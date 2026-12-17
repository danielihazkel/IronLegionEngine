//! Whether a save may be loaded with the mods that are enabled now
//! (T5-040; Modding SDK §8, REQ-SAVE-004).
//!
//! The header of a save lists the mods that wrote it, in load order, with
//! their versions. [`check`] compares that list with the loaded content's
//! and answers by the table of the Modding SDK: load silently, load with
//! warnings, or refuse. It reads only the header, so a load screen can
//! show the verdict of every file without opening a body.

use il_data::Registries;

use crate::SaveHeader;

/// The verdict on a save and the enabled mods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compat {
    /// The same mods in the same versions and order, the same files.
    Ok,
    /// Loads, and the person is told each of these.
    Warn(Vec<String>),
    /// Does not load, for this reason.
    Refuse(String),
}

impl Compat {
    /// The warnings; none of a silent load or a refusal.
    pub fn warnings(&self) -> &[String] {
        match self {
            Compat::Warn(warnings) => warnings,
            _ => &[],
        }
    }
}

/// The table of Modding SDK §8, in its order, for a body of a kind whose
/// newest schema version is `newest_schema`:
///
/// - a schema newer than this engine reads: refuse;
/// - a mod of the save that is not enabled and that an enabled mod depends
///   on: refuse, naming both;
/// - a mod of the save that is not enabled: warn (what the save has of it
///   is replaced or dropped at load, kind by kind);
/// - a mod in another version: warn, `id old → new`;
/// - an enabled mod the save has not: warn;
/// - the same mods in another order: warn;
/// - none of these and a content hash that differs: warn that the game's
///   files have changed.
pub fn check(header: &SaveHeader, regs: &Registries, newest_schema: u32) -> Compat {
    if header.schema_version > newest_schema {
        return Compat::Refuse(format!(
            "cannot load: the save's format is version {} and this engine reads up to version {newest_schema}",
            header.schema_version
        ));
    }
    let mut warnings = Vec::new();
    for (id, version) in &header.mods {
        match regs.mods.iter().find(|m| &m.id == id) {
            Some(now) if &now.version != version => {
                warnings.push(format!("{id} {version} → {}", now.version));
            }
            Some(_) => {}
            None => {
                if let Some(needs) = regs.mods.iter().find(|m| m.dependencies.contains(id)) {
                    return Compat::Refuse(format!(
                        "cannot load: save requires \"{id}\" {version} (dependency of \"{}\")",
                        needs.id
                    ));
                }
                warnings.push(format!(
                    "\"{id}\" {version} is not enabled: what the save has of it is replaced or dropped"
                ));
            }
        }
    }
    for now in &regs.mods {
        if !header.mods.iter().any(|(id, _)| id == &now.id) {
            warnings.push(format!(
                "\"{}\" {} is enabled and was not when the save was written",
                now.id, now.version
            ));
        }
    }
    let same_mods = header.mods.len() == regs.mods.len()
        && header
            .mods
            .iter()
            .all(|(id, _)| regs.mods.iter().any(|m| &m.id == id));
    let same_order = header
        .mods
        .iter()
        .map(|(id, _)| id)
        .eq(regs.mods.iter().map(|m| &m.id));
    if same_mods && !same_order {
        let order: Vec<&str> = regs.mods.iter().map(|m| m.id.as_str()).collect();
        warnings.push(format!(
            "the mods load in another order now: {}",
            order.join(", ")
        ));
    }
    if warnings.is_empty() && header.content_registry_hash != regs.content_registry_hash {
        warnings.push("the game's files have changed since the save was written".to_string());
    }
    if warnings.is_empty() {
        Compat::Ok
    } else {
        Compat::Warn(warnings)
    }
}

#[cfg(test)]
mod tests {
    use il_data::ModInfo;

    use super::*;
    use crate::{Compression, SaveKind};

    fn info(id: &str, version: &str, dependencies: &[&str]) -> ModInfo {
        ModInfo {
            id: id.to_string(),
            version: version.to_string(),
            dependencies: dependencies.iter().map(|d| (*d).to_string()).collect(),
        }
    }

    fn enabled(mods: Vec<ModInfo>) -> Registries {
        Registries {
            mods,
            content_registry_hash: 11,
            ..Registries::default()
        }
    }

