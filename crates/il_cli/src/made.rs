//! The record of what a generator made (T5-083, Agent Interface Spec §8.1):
//! `il_cli assets gen` and `il_cli map apply` each keep, in the game
//! folder, a list of the files they wrote and the source each came from.
//! With `--prune`, a file on the list whose source is gone, or no longer
//! makes it, is deleted. A file that is not on the list is never touched:
//! the tools cannot tell a file they made long ago from one a person put
//! there.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::output::display_path;

/// The record of `assets gen`, under the game folder.
pub const ASSETS_RECORD: &str = "assets_src/made.json";
/// The record of `map apply`, under the game folder.
pub const MAPS_RECORD: &str = "maps_src/made.json";
/// The record of `campaign map apply`, under the game folder: a record of
/// its own, since each run keeps only the files of its own folders.
pub const CAMPAIGN_RECORD: &str = "maps_src/campaign/made.json";

/// A record file.
#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The command that keeps the file.
    #[serde(default)]
    pub by: String,
    /// A file the command made and the source it made it from, both as
    /// paths under the game folder with `/`.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

/// One run of a generator, as [`update`] needs it.
pub struct Run<'a> {
    /// The command, as the record names it (`il_cli assets gen`).
    pub by: &'a str,
    /// The record's path under the game folder.
    pub record: &'a str,
    /// The folders a recorded file may lie in (`assets/`). The record is a
    /// file anyone can edit: an entry outside these is dropped, and nothing
    /// outside them is ever deleted.
    pub within: &'a [&'a str],
    /// The sources this run read to the end, whatever they made.
    pub sources: &'a [String],
    /// What the run made: the file and its source.
    pub made: &'a [(String, String)],
    /// Delete what is stale.
    pub prune: bool,
}

/// What [`update`] found and did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// The recorded files whose source is gone or no longer makes them,
    /// each with that source. Deleted when the run pruned; otherwise left
    /// where they are and still on the record.
    pub stale: Vec<(String, String)>,
    /// The record's size when this run wrote it; `None` when it already
    /// held these bytes (or there is nothing to record).
    pub written: Option<usize>,
}

/// Whether `path` is a path under the game folder, inside one of `within`.
fn safe(path: &str, within: &[&str]) -> bool {
    !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
        && within.iter().any(|dir| path.starts_with(dir))
}

/// A game's content for a tool that makes its maps from a script, and the
/// built campaign maps that were left out of it (T5-075; the campaign
/// rehearsal met this).
///
/// A built campaign map names terrains that the battle maps carried when it
/// was built. Take a tag off a battle map and the built campaign map no
/// longer loads; nor, then, does anything else, the two tools that would
/// make the maps anew among them. So where the content fails to load and
/// every error is in a campaign map that a script made (the record
/// [`CAMPAIGN_RECORD`]), the content is loaded without those files: each is
/// moved aside for the load and put back after it. They are returned as
/// paths under the game folder. Any other error is returned as it is.
pub fn load_for_maps(
    game: &Path,
    mods: &[std::path::PathBuf],
) -> anyhow::Result<(std::sync::Arc<il_data::Registries>, Vec<String>)> {
    let strict = match crate::load_registries_with_mods(game, mods) {
        Ok(regs) => return Ok((regs, Vec::new())),
        Err(e) => e,
    };
    let record = read(game, CAMPAIGN_RECORD);
    let stale: Vec<String> = {
        let Some(content) = strict.downcast_ref::<crate::output::ContentError>() else {
            return Err(strict);
        };
        let mut stale = Vec::new();
        for fault in content.diagnostics.0.iter().filter(|d| d.is_error()) {
            let Some(built) = record
                .files
                .keys()
                .find(|built| fault.file.ends_with(Path::new(built.as_str())))
            else {
                return Err(strict);
            };
            if !stale.contains(built) {
                stale.push(built.clone());
            }
        }
        stale
    };
    if stale.is_empty() {
        return Err(strict);
    }
    let aside = |built: &String| game.join(format!("{built}.stale"));
    let mut moved = Vec::new();
    for built in &stale {
        if std::fs::rename(game.join(built), aside(built)).is_ok() {
            moved.push(built);
        }
    }
    let loaded = if moved.len() == stale.len() {
        crate::load_registries_with_mods(game, mods)
    } else {
        Err(strict)
    };
    for built in moved {
        std::fs::rename(aside(built), game.join(built))
            .map_err(|e| anyhow::anyhow!("putting {built} back: {e}"))?;
    }
    loaded.map(|regs| (regs, stale))
}

