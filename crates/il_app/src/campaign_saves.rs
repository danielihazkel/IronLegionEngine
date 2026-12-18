//! A campaign's saves in the application (T5-041, REQ-SAVE-001,
//! REQ-SAVE-006; the owner's decisions 53 and 54): the quick slot, the
//! three autosaves, the named saves, and the load that opens a save on the
//! campaign's map or inside the battle it was written in.
//!
//! The body and the compatibility check are `il_save`'s (T5-040); this
//! module is where the files go and what a session is rebuilt from.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use il_core::BattleId;
use il_data::{Locale, Registries};
use il_save::{CampaignBattle, CampaignSave, SaveKind};
use il_sim_campaign::CampaignWorld;
use il_ui::{
    LoadAction, SaveDialogAction, SaveDialogModel, SaveDialogState, SaveEntry, load_screen,
    save_dialog,
};

use crate::campaign::CampaignSession;
use crate::session::BattleSession;

/// The campaign's quick save under the saves directory (`Ctrl+S` on the
/// campaign's map and in a battle of it). A battle on its own keeps
/// `quick.ilsv`.
pub const CAMPAIGN_QUICK: &str = "campaign_quick.ilsv";

/// How many autosaves are kept.
pub const AUTOSAVES: u32 = 3;

/// `autosave_<n>.ilsv`, `n` from 1 (the newest) to [`AUTOSAVES`].
pub fn autosave_path(dir: &Path, n: u32) -> PathBuf {
    dir.join(format!("autosave_{n}.{}", il_save::SAVE_EXTENSION))
}

/// Writes the campaign, and the battle being fought in it, to `path`.
pub fn write(
    path: &Path,
    world: &CampaignWorld,
    battle: Option<CampaignBattle>,
) -> anyhow::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let save = CampaignSave::of(world, battle);
    il_save::write(path, &save.header(world), &save.to_bytes())
        .with_context(|| format!("writing {}", path.display()))
}

/// Takes an autosave: the newest is always `autosave_1`, the one before
/// it `autosave_2`, and the third falls away. No clock is read, so two
/// autosaves of one second keep their order.
pub fn autosave(dir: &Path, world: &CampaignWorld) -> anyhow::Result<PathBuf> {
    for n in (1..AUTOSAVES).rev() {
        let from = autosave_path(dir, n);
        if from.exists() {
            let to = autosave_path(dir, n + 1);
            std::fs::rename(&from, &to)
                .with_context(|| format!("moving {} to {}", from.display(), to.display()))?;
        }
    }
    let path = autosave_path(dir, 1);
    write(&path, world, None)?;
    Ok(path)
}

/// The file a named save goes to, or `None` for a name that cannot be
/// one: empty, longer than 60 characters, with a character that is no
/// letter, digit, space, `-` or `_`, or the name of a quick save or an
/// autosave. A space becomes `_`.
pub fn named_path(dir: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim();
    let fits = !name.is_empty()
        && name.chars().count() <= 60
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'));
    if !fits {
        return None;
    }
    let stem = name.replace(' ', "_");
    let lower = stem.to_lowercase();
    if lower == "quick" || lower == "campaign_quick" || lower.starts_with("autosave_") {
        return None;
    }
    Some(dir.join(format!("{stem}.{}", il_save::SAVE_EXTENSION)))
}

/// Whether the name in the save dialog can be a file's, and whether a
/// save of that name exists.
pub fn name_state(dir: &Path, dialog: Option<&SaveDialogState>) -> (bool, bool) {
    dialog.map_or((false, false), |s| match named_path(dir, &s.name) {
        Some(path) => (true, path.exists()),
        None => (false, false),
    })
}

/// A name the save dialog offers: what `text` holds of letters and digits,
/// in lower case, the rest as single `_` (`Rome`, `280 BC`, `Spring` give
/// `rome_280_bc_spring`).
pub fn offered_name(parts: &[&str]) -> String {
    let mut name = String::new();
    for c in parts.join(" ").chars() {
        if c.is_alphanumeric() {
            name.extend(c.to_lowercase());
        } else if !name.is_empty() && !name.ends_with('_') {
            name.push('_');
        }
    }
    name.trim_end_matches('_').to_string()
}

