//! `il_cli map` (T4-043, Agent Interface Spec §8.4, REQ-AGT-032): a battle
//! map made, checked and drawn from the command line, with no window and no
//! GPU. `apply` runs a map script through the editor's core
//! (`il_mapedit::script`) and saves as the editor's Save does; `check`
//! prints the editor's diagnostics for a script's map or a map of the
//! content; `plot` draws the map, its deployment zones, its reinforcement
//! edges and the nav preview.
//!
//! The editing itself is `il_mapedit`'s, float code as the editor's always
//! was; this file holds none.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use il_core::{S, Scalar, V2};
use il_data::{ContentId, Diagnostic, MapEdge, Registries, Severity};
use il_mapedit::script::{self, ScriptError};
use il_mapedit::{MapDocument, MapSession};
use serde_json::{Value, json};

use crate::codes;
use crate::output::{CliError, DiagnosticOut, ExitClass, Outcome, bad_argument, display_path};
use crate::plot::{self, Scale, WIDTH_RANGE};
use crate::raster::{Px, Rgb};

/// The version of the map picture's sidecar.
pub const SIDECAR_VERSION: u32 = 1;
/// A passable nav cell whose corridor is narrower than this is marked: a
/// regiment in line has to change to a column there (the editor's preview).
pub const NARROW_CORRIDOR_M: i32 = 12;

const IMPASSABLE: Rgb = [40, 20, 20];
const COSTLY: Rgb = [230, 190, 60];
const NARROW: Rgb = [230, 60, 200];

/// Where the map of a `map` command comes from.
pub struct Source {
    /// A script file, or a map's Content ID.
    pub what: String,
    pub content_root: PathBuf,
    pub mods: Vec<PathBuf>,
}

impl Source {
    fn roots(&self) -> Vec<PathBuf> {
        let mut roots = vec![self.content_root.clone()];
        roots.extend(self.mods.iter().cloned());
        roots
    }

    /// The script file, when the source is one: a path that exists, or a
    /// name that is no Content ID (so a mistyped path is reported as a
    /// missing file, not as an unknown map).
    pub(crate) fn script_path(&self) -> Option<PathBuf> {
        let path = PathBuf::from(&self.what);
        (path.is_file() || ContentId::new(&self.what).is_err()).then_some(path)
    }
}

/// A session opened from a source, and what it was opened from.
pub struct Opened {
    pub session: MapSession,
    /// The script's path, when a script made the map.
    pub script: Option<PathBuf>,
    /// The script's operations applied.
    pub operations: usize,
    /// Built campaign maps left out of the content the script was applied
    /// on ([`crate::made::load_for_maps`]).
    pub set_aside: Vec<String>,
}

fn script_fault(e: ScriptError, file: &Path) -> anyhow::Error {
    let mut err = CliError::new(ExitClass::GameFault, e.code, e.message).file(file);
    if e.line > 0 {
        err = err.at(e.line, e.col);
    }
    err.into()
}

/// The map of `source`: a script applied, or a map of the loaded content
/// opened as the editor opens it.
pub fn open(source: &Source) -> anyhow::Result<Opened> {
    // A script does not need the game's built campaign maps to load.
    let (regs, set_aside) = if source.script_path().is_some() {
        crate::made::load_for_maps(&source.content_root, &source.mods)?
    } else {
        (
            crate::load_registries_with_mods(&source.content_root, &source.mods)?,
            Vec::new(),
        )
    };
    let mut opened = open_with(source, regs)?;
    opened.set_aside = set_aside;
    Ok(opened)
}

fn open_with(source: &Source, regs: Arc<Registries>) -> anyhow::Result<Opened> {
    let roots = source.roots();
    if let Some(path) = source.script_path() {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading the map script {}", path.display()))?;
        let parsed = script::parse(&text).map_err(|e| script_fault(e, &path))?;
        let session = script::apply(&parsed, regs, roots, &display_path(&path))
            .map_err(|e| script_fault(e, &path))?;
        return Ok(Opened {
            session,
            operations: parsed.ops.len(),
            script: Some(path),
            set_aside: Vec::new(),
        });
    }
    let id = ContentId::new(&source.what).map_err(|e| bad_argument(e.to_string()))?;
    let doc = MapDocument::from_registry(&regs, &id, &roots).map_err(|e| {
        bad_argument(format!(
            "{e}: give a map's Content ID (`il_cli describe registry --kind maps` lists them) or a map script file"
        ))
    })?;
    let session = MapSession::open(doc, regs, roots, None)
        .with_context(|| format!("opening the map {id}"))?;
    Ok(Opened {
        session,
        script: None,
        operations: 0,
        set_aside: Vec::new(),
    })
}

