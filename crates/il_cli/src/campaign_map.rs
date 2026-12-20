//! `il_cli campaign map` (T5-013, Agent Interface Spec §8.8, REQ-AGT-032):
//! a campaign map made, checked and drawn from the command line. `apply`
//! builds the map a campaign map script describes
//! (`il_mapedit::campaign_script`) and writes `content/campaign/<item>.json5`;
//! `check` prints what the script's geometry and the loader's checks find,
//! for a script's map or a map of the content; `plot` draws the provinces,
//! the edges, the settlements and who starts where, with no GPU.
//!
//! The geometry is `il_mapedit`'s, on an integer grid of 1/100 of a map
//! unit; this file scales it to pixels with integers and holds no float.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use il_data::{CampaignMap, ContentId, Registries};
use il_mapedit::campaign_script::{self, EdgeKind, G, GRID, Layout};
use serde_json::{Value, json};

use crate::codes;
use crate::map::Source;
use crate::output::{CliError, DiagnosticOut, ExitClass, Outcome, bad_argument, display_path};
use crate::plot::{self, WIDTH_RANGE};
use crate::raster::{Canvas, Px, Rgb, text_width};

/// The version of the campaign map picture's sidecar.
pub const SIDECAR_VERSION: u32 = 1;

const SEA: Rgb = [52, 86, 128];
const LOOSE: Rgb = [128, 128, 120];
const REBELS: Rgb = [176, 166, 140];
const BORDER: Rgb = [36, 36, 36];
const INK: Rgb = [16, 16, 16];
const PAPER: Rgb = [250, 250, 244];

/// A campaign map opened from a source, with what was found on the way.
pub struct Opened {
    /// The map's Content ID.
    pub id: String,
    /// The script's path, when a script made the map.
    pub script: Option<PathBuf>,
    pub layout: Layout,
    /// The map as the loader resolves it; `None` when a script's errors
    /// left no map to resolve.
    pub map: Option<CampaignMap>,
    /// The content file's text, for a script without errors.
    pub text: Option<String>,
    pub found: Vec<DiagnosticOut>,
    pub regs: Arc<Registries>,
    /// Built campaign maps left out of the content the script was built
    /// on ([`crate::made::load_for_maps`]).
    pub set_aside: Vec<String>,
}

impl Opened {
    fn errors(&self) -> usize {
        self.found.iter().filter(|d| d.severity == "error").count()
    }

    fn warnings(&self) -> usize {
        self.found
            .iter()
            .filter(|d| d.severity == "warning")
            .count()
    }

    fn edges(&self) -> usize {
        self.layout
            .provinces
            .iter()
            .map(|p| p.neighbours.len())
            .sum::<usize>()
            / 2
    }

    fn summary(&self) -> Value {
        json!({
            "map": self.id,
            "script": self.script.as_deref().map(display_path),
            "grid": GRID,
            "size": [self.layout.size.0, self.layout.size.1],
            "provinces": self.layout.provinces.len(),
            "edges": self.edges(),
            "errors": self.errors(),
            "warnings": self.warnings(),
        })
    }
}

