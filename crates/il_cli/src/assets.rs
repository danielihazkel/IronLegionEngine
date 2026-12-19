//! `il_cli assets` (T4-040, Agent Interface Spec §8.5 to §8.7,
//! REQ-AGT-030): what a game is seen and heard through, brought in, packed,
//! checked and shown, with no window, no GPU and no audio device.
//!
//! `gen` renders the recipes that describe what to synthesise (sounds,
//! T4-042; the drawn sprites arrive with T4-041); `import` brings frames
//! or a sample from outside into `assets_src/`; `pack` lays the frames of
//! the `frames` recipes into sheets with their sprite sets and copies the
//! samples into `assets/`; `lint` holds every
//! sheet and sample the game's content names to what a person would see or
//! hear; `sheet` draws contact sheets to look at. The work is
//! `il_assets`'s; this file reads the command line, writes the files and
//! reports.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;
use il_assets::import::{self, ImportError, SpriteImport};
use il_assets::lint::{self, Level};
use il_assets::pack::{self, Fault, Made};
use il_assets::sheet::{self, Contact};
use il_assets::{png_io, raster};
use serde_json::{Value, json};

use crate::codes;
use crate::output::{CliError, DiagnosticOut, ExitClass, Outcome, bad_argument, display_path};
use crate::plot;

/// The version of a contact sheet's sidecar.
pub const SIDECAR_VERSION: u32 = 1;

/// A fault as a diagnostic. Its file lies under `game`, or is shown as it
/// was given when there is none (an import's source is outside the game).
fn fault_out(game: Option<&Path>, fault: &Fault) -> DiagnosticOut {
    let file = match game {
        Some(game) => game.join(&fault.file),
        None => PathBuf::from(&fault.file),
    };
    let mut d = DiagnosticOut::error(fault.code, fault.message.clone()).file(&file);
    if fault.line > 0 {
        d.line = Some(fault.line);
        d.column = Some(fault.col);
    }
    d
}

fn print(found: &[DiagnosticOut], out: &mut dyn Write) -> std::io::Result<()> {
    for d in found {
        writeln!(
            out,
            "{}[{}] {}: {}",
            d.severity,
            d.code,
            d.file.as_deref().unwrap_or(""),
            d.message
        )?;
    }
    Ok(())
}

fn unwritable(game: &Path, e: std::io::Error) -> anyhow::Error {
    CliError::new(ExitClass::Stopped, codes::UNREADABLE, e.to_string())
        .file(game)
        .into()
}

/// Writes every file, whether it changed or not, and prints a line each.
fn write_all(game: &Path, made: &[Made], out: &mut dyn Write) -> anyhow::Result<Vec<String>> {
    let mut files = Vec::new();
    for file in made {
        let path = game.join(&file.path);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        std::fs::write(&path, &file.bytes)
            .with_context(|| format!("writing {}", path.display()))?;
        writeln!(
            out,
            "wrote {} ({} bytes)",
            display_path(&path),
            file.bytes.len()
        )?;
        files.push(display_path(&path));
    }
    Ok(files)
}

/// What `assets import` brings in.
pub enum ImportWhat {
    /// Frames for the sprite set with this Content ID.
    Sprites {
        id: String,
        name: Option<String>,
        frame: [u32; 2],
        origin: [u32; 2],
        /// `idle:1,walk:4@8`.
        anims: String,
        facings: u32,
        atlas: Option<String>,
        replace: bool,
    },
    /// A sample with this name.
    Sound { name: String },
    /// A piece of music with this name (T5-060).
    Music { name: String },
}

pub struct ImportOptions {
    /// A PNG, a folder of frames, or a WAV file.
    pub source: PathBuf,
    pub game: PathBuf,
    pub what: ImportWhat,
}