/// The editor's diagnostics as the envelope's, named after the script or
/// the map instead of the editor's document.
fn diagnostics_out(opened: &Opened) -> Vec<DiagnosticOut> {
    let name = match &opened.script {
        Some(path) => display_path(path),
        None => opened.session.doc.def.id.as_str().to_string(),
    };
    let mut sorted: Vec<&Diagnostic> = opened.session.diagnostics.iter().collect();
    // Warnings first, then errors, as `validate` prints them.
    sorted.sort_by_key(|d| d.is_error());
    sorted
        .into_iter()
        .map(|d| {
            let mut out = DiagnosticOut::new(d.code, d.severity, d.message.clone());
            out.file = Some(name.clone());
            out.field = (!d.field.is_empty()).then(|| d.field.clone());
            out.expected = d.expected.clone();
            if let Some(hint) = &d.hint {
                out.hint = Some(hint.clone());
            }
            out
        })
        .collect()
}

fn print_diagnostics(found: &[DiagnosticOut], out: &mut dyn Write) -> std::io::Result<()> {
    for d in found {
        let field = d
            .field
            .as_deref()
            .map_or(String::new(), |f| format!(" {f}"));
        writeln!(
            out,
            "{}[{}] {}{field}: {}",
            d.severity,
            d.code,
            d.file.as_deref().unwrap_or(""),
            d.message
        )?;
    }
    Ok(())
}

fn counts(session: &MapSession) -> (usize, usize) {
    let errors = session
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    (errors, session.diagnostics.len() - errors)
}

fn summary(opened: &Opened) -> Value {
    let d = &opened.session.doc.def;
    let (errors, warnings) = counts(&opened.session);
    json!({
        "map": d.id.as_str(),
        "script": opened.script.as_deref().map(display_path),
        "operations": opened.operations,
        "size_mm": [plot::mm(d.size.w), plot::mm(d.size.h)],
        "zones": d.zones.len() + opened.session.doc.raster_zones.len(),
        "rivers": d.rivers.len(),
        "deployment": d.deployment.iter().map(|z| z.side).collect::<Vec<_>>(),
        "errors": errors,
        "warnings": warnings,
    })
}

pub struct ApplyOptions {
    pub source: Source,
    /// The mod folder the map is saved into.
    pub out: PathBuf,
}

/// `map apply`: the script applied and the map saved into `opts.out`, as
/// the editor's Save writes it. An error among the diagnostics saves
/// nothing (exit code 1), as it blocks the editor's Save.
pub fn apply(opts: &ApplyOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    apply_with(opts, false, out)
}

/// [`apply`], which keeps the record of what it made ([`crate::made`]).
/// With `prune` it also deletes the files a script of the mod folder had
/// made when that script is gone or now makes another map (T5-083): those
/// on the record `maps_src/made.json`, and no other.
pub fn apply_with(
    opts: &ApplyOptions,
    prune: bool,
    out: &mut dyn Write,
) -> anyhow::Result<Outcome> {
    if opts.source.script_path().is_none() {
        return Err(bad_argument(format!(
            "map apply takes a map script file; `{}` is a Content ID (use `map check` or `map plot` for a map of the content)",
            opts.source.what
        )));
    }
    let mut opened = open(&opts.source)?;
    opened.session.target = display_path(&opts.out);
    opened.session.refresh_diagnostics();
    let found = diagnostics_out(&opened);
    print_diagnostics(&found, out)?;
    let (errors, _) = counts(&opened.session);
    let mut data = summary(&opened);
    data["out"] = json!(display_path(&opts.out));
    data["files"] = json!([]);
    data["record"] = json!(display_path(&opts.out.join(crate::made::MAPS_RECORD)));
    data["stale"] = json!([]);
    data["pruned"] = json!(prune);
    if errors > 0 {
        writeln!(out, "{errors} errors: nothing saved")?;
        return Ok(Outcome {
            class: ExitClass::GameFault,
            data,
            diagnostics: found,
        });
    }
    let Some(saved) = opened.session.save() else {
        let why = opened.session.note.clone().unwrap_or_default();
        return Err(CliError::new(ExitClass::Stopped, codes::UNREADABLE, why)
            .file(&opts.out)
            .into());
    };
    let mut files = Vec::new();
    for path in [&saved.json5, &saved.hgt] {
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        writeln!(out, "wrote {} ({bytes} bytes)", display_path(path))?;
        files.push(display_path(path));
    }
    // The record (T5-083): what this script made, when the script is one
    // of the folder's own. A script kept elsewhere is not recorded, since
    // nothing in the folder says whether it is still there.
    let own = opened
        .script
        .as_deref()
        .and_then(|script| crate::made::under(&opts.out, script));
    let made: Vec<(String, String)> = own
        .iter()
        .flat_map(|source| {
            [&saved.json5, &saved.hgt]
                .into_iter()
                .filter_map(|file| crate::made::under(&opts.out, file))
                .map(move |file| (file, source.clone()))
        })
        .collect();
    let sources: Vec<String> = own.into_iter().collect();
    let kept = crate::made::update(
        &opts.out,
        &crate::made::Run {
            by: "il_cli map apply",
            record: crate::made::MAPS_RECORD,
            within: &["content/maps/", "assets/maps/"],
            sources: &sources,
            made: &made,
            prune,
        },
    )
    .map_err(|e| {
        CliError::new(ExitClass::Stopped, codes::UNREADABLE, e.to_string()).file(&opts.out)
    })?;
    for built in &opened.set_aside {
        writeln!(
            out,
            "{}",
            crate::made::stale_campaign_line(&opts.source.content_root, built)
        )?;
    }
    crate::made::print(
        &opts.out,
        crate::made::MAPS_RECORD,
        &kept,
        prune,
        "map script",
        out,
    )?;
    writeln!(
        out,
        "{}: {} operations applied",
        opened.session.doc.def.id, opened.operations
    )?;
    data["files"] = json!(files);
    data["stale"] = crate::made::stale_json(&opts.out, &kept);
    Ok(Outcome::ok(data).with(found))
}

