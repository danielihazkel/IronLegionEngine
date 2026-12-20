# The MVP exit audit (T5-071, 2026-12-20)

Phase 5's exit checklist (`docs/09-tasks-phase-3-5.md`) and the PRD's success criteria (§31), each with the command that holds it and what the command said on the day of the audit. Everything here was run on the target machine on 2026-12-20, on the branch of the audit, unless a row says it is CI's.

## The exit checklist

| The criterion | The command | The result |
|---|---|---|
| Thirty powers, a hundred turns, under 5 s a turn | `cargo run --release -q -p il_cli -- campaign run c30:generated --mod tests/mods/campaign_30 --turns 100 --hash-every 100 --time --assert "turn_ms.max <= 5000"` | `turn_ms: mean 13.540, p95 27.751, max 38.550 over 100 turns`; the assertion holds. The run of 2026-12-16 is `campaign_30.md` (max 30.8 ms); the campaign's rules were tuned since, which is why the turn 100 hash differs from that page's |
| A campaign saved inside a battle goes on to the same hashes | `cargo test -p il_app a_campaign_saved_inside_a_battle_loads_and_goes_on_to_the_same_hashes`; `cargo test -p il_cli --test play_campaign_battle` | pass, on every push: every tick's hash of the battle from the save to its end, and the campaign's hash after the result |
| Battles launched from the campaign apply their results | `cargo test -p il_app --test script campaign_battle_is_fought_and_continued`; `cargo test -p il_app a_campaign_goes_through_its_orders_and_each_way_of_a_battle_the_same_across_a_save`; `il_cli accept game --only campaign_battle` | pass: by clicks from the main menu to the next turn's report; fought, simulated and by the formula, the campaign's hash equal across a save; the acceptance check resolves a battle three ways for every held game |
| An agent plays a campaign through the play protocol, and the proof game's campaign passes acceptance | `cargo test -p il_cli --test play_campaign --test play_campaign_battle`; the proof (`canaan-campaign/README.md`) | pass; the proof's agent played its campaign by requests alone, and its game is accepted in full on Windows and on Linux (the nightly it dispatched, run 50600767343) |
| The 20,000 soldiers of criterion 3 | the command of `lod_20k_mvp.md` | a mean tick of 31.1 ms, 392 frames a second; the commit that closed Phase 3, measured the same day, is no faster |

## The Must requirements of Phase 5

The twenty-six requirements the PRD tags Must and Phase 5, read from its tables by a script on the day; the exit checklist's list is the same twenty-six. Each is held by a ticked task, and by a test or a command that runs on every push.