/// The campaign map of `source`: a script built, or a map of the loaded
/// content.
pub fn open(source: &Source) -> anyhow::Result<Opened> {
    // A script does not need the built maps to load, the one it makes
    // least of all.
    let (regs, set_aside) = if source.script_path().is_some() {
        crate::made::load_for_maps(&source.content_root, &source.mods)?
    } else {
        (
            crate::load_registries_with_mods(&source.content_root, &source.mods)?,
            Vec::new(),
        )
    };
    let Some(path) = source.script_path() else {
        let id = ContentId::new(&source.what).map_err(|e| bad_argument(e.to_string()))?;
        let Some(handle) = regs.campaign_maps.lookup(&id) else {
            return Err(bad_argument(format!(
                "no campaign map {id}: give a campaign map's Content ID (`il_cli describe registry --kind campaign` lists them) or a campaign map script file"
            )));
        };
        let map = regs.campaign_maps.get(handle).clone();
        let layout = campaign_script::layout_of(&map);
        // Named after the map, as a script's findings are after the script.
        let found = overlap_warnings(&layout, id.as_str());
        return Ok(Opened {
            id: id.as_str().to_string(),
            script: None,
            layout,
            map: Some(map),
            text: None,
            found,
            regs,
            set_aside,
        });
    };
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("reading the campaign map script {}", path.display()))?;
    let script = campaign_script::parse(&text).map_err(|e| {
        let mut err = CliError::new(ExitClass::GameFault, e.code, e.message).file(&path);
        if e.line > 0 {
            err = err.at(e.line, e.col);
        }
        anyhow::Error::from(err)
    })?;
    let name = display_path(&path);
    let built = campaign_script::build(&script, &name);
    let mut found: Vec<DiagnosticOut> = built
        .findings
        .iter()
        .map(|f| {
            let mut d = DiagnosticOut::new(f.code, f.severity, f.message.clone());
            d.file = Some(name.clone());
            d.field = Some(f.field.clone());
            if f.line > 0 {
                d.line = Some(f.line);
                d.column = Some(f.col);
            }
            d
        })
        .collect();
    // The loader's own checks, on the document the script makes: the start
    // block, the graph, a battle map for every terrain, the rules files.
    let mut map = None;
    if let Some(document) = &built.document {
        match il_data::check_campaign_map(&regs, document) {
            Ok((resolved, diags)) => {
                for d in diags {
                    let mut out = DiagnosticOut::new(d.code, d.severity, d.message);
                    out.file = Some(name.clone());
                    out.field = (!d.field.is_empty()).then_some(d.field);
                    out.expected = d.expected;
                    found.push(out);
                }
                map = Some(resolved);
            }
            Err(why) => {
                let mut d = DiagnosticOut::error(
                    il_data::codes::CAMPAIGN_SCRIPT_INVALID,
                    format!(
                        "the map this script makes is no campaign map (`il_cli schema campaign-map`): {why}"
                    ),
                );
                d.file = Some(name.clone());
                found.push(d);
            }
        }
    }
    found.extend(overlap_warnings(&built.layout, &name));
    // Warnings first, then errors, as `validate` prints them.
    found.sort_by_key(|d| d.severity == "error");
    let errors = found.iter().any(|d| d.severity == "error");
    Ok(Opened {
        id: script.map.id.as_str().to_string(),
        script: Some(path),
        layout: built.layout,
        map,
        text: built.text.filter(|_| !errors),
        found,
        regs,
        set_aside,
    })
}

fn overlap_warnings(layout: &Layout, file: &str) -> Vec<DiagnosticOut> {
    campaign_script::overlaps(layout)
        .into_iter()
        .map(|(a, b, at)| {
            let mut d = DiagnosticOut::warning(
                il_data::codes::CAMPAIGN_OVERLAP,
                format!(
                    "the outlines of {:?} and {:?} overlap around [{}, {}]",
                    layout.provinces[a].id,
                    layout.provinces[b].id,
                    campaign_script::units(at.0),
                    campaign_script::units(at.1)
                ),
            );
            d.file = Some(file.to_string());
            d.field = Some(format!("provinces[{b}].polygon"));
            d
        })
        .collect()
}

fn print_diagnostics(found: &[DiagnosticOut], out: &mut dyn Write) -> std::io::Result<()> {
    for d in found {
        let place = match (d.file.as_deref(), d.line) {
            (Some(file), Some(line)) => format!("{file}:{line}"),
            (Some(file), None) => file.to_string(),
            _ => String::new(),
        };
        let field = d
            .field
            .as_deref()
            .map_or(String::new(), |f| format!(" {f}"));
        writeln!(
            out,
            "{}[{}] {place}{field}: {}",
            d.severity, d.code, d.message
        )?;
    }
    Ok(())
}

