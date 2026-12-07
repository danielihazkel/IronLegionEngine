//! Replay and battle-save files for the app (T2-101, REQ-SAVE-005,
//! REQ-SAVE-006): where they go, what their headers say, and how a session
//! is rebuilt from one. The container itself is `il_save`; the writers are
//! `il_cli::session`'s (T4-020), which `il_cli play` uses too.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, anyhow};
use il_data::Registries;
use il_save::{BattleSave, Replay, SaveKind};
use il_sim_battle::SNAPSHOT_VERSION;

pub use il_cli::session::{write_replay, write_save};

use crate::session::BattleSession;

/// The quick save's file name under the saves directory.
pub const QUICK_SAVE: &str = "quick.ilsv";

/// Checks a header against the loaded content and the expected kind.
fn check(
    header: &il_save::SaveHeader,
    regs: &Registries,
    kind: SaveKind,
    schema: u32,
) -> anyhow::Result<()> {
    if header.kind != kind {
        return Err(anyhow!("this file is a {:?}, not a {kind:?}", header.kind));
    }
    if header.schema_version != schema {
        return Err(anyhow!(
            "schema version {} (this build reads {schema})",
            header.schema_version
        ));
    }
    if !il_save::content_matches(header, regs) {
        return Err(anyhow!(
            "the loaded content differs from the content that wrote it (mods {:?})",
            header.mods
        ));
    }
    Ok(())
}

/// Rebuilds a session from a battle save.
pub fn load_save(
    path: &Path,
    regs: Arc<Registries>,
    threads: usize,
) -> anyhow::Result<BattleSession> {
    let file = il_save::read(path).with_context(|| format!("reading {}", path.display()))?;
    check(&file.header, &regs, SaveKind::Battle, SNAPSHOT_VERSION)?;
    let save = BattleSave::from_bytes(&file.body)?;
    Ok(BattleSession::from_save(save, regs, threads)?)
}

/// Starts a watch-only playback of a replay file.
pub fn load_replay(
    path: &Path,
    regs: Arc<Registries>,
    threads: usize,
) -> anyhow::Result<BattleSession> {
    let file = il_save::read(path).with_context(|| format!("reading {}", path.display()))?;
    check(
        &file.header,
        &regs,
        SaveKind::Replay,
        il_save::REPLAY_VERSION,
    )?;
    let replay = Replay::from_bytes(&file.body)?;
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(BattleSession::from_replay(replay, regs, threads)?.with_stem(stem))
}