/// The line a map tool prints for a built campaign map [`load_for_maps`]
/// left out: what to run to make it anew.
pub fn stale_campaign_line(game: &Path, built: &str) -> String {
    let record = read(game, CAMPAIGN_RECORD);
    let root = crate::output::display_path(game);
    let script = record.files.get(built).cloned().unwrap_or_default();
    format!(
        "{root}/{built} no longer loads beside the game's maps as they are now: apply its script again (`il_cli campaign map apply {root}/{script} --out {root} --content-root {root}`)"
    )
}

/// A path under the game folder as the record writes it.
pub fn under(game: &Path, file: &Path) -> Option<String> {
    let relative = match file.strip_prefix(game) {
        Ok(relative) => relative.to_path_buf(),
        Err(_) => {
            let (game, file) = (game.canonicalize().ok()?, file.canonicalize().ok()?);
            file.strip_prefix(&game).ok()?.to_path_buf()
        }
    };
    let text = relative.to_str()?.replace('\\', "/");
    (!text.is_empty()).then_some(text)
}

/// Reads the record; a file that is missing or does not read is an empty
/// record (nothing is known to have been made, so nothing is deleted).
pub fn read(game: &Path, record: &str) -> Record {
    std::fs::read_to_string(game.join(record))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Brings the record up to date with a run and, when the run prunes,
/// deletes the stale files.
///
/// A recorded file is stale when its source is no longer a file, or when
/// the run read that source to the end and it did not make the file again.
/// A source the run did not read (another recipe under `--only`, a recipe
/// with a fault) keeps its files.
pub fn update(game: &Path, run: &Run<'_>) -> std::io::Result<Kept> {
    let old = read(game, run.record);
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    let mut stale = Vec::new();
    for (path, source) in old.files {
        if !safe(&path, run.within) || run.made.iter().any(|(made, _)| *made == path) {
            continue;
        }
        let gone = !game.join(&source).is_file();
        if gone || run.sources.contains(&source) {
            stale.push((path, source));
        } else {
            files.insert(path, source);
        }
    }
    for (path, source) in run.made {
        if safe(path, run.within) {
            files.insert(path.clone(), source.clone());
        }
    }
    for (path, source) in &stale {
        if run.prune {
            match std::fs::remove_file(game.join(path)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        } else {
            files.insert(path.clone(), source.clone());
        }
    }
    let file = game.join(run.record);
    let before = std::fs::read(&file).ok();
    let mut written = None;
    if before.is_some() || !files.is_empty() {
        let record = Record {
            by: run.by.to_string(),
            files,
        };
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(&record).map_err(std::io::Error::other)?
        );
        if before.as_deref() != Some(text.as_bytes()) {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&file, &text)?;
            written = Some(text.len());
        }
    }
    Ok(Kept { stale, written })
}

/// The lines a generator prints about its record: a `pruned` line per file
/// deleted, the record when it was written, and, when nothing was asked to
/// be pruned, what is stale and how to remove it. `source` is what the
/// generator reads (`recipe`, `map script`).
pub fn print(
    game: &Path,
    record: &str,
    kept: &Kept,
    pruned: bool,
    source: &str,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    if pruned {
        for (path, from) in &kept.stale {
            writeln!(
                out,
                "pruned {} (made from {})",
                display_path(&game.join(path)),
                display_path(&game.join(from))
            )?;
        }
    }
    if let Some(bytes) = kept.written {
        writeln!(
            out,
            "wrote {} ({bytes} bytes)",
            display_path(&game.join(record))
        )?;
    }
    if !pruned && !kept.stale.is_empty() {
        let files: Vec<String> = kept
            .stale
            .iter()
            .map(|(path, _)| display_path(&game.join(path)))
            .collect();
        writeln!(
            out,
            "{} file(s) made from a {source} that is gone or no longer makes them are still there; `--prune` deletes them: {}",
            files.len(),
            files.join(", ")
        )?;
    }
    Ok(())
}