pub struct ApplyOptions {
    pub source: Source,
    /// The game folder the map is written into.
    pub out: PathBuf,
    /// Delete the map a script that is gone, or that now makes another
    /// map, had made.
    pub prune: bool,
}

/// `campaign map apply`: the script's map written to
/// `<out>/content/campaign/<item>.json5`. An error among the diagnostics
/// writes nothing (exit code 1).
pub fn apply(opts: &ApplyOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    if opts.source.script_path().is_none() {
        return Err(bad_argument(format!(
            "campaign map apply takes a campaign map script file; `{}` is a Content ID (use `campaign map check` or `campaign map plot` for a map of the content)",
            opts.source.what
        )));
    }
    let opened = open(&opts.source)?;
    print_diagnostics(&opened.found, out)?;
    let mut data = opened.summary();
    data["out"] = json!(display_path(&opts.out));
    data["files"] = json!([]);
    data["record"] = json!(display_path(&opts.out.join(crate::made::CAMPAIGN_RECORD)));
    data["stale"] = json!([]);
    data["pruned"] = json!(opts.prune);
    let Some(text) = &opened.text else {
        writeln!(out, "{} errors: nothing written", opened.errors())?;
        return Ok(Outcome {
            class: ExitClass::GameFault,
            data,
            diagnostics: opened.found,
        });
    };
    let item = opened.id.split_once(':').map_or("", |(_, item)| item);
    let file = opts
        .out
        .join("content/campaign")
        .join(format!("{item}.json5"));
    let unreadable = |e: std::io::Error, at: &PathBuf| {
        anyhow::Error::from(
            CliError::new(ExitClass::Stopped, codes::UNREADABLE, e.to_string()).file(at),
        )
    };
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| unreadable(e, &file))?;
    }
    std::fs::write(&file, text).map_err(|e| unreadable(e, &file))?;
    writeln!(out, "wrote {} ({} bytes)", display_path(&file), text.len())?;
    // A built map that no longer loaded and is not the one just written.
    let written = crate::made::under(&opts.source.content_root, &file);
    for built in &opened.set_aside {
        if written.as_ref() != Some(built) {
            writeln!(
                out,
                "{}",
                crate::made::stale_campaign_line(&opts.source.content_root, built)
            )?;
        }
    }
    // The record: what this script made, when the script is the folder's own.
    let own = opened
        .script
        .as_deref()
        .and_then(|script| crate::made::under(&opts.out, script));
    let made: Vec<(String, String)> = own
        .iter()
        .filter_map(|source| {
            crate::made::under(&opts.out, &file).map(|made| (made, source.clone()))
        })
        .collect();
    let sources: Vec<String> = own.into_iter().collect();
    let kept = crate::made::update(
        &opts.out,
        &crate::made::Run {
            by: "il_cli campaign map apply",
            record: crate::made::CAMPAIGN_RECORD,
            within: &["content/campaign/"],
            sources: &sources,
            made: &made,
            prune: opts.prune,
        },
    )
    .map_err(|e| unreadable(e, &opts.out))?;
    crate::made::print(
        &opts.out,
        crate::made::CAMPAIGN_RECORD,
        &kept,
        opts.prune,
        "campaign map script",
        out,
    )?;
    writeln!(
        out,
        "{}: {} provinces, {} edges",
        opened.id,
        opened.layout.provinces.len(),
        opened.edges()
    )?;
    data["files"] = json!([display_path(&file)]);
    data["stale"] = crate::made::stale_json(&opts.out, &kept);
    Ok(Outcome::ok(data).with(opened.found))
}

pub struct CheckOptions {
    pub source: Source,
    pub deny_warnings: bool,
}