pub struct CheckOptions {
    pub source: Source,
    /// The mod folder the map would be saved into: adds the editor's check
    /// of the map's namespace against that mod's.
    pub target: Option<PathBuf>,
    pub deny_warnings: bool,
}

/// `map check`: the editor's diagnostics for the map, nothing saved. An
/// error is exit code 1; so is a warning with `--deny-warnings`.
pub fn check(opts: &CheckOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let mut opened = open(&opts.source)?;
    if let Some(target) = &opts.target {
        opened.session.target = display_path(target);
        opened.session.refresh_diagnostics();
    }
    let mut found = diagnostics_out(&opened);
    print_diagnostics(&found, out)?;
    let (errors, warnings) = counts(&opened.session);
    writeln!(
        out,
        "{}: {errors} errors, {warnings} warnings",
        opened.session.doc.def.id
    )?;
    let data = summary(&opened);
    if errors == 0 && !(opts.deny_warnings && warnings > 0) {
        return Ok(Outcome::ok(data).with(found));
    }
    if errors == 0 {
        found.push(DiagnosticOut::error(
            codes::WARNINGS_DENIED,
            format!("{warnings} warnings with --deny-warnings"),
        ));
    }
    Ok(Outcome {
        class: ExitClass::GameFault,
        data,
        diagnostics: found,
    })
}

pub struct PlotOptions {
    pub source: Source,
    /// The PNG; the sidecar is the same path with the extension `json`.
    pub out: PathBuf,
    pub width: u32,
}

fn edge_name(edge: MapEdge) -> &'static str {
    match edge {
        MapEdge::North => "north",
        MapEdge::South => "south",
        MapEdge::East => "east",
        MapEdge::West => "west",
    }
}

fn pixels(scale: Scale, points: &[V2]) -> Vec<Px> {
    points.iter().map(|p| plot::point(scale, *p)).collect()
}

fn pairs(points: &[Px]) -> Vec<Value> {
    points.iter().map(|(x, y)| json!([x, y])).collect()
}

