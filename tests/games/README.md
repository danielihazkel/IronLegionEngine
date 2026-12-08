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
