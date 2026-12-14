//! Diagnostic codes of the battle simulation (T4-010, Agent Interface Spec
//! §5.1, TDD §3.5): the areas `setup` (a battle the simulation refuses or
//! adjusts) and `command` (a Command it rejects).
//!
//! The codes are names for kinds of problem that already exist as enum
//! variants; each `code()` below is an exhaustive match, so a new variant
//! does not compile without a code. Nothing here is hashed, stored in a
//! snapshot or read by a system.

use il_data::codes::Code;

use crate::command::{AbilityFail, RejectReason};
use crate::spawn::{SetupError, SetupWarning};

il_data::codes! {
    // ----------------------------------------------------------------- setup
    NO_SIDES = "setup.no_sides", "A battle without a side",
        "A `BattleSetup` needs at least one side; this one lists none.",
        "Add the sides to the scenario's `sides` list.";
    OVER_CAP = "setup.over_cap", "More soldiers than the engine simulates",
        "The regiments of every side, reinforcements included, add up to more soldiers than the cap (SIM-CORE-006).",
        "Lower the regiment counts, or remove regiments, until the total is under the cap the message names.";
    TOO_MANY_SIDES = "setup.too_many_sides", "More sides than a battle can hold",
        "A battle holds at most 255 sides.",
        "Remove sides.";
    UNKNOWN_CONTENT = "setup.unknown_content", "The setup names content that is not loaded",
        "A unit type, a formation, a map or an AI profile named by the scenario is not in the registries. Either the id is wrong or the mod that defines it was not given to the command.",
        "Correct the id, or add the mod with `--content-root` or `--mod`; `il_cli validate` on the same roots shows what is loaded.";
    BAD_GENERAL = "setup.bad_general", "A side whose general cannot be placed",
        "Every side has one general, whose unit type is of category general and who rides with one of the side's own regiments (SIM-GEN-001).",
        "Give the side a `general` whose `unit_type` is a general, and a `bodyguard` that is the id of one of the side's regiments (or leave it out to take the first).";
    EMPTY_REGIMENT = "setup.empty_regiment", "A regiment or unit group with no soldiers",
        "A regiment needs soldiers: a positive `count`, or a `units` list whose every group has a positive count (SIM-FORM-012).",
        "Give the regiment a count of at least 1, or remove it.";
    BOTH_UNIT_FORMS = "setup.both_unit_forms", "A regiment written in both of its forms",
        "A regiment is either the `unit_type` and `count` shorthand or a `units` composition, never both (SIM-FORM-012).",
        "Keep one of the two forms.";
    BAD_MAP = "setup.bad_map", "A map the simulation cannot install",
        "The map's own data does not hold together: the heightmap has the wrong number of samples, there are more than 255 zone polygons, or the base zone did not resolve.",
        "Run `il_cli validate` on the roots: the load diagnostics name the map file and the field.";
    MISSING_ZONE = "setup.missing_zone", "The map lacks a zone or an edge the setup uses",
        "A side deploys in a deployment zone the map defines no polygon for, or brings reinforcements over an edge the map does not list for that zone.",
        "Use a zone and an edge the map defines, or add the deployment polygon or reinforcement edge to the map.";
    OUT_OF_MAP = "setup.out_of_map", "A regiment placed outside the map",
        "The scenario places a regiment at an explicit position that lies outside the map's rectangle.",
        "Move the position inside the map (0 to its width and height in metres), or drop the position to deploy in the side's zone.";
    NO_WEATHER_RULES = "setup.no_weather_rules", "Rain or fog in a game without weather rules",
        "The setup's `weather` is `rain` or `fog`, and the game has no `content/rules/weather.json5`. The file holds what each weather does to sight, ranged accuracy and fatigue (SIM-WTH-001..003); it is required only of a game that uses weather, and a game without it fights every battle in clear weather.",
        "Set the setup's `weather` to `clear`, or add `content/rules/weather.json5` to the game: `il_cli describe rules` lists its fields and the flagship's `game/content/rules/weather.json5` is a complete example.";
    NO_SHARED_FORMATION = "setup.no_shared_formation", "A mixed regiment whose groups share no formation",
        "The unit groups of a mixed regiment have no formation in common, so the regiment takes the first group's list (SIM-FORM-014). This is a warning: the battle is built.",
        "Give the unit types a formation in common, or order the groups so that the first one's formations suit the regiment.";

    // --------------------------------------------------------------- command
    STALE_TICK = "command.stale_tick", "A command stamped with the wrong tick",
        "A command applies on exactly the tick it is stamped with; this one named a tick that is not the one being simulated (SIM-CMD-001).",
        "Stamp the command with the next tick, or leave the stamping to the tool that sends it.";
    UNKNOWN_REGIMENT = "command.unknown_regiment", "A command for a regiment that does not exist",
        "No regiment has this id: it never existed, or it has not arrived yet.",
        "Use a regiment id from the observation or from the scenario.";
    NOT_OWNER = "command.not_owner", "A command for another player's regiment",
        "A player orders only regiments of its own side (SIM-CMD-003).",
        "Send the command as the player that owns the regiment.";
    ROUTING = "command.routing", "A command for a regiment that is routing",
        "Routing and shattered regiments take no orders (SIM-CMD-004).",
        "Wait until the regiment rallies; a shattered one never does.";
    WRONG_PHASE = "command.wrong_phase", "A command the battle phase does not allow",
        "Some commands belong to one phase: deployment commands before the battle starts, orders after it, nothing once it has ended.",
        "Send the command in the phase it belongs to; the observation names the current phase.";
    COMMAND_UNKNOWN_CONTENT = "command.unknown_content", "A command that names content that is not loaded",
        "The formation, group formation or ability the command names is not in the registries.",
        "Correct the id; `il_cli validate --verbose` shows what is loaded.";
    FORMATION_NOT_ALLOWED = "command.formation_not_allowed", "A formation the regiment's unit does not have",
        "A regiment takes only the formations its unit type lists.",
        "Use one of the unit type's `formations`, or add the formation to the unit type.";
    INVALID_TARGET = "command.invalid_target", "A target that cannot be attacked",
        "The target regiment is on the commander's own side, or it has no soldier left.",
        "Target a living enemy regiment.";
    NOT_RANGED = "command.not_ranged", "A fire order for a unit that cannot shoot",
        "Fire modes apply to regiments whose unit type has a `ranged` block.",
        "Send it to a ranged regiment.";
    NOT_VISIBLE = "command.not_visible", "A target the commander cannot see",
        "An enemy regiment hidden by the fog of war cannot be named as a target (SIM-VIS-004).",
        "Target a regiment the observation lists as visible, or move to where it can be seen.";
    OUTSIDE_DEPLOYMENT_ZONE = "command.outside_deployment_zone", "A deployment outside the side's zone",
        "During deployment a regiment may be placed only inside its side's deployment polygon (SIM-FLOW-011).",
        "Choose a point inside the polygon; the map lists it under `deployment`.";
    NOT_IMPLEMENTED = "command.not_implemented", "A command kind the simulation does not handle",
        "The command kind is defined but no system applies it. No shipped command reaches this.",
        "Use another command, or build the handling in the engine.";
    ABILITY_NOT_OWNED = "command.ability_not_owned", "An ability the regiment does not have",
        "Neither the regiment's unit type nor its living general lists the ability.",
        "Use an ability from the unit type's `abilities`, or add it there.";
    ABILITY_ON_COOLDOWN = "command.ability_on_cooldown", "An ability that is still cooling down",
        "The ability was used less than its cooldown ago.",
        "Wait; the observation gives the ticks left.";
    ABILITY_NO_ENERGY = "command.ability_no_energy", "Not enough energy for the ability",
        "The ability costs more energy than the regiment holds.",
        "Wait for the energy to recover, or lower the ability's cost.";
    ABILITY_BAD_TARGET = "command.ability_bad_target", "A target the ability does not take",
        "The target does not fit the ability's targeting: the wrong side, an empty or hidden regiment, or a point off the map.",
        "Give the target the ability's `targeting` asks for.";
    ABILITY_OUT_OF_RANGE = "command.ability_out_of_range", "A target beyond the ability's range",
        "The target lies farther away than the ability reaches.",
        "Move closer, or raise the ability's range.";
    ABILITY_ENGAGED = "command.ability_engaged", "An ability that cannot be used in melee",
        "The ability has `requires_not_engaged` and the regiment is fighting.",
        "Use it before contact or after disengaging.";
    ABILITY_MOVING = "command.ability_moving", "An ability that cannot be used on the move",
        "The ability has `requires_not_moving` and the regiment is following a path.",
        "Halt the regiment first.";
}