/// `map plot`: the map from above on the CPU. The ground as `il_cli plot`
/// draws it, then the nav preview (cells no soldier can enter darkened,
/// cells that cost more than open ground tinted, narrow corridors dotted),
/// the deployment polygons and the reinforcement edges in their side's
/// colour. The sidecar says where each of these is in the picture.
pub fn plot(opts: &PlotOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    if !WIDTH_RANGE.contains(&opts.width) {
        return Err(bad_argument(format!(
            "--width takes {} to {} pixels",
            WIDTH_RANGE.start(),
            WIDTH_RANGE.end()
        )));
    }
    let mut opened = open(&opts.source)?;
    let s = &mut opened.session;
    // A script's last strokes may still be waiting for the preview's worker.
    s.nav.rebuild_now(&s.loaded, &s.regs);
    let scale = Scale::of_map(&s.loaded, opts.width);
    let mut canvas = plot::terrain_of(&s.loaded, &s.regs, opts.width);

    let (mut impassable, mut costly, mut narrow) = (0u32, 0u32, 0u32);
    let mut nav_cell = 0i64;
    let mut nav_dims = (0u32, 0u32);
    if let Some(nav) = s.nav.grid.clone() {
        nav_cell = plot::mm(nav.cell());
        nav_dims = (nav.cols(), nav.rows());
        let corridor = S::from_i32(NARROW_CORRIDOR_M);
        for cy in 0..nav.rows() {
            for cx in 0..nav.cols() {
                let cost = nav.cost(cx, cy);
                let (x0, y0) = (i64::from(cx) * nav_cell, i64::from(cy) * nav_cell);
                let a = scale.pixel((x0, y0 + nav_cell));
                let b = scale.pixel((x0 + nav_cell, y0));
                // Half-open, and never thinner than a pixel.
                let (x1, y1) = (b.0.max(a.0 + 1), b.1.max(a.1 + 1));
                if cost == 0 {
                    impassable += 1;
                    canvas.blend_rect(a.0, a.1, x1, y1, IMPASSABLE, 120);
                    continue;
                }
                if cost > 100 {
                    costly += 1;
                    canvas.blend_rect(a.0, a.1, x1, y1, COSTLY, 70);
                }
                let run = nav.passable_run_x(cx, cy).min(nav.passable_run_y(cx, cy));
                if S::from_i32(i32::from(run)) * nav.cell() < corridor {
                    narrow += 1;
                    canvas.set((a.0 + x1 - 1) / 2, (a.1 + y1 - 1) / 2, NARROW);
                }
            }
        }
    }

    let def = &s.doc.def;
    let mut deployment = Vec::new();
    for zone in &def.deployment {
        let corners = pixels(scale, &zone.polygon);
        canvas.outline(&corners, plot::side_colour(zone.side));
        deployment.push(json!({
            "side": zone.side,
            "polygon": pairs(&corners),
            "bounds": plot::bounds(&corners),
        }));
    }
    let (w, h) = (canvas.width() as i32, canvas.height() as i32);
    let mut edges = Vec::new();
    for e in &def.reinforcement_edges {
        // A band three pixels deep along the edge; the bounds have both ends in.
        let rect = match e.edge {
            MapEdge::South => [0, h - 3, w - 1, h - 1],
            MapEdge::North => [0, 0, w - 1, 2],
            MapEdge::West => [0, 0, 2, h - 1],
            MapEdge::East => [w - 3, 0, w - 1, h - 1],
        };
        canvas.fill_rect(
            rect[0],
            rect[1],
            rect[2] + 1,
            rect[3] + 1,
            plot::side_colour(e.side),
        );
        edges.push(json!({ "side": e.side, "edge": edge_name(e.edge), "bounds": rect }));
    }
    let rivers: Vec<Value> = def
        .rivers
        .iter()
        .map(|r| {
            json!({
                "width_mm": plot::mm(r.width),
                "points": pairs(&pixels(scale, &r.points)),
            })
        })
        .collect();
    let zones: Vec<Value> = def
        .zones
        .iter()
        .map(|z| {
            json!({
                "zone": z.type_id.as_str(),
                "bounds": plot::bounds(&pixels(scale, &z.polygon)),
            })
        })
        .collect();

    let png = crate::genart::encode_png(canvas.rgba(), canvas.width(), canvas.height())?;
    if let Some(dir) = opts.out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    std::fs::write(&opts.out, &png).with_context(|| format!("writing {}", opts.out.display()))?;
    let checksum = plot::checksum(&png);
    let sidecar_path = opts.out.with_extension("json");
    let image = opts
        .out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let sidecar = json!({
        "sidecar_version": SIDECAR_VERSION,
        "map": def.id.as_str(),
        "script": opened.script.as_deref().map(display_path),
        "image": image,
        "width": canvas.width(),
        "height": canvas.height(),
        "checksum": checksum,
        "size_mm": [scale.map_w, scale.map_h],
        "deployment": deployment,
        "edges": edges,
        "rivers": rivers,
        "zones": zones,
        "nav": {
            "cell_mm": nav_cell,
            "cols": nav_dims.0,
            "rows": nav_dims.1,
            "impassable": impassable,
            "costly": costly,
            "narrow": narrow,
            "narrow_under_mm": i64::from(NARROW_CORRIDOR_M) * 1000,
        },
    });
    std::fs::write(
        &sidecar_path,
        format!("{}\n", serde_json::to_string_pretty(&sidecar)?),
    )
    .with_context(|| format!("writing {}", sidecar_path.display()))?;
    writeln!(
        out,
        "wrote {} ({} bytes)",
        display_path(&opts.out),
        png.len()
    )?;
    let bytes = std::fs::metadata(&sidecar_path)
        .map(|m| m.len())
        .unwrap_or(0);
    writeln!(out, "wrote {} ({bytes} bytes)", display_path(&sidecar_path))?;
    let mut data = summary(&opened);
    data["image"] = json!(display_path(&opts.out));
    data["sidecar"] = json!(display_path(&sidecar_path));
    data["width"] = json!(canvas.width());
    data["height"] = json!(canvas.height());
    data["checksum"] = json!(checksum);
    Ok(Outcome::ok(data))
}