/// The stale files of a run as the envelope lists them.
pub fn stale_json(game: &Path, kept: &Kept) -> Value {
    kept.stale
        .iter()
        .map(|(path, from)| {
            json!({
                "path": display_path(&game.join(path)),
                "source": display_path(&game.join(from)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("il_made_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("out")).unwrap();
        dir
    }

    fn pair(made: &str, source: &str) -> (String, String) {
        (made.to_string(), source.to_string())
    }

    #[test]
    fn only_what_the_record_lists_is_ever_deleted() {
        let game = scratch("prune");
        for file in [
            "src/a.json5",
            "src/b.json5",
            "out/a.png",
            "out/b.png",
            "out/mine.png",
        ] {
            std::fs::write(game.join(file), file).unwrap();
        }
        let run = |sources: &[&str], made: &[(String, String)], prune: bool| {
            let sources: Vec<String> = sources.iter().map(|s| s.to_string()).collect();
            update(
                &game,
                &Run {
                    by: "test",
                    record: "src/made.json",
                    within: &["out/"],
                    sources: &sources,
                    made,
                    prune,
                },
            )
            .unwrap()
        };
        let both = [
            pair("out/a.png", "src/a.json5"),
            pair("out/b.png", "src/b.json5"),
        ];
        let first = run(&["src/a.json5", "src/b.json5"], &both, false);
        assert!(first.stale.is_empty() && first.written.is_some());
        // The same run again writes nothing.
        assert_eq!(
            run(&["src/a.json5", "src/b.json5"], &both, true),
            Kept::default()
        );

        // A source is removed. Without `--prune` its file is named and
        // stays, on the record too; with it, it goes, and nothing else.
        std::fs::remove_file(game.join("src/a.json5")).unwrap();
        let b = [pair("out/b.png", "src/b.json5")];
        let named = run(&["src/b.json5"], &b, false);
        assert_eq!(named.stale, [pair("out/a.png", "src/a.json5")]);
        assert!(game.join("out/a.png").is_file());
        let pruned = run(&["src/b.json5"], &b, true);
        assert_eq!(pruned.stale, [pair("out/a.png", "src/a.json5")]);
        assert!(!game.join("out/a.png").exists());
        assert!(game.join("out/b.png").is_file() && game.join("out/mine.png").is_file());
        assert_eq!(read(&game, "src/made.json").files.len(), 1);

        // A source that was not read this run keeps its files; one that was
        // read and made nothing loses them.
        assert!(run(&[], &[], true).stale.is_empty());
        assert!(game.join("out/b.png").is_file());
        assert_eq!(run(&["src/b.json5"], &[], true).stale.len(), 1);
        assert!(!game.join("out/b.png").exists());
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn an_entry_outside_the_made_folders_is_dropped_not_deleted() {
        let game = scratch("outside");
        std::fs::write(game.join("src/keep.txt"), "mine").unwrap();
        std::fs::write(
            game.join("src/made.json"),
            r#"{ "by": "someone", "files": { "src/keep.txt": "src/gone.json5", "../x": "src/gone.json5", "out/../src/keep.txt": "src/gone.json5" } }"#,
        )
        .unwrap();
        let kept = update(
            &game,
            &Run {
                by: "test",
                record: "src/made.json",
                within: &["out/"],
                sources: &[],
                made: &[],
                prune: true,
            },
        )
        .unwrap();
        assert!(kept.stale.is_empty());
        assert!(game.join("src/keep.txt").is_file());
        assert!(read(&game, "src/made.json").files.is_empty());
        assert!(safe("out/a.png", &["out/"]));
        for bad in [
            "/out/a.png",
            "out//a.png",
            "C:/out/a.png",
            "out\\a.png",
            "other/a.png",
        ] {
            assert!(!safe(bad, &["out/"]), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&game);
    }
}
