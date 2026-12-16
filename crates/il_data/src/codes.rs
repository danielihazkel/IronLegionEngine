//! Stable diagnostic codes (T4-010, Agent Interface Spec §5.1, TDD §3.5).
//!
//! A code is `area.problem`: a name an agent can match on and look up with
//! `il_cli explain`. One code per kind of problem whose fix differs. A code
//! is never renamed and never reused once shipped (the table in Modding SDK
//! §3.6 is compared with `il_cli explain --list` by a test).
//!
//! A [`Code`] can only be made by the [`codes!`](crate::codes!) macro, which
//! emits the constant together with its entry in `ALL`, so a code cannot
//! exist without its title, paragraph and fix hint. This module holds the
//! areas `schema`, `content`, `merge`, `mod`, `locale`, `map` and `campaign`; `il_sim_battle`
//! and `il_cli` keep their own tables with the same macro.

use core::fmt;

/// A diagnostic code such as `content.unknown_reference`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Code(&'static str);

impl Code {
    /// Only for the `codes!` macro.
    #[doc(hidden)]
    pub const fn __new(text: &'static str) -> Self {
        Self(text)
    }

    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// The part before the first dot (`content`).
    pub fn area(self) -> &'static str {
        self.0.split('.').next().unwrap_or(self.0)
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// What `il_cli explain <code>` prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeInfo {
    pub code: Code,
    /// The problem in a few words.
    pub title: &'static str,
    /// What the check is and why it fails.
    pub explain: &'static str,
    /// How to fix it.
    pub hint: &'static str,
}