/// `assets import`: frames or a sample from outside, written under the
/// game's `assets_src/` in the layout the packer reads.
pub fn import(opts: &ImportOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let (kind, result) = match &opts.what {
        ImportWhat::Sprites {
            id,
            name,
            frame,
            origin,
            anims,
            facings,
            atlas,
            replace,
        } => {
            il_data::ContentId::new(id).map_err(|e| bad_argument(format!("--sprites: {e}")))?;
            let anims =
                import::parse_anims(anims).map_err(|e| bad_argument(format!("--anims: {e}")))?;
            let request = SpriteImport {
                source: &opts.source,
                id,
                name: name.as_deref(),
                frame: *frame,
                origin: *origin,
                anims: &anims,
                facings: *facings,
                atlas: atlas.as_deref(),
                replace: *replace,
            };
            ("sprites", import::sprites(&opts.game, &request))
        }
        ImportWhat::Sound { name } => ("sound", import::sound(&opts.source, name)),
        ImportWhat::Music { name } => ("music", import::music(&opts.source, name)),
    };
    let mut data = json!({
        "kind": kind,
        "game": display_path(&opts.game),
        "source": display_path(&opts.source),
        "files": [],
    });
    match result {
        Ok(made) => {
            data["files"] = json!(write_all(&opts.game, &made, out)?);
            Ok(Outcome::ok(data))
        }
        Err(ImportError::Faults(faults)) => {
            let found: Vec<DiagnosticOut> = faults.iter().map(|f| fault_out(None, f)).collect();
            print(&found, out)?;
            writeln!(out, "{} errors: nothing imported", found.len())?;
            Ok(Outcome {
                class: ExitClass::GameFault,
                data,
                diagnostics: found,
            })
        }
        Err(ImportError::Refused(why)) => Err(bad_argument(why)),
        Err(ImportError::Io(why)) => Err(CliError::new(ExitClass::Stopped, codes::UNREADABLE, why)
            .file(&opts.source)
            .into()),
    }
}

/// `assets pack`: the `frames` recipes packed into sheets and sprite sets,
/// the imported samples copied into `assets/`. A file that would not
/// change is not written. A source with a fault makes no file and the
/// command exits 1; the other sources are packed all the same.
pub fn pack(game: &Path, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let packed = pack::pack(game);
    let written = pack::write_changed(game, &packed.made).map_err(|e| unwritable(game, e))?;
    for w in written.iter().filter(|w| w.changed) {
        writeln!(
            out,
            "wrote {} ({} bytes)",
            display_path(&game.join(&w.path)),
            w.bytes
        )?;
    }
    let found: Vec<DiagnosticOut> = packed
        .faults
        .iter()
        .map(|f| fault_out(Some(game), f))
        .collect();
    print(&found, out)?;
    let changed = written.iter().filter(|w| w.changed).count();
    writeln!(
        out,
        "{}: {} files packed, {changed} written, {} unchanged, {} errors",
        display_path(game),
        written.len(),
        written.len() - changed,
        found.len()
    )?;
    let files: Vec<Value> = written
        .iter()
        .zip(&packed.made)
        .map(|(w, m)| {
            json!({
                "path": display_path(&game.join(&w.path)),
                "bytes": w.bytes,
                "changed": w.changed,
                "source": display_path(&game.join(&m.source)),
            })
        })
        .collect();
    let left: Vec<String> = packed
        .left_to_gen
        .iter()
        .map(|p| display_path(&game.join(p)))
        .collect();
    let data = json!({
        "game": display_path(game),
        "files": files,
        "left_to_gen": left,
    });
    Ok(Outcome {
        class: if found.is_empty() {
            ExitClass::Ok
        } else {
            ExitClass::GameFault
        },
        data,
        diagnostics: found,
    })
}

/// `assets gen`: the recipes rendered into the files the engine loads.
/// With `only`, the recipes with those file names and no other. A file
/// that would not change is not written. A recipe with a fault makes no
/// file and the command exits 1; the others are generated all the same.
pub fn generate(game: &Path, only: &[String], out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let opts = GenOptions {
        game: game.to_path_buf(),
        only: only.to_vec(),
        prune: false,
    };
    generate_with(&opts, out)
}

/// What `assets gen` is asked for.
pub struct GenOptions {
    /// The game folder.
    pub game: PathBuf,
    /// The recipes to render, by file name; all of them when empty.
    pub only: Vec<String>,
    /// Delete the files a recipe that is gone, or changed, had made
    /// (T5-083): those on the record `assets_src/made.json`, and no other.
    pub prune: bool,
}

