//! Iron Legion application shell (TDD §15, SAD §6.1).
//!
//! A main menu that starts a custom battle from a scenario file, the battle
//! state on a fixed-step accumulator, rendered and driven through bindings
//! (T1-070). A scenario on the command line skips the menu.
//!
//! The application is a library with a one-line binary (T4-030), as `il_cli`
//! is: [`main_from`] takes a command line and returns the process exit code
//! (Agent Interface Spec §5.1), so tests drive what a shell drives. It builds
//! on Linux as well as on Windows; there only the commands that need no
//! window run (the capture command `il_app shot`, the offscreen application).

mod app;
mod audio;
pub mod audio_log;
mod battle_ui;
mod bench;
pub mod campaign;
mod campaign_perf;
pub mod campaign_saves;
mod campaign_shot;
pub mod cli;
mod gfx;
mod icons;
mod load_report;
mod menus;
pub mod perf;
mod profiler;
mod replay_io;
pub mod scene;
pub mod script;
mod session;
mod settings;
pub mod shot;
mod sim_thread;
mod state;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use il_cli::output::ContentError;
use il_data::Registries;

pub use cli::{command, main_from};

/// With the `dev` feature the app watches the mod folders and swaps
/// reloaded registries into the sim between ticks (T1-025).
#[cfg(feature = "dev")]
pub(crate) type HotReloadHandle = Option<il_data::hot_reload::HotReload>;
#[cfg(not(feature = "dev"))]
pub(crate) type HotReloadHandle = ();

/// Loads the game root and the extra mod folders. Content that does not
/// load is a fault of the game's files (exit code 1), reported with every
/// diagnostic as `il_cli` reports it.
#[cfg_attr(not(feature = "dev"), allow(clippy::let_unit_value))]
pub(crate) fn load_registries(
    root: &Path,
    mods: &[PathBuf],
) -> anyhow::Result<(Arc<Registries>, HotReloadHandle)> {
    let mut roots = vec![root.to_path_buf()];
    roots.extend(mods.iter().cloned());
    let failed = |diagnostics| ContentError {
        content_root: root.to_path_buf(),
        roots: roots.clone(),
        diagnostics,
    };
    let set = il_data::discover_set(&roots).map_err(failed)?;
    let regs = Arc::new(il_data::load(&set).map_err(failed)?);
    let hot_reload = hot_reload_handle(set, &regs);
    Ok((regs, hot_reload))
}

#[cfg(feature = "dev")]
fn hot_reload_handle(set: il_data::ModSet, regs: &Arc<Registries>) -> HotReloadHandle {
    match il_data::hot_reload::HotReload::new(set, regs.clone()) {
        Ok(h) => Some(h),
        Err(e) => {
            eprintln!("hot reload disabled: {e}");
            None
        }
    }
}

#[cfg(not(feature = "dev"))]
fn hot_reload_handle(_set: il_data::ModSet, _regs: &Arc<Registries>) -> HotReloadHandle {}