impl SetupError {
    /// The diagnostic code of this refusal.
    pub fn code(&self) -> Code {
        match self {
            Self::NoSides => NO_SIDES,
            Self::OverCap { .. } => OVER_CAP,
            Self::TooManySides { .. } => TOO_MANY_SIDES,
            Self::UnknownUnitType { .. }
            | Self::UnknownGeneralUnitType { .. }
            | Self::UnknownFormation { .. }
            | Self::UnknownMap(_)
            | Self::UnknownAiProfile { .. }
            | Self::UnknownUnit { .. } => UNKNOWN_CONTENT,
            Self::GeneralCategory { .. }
            | Self::UnknownBodyguard { .. }
            | Self::NoBodyguard { .. } => BAD_GENERAL,
            Self::EmptyRegiment { .. }
            | Self::EmptyComposition { .. }
            | Self::GroupCountZero { .. } => EMPTY_REGIMENT,
            Self::BothUnitForms { .. } => BOTH_UNIT_FORMS,
            Self::Map(_) => BAD_MAP,
            Self::UnknownReinforcementEdge { .. } | Self::MissingDeploymentZone { .. } => {
                MISSING_ZONE
            }
            Self::PositionOutOfMap { .. } => OUT_OF_MAP,
            Self::NoWeatherRules { .. } => NO_WEATHER_RULES,
        }
    }
}