/// `campaign map check`: what the geometry and the loader's checks find,
/// nothing written. An error is exit code 1; so is a warning with
/// `--deny-warnings`.
pub fn check(opts: &CheckOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let opened = open(&opts.source)?;
    print_diagnostics(&opened.found, out)?;
    let (errors, warnings) = (opened.errors(), opened.warnings());
    writeln!(out, "{}: {errors} errors, {warnings} warnings", opened.id)?;
    let data = opened.summary();
    let mut found = opened.found;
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

/// Map units on the grid to pixels, y up to y down.
#[derive(Clone, Copy)]
struct Scale {
    size: G,
    width: i64,
    height: i64,
}

impl Scale {
    fn of(size: G, width: u32) -> Self {
        let width = i64::from(width);
        let height = (width * size.1.max(1) / size.0.max(1)).max(1);
        Self {
            size: (size.0.max(1), size.1.max(1)),
            width,
            height,
        }
    }

    fn pixel(self, p: G) -> Px {
        let x = (p.0 * self.width / self.size.0).clamp(0, self.width - 1);
        let y = (p.1 * self.height / self.size.1).clamp(0, self.height - 1);
        (x as i32, (self.height - 1 - y) as i32)
    }
}

/// Fills a ring, any shape, by scan lines: a pixel is inside when an odd
/// number of edges lie to its west.
fn fill_ring(canvas: &mut Canvas, ring: &[Px], colour: Rgb) {
    let Some(top) = ring.iter().map(|p| p.1).min() else {
        return;
    };
    let bottom = ring.iter().map(|p| p.1).max().unwrap_or(top);
    for y in top..=bottom {
        let mut xs: Vec<i32> = Vec::new();
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            if (a.1 <= y) != (b.1 <= y) {
                xs.push(a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1));
            }
        }
        xs.sort_unstable();
        for pair in xs.as_chunks::<2>().0 {
            canvas.fill_rect(pair[0], y, pair[1] + 1, y + 1, colour);
        }
    }
}

/// A faction's colour made pale, so that borders and names read on it.
fn pale(c: [u8; 3]) -> Rgb {
    c.map(|v| ((u16::from(v) * 3 + 255 * 2) / 5) as u8)
}

fn edge_colour(kind: EdgeKind) -> Rgb {
    match kind {
        EdgeKind::Land | EdgeKind::None => [96, 72, 48],
        EdgeKind::RiverCrossing => [40, 110, 220],
        EdgeKind::MountainPass => [110, 110, 110],
        EdgeKind::Sea => [222, 232, 250],
    }
}

fn pair(p: (i64, i64)) -> Value {
    json!([p.0, p.1])
}