| Requirement | Task | Held by |
|---|---|---|
| REQ-VIS-001 a campaign layer and a battle layer over a defined interface | T5-052 | `BattleSetup` out, `BattleResult` in and nothing else (`il_sim_campaign::battle`); `dep_rules`: the campaign crate steps no battle |
| REQ-TECH-006 saves compact binary with a JSON header | T5-040 | `il_save::campaign`: postcard body, JSON header; its round-trip tests |
| REQ-SIM-002 the campaign is deterministic | T5-020, T5-027 | `il_tests --test campaign_determinism`; the guard's golden `campaign_mediterranean`, the same on Windows and Linux |
| REQ-CAMP-001, 002 turns, a fixed order, phases | T5-020 | `il_sim_campaign::turn` and its tests; Simulation Spec SIM-CAMP-001 |
| REQ-CAMP-003 a battle pauses the turn and the turn resumes | T5-052, T5-054 | `campaign_battle.json5`; `a_waiting_battle_is_answered_by_the_formula_or_by_a_simulated_battle` |
| REQ-SIM-062, REQ-CMBT-023 the result applied by one path, a general's fate with it | T5-025 | `a_battle_fought_in_the_session_applies_as_apply_battle_result_does_in_process`; `il_tests --test result` |
| REQ-CAMP-010 provinces as polygons with a graph | T5-001, T5-013 | the campaign map kind and its validation; `il_cli campaign map apply`, the same bytes on every system |
| REQ-CAMP-011, 012, REQ-PATH-008 armies on the graph, movement points, interception | T5-021 | `cargo test -p il_sim_campaign --test movement`; `every_provinces_battle_is_decided_by_arms` |
| REQ-CAMP-020, 022 treasury, income and upkeep; buildings as data | T5-022 | `il_sim_campaign::economy` tests; `five_building_chains_of_three_levels` |
| REQ-CAMP-030, 032 the four diplomatic actions; attitudes from data | T5-024 | `il_sim_campaign::diplomacy` tests; `the_worked_treaty_session_is_what_the_binary_answers` |
| REQ-CAMP-040, 041 technologies; recruitment by building and faction | T5-023 | `il_sim_campaign::research` and `recruit` tests; `every_power_recruits_a_unit_of_the_second_tier` |
| REQ-AI-004 the campaign AI with a character from data | T5-026 | `il_cli campaign bands` on the flagship (the guard's and acceptance's `campaign_bands`); no order of the engine's refused |
| REQ-UI-002 the campaign's panels | T5-050, T5-051, T5-053 | the application scripts `campaign_turn`, `campaign_affairs`, run by `il_app --test script` and `--test walkthroughs` |
| REQ-UI-004 the result screen and the turn report | T5-052, T5-054 | `campaign_battle.json5`, `campaign_report.json5` |
| REQ-SAVE-001 campaign saves, saves in a battle, autosaves, the quick save | T5-041 | `campaign_saves.json5`; the two tests of the second row above |
| REQ-SAVE-002, 003, 004 the header, schema versions and migrations, a changed mod list | T5-040 | `il_save::campaign` and `compat` tests; `a_save_under_changed_content_loads_with_warnings_at_the_battles_choice` |
| REQ-AGT-011 the play protocol covers the campaign | T5-028, T5-073, T5-072 | `il_cli --test play_campaign`; acceptance's five campaign checks; the proof |

Should, delivered: REQ-PERF-006 a battle loads in 10 s (T5-054, `load_time.md`), REQ-PERF-009 a turn in 5 s (T5-029), REQ-CAMP-004 seasons (T5-023), REQ-SIM-064 the formula (T5-025), REQ-CAMP-021 public order (T5-022), REQ-CAMP-042 and 043 experience and replenishment (T5-023), REQ-AUD-004 music (T5-060). Could, delivered: REQ-SIM-046 weather in a battle (T5-030). These nine are the only ones so tagged for Phase 5.

## The success criteria

PRD §31 has the table, a row a criterion: 1, 2, 3, 6, 7 and 8 hold; 4 (historical and fantasy factions in one game) is Phase 6's and 5 (new factions entirely through mods, packaged) is Phase 7's.

## The documents

Each task of the phase changed its documents in its own commit. The audit searched `docs/` for sentences that still spoke of Phase 5 as to come and changed five: the TDD's "Planned" panels line; the SAD's dependency diagram (thirteen edges solid, six it lacked added) and its T-12 row; the SDK's "Inert until Phase 5" beside a scenario's weather; the Agent Interface Spec's version and status; and the PRD's §30 state and §31 audit, which did not exist. `CLAUDE.md` names the phase as closed.

## What stays open, and whose it is

None of these is a Must of Phase 5, and the audit closes none of them.

| The item | Where it is recorded |
|---|---|
| Whether a morale modifier of the campaign should last a battle (the holy place, debt, a technology) | task list, CF-1: the owner's to decide |
| Whether an engine power may keep an army above its income from a full treasury | task list, CF-2: the owner's to decide |
| CF-3 to CF-9, the tool items the campaign proof left | task list, "After Phase 5" |
| The flagship's music and its campaign, judged by a person playing | the owner's pause to play; notes become a fix of their own |
| The pointer over the UI in a real window: by the source every press on the ground reaches the ground, and a script holds it; one look in a window was asked for | task list, T4-031's note |
| The map editor's top bar wraps over the Tools panel in a narrow window | noted at Phase 4's batch 5; no task yet |
| Several stages of the 20,000-soldier melee run over their own budgets while the tick's mean holds | SAD T-20 |
| The kit rests on the format of a session transcript and on how a permission list is matched, which are Claude Code's and may change | SAD T-24 |
| This PC's `il_cli bench` reads about twice its baseline since mid-December whatever the code; the application's own measurement has not moved | `lod_20k_mvp.md` |