/// [`generate`] with its options. It keeps the record of what it made
/// ([`crate::made`]) and names, or with `prune` deletes, what is stale.
pub fn generate_with(opts: &GenOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let (game, only) = (opts.game.as_path(), opts.only.as_slice());
    let generated = il_assets::generate::generate(game, only).map_err(bad_argument)?;
    let written = pack::write_changed(game, &generated.made).map_err(|e| unwritable(game, e))?;
    for w in written.iter().filter(|w| w.changed) {
        writeln!(
            out,
            "wrote {} ({} bytes)",
            display_path(&game.join(&w.path)),
            w.bytes
        )?;
    }
    let made: Vec<(String, String)> = generated
        .made
        .iter()
        .map(|m| (m.path.clone(), m.source.clone()))
        .collect();
    let kept = crate::made::update(
        game,
        &crate::made::Run {
            by: "il_cli assets gen",
            record: crate::made::ASSETS_RECORD,
            within: &["assets/", "content/sprites/"],
            sources: &generated.sources,
            made: &made,
            prune: opts.prune,
        },
    )
    .map_err(|e| unwritable(game, e))?;
    crate::made::print(
        game,
        crate::made::ASSETS_RECORD,
        &kept,
        opts.prune,
        "recipe",
        out,
    )?;
    let found: Vec<DiagnosticOut> = generated
        .faults
        .iter()
        .map(|f| fault_out(Some(game), f))
        .collect();
    print(&found, out)?;
    let changed = written.iter().filter(|w| w.changed).count();
    writeln!(
        out,
        "{}: {} files generated, {changed} written, {} unchanged, {} errors",
        display_path(game),
        written.len(),
        written.len() - changed,
        found.len()
    )?;
    let files: Vec<Value> = written
        .iter()
        .zip(&generated.made)
        .map(|(w, m)| {
            json!({
                "path": display_path(&game.join(&w.path)),
                "bytes": w.bytes,
                "changed": w.changed,
                "source": display_path(&game.join(&m.source)),
            })
        })
        .collect();
    let left: Vec<String> = generated
        .left_to_pack
        .iter()
        .map(|p| display_path(&game.join(p)))
        .collect();
    let data = json!({
        "game": display_path(game),
        "files": files,
        "left_to_pack": left,
        "record": display_path(&game.join(crate::made::ASSETS_RECORD)),
        "stale": crate::made::stale_json(game, &kept),
        "pruned": opts.prune,
    });
    Ok(Outcome {
        class: if found.is_empty() {
            ExitClass::Ok
        } else {
            ExitClass::GameFault
        },
        data,
        diagnostics: found,
    })
}

pub struct LintOptions {
    /// The game folder: its content, its `assets/` and its `assets_src/`.
    pub game: PathBuf,
    /// Extra mod roots whose content is loaded after the game's.
    pub mods: Vec<PathBuf>,
    pub deny_warnings: bool,
}

/// `assets lint`: every sheet and sample the game's content names, each
/// finding a diagnostic. An error is exit code 1; so is a warning with
/// `--deny-warnings`. A waived finding is a note and never fails.
pub fn lint(opts: &LintOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let regs = crate::load_registries_with_mods(&opts.game, &opts.mods)?;
    let report = lint::lint(&opts.game, &regs);
    let found: Vec<DiagnosticOut> = report
        .findings
        .iter()
        .map(|f| {
            let d = match f.level {
                Level::Error => DiagnosticOut::error(f.code, f.message.clone()),
                Level::Warning => DiagnosticOut::warning(f.code, f.message.clone()),
                Level::Note => DiagnosticOut::note(f.code, f.message.clone()),
            };
            d.file(&opts.game.join(&f.file))
        })
        .collect();
    print(&found, out)?;
    let (errors, warnings, notes) = (
        report.count(Level::Error),
        report.count(Level::Warning),
        report.count(Level::Note),
    );
    writeln!(
        out,
        "{}: {} sprite sets, {} samples: {errors} errors, {warnings} warnings, {notes} waived",
        display_path(&opts.game),
        report.sets.len(),
        report.samples.len()
    )?;
    let sets: Vec<Value> = report
        .sets
        .iter()
        .map(|s| {
            json!({
                "set": s.set,
                "sheet": display_path(&opts.game.join(&s.sheet)),
                "units": s.units,
                "idle_box": s.idle_box,
                "contrast": s.contrast.as_ref().map(|(share, side, ground)| json!({
                    "per_mille": share, "side": side, "ground": ground,
                })),
                "facings": s.facings.map(|(d, a, b)| json!({ "per_mille": d, "a": a, "b": b })),
            })
        })
        .collect();
    let pairs: Vec<Value> = report
        .pairs
        .iter()
        .map(|p| json!({ "faction": p.faction, "a": p.a, "b": p.b, "per_mille": p.per_mille }))
        .collect();
    let samples: Vec<Value> = report
        .samples
        .iter()
        .map(|s| {
            let m = &s.measured;
            json!({
                "file": display_path(&opts.game.join(&s.file)),
                "used_as": s.used_as.name(),
                "length_ms": m.length_ms,
                "peak": m.peak,
                "loudness": m.loudness,
                "clipped": m.clipped,
                "leading_silence_ms": m.leading_silence_ms,
                "trailing_silence_ms": m.trailing_silence_ms,
                "dc_offset": m.dc_offset,
                "seam": m.seam,
                "mean_step": m.mean_step,
            })
        })
        .collect();
    let data = json!({
        "game": display_path(&opts.game),
        "errors": errors,
        "warnings": warnings,
        "waived": notes,
        "sprite_sets": sets,
        "pairs": pairs,
        "samples": samples,
    });
    let failed = errors > 0 || (opts.deny_warnings && warnings > 0);
    let mut found = found;
    if errors == 0 && failed {
        found.push(DiagnosticOut::error(
            codes::WARNINGS_DENIED,
            format!("{warnings} warnings, with warnings denied"),
        ));
    }
    Ok(Outcome {
        class: if failed {
            ExitClass::GameFault
        } else {
            ExitClass::Ok
        },
        data,
        diagnostics: found,
    })
}