/// `campaign map plot`: the map from above on the CPU. The sea, the land
/// no province reaches, each province in its starting owner's colour, the
/// borders, the edges between settlements coloured by kind (a road drawn
/// twice as thick), the settlements sized by tier, and each province's id.
/// The sidecar lists every province with its centre, area, neighbours and
/// owner, and where it is in the picture.
pub fn plot(opts: &PlotOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    if !WIDTH_RANGE.contains(&opts.width) {
        return Err(bad_argument(format!(
            "--width takes {} to {} pixels",
            WIDTH_RANGE.start(),
            WIDTH_RANGE.end()
        )));
    }
    let opened = open(&opts.source)?;
    let layout = &opened.layout;
    let scale = Scale::of(layout.size, opts.width);
    let mut canvas = Canvas::new(scale.width as u32, scale.height as u32, SEA);
    let pixels = |ring: &[G]| -> Vec<Px> { ring.iter().map(|p| scale.pixel(*p)).collect() };
    for ring in &layout.land {
        fill_ring(&mut canvas, &pixels(ring), LOOSE);
    }

    // Who holds each province at the start.
    let owner = |i: usize| -> Option<(String, Rgb)> {
        let map = opened.map.as_ref()?;
        let id = &layout.provinces.get(i)?.id;
        let (faction, handle) = match map.start_owner(id) {
            Some(k) => (&map.start.factions[k].faction, map.start.factions[k].handle),
            None => (&map.start.rebels, None),
        };
        let colour = handle.map_or(REBELS, |h| {
            pale(opened.regs.factions.get(h).colour_primary.0)
        });
        Some((faction.as_str().to_string(), colour))
    };
    for (i, p) in layout.provinces.iter().enumerate() {
        let colour = owner(i).map_or(REBELS, |(_, c)| c);
        fill_ring(&mut canvas, &pixels(&p.ring), colour);
    }
    for p in &layout.provinces {
        if p.ring.len() >= 3 {
            canvas.outline(&pixels(&p.ring), BORDER);
        }
    }
    for (i, p) in layout.provinces.iter().enumerate() {
        for e in p.neighbours.iter().filter(|e| e.to > i) {
            let (a, b) = (scale.pixel(p.at), scale.pixel(layout.provinces[e.to].at));
            let colour = edge_colour(e.kind);
            canvas.line(a, b, colour);
            if e.road {
                canvas.line((a.0 + 1, a.1), (b.0 + 1, b.1), colour);
                canvas.line((a.0, a.1 + 1), (b.0, b.1 + 1), colour);
            }
        }
    }
    let tier = |i: usize| -> Option<u8> {
        let map = opened.map.as_ref()?;
        Some(map.provinces.get(i)?.settlement.tier)
    };
    let mut rows = Vec::new();
    for (i, p) in layout.provinces.iter().enumerate() {
        let at = scale.pixel(p.at);
        let radius = 1 + i32::from(tier(i).unwrap_or(1));
        canvas.disc(at, radius + 1, INK);
        canvas.disc(at, radius, PAPER);
        let label_x = (at.0 - text_width(&p.id, 1) / 2).max(0);
        canvas.text(label_x, at.1 + radius + 3, &p.id, INK, 1);
        let ring = pixels(&p.ring);
        let terrain = opened
            .map
            .as_ref()
            .and_then(|m| m.provinces.get(i))
            .map(|d| d.terrain.clone());
        let centre = scale.pixel(p.centre);
        let bounds = if ring.is_empty() {
            Value::Null
        } else {
            json!(plot::bounds(&ring))
        };
        let neighbours: Vec<Value> = p
            .neighbours
            .iter()
            .map(|e| {
                json!({
                    "province": layout.provinces[e.to].id,
                    "kind": e.kind.name(),
                    "road": e.road,
                    "cost": e.cost,
                })
            })
            .collect();
        rows.push(json!({
            "id": p.id,
            "terrain": terrain,
            "owner": owner(i).map(|(id, _)| id),
            "tier": tier(i),
            "at": pair(p.at),
            "at_px": [at.0, at.1],
            "centre": pair(p.centre),
            "centre_px": [centre.0, centre.1],
            "area": p.area,
            "coastal": p.coastal,
            "bounds": bounds,
            "neighbours": neighbours,
        }));
    }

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
    let unreached: Vec<Value> = layout
        .loose
        .iter()
        .map(|ring| json!({ "bounds": plot::bounds(&pixels(ring)), "corners": ring.len() }))
        .collect();
    let sidecar = json!({
        "sidecar_version": SIDECAR_VERSION,
        "map": opened.id,
        "script": opened.script.as_deref().map(display_path),
        "image": image,
        "width": canvas.width(),
        "height": canvas.height(),
        "checksum": checksum,
        "grid": GRID,
        "size": [layout.size.0, layout.size.1],
        "provinces": rows,
        "unreached": unreached,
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
    let mut data = opened.summary();
    data["image"] = json!(display_path(&opts.out));
    data["sidecar"] = json!(display_path(&sidecar_path));
    data["width"] = json!(canvas.width());
    data["height"] = json!(canvas.height());
    data["checksum"] = json!(checksum);
    Ok(Outcome::ok(data))
}