/// Whether `path` is a campaign's save, by its header; a file that cannot
/// be read is not.
pub fn is_campaign(path: &Path) -> bool {
    il_save::read_header(path).is_ok_and(|h| h.kind == SaveKind::Campaign)
}

/// A campaign save, opened.
pub struct LoadedGame {
    /// The campaign, its log saying what was loaded and what the load
    /// warned of.
    pub session: Box<CampaignSession>,
    /// The battle the save was written in, at its tick, and the campaign
    /// battle it is. `None` for a save of the map, and under changed
    /// content, where the campaign waits at the battle's choice.
    pub battle: Option<(BattleSession, BattleId)>,
}

/// Opens a campaign save on the loaded content (`il_save::load_campaign`).
pub fn load(
    path: &Path,
    regs: &Arc<Registries>,
    threads: usize,
    debug_view: bool,
) -> anyhow::Result<LoadedGame> {
    let file = il_save::read(path).with_context(|| format!("reading {}", path.display()))?;
    let loaded = il_save::load_campaign(&file, regs)?;
    let battle = match loaded.battle {
        Some(battle) => {
            let id = loaded
                .world
                .pending()
                .map(|p| p.id)
                .context("the save holds a battle and its campaign waits for none")?;
            // The campaign's registries hold the placeholder unit when
            // the save needs it: the battle is restored on them.
            let session =
                BattleSession::from_save(battle.save, loaded.world.regs().clone(), threads)?;
            Some((session, id))
        }
        None => None,
    };
    let mut session = CampaignSession::resume(loaded.world, debug_view)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    session.note_loaded(&name, &loaded.warnings);
    Ok(LoadedGame {
        session: Box::new(session),
        battle,
    })
}

/// What the load screen says of a campaign's save: a refusal, or what the
/// load will warn of (Modding SDK §8).
pub fn verdict(
    header: &il_save::SaveHeader,
    regs: &Registries,
) -> (Option<String>, Option<String>) {
    match il_save::compat::check(header, regs, il_save::CAMPAIGN_SAVE_VERSION) {
        il_save::compat::Compat::Ok => (None, None),
        il_save::compat::Compat::Warn(warnings) => (None, Some(warnings.join("; "))),
        il_save::compat::Compat::Refuse(reason) => (Some(reason), None),
    }
}

/// The pause menu's Save dialog and Load list over a campaign or a battle
/// of one: at most one is open. Returns their clicks.
pub fn overlays(
    ctx: &egui::Context,
    save_as: &mut Option<SaveDialogState>,
    name: (bool, bool),
    load_list: Option<&[SaveEntry]>,
    locale: &Locale,
) -> (Option<SaveDialogAction>, Option<LoadAction>) {
    let (valid, replaces) = name;
    let save = save_as.as_mut().and_then(|state| {
        save_dialog(
            ctx,
            state,
            &SaveDialogModel {
                valid,
                replaces,
                locale,
            },
        )
    });
    let load = match (save_as.is_some(), load_list) {
        (false, Some(entries)) => load_screen(ctx, entries, locale),
        _ => None,
    };
    (save, load)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_a_file_or_is_refused() {
        let dir = Path::new("saves");
        assert_eq!(
            named_path(dir, " before the war "),
            Some(dir.join("before_the_war.ilsv"))
        );
        assert_eq!(
            named_path(dir, "rome_280_bc-spring"),
            Some(dir.join("rome_280_bc-spring.ilsv"))
        );
        for bad in [
            "",
            "   ",
            "a/b",
            "..\\up",
            "name.ilsv",
            "quick",
            "Campaign_Quick",
            "autosave_2",
            "autosave 9",
        ] {
            assert_eq!(named_path(dir, bad), None, "{bad:?}");
        }
        assert_eq!(named_path(dir, &"x".repeat(61)), None);
        assert!(named_path(dir, &"x".repeat(60)).is_some());
    }

    #[test]
    fn the_offered_name_is_a_name() {
        let name = offered_name(&["Rome", "280 BC", "Spring"]);
        assert_eq!(name, "rome_280_bc_spring");
        assert!(named_path(Path::new("."), &name).is_some());
        assert_eq!(offered_name(&["  ", "--"]), "");
    }
}
