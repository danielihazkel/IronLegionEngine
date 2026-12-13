# Broken games

Five games that `il_cli accept` must refuse, each on exactly one check (T4-050, Agent Interface Spec §10).
A folder holds only the files that differ from a fresh scaffold: the tests (`crates/il_cli/tests/accept.rs`,
`crates/il_app/tests/accept.rs`) run `il_cli new game broken --namespace bk`, lay one folder over the
result and read the report.

| Folder | What is wrong | The check that fails |
|---|---|---|
| `missing_locale_key` | a faction names a locale key the locale does not have | `strings` |
| `failing_band` | a band whose assertion cannot hold | `bands` |
| `unknown_map` | a scenario on a map that does not exist | `scenarios` |
| `failing_lint` | a side colour that hides its soldiers in the forest | `assets` |
| `too_few_units` | a manifest that asks for more unit types than the game has | `minimums` |

## Warned games

`warnings/` holds six more, laid over the same scaffold: games that load, and whose scenarios will not fight
the battle their author meant (T5-084, Agent Interface Spec §5.5). `il_cli validate --json` answers each with
warnings of one code and of no other (`crates/il_cli/tests/scenario_lint.rs`).

| Folder | What is wrong | The code |
|---|---|---|
| `tired_on_arrival` | 120 spearmen sent on foot at an enemy 280 m away | `scenario.tired_on_arrival` |
| `missile_outranges_approach` | archers who reach 120 m, in front of an AI-led line that rests 100 m away | `scenario.missile_outranges_approach` |
| `two_deaths_break` | a regiment of 30 under a `casualty_rate_ref` of 0.05 | `scenario.two_deaths_break` |
| `charge_window_short` | a spearman who strikes every 80 ticks under a charge window of 60 | `scenario.charge_window_short` |
| `limit_before_contact` | a band that gives two AI-led sides 220 m apart 400 ticks | `scenario.limit_before_contact` |
| `waiver_unused` | a `lint_allow` entry for a warning the scenario does not raise | `scenario.waiver_unused` |

## Campaign map scripts

`campaign/` holds no game: ten campaign map scripts over the flagship, each the worked example
`docs/schemas/examples/campaign-map-script.island.json5` with one thing wrong (T5-013, Agent Interface Spec §8.8).
`il_cli campaign map check <script> --json` answers each with one diagnostic of its code
(`crates/il_cli/tests/campaign_map.rs`).

| Script | What is wrong | The code |
|---|---|---|
| `no_land` | a province on another's settlement | `campaign.no_land` |
| `site_off_land` | a settlement in the bay | `campaign.site_off_land` |
| `unreached_land` | an islet with no province (a warning) | `campaign.unreached_land` |
| `unreachable_province` | an islet with a province and no sea edge | `campaign.bad_graph` |
| `start_province_missing` | a faction that starts with a province the map does not have | `campaign.bad_start` |
| `start_province_twice` | two factions that start with one province | `campaign.bad_start` |
| `no_battle_map` | a terrain tag no battle map carries | `campaign.no_battle_map` |
| `edge_without_border` | a mountain pass between provinces that share no border | `campaign.script_edge` |
| `land_crosses_itself` | a land outline that crosses itself | `campaign.script_geometry` |
| `two_ids` | two provinces with one id | `campaign.script_invalid` |

An edge one province lists and the other does not cannot come from a script: `tests/mods/broken/campaign.bad_graph`
is that map, and the same test checks it by its Content ID.