    fn saved(mods: &[(&str, &str)]) -> SaveHeader {
        SaveHeader {
            engine_version: "0.1.0".into(),
            schema_version: 1,
            kind: SaveKind::Campaign,
            mods: mods
                .iter()
                .map(|(id, version)| ((*id).to_string(), (*version).to_string()))
                .collect(),
            content_registry_hash: 11,
            mod_list_hash: 0,
            created: "2026-12-17T12:00:00Z".into(),
            turn: Some(4),
            tick: None,
            summary: String::new(),
            compression: Compression::None,
        }
    }

    // Modding SDK §8, row 1.
    #[test]
    fn the_same_ids_versions_and_order_load_silently() {
        let regs = enabled(vec![
            info("rome", "1.0.0", &[]),
            info("mymod", "1.2.0", &["rome"]),
        ]);
        let header = saved(&[("rome", "1.0.0"), ("mymod", "1.2.0")]);
        assert_eq!(check(&header, &regs, 1), Compat::Ok);
        assert!(check(&header, &regs, 1).warnings().is_empty());
    }

    // Row 2.
    #[test]
    fn a_mod_in_another_version_warns_with_both_versions() {
        let regs = enabled(vec![
            info("rome", "1.0.0", &[]),
            info("mymod", "1.3.0", &[]),
        ]);
        let header = saved(&[("rome", "1.0.0"), ("mymod", "1.2.0")]);
        assert_eq!(
            check(&header, &regs, 1),
            Compat::Warn(vec!["mymod 1.2.0 → 1.3.0".to_string()])
        );
    }

    // Row 3.
    #[test]
    fn an_enabled_mod_the_save_has_not_warns() {
        let regs = enabled(vec![
            info("rome", "1.0.0", &[]),
            info("extra", "0.3.0", &[]),
        ]);
        let header = saved(&[("rome", "1.0.0")]);
        let verdict = check(&header, &regs, 1);
        assert_eq!(verdict.warnings().len(), 1, "{verdict:?}");
        assert!(verdict.warnings()[0].contains("\"extra\" 0.3.0 is enabled"));
    }

    // Row 4: what becomes of the content it gave is the loader's part
    // (`campaign::tests`).
    #[test]
    fn a_mod_of_the_save_that_nothing_depends_on_warns() {
        let regs = enabled(vec![info("rome", "1.0.0", &[])]);
        let header = saved(&[("rome", "1.0.0"), ("mymod", "1.2.0")]);
        let verdict = check(&header, &regs, 1);
        assert_eq!(verdict.warnings().len(), 1, "{verdict:?}");
        assert!(verdict.warnings()[0].starts_with("\"mymod\" 1.2.0 is not enabled"));
    }

    // Row 5.
    #[test]
    fn a_mod_of_the_save_that_an_enabled_mod_depends_on_refuses() {
        let regs = enabled(vec![
            info("rome", "1.0.0", &[]),
            info("mymod_addon", "0.1.0", &["rome", "mymod"]),
        ]);
        let header = saved(&[("rome", "1.0.0"), ("mymod", "1.2.0")]);
        assert_eq!(
            check(&header, &regs, 1),
            Compat::Refuse(
                "cannot load: save requires \"mymod\" 1.2.0 (dependency of \"mymod_addon\")"
                    .to_string()
            )
        );
    }

    #[test]
    fn a_newer_schema_refuses_and_an_older_one_does_not() {
        let regs = enabled(vec![info("rome", "1.0.0", &[])]);
        let mut header = saved(&[("rome", "1.0.0")]);
        header.schema_version = 2;
        assert!(
            matches!(check(&header, &regs, 1), Compat::Refuse(text) if text.contains("version 2"))
        );
        header.schema_version = 0;
        assert_eq!(check(&header, &regs, 1), Compat::Ok);
    }

    #[test]
    fn another_order_and_changed_files_are_warnings_of_their_own() {
        let regs = enabled(vec![info("b", "1.0.0", &[]), info("a", "1.0.0", &[])]);
        let header = saved(&[("a", "1.0.0"), ("b", "1.0.0")]);
        let verdict = check(&header, &regs, 1);
        assert_eq!(
            verdict,
            Compat::Warn(vec!["the mods load in another order now: b, a".to_string()])
        );
        // The same mods, versions and order, and other files.
        let regs = enabled(vec![info("a", "1.0.0", &[])]);
        let mut header = saved(&[("a", "1.0.0")]);
        header.content_registry_hash = 12;
        assert_eq!(
            check(&header, &regs, 1),
            Compat::Warn(vec![
                "the game's files have changed since the save was written".to_string()
            ])
        );
    }
}