/// Declares a table of codes: one `pub const NAME: Code` per row and
/// `pub const ALL: &[CodeInfo]` holding every row in the order written.
///
/// ```ignore
/// il_data::codes! {
///     NOT_FOUND = "cli.not_found", "A path that does not exist",
///         "The paragraph.", "The fix hint.";
/// }
/// ```
#[macro_export]
macro_rules! codes {
    ($( $(#[$meta:meta])* $name:ident = $code:literal, $title:literal, $explain:literal, $hint:literal; )+) => {
        $(
            $(#[$meta])*
            pub const $name: $crate::codes::Code = $crate::codes::Code::__new($code);
        )+
        /// Every code of this table with its explain entry, in declaration order.
        pub const ALL: &[$crate::codes::CodeInfo] = &[
            $( $crate::codes::CodeInfo { code: $name, title: $title, explain: $explain, hint: $hint }, )+
        ];
    };
}

/// True when `text` has the shape `area.problem`: lower-case words joined by
/// dots, underscores allowed after the area (the pattern of `$defs/code` in
/// `docs/schemas/cli-output.schema.json`).
pub fn is_well_formed(text: &str) -> bool {
    let mut parts = text.split('.');
    let Some(area) = parts.next() else {
        return false;
    };
    let word = |s: &str, underscore: bool| {
        s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || (underscore && c == '_'))
    };
    let mut rest = 0;
    for part in parts {
        if !word(part, true) {
            return false;
        }
        rest += 1;
    }
    word(area, false) && rest >= 1
}

codes! {
    // ---------------------------------------------------------------- schema
    UNREADABLE = "schema.unreadable", "A file or folder that cannot be read",
        "The loader found the file or folder but the operating system refused to read or list it, or its bytes are not UTF-8 text.",
        "Check that the path exists, is readable and holds UTF-8 text; the message carries the system's reason.";
    SYNTAX = "schema.syntax", "Text that is not JSON5",
        "The file does not parse as JSON5. The position is where the parser gave up, which is at or just after the mistake.",
        "Fix the syntax at the given line and column: look for a missing comma, quote, bracket or brace just before it.";
    WRONG_SHAPE = "schema.wrong_shape", "A file whose top level has the wrong shape",
        "A content file must hold one object or an array of objects; a rules, bindings or locale file must hold one object.",
        "Wrap the content in an object, or in an array of objects for several items of one kind.";
    MISSING_FIELD = "schema.missing_field", "A required field is absent",
        "The kind's schema requires the field and neither the item nor anything it merges with supplies it. Validation runs on the merged result, so a fragment that only overrides may leave fields out but a new item may not.",
        "Add the field; `expected` says what it must hold, and the kind's schema under docs/schemas/ describes it.";
    UNKNOWN_FIELD = "schema.unknown_field", "A field the schema does not know",
        "Schemas are closed: a field the kind does not define is an error, so a misspelt name cannot be ignored in silence.",
        "Correct the spelling (the message suggests the nearest name) or remove the field.";
    WRONG_TYPE = "schema.wrong_type", "A value of the wrong JSON type",
        "The field holds a string where a number is wanted, an object where a list is wanted, and so on.",
        "Give the field a value of the type named in `expected`.";
    OUT_OF_RANGE = "schema.out_of_range", "A number outside its allowed range",
        "The schema bounds the field and the value lies below the minimum or above the maximum.",
        "Use a value inside the range named in `expected`.";
    NOT_ALLOWED = "schema.not_allowed", "A value that is not one of the allowed ones",
        "The field takes one of a fixed list of values and this one is not in the list.",
        "Use one of the values listed in `expected`.";
    BAD_FORMAT = "schema.bad_format", "A string of the wrong form",
        "The string does not match the pattern or the length the field requires. Content ids are `namespace:item` in lower-case letters, digits and underscores.",
        "Rewrite the string in the form named in `expected`.";
    WRONG_COUNT = "schema.wrong_count", "A list with too few or too many items",
        "The schema bounds the number of items in the list.",
        "Add or remove items until the count is inside the bounds named in `expected`.";
    INVALID_VALUE = "schema.invalid_value", "A value the schema refuses",
        "The value fails the field's schema in a way none of the more specific codes describes, usually because it matches none of several allowed shapes.",
        "Read the message and the field's schema under docs/schemas/, then give the value one of the accepted shapes.";
    LOADER_MISMATCH = "schema.loader_mismatch", "The schema accepted what the loader cannot read",
        "The value passed its schema but the typed loader could not read it. The schema and the loader disagree, which is an engine fault and not a fault of the content.",
        "Change the value to the plainest accepted form to get past it, and report or fix the disagreement between the schema and the Rust type.";

    // --------------------------------------------------------------- content
    UNKNOWN_REFERENCE = "content.unknown_reference", "A content id that no loaded mod defines",
        "A field names another item by id (a unit type in a faction, a formation in a unit, a zone type in a map) and no item of that kind with that id exists once every mod is merged, or a mod deleted it.",
        "Correct the id (`expected` lists the nearest match), define the item, or add the mod that defines it to the roots.";
    DUPLICATE_ID = "content.duplicate_id", "Two items of one kind with the same id in one mod",
        "A mod may define an id once per kind. Changing an item that another mod defines is done with `$override`, not by defining it again.",
        "Rename one of the two, or merge them into one object.";
    WRONG_NAMESPACE = "content.wrong_namespace", "New content outside the mod's own namespace",
        "A mod defines new items only under its own id as the namespace (`mymod:item`); another namespace is taken as an attempt to change an item that does not exist.",
        "Give the item an id in the mod's namespace, or add `$override` if the aim was to change an item another mod defines.";
    MISSING_FILE = "content.missing_file", "A required single file that no mod ships",
        "Rules and bindings files exist once, merged across mods, and every field in them is required; none of the enabled mods ships this one.",
        "Add the file to the game's content, copying the flagship's as a start.";
    BAD_HEIGHTMAP = "content.bad_heightmap", "A heightmap sidecar that is missing or of the wrong size",
        "A map's `heightmap.path` names a file of 16-bit samples, one per height cell; the file is absent, unreadable or does not hold exactly columns times rows samples.",
        "Regenerate the map (`il_cli genmap`, or the editor's Save) so that the map and its sidecar agree, or correct `heightmap.path`.";
    UNSUPPORTED_EFFECT = "content.unsupported_effect", "An ability effect the engine does not execute yet",
        "The effect kind is in the schema but the simulation has no system for it yet, so an ability that used it would do nothing.",
        "Use an effect the engine executes, or build the effect in the engine first (Simulation Spec §10).";
    INCONSISTENT = "content.inconsistent", "Fields of one item that contradict each other",
        "Each field is valid by itself but together they break a rule the schema cannot express: a buff without a duration, an AI action of a kind its scope does not allow, a duplicate name inside one list, an empty list where one entry is needed.",
        "Read the message, which names the rule, and change one of the fields it mentions.";

    // ----------------------------------------------------------------- merge
    BAD_DIRECTIVE = "merge.bad_directive", "A merge directive that is malformed or not allowed here",
        "`$override`, `$delete` and `$from` take fixed values and fixed company: `$override` is \"merge\" or \"replace\", `$delete` is true and stands alone beside `id`, `$from` is a content id and cannot be combined with a replacing override. Rules and bindings files take no directive at all.",
        "Rewrite the directive as Modding SDK §3.4 shows it, or remove it.";
    BAD_LIST_OP = "merge.bad_list_op", "A list operation that is malformed or applied to a non-list",
        "`$append`, `$remove` and `$replace` take arrays and apply only to a field that holds a list in the item being changed.",
        "Give the operation an array, and use it only on list fields.";
    FROM_CYCLE = "merge.from_cycle", "Items that derive from each other in a circle",
        "`$from` copies another item as the base; here the chain of bases leads back to the item itself.",
        "Break the circle: one of the items must be written out in full.";
    FROM_TOO_DEEP = "merge.from_too_deep", "A chain of `$from` that is too long",
        "A base may itself derive from a base, up to eight levels.",
        "Derive from an item nearer the root of the chain, or write the item out in full.";
    FROM_UNKNOWN = "merge.from_unknown", "`$from` names an item that does not exist",
        "The base of a derived item must be an item of the same kind that is defined, in this mod or one loaded before it, and not deleted.",
        "Correct the id (the message lists the nearest match) or load the mod that defines the base.";
    FROM_EXISTING = "merge.from_existing", "`$from` on an id that already exists",
        "`$from` creates a new item from a base. The id given is already defined, and changing an existing item is `$override`'s job.",
        "Give the derived item a new id, or replace `$from` with `$override`.";
    TARGET_MISSING = "merge.target_missing", "An override or a delete whose target does not exist",
        "The fragment changes or deletes an id that no enabled mod defines, so it is ignored. This is a warning: the load goes on.",
        "Correct the id, enable the mod that defines the target, or remove the fragment.";

    // ------------------------------------------------------------------- mod
    BAD_VERSION = "mod.bad_version", "A version or version range that does not parse",
        "`version` is MAJOR.MINOR.PATCH; `engine_version` and each dependency's `version` are semver ranges such as \">=0.1.0 <0.2.0\".",
        "Rewrite the field in the form named in `expected`.";
    NAMESPACES_IGNORED = "mod.namespaces_ignored", "`namespaces` on a mod that is not the game",
        "Only the first root, the game, may claim several namespaces; any other mod owns exactly the namespace of its id. The field is ignored. This is a warning.",
        "Remove `namespaces`, or make the folder the content root.";
    DUPLICATE_MOD_ID = "mod.duplicate_id", "Two enabled mods with the same id",
        "Mod ids are the namespace of everything a mod defines, so two enabled mods cannot share one.",
        "Rename one of the mods (its `id` and the namespace of its content), or load only one of them.";
    UNKNOWN_ENABLED = "mod.unknown_enabled", "An enabled mod that was not found",
        "The mod list enables an id that none of the roots holds.",
        "Add the root that holds the mod, or remove the id from the list.";
    MISSING_DEPENDENCY = "mod.missing_dependency", "A dependency that is not loaded",
        "The manifest lists a mod under `dependencies` and that mod is not among the enabled ones.",
        "Add the dependency's root to the command (`--mod <dir>`), or remove the dependency.";
    DEPENDENCY_VERSION = "mod.dependency_version", "A dependency of the wrong version",
        "The dependency is loaded but its `version` is outside the range the manifest asks for.",
        "Widen the range in `dependencies`, or load a version of the dependency inside it.";
    LOAD_ORDER_CYCLE = "mod.load_order_cycle", "Mods that must each load before the other",
        "Dependencies, `load_after` and `load_before` together ask for an order that does not exist. Soft edges are dropped first; this cycle remains through dependencies alone.",
        "Remove one of the edges the message lists.";
    ENGINE_VERSION = "mod.engine_version_outside_range", "A mod that targets another engine version",
        "The manifest's `engine_version` range does not contain the running engine's version. The mod is loaded anyway. This is a warning.",
        "Set `engine_version` to a range that contains the engine's version once the mod is checked against it.";
    SOFT_EDGE_DROPPED = "mod.soft_edge_dropped", "A load-order preference that was dropped",
        "A `load_after` or `load_before` entry was part of a cycle and was ignored so that an order exists. This is a warning.",
        "Remove the entry the message names, or the one that contradicts it.";

    // ---------------------------------------------------------------- locale
    LOCALE_VALUE = "locale.wrong_value", "A locale entry that is not text",
        "A locale file is an object of strings, nested by key prefix; this value is neither a string nor an object.",
        "Make the value a string, or an object of strings.";

    // ------------------------------------------------------------------- map
    // Raised by the map editor's checks (`il_mapedit::diagnostics`), which
    // the editor shows and `il_cli map check` prints (T4-043), and by map
    // scripts (`il_mapedit::script`). They live here because the map
    // definition does.
    MAP_INVALID_ZONES = "map.invalid_zones", "Zone polygons the map cannot hold",
        "The painted zones do not turn into a valid polygon list: there are more polygons than a map may carry (255), or one of them is degenerate.",
        "Simplify the zones: merge small patches of one type and remove slivers.";
    MAP_NO_DEPLOYMENT_ZONE = "map.no_deployment_zone", "A side with a reinforcement edge and no deployment polygon",
        "The map lists a reinforcement edge for a side that has no deployment polygon, so a battle for that side cannot be set up on it. This is a warning.",
        "Draw the side's deployment polygon, or remove the reinforcement edge.";
    MAP_DEPLOYMENT_FAR_FROM_EDGE = "map.deployment_far_from_edge", "A deployment zone far from its reinforcement edge",
        "Reinforcements enter over the side's edge and march to the army; the side's deployment polygon does not come within 40 m of that edge. This is a warning.",
        "Extend the deployment polygon toward the edge, or choose the edge it lies along.";
    MAP_RIVER_WITHOUT_CROSSING = "map.river_without_crossing", "A river with no ford and no bridge",
        "Nothing crosses this river, so the two banks are connected only around its ends, if at all. This is a warning.",
        "Add a ford or a bridge, or shorten the river so that it can be walked around.";
    MAP_HIGH_GROUND_ON_EDGE = "map.high_ground_on_edge", "The ground a defending army takes lies on the map's edge",
        "An army the engine plays, when it defends, forms its line on the highest ground within its AI profile's `defend_search_radius` of where it stands (SIM-AI-012). Measured from the centre of this side's deployment zone, that ground is within 40 m of the map's edge: the line would stand with its back to the edge, with no room behind it, and the battle is not the one the map was drawn for. This is a warning.",
        "Move the crest 40 m or more inside the map, or raise ground further in so that it is the highest within the radius; the message gives the place, its height and the radius. A ridge meant to run off the map can be lowered over its last metres.";
    MAP_SCRIPT_INVALID = "map.script_invalid", "A map script the schema refuses",
        "The file is JSON5, but it is not a map script: an unknown operation, a field an operation does not have, a missing field, or a value outside its range. Nothing was applied.",
        "Compare the script with `il_cli schema map-script` and the worked example `docs/schemas/examples/map-script.valley_crossing.json5`; the message names each place the schema refuses.";
    MAP_SCRIPT_OP = "map.script_op", "An operation of a map script that cannot be applied",
        "The script is well formed, but one operation cannot be carried out on the map as it stands at that point: a zone type or a map the loaded content does not have, a feature index past the end of its list, a wall without points, a size or an id the editor would refuse. Nothing was saved.",
        "Read the message: it gives the operation's number, its name and the reason. Zone types are listed by `il_cli describe registry --kind zones`; feature indices count from 0 in the order the map file lists them at that point of the script.";
    CAMPAIGN_MISSING_RULES = "campaign.missing_rules", "A campaign map in a game without the campaign's rules files",
        "A game with a campaign map needs three rules files beside the eight every game has: `content/rules/campaign.json5`, `diplomacy.json5` and `weather.json5`. They are required only of a game that has a campaign map, so that a game of battles carries no campaign numbers, and the engine supplies no value of its own. One of them is missing here.",
        "Add the file the message names. `il_cli describe rules` lists every tunable with its unit and the rule that reads it, Simulation Spec §15.1 gives a starting value for each, and the flagship's files under `game/content/rules/` are a complete example.";
    CAMPAIGN_NO_AI = "campaign.no_ai", "A faction of a campaign that the engine could not play",
        "Every faction a campaign map's `start` block names may be played by the engine, so each needs a campaign AI: its `ai_profile` must have a `campaign` block (the army it aims for, its composition, its garrison floor) and name, in `action_sets`, an action set of scope `campaign` beside its army set and its regiment set (SIM-CAMP-050). This faction's profile lacks one of the two. The rebels need neither: they decide nothing. A game without a campaign map is not held to this.",
        "Give the faction a profile that has both. The usual way is a profile made by `$from` over the game's battle profile that adds the `campaign` block and lists a third action set; the flagship's `game/content/ai/profiles/rome.json5` and `game/content/ai/actions/campaign_default.json5` are a complete example, and `il_cli describe ai-inputs` lists what a campaign action may read.";
    CAMPAIGN_NO_BATTLE_MAP = "campaign.no_battle_map", "A province whose terrain no battle map can stand for",
        "A battle in a province is fought on a battle map whose `campaign_terrain_tags` hold the province's `terrain` tag (SIM-CAMP-013). No loaded battle map qualifies for this tag: it must carry the tag, carry no `settlement_tier_*` tag, and list a reinforcement edge for side 0 and for side 1, since armies that join a battle enter by one.",
        "Add the tag to a battle map's `campaign_terrain_tags` (and give that map `reinforcement_edges` for both sides), or change the province's `terrain` to a tag a map already carries; the message lists the tags that have a map.";
    CAMPAIGN_BAD_GRAPH = "campaign.bad_graph", "A province graph that does not hold together",
        "The provinces of a campaign map and their `neighbours` must form one graph: province ids are unique, an edge names another province of the map, each edge is written on both of its provinces with the same `cost`, `kind` and `road`, a `sea` edge has no road, and every province can be reached from every other.",
        "Read the message: it names the provinces. Write the missing half of an edge, make the two halves alike, or join a cut-off province to the rest with an edge (of kind `sea` if it is an island). A map made by `il_cli campaign map apply` has a sound graph by construction.";
    CAMPAIGN_BAD_START = "campaign.bad_start", "A start block that contradicts the map or the content",
        "The `start` block of a campaign map gives each playing faction its provinces, treasury and armies. Here it names a faction twice or names the rebels as a playing faction, gives one province to two factions or names a province the map does not have, places an army outside its faction's provinces, leads an army by a unit that is not of category `general`, fields a unit type its faction does not list in `units`, starts a settlement with two buildings of one chain or a building above its tier, or gives a relation for factions the block does not list.",
        "Read the message: it names the entry and what it expected. A province no faction lists begins with the rebels; an army stands in one of its own faction's provinces and is led by one of its faction's `general` units.";
    CAMPAIGN_BAD_GEOMETRY = "campaign.bad_geometry", "An outline or a settlement outside its place",
        "Every vertex of a province's `polygon` lies inside the map's `size`, and a settlement's `at` lies inside its own province's polygon: armies are drawn there and edge costs are measured from it.",
        "Move the point the message names, or enlarge `size`. Coordinates are map units from the south-west corner, x east and y north.";
    CAMPAIGN_SCRIPT_INVALID = "campaign.script_invalid", "A campaign map script the schema refuses",
        "The file is JSON5, but it is not a campaign map script: an unknown field, a missing one, a value outside its range, two provinces with one id, or an `edges` entry or a start province that names a province the script does not have. Nothing was computed.",
        "Compare the script with `il_cli schema campaign-map-script` and the worked example `docs/schemas/examples/campaign-map-script.island.json5`; the message names each place the schema refuses.";
    CAMPAIGN_SCRIPT_GEOMETRY = "campaign.script_geometry", "Land a campaign map script cannot be cut into provinces",
        "A script's `land` is one or more outlines, each a simple polygon inside the map's `size`: at least three points, no edge crossing another, no outline over another. Provinces are cut from it by the nearest-site rule, and a province's outline is one ring: a province that would surround another cannot be written.",
        "Read the message: it names the outline and the point, or the two provinces. Redraw the outline without the crossing, keep it inside `size`, or give the surrounded province a way to the coast by moving a site or an `also` point.";
    CAMPAIGN_SITE_OFF_LAND = "campaign.site_off_land", "A province's site in the sea",
        "A province's `at` is where its settlement stands and the point its land is measured from: it must lie on the land the script draws. An `also` point may lie anywhere; `at` may not.",
        "Move `at` onto the land, or extend the land outline to hold it. `il_cli campaign map plot <script> --out x.png` draws the land and the sites.";
    CAMPAIGN_NO_LAND = "campaign.no_land", "A province with no land",
        "Each province gets the land nearer to its points than to any other province's. This one gets none: every piece of land is nearer another site, or two provinces stand at the same point.",
        "Move the province's `at` away from its neighbours' and onto the land, or remove the province.";
    CAMPAIGN_UNREACHED_LAND = "campaign.unreached_land", "Land no province reaches",
        "A province is the one piece of its nearest land that holds its settlement. This piece of land is nearest to a province whose settlement it is cut off from, by the sea or by another province, so it belongs to no province: it is drawn as land and nothing can stand on it.",
        "Give the piece to a province that touches it with an `also` point inside it (`also: [[x, y]]` on that province), give it a province of its own, or leave it out of the land outline. The message gives its centre and its area.";
    CAMPAIGN_SCRIPT_EDGE = "campaign.script_edge", "An edge of a campaign map script that the geometry does not allow",
        "An entry of `edges` changes an edge the geometry found or adds a sea edge. A `land`, `river_crossing` or `mountain_pass` edge, and `none`, need two provinces that share a border of at least `min_border`; a `sea` edge needs two provinces with a coast and its own `cost`; a pair is named once.",
        "Read the message: it names the pair. `il_cli campaign map plot <script> --out x.png` draws the borders; its sidecar lists each province's neighbours and whether it has a coast.";
    CAMPAIGN_OVERLAP = "campaign.overlap", "Two province outlines that overlap",
        "The outlines of two provinces cover the same ground: an edge of one crosses an edge of the other, or a corner of one lies inside the other. The loader does not check this, since the simulation reads the graph and not the outlines, but a click on the map there has two answers. A map made by `il_cli campaign map apply` has none.",
        "Move the vertices the message names so that the two outlines share a border, or make the map from a script (`il_cli campaign map apply`).";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_well_formed_unique_and_explained() {
        let mut seen = std::collections::BTreeSet::new();
        for info in ALL {
            let code = info.code.as_str();
            assert!(is_well_formed(code), "{code}");
            assert!(seen.insert(code), "{code} appears twice");
            assert!(
                [
                    "schema", "content", "merge", "mod", "locale", "map", "campaign"
                ]
                .contains(&info.code.area()),
                "{code} is in an area this crate does not own"
            );
            assert!(
                !info.title.is_empty() && !info.title.ends_with('.'),
                "{code} title"
            );
            assert!(info.explain.ends_with('.'), "{code} explain");
            assert!(info.hint.ends_with('.'), "{code} hint");
        }
        assert_eq!(UNKNOWN_REFERENCE.to_string(), "content.unknown_reference");
        assert_eq!(UNKNOWN_REFERENCE.area(), "content");
    }

    #[test]
    fn the_grammar_refuses_malformed_codes() {
        for good in ["cli.usage", "content.unknown_reference", "a1.b_2.c"] {
            assert!(is_well_formed(good), "{good}");
        }
        for bad in [
            "",
            "content",
            "content.",
            ".x",
            "Content.x",
            "content.X",
            "con_tent.x",
            "a..b",
            "a.1b",
        ] {
            assert!(!is_well_formed(bad), "{bad}");
        }
    }
}
