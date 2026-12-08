//! `il_cli gensound`: a game's battle sounds, regenerated from its sound
//! recipes (T2-100; T4-042).
//!
//! Until T4-042 this module synthesised the flagship's eighteen sounds
//! with float DSP of its own. The sounds are now described by the recipes
//! under `game/assets_src/sounds/` and rendered by `il_assets::synth` in
//! integer arithmetic, which is what `il_cli assets gen` runs; this
//! command stays as the short way to write every sample of a game again,
//! whether it changed or not, with a line per file. The sound set
//! (`content/sounds/battle.json5`) is written content and is not touched.

use std::io::Write;
use std::path::Path;

use anyhow::Context;

/// The sample rate of every sample (`il_assets::pack::SAMPLE_RATE`).
pub const SAMPLE_RATE: u32 = il_assets::pack::SAMPLE_RATE;

/// Every sample the recipes of `mod_root` make: `(path relative to the mod
/// root, bytes)`, by path. A recipe that does not read is the error.
pub fn artifacts(mod_root: &Path) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    let generated = il_assets::generate::generate(mod_root, &[]).map_err(anyhow::Error::msg)?;
    if let Some(fault) = generated.faults.first() {
        anyhow::bail!("{}: {}", fault.file, fault.message);
    }
    Ok(generated
        .made
        .into_iter()
        .filter(|m| m.path.starts_with("assets/sounds/"))
        .map(|m| (m.path, m.bytes))
        .collect())
}

/// Writes every sample under `mod_root` (`game/` by default).
pub fn generate(mod_root: &Path, out: &mut dyn Write) -> anyhow::Result<()> {
    for (rel, bytes) in artifacts(mod_root)? {
        let path = mod_root.join(&rel);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        std::fs::write(&path, &bytes).with_context(|| format!("writing {}", path.display()))?;
        writeln!(out, "wrote {} ({} bytes)", path.display(), bytes.len())?;
    }
    Ok(())
}
