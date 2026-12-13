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
