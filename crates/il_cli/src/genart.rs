//! `il_cli genart`: a game's sprite sheets, regenerated from its sprite
//! recipes (T1-051; T4-041).
//!
//! Until T4-041 this module drew six placeholder sheets, a disc with a
//! mark per unit category, with float maths of its own, and its bytes were
//! a golden of the system they were made on. The sprites are now described
//! by the recipes under `game/assets_src/sprites/` and drawn by
//! `il_assets::figure` in integer arithmetic, which is what
//! `il_cli assets gen` runs; this command stays as the short way to write
//! every sheet, mask, icon and sprite set of a game again, whether it
//! changed or not, with a line per file.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;

/// The block sheet's id item; `il_render::BLOCK_SET_NAME` looks it up.
pub const BLOCK_SET_ITEM: &str = il_assets::lint::BLOCK_SET_ITEM;

/// Encodes RGBA8 rows as a PNG (`il_assets::png_io::encode_png`).
pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> anyhow::Result<Vec<u8>> {
    Ok(il_assets::png_io::encode_png(rgba, width, height)?)
}

/// Every file the drawn sprite recipes of `mod_root` make: `(path relative
/// to the mod root, bytes)`, by path. A recipe that does not read is the
/// error.
pub fn artifacts(mod_root: &Path) -> anyhow::Result<Vec<(PathBuf, Vec<u8>)>> {
    let generated = il_assets::generate::generate(mod_root, &[]).map_err(anyhow::Error::msg)?;
    if let Some(fault) = generated.faults.first() {
        anyhow::bail!("{}: {}", fault.file, fault.message);
    }
    Ok(generated
        .made
        .into_iter()
        .filter(|m| m.source.starts_with("assets_src/sprites/"))
        .map(|m| (PathBuf::from(m.path), m.bytes))
        .collect())
}

/// Writes every artifact under `mod_root` (`game/` by default).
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