pub struct SheetOptions {
    pub game: PathBuf,
    pub mods: Vec<PathBuf>,
    /// Units to draw a sheet of, by Content ID.
    pub units: Vec<String>,
    /// Factions to draw the roster of.
    pub factions: Vec<String>,
    /// The ground a unit's sheet is drawn over: a zone id or `water`.
    pub ground: Option<String>,
    /// The folder the pictures and their sidecars are written into.
    pub out: PathBuf,
}

fn hex(c: raster::Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn write_sheet(
    opts: &SheetOptions,
    kind: &str,
    id: &str,
    file: &str,
    contact: &Contact,
    out: &mut dyn Write,
) -> anyhow::Result<Value> {
    let canvas = &contact.canvas;
    let png = png_io::encode_png(canvas.rgba(), canvas.width(), canvas.height())?;
    let path = opts.out.join(format!("{file}.png"));
    let sidecar_path = opts.out.join(format!("{file}.json"));
    std::fs::create_dir_all(&opts.out)
        .with_context(|| format!("creating {}", opts.out.display()))?;
    std::fs::write(&path, &png).with_context(|| format!("writing {}", path.display()))?;
    let cells: Vec<Value> = contact
        .cells
        .iter()
        .map(|c| {
            json!({
                "unit": c.unit,
                "set": c.set,
                "state": c.state,
                "facing": c.facing,
                "frames": c.frames,
                "ground": c.ground,
                "rect": c.rect,
            })
        })
        .collect();
    let checksum = plot::checksum(&png);
    let sidecar = json!({
        "sidecar_version": SIDECAR_VERSION,
        "kind": kind,
        "id": id,
        "image": format!("{file}.png"),
        "width": canvas.width(),
        "height": canvas.height(),
        "checksum": checksum,
        "scale": sheet::SCALE,
        "tint": hex(contact.tint),
        "cells": cells,
    });
    let text = format!("{}\n", serde_json::to_string_pretty(&sidecar)?);
    std::fs::write(&sidecar_path, &text)
        .with_context(|| format!("writing {}", sidecar_path.display()))?;
    writeln!(out, "wrote {} ({} bytes)", display_path(&path), png.len())?;
    writeln!(
        out,
        "wrote {} ({} bytes)",
        display_path(&sidecar_path),
        text.len()
    )?;
    Ok(json!({
        "kind": kind,
        "id": id,
        "image": display_path(&path),
        "sidecar": display_path(&sidecar_path),
        "width": canvas.width(),
        "height": canvas.height(),
        "cells": contact.cells.len(),
        "checksum": checksum,
    }))
}

/// `assets sheet`: a contact sheet per unit and per faction asked for,
/// each a PNG with a sidecar that lists its cells.
pub fn sheet(opts: &SheetOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    if opts.units.is_empty() && opts.factions.is_empty() {
        return Err(bad_argument(
            "give `--unit <id>` or `--faction <id>` (either may repeat)",
        ));
    }
    let regs = crate::load_registries_with_mods(&opts.game, &opts.mods)?;
    let item = |id: &str| id.split_once(':').map_or(id, |(_, item)| item).to_string();
    let drawn = |result: Result<Contact, sheet::SheetError>| -> anyhow::Result<Contact> {
        result.map_err(|e| {
            if e.bad_request {
                bad_argument(e.message)
            } else {
                CliError::new(
                    ExitClass::GameFault,
                    il_assets::codes::SHEET_MISSING,
                    e.message,
                )
                .into()
            }
        })
    };
    let mut sheets = Vec::new();
    for id in &opts.units {
        let contact = drawn(sheet::unit(&opts.game, &regs, id, opts.ground.as_deref()))?;
        sheets.push(write_sheet(opts, "unit", id, &item(id), &contact, out)?);
    }
    for id in &opts.factions {
        let contact = drawn(sheet::faction(&opts.game, &regs, id))?;
        let file = format!("{}_roster", item(id));
        sheets.push(write_sheet(opts, "roster", id, &file, &contact, out)?);
    }
    Ok(Outcome::ok(json!({
        "game": display_path(&opts.game),
        "out": display_path(&opts.out),
        "sheets": sheets,
    })))
}