impl SetupWarning {
    /// The diagnostic code; there is one kind of setup warning today.
    pub fn code(&self) -> Code {
        NO_SHARED_FORMATION
    }
}

impl AbilityFail {
    /// The diagnostic code of this refusal.
    pub fn code(self) -> Code {
        match self {
            Self::NotOwned => ABILITY_NOT_OWNED,
            Self::OnCooldown => ABILITY_ON_COOLDOWN,
            Self::NoEnergy => ABILITY_NO_ENERGY,
            Self::BadTarget => ABILITY_BAD_TARGET,
            Self::OutOfRange => ABILITY_OUT_OF_RANGE,
            Self::Engaged => ABILITY_ENGAGED,
            Self::Moving => ABILITY_MOVING,
        }
    }
}

impl RejectReason {
    /// The diagnostic code of this rejection; an ability refusal carries the
    /// code of its reason.
    pub fn code(&self) -> Code {
        match self {
            Self::StaleTick { .. } => STALE_TICK,
            Self::UnknownRegiment(_) => UNKNOWN_REGIMENT,
            Self::NotOwner(_) => NOT_OWNER,
            Self::Routing(_) => ROUTING,
            Self::WrongPhase => WRONG_PHASE,
            Self::UnknownContent(_) => COMMAND_UNKNOWN_CONTENT,
            Self::FormationNotAllowed { .. } => FORMATION_NOT_ALLOWED,
            Self::InvalidTarget(_) => INVALID_TARGET,
            Self::NotRanged(_) => NOT_RANGED,
            Self::Ability { why, .. } => why.code(),
            Self::NotVisible(_) => NOT_VISIBLE,
            Self::OutsideDeploymentZone { .. } => OUTSIDE_DEPLOYMENT_ZONE,
            Self::NotImplemented => NOT_IMPLEMENTED,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_core::RegimentId;
    use il_data::ContentId;

    #[test]
    fn every_code_is_well_formed_unique_and_explained() {
        let mut seen = std::collections::BTreeSet::new();
        for info in ALL {
            let code = info.code.as_str();
            assert!(il_data::codes::is_well_formed(code), "{code}");
            assert!(seen.insert(code), "{code} appears twice");
            assert!(["setup", "command"].contains(&info.code.area()), "{code}");
            assert!(
                !info.title.is_empty() && !info.title.ends_with('.'),
                "{code} title"
            );
            assert!(info.explain.ends_with('.'), "{code} explain");
            assert!(info.hint.ends_with('.'), "{code} hint");
        }
    }

    #[test]
    fn variants_map_to_codes_of_their_area() {
        assert_eq!(SetupError::NoSides.code(), NO_SIDES);
        assert_eq!(
            SetupError::OverCap { count: 9, cap: 1 }.code().as_str(),
            "setup.over_cap"
        );
        let id = ContentId::new("rome:x").unwrap();
        assert_eq!(SetupError::UnknownMap(id.clone()).code(), UNKNOWN_CONTENT);
        let warning = SetupWarning {
            side: 0,
            regiment: 1,
            text: String::new(),
        };
        assert_eq!(warning.code().area(), "setup");
        let refused = RejectReason::Ability {
            regiment: RegimentId(1),
            ability: id,
            why: AbilityFail::OnCooldown,
        };
        assert_eq!(refused.code(), ABILITY_ON_COOLDOWN);
        assert_eq!(RejectReason::WrongPhase.code().area(), "command");
    }
}
