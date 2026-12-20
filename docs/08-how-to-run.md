# How to run and operate the engine

Everything here works on the code as it stands (Phases 0 to 3 complete; Phase 4, the agent interface, under way): one rendered battlefield, regiments you can select and move, melee, ranged fire, morale, the engine AI, the map editor. Commands are run from the repository root in PowerShell or Git Bash.

> **Two parts (T4-052, 2026-12-09).** Part one is what an agent runs: the build (§1), the table of every check with the command that proves it (§1a), the tools (§5), mods and hot reload (§6, §7), the tests (§8) and where things are (§9). Part two is for a person at a window: how to run the application (§2), its controls (§3) and the walkthroughs (§4 to §4i), kept whole; since REQ-TEST-007 they are optional spot checks that gate no task. The section numbers are the ones the document had before it was split, so that every reference to them elsewhere still holds; they are therefore not in order. The [Agent Interface Spec](10-agent-interface-spec.md) §3 says what an agent can and cannot do with the engine as it stands.

## Part one: commands an agent runs

Nothing here needs a window, a person's eyes or a person's hands. Where a command draws, it draws into a file (§5a, §5m), on the software adapter where the machine has no GPU.

## 1. Build

```
cargo build --workspace            # debug: fast to build, sim about 2x slower
cargo build --release -p il_app    # release: what the performance numbers were measured with
```

The first release build takes a few minutes. Debug builds already optimise dependencies, so they are fine for looking around; use release when you want the profiler numbers to mean something.

## 1a. Every check and the command that proves it

Part two's walkthroughs are numbered checks a person once made at a window. Each has its command here (T4-052, REQ-TEST-007): an application script played without a window (§5m), a capture, a sound log, a map script, a test. The commands run in CI on every push unless the row says nightly; the frame rates, which need the target machine's GPU, are the reports of §5b committed under `docs/evidence/phase3/`. A check's number is its section and, where the walkthrough is a numbered list, its item: §4f.3 is item 3 of §4f. `cargo test -p il_tests --test docs_rules every_check_names_its_command` fails when a walkthrough gains an item without a row, or a row names a test, a script or a file that is not there.

| Check | What a person looked for | The command | What it reads |
|---|---|---|---|
| §2a | The settings screen's three tabs; a binding changed, saved and still there when the screen is opened again | `cargo test -p il_app --test script rebind_passes_and_repeats`; `cargo test -p il_app --test script show_keys_shows_only_keys` opens each tab | `tests/app_scripts/rebind.json5`: the settings file under `--out`, the tree `rebound` |
| §2b | The editor opens a map or makes a new one; brushes, undo and redo, Save into a mod folder, the editor menu | `cargo test -p il_app --test script editor_map_passes_and_repeats`; `cargo test -p il_tests --test editor` | `tests/app_scripts/editor_map.json5`: the two files saved, the game loaded with the mod's map |
| §4.1 | Paused before the scripted move; zoomed out until the ten regiments are in view | `cargo test -p il_app --test script drag_formation_passes_and_repeats` | `tests/app_scripts/drag_formation.json5`: `hud.pause` reads Resume, the tree `selected` |
| §4.2 | Select all: the selection card lists the ten with unit, count, formation and order | `cargo test -p il_app --test script drag_formation_passes_and_repeats` | the script's assertions on `command.selection.0` to `.9` |
| §4.3 | Unpaused; a right-drag of about 300 m on open ground | `cargo test -p il_app --test script drag_formation_passes_and_repeats` | the script's `drag` step and the command count on `hud.commands` |
| §4.4 | Every regiment goes to its own place along the line, side by side; one `GroupFormation` command | `cargo test -p il_app --test script drag_formation_passes_and_repeats` | the quick save: the command, and the ten regiments' places through the debug observation |
| §4.5 | The slots (`F6`) and the paths (`F7`) are drawn | `cargo test -p il_app --test script drag_formation_passes_and_repeats` | the captures `moving_plain`, `moving` (paths) and `in_line` (slots): the lines each drew |
| §4a | The line advances, the regiments lock together, the fallen stay on the ground, the weaker side thins out first and breaks before it is wiped out | `cargo test -p il_app --test walkthroughs the_melee_check` | `tests/app_scripts/melee_check.json5`: the casualties lines at four moments, the capture `locked` |
| §4b | Volleys in the air, a few fall each time; hold fire stops it and fire at will resumes it; the javelins run out | `cargo test -p il_app --test walkthroughs the_volley_check` | `tests/app_scripts/volley_check.json5`: the capture's projectile count, the card's volleys, the casualties while held |
| §4c | Charged from behind the hastati break, run for their edge and are cut down as they go | `cargo test -p il_app --test walkthroughs the_rout_check`; the rally in `cargo test -p il_sim_battle --test rout a_routing_regiment_rallies_when_safe` | `tests/app_scripts/rout_check.json5`: who fled and who was killed, at the charge, in the rout and at the end |
| §4d | An enemy out of sight is not drawn; one that was seen leaves a mark for twenty seconds; it is drawn again when seen again; a hidden regiment cannot be picked | `cargo test -p il_app --test walkthroughs the_hill_check`; `cargo test -p il_ui --test pick a_hidden_enemy_is_not_pickable` | `tests/app_scripts/hill_check.json5`: what each of five captures drew of the other side, and the marks |
| §4e | The engine's hoplites meet the cavalry in a square, by an order of the engine's own; the AI's plan against the other files | `cargo test -p il_app --test walkthroughs the_ai_check`; `cargo test --release -p il_tests --test scenarios -- --ignored` (the AI bands, nightly) | `tests/app_scripts/ai_check.json5`: the formation in the quick save, the engine's command in it |
| §4f.1 | Before a blow: a full card, nothing lost on the casualties line, the minimap with what the player's side sees | `cargo test -p il_app --test walkthroughs the_battle_panels_check`; `cargo test -p il_ui --test minimap` | `tests/app_scripts/battle_panels.json5`: the tree `start` |
| §4f.2 | A click on a card selects and opens the command card, a shift-click adds, a double click takes the camera to the regiment | `cargo test -p il_app --test script mouse_only_battle_passes_and_repeats`; `cargo test -p il_app --test walkthroughs the_battle_panels_check` | `tests/app_scripts/mouse_only_battle.json5`: the tree `selected`; `battle_panels.json5`: the camera of `at_the_regiment` |
| §4f.3 | Attack-move by its button and a click on the ground; a right click on an enemy in sight attacks that regiment | `cargo test -p il_app --test script mouse_only_battle_passes_and_repeats`; `cargo test -p il_app --test walkthroughs the_battle_panels_check` | the `AttackMove` and the `AttackRegiment` in the two replays |
| §4f.4 | A right click on the minimap moves the selection there, a left click the camera | `cargo test -p il_app --test walkthroughs the_battle_panels_check` | the `Move` in the replay; the camera of the capture `at_the_middle` |
| §4f.5 | The command card's buttons: hold fire, run or walk, a formation, an ability | `cargo test -p il_app --test walkthroughs the_battle_panels_check`; hold fire in `cargo test -p il_app --test walkthroughs the_volley_check` | the tree `ordered`; the `SetFormation`, `SetSpeedMode` and `UseAbility` in the replay |
| §4f.6 | As soldiers fall the card and the casualties line count them | `cargo test -p il_app --test walkthroughs the_battle_panels_check` | the tree `fighting` |
| §4f.7 | Menu stops the clock, Resume goes on, Surrender ends the battle against you; the result screen and its two buttons | `cargo test -p il_app --test script mouse_only_battle_passes_and_repeats` | the captures `pause_menu` and `result`, the tree `result`, the `Surrender` in the replay |
| §4f.8 | A custom battle built in the menu by clicks, deployed, confirmed and fought; no English word under `--show-keys` | `cargo test -p il_app --test script mouse_only_battle_passes_and_repeats`; `cargo test -p il_app --test script show_keys_shows_only_keys`; `cargo test -p il_ui --test custom_battle` | the tree `form`; the 23 trees of `tests/app_scripts/show_keys.json5` |
| §4g.1 | A quick save, then a quick load: the saved moment again, the same clock, cards and casualties, and the battle goes on as before | `cargo test -p il_app --test walkthroughs the_save_load_and_replay_check` | `tests/app_scripts/save_load.json5`: the trees `saved`, `loaded`, `later`, `later_again` |
| §4g.2 | The battle left by the load and the battle fought to its end each leave a replay | `cargo test -p il_app --test walkthroughs the_save_load_and_replay_check` | the two files under `<out>/replays/` |
| §4g.3 | Each replay verifies headless; the application plays one back to the recording's own end and takes no order on the way | `cargo test -p il_app --test walkthroughs the_save_load_and_replay_check` | `il_cli`'s verification of both; `tests/app_scripts/replay_playback.json5`: the final tick and state hash, the tree `ordered` |
| §4g.4 | The 20,000-soldier fight recorded, verified on eight threads and compared with a fresh run | `cargo run --release -p il_cli -- replay target/perf_20k.ilrp --verify --threads 8` after the `autoresolve` of §4g (the nightly's two steps); the application's playback is §4g.3's | `.github/workflows/nightly.yml`: the verified tick count and the final hash against `il_cli run` |
| §4h | Every charge a shout; nothing from outside the listener's range; only the roar at the strategic zoom, following the engaged count; the rate limits | `cargo test -p il_app --test audio_log` | the sound log of the AI skirmish heard from a ladder of cameras (§5g) |
| §4i.1 | New map by the form: id, size, height cell, ground | `cargo test -p il_app --test script editor_map_passes_and_repeats` | `tests/app_scripts/editor_map.json5`: `editor.top.map` names the map |
| §4i.2 | The height brush raises a ridge, smooths and flattens | `cargo test -p il_app --test script editor_map_passes_and_repeats`; `cargo test -p il_mapedit flatten_converges_and_smooth_evens_out` | the saved `.hgt`; the brush's own test |
| §4i.3 | The zone brush paints forest and marsh | `cargo test -p il_app --test script editor_map_passes_and_repeats` | the zone in the saved map file |
| §4i.4 | A river across the valley | `cargo test -p il_tests --test map_script` | `game/maps_src/valley_crossing.json5`, one operation a step through the calls the tool panel makes |
| §4i.5 | A bridge polygon and a ford across the river | `cargo test -p il_tests --test map_script` | the same script; the committed map files equal what it makes |
| §4i.6 | A road over the bridge | `cargo test -p il_tests --test map_script` | the same script |
| §4i.7 | A deployment zone and a reinforcement edge a side | `cargo test -p il_tests --test map_script` | the same script |
| §4i.8 | The map's terrain tags and weather | `cargo test -p il_tests --test map_script` | the same script |
| §4i.9 | The nav preview shows the bridge open and narrow | `cargo test -p il_tests --test editor` | the map opens clean and is crossed at its crossings |
| §4i.10 | No error listed; Save writes the map file and the height file into the target folder | `cargo test -p il_app --test script editor_map_passes_and_repeats` | the two files under the mod folder |
| §4i.11 | `validate` is clean with the mod, the custom battle lists the map and a battle on it is fought to a result | `cargo test -p il_app --test script editor_map_passes_and_repeats`; `cargo test -p il_tests --test editor` | the game loaded with the mod; `a_battle_on_valley_crossing_ends_with_a_winner` |
| §4j.1 | A campaign opens on the player's first army and its province, with the treasury and the date in the top bar | `cargo test -p il_app --test script campaign_turn_passes_and_repeats` | `tests/app_scripts/campaign_turn.json5`: the tree `start` |
| §4j.2 | A tax level is set by a click | `cargo test -p il_app --test script campaign_turn_passes_and_repeats` | the level's toggle holds `true`; the line in the turn log |
| §4j.3 | A building is paid when ordered and paid back when called off in the same turn; another is ordered | `cargo test -p il_app --test script campaign_turn_passes_and_repeats`; `cargo test -p il_app --lib campaign` | the treasury label before and after; the construction row |
| §4j.4 | A regiment is ordered | `cargo test -p il_app --test script campaign_turn_passes_and_repeats` | the treasury label; the line in the turn log |
| §4j.5 | A click on a province selects it (another faction's shows only what everyone knows), a click on a banner the army; a right click sends the army, its way and its turns shown | `cargo test -p il_app --test script campaign_turn_passes_and_repeats` | the trees `foreign` and `marching`; the capture `marching` |
| §4j.6 | End turn plays the turn: the army stands where it was sent, the regiment has trained, the building has a turn less to go, and every order is in the turn log | `cargo test -p il_app --test script campaign_turn_passes_and_repeats` | the tree `next_turn`; the campaign's hash equals that of the same commands given with no window |
| §4j.7 | No English word in a campaign panel or screen under `--show-keys` | `cargo test -p il_app --test script campaign_panels_show_only_keys` | the 8 trees of `tests/app_scripts/campaign_keys.json5` |
| §4k.1 | New campaign on the main menu opens a form with the game's campaigns, their factions and a seed; Start opens the campaign | `cargo test -p il_app --test script campaign_battle_is_fought_and_continued`; `cargo test -p il_ui --test campaign the_new_campaign_form_offers_the_games_campaigns_and_their_factions` | `tests/app_scripts/campaign_battle.json5`: the tree `form` |
| §4k.2 | An army sent into a hostile province stops the turn at the battle's choice, with both forces, the ground, the weather and the odds | `cargo test -p il_app --test script campaign_battle_is_fought_and_continued`; `cargo test -p il_ui --test campaign the_battles_choice_shows_both_forces_and_answers_a_click` | the tree `choice`: a row a regiment of the campaign's own view |
| §4k.3 | Fight opens the battle with the player on their side; its result screen has Continue alone | `cargo test -p il_app --test script campaign_battle_is_fought_and_continued` | the tree `result`; `--ai 0` has the engine command the player's side |
| §4k.4 | Continue goes back to the campaign, which takes the result: the province is taken, the log says so, the next turn begins | `cargo test -p il_app --test script campaign_battle_is_fought_and_continued`; `cargo test -p il_app --lib campaign` | the tree `after`; the campaign's hash equals that of the same orders and the same battle with no window |
| §4k.5 | Letting the engine fight it shows how far the battle has come; stopping the wait takes the formula's result, which is shown before the campaign takes it | `cargo test -p il_app --test script campaign_screens_show_only_keys`; `cargo test -p il_app --lib campaign` | `tests/app_scripts/campaign_screens_keys.json5`: the trees `simulating` and `outcome`; the hash equals the formula's |
| §4k.6 | The marches of a turn are shown one after the other and a click passes over them | `cargo test -p il_app --lib campaign` | `a_march_is_shown_step_by_step_and_can_be_skipped` |
| §4k.7 | Escape opens the pause menu on the campaign map: resume, settings, quit to the menu | `cargo test -p il_app --test script campaign_screens_show_only_keys` | the tree `pause` |
| §4l.1 | The pause menu of the campaign map saves under a name it offers, and refuses a name that is no file's | `cargo test -p il_app --test script campaign_saves_are_written_listed_and_loaded`; `cargo test -p il_ui --test campaign a_campaign_is_saved_by_name_and_its_saves_are_listed` | `tests/app_scripts/campaign_saves.json5`: the tree `save_as`; the file's header |
| §4l.2 | A turn played on leaves an autosave, a battle of yours one before its choice; three are kept, the newest `autosave_1` | `cargo test -p il_app --lib the_autosaves_are_the_last_three` | five turns: the files of turns 5, 4 and 3 |
| §4l.3 | Inside a battle of the campaign `Ctrl+S` saves the campaign with the battle in it and `Ctrl+L` comes back to that tick; the battle and then the campaign go on to the same hashes | `cargo test -p il_app --lib a_campaign_saved_inside_a_battle_loads_and_goes_on_to_the_same_hashes`; `cargo test -p il_app --test script campaign_saves_are_written_listed_and_loaded` | Phase 5's exit criterion 2: 800 battle hashes and the campaign's hash after the result; the tree `loaded` |
| §4l.4 | The load list shows every save, the newest first, a campaign's with its turn; Load opens it on the map or in its battle | `cargo test -p il_app --test script campaign_saves_are_written_listed_and_loaded` | the tree `list`; the final hash is the campaign's as it began |
| §4l.5 | A save written under other content loads with a warning, at the battle's choice if it was made in a battle; the list says so beforehand | `cargo test -p il_app --lib a_save_under_changed_content_loads_at_the_battles_choice_with_its_warning` | the same game with a mod more |
| §4m.1 | The note above End turn says no research is chosen, and a click on it opens the research tree | `cargo test -p il_app --test script campaign_affairs_are_ordered_from_the_screens` | `tests/app_scripts/campaign_affairs.json5`: the note's text; the tree `research` |
| §4m.2 | A click on a technology starts it; another click switches at once while no point is gathered; `Escape` closes the screen | `cargo test -p il_app --test script campaign_affairs_are_ordered_from_the_screens` | no question in the tree; the line in the turn log |
| §4m.3 | The diplomacy screen shows each power's attitude with its terms, and what a proposal needs | `cargo test -p il_app --test script campaign_affairs_are_ordered_from_the_screens`; `cargo test -p il_ui --test campaign the_three_screens_draw_and_a_click_is_its_order` | `needs 500 gold` and the gold field at 500 |
| §4m.4 | A declaration of war waits for the turn's end, is shown as ordered and is withdrawn | `cargo test -p il_app --test script campaign_affairs_are_ordered_from_the_screens`; `cargo test -p il_app --lib the_screens_open_one_at_a_time_and_their_clicks_are_orders` | the tree `ordered`; the button enabled again after Withdraw |
| §4m.5 | A trade offered with the gold it needs is signed at the turn's end and is a term of the budget | `cargo test -p il_app --test script campaign_affairs_are_ordered_from_the_screens` | the tree `after`: `trading`; the overview's trade row; the campaign's hash equals that of the same commands with no window |
| §4m.6 | The overview lists a turn's gold term by term, the provinces and the armies | `cargo test -p il_app --test script campaign_affairs_are_ordered_from_the_screens` | the tree `overview`: `In all +720` |
| §4m.7 | A switch of research that would lose points asks first, and only its yes switches | `cargo test -p il_app --test script campaign_affairs_are_ordered_from_the_screens`; `cargo test -p il_ui --test campaign the_three_screens_draw_and_a_click_is_its_order` | the tree `switch`: the question's text |
| §4m.8 | Every command the campaign takes can be given from the window | `cargo test -p il_app --lib every_campaign_command_is_given_from_the_window` | the 15 kinds read from the simulation's source |
| §4n.1 | A new turn opens with one report: its date, the proposals to answer, what the turn brought group by group; what is routine is in the log only | `cargo test -p il_app --test script campaign_report_opens_the_turn_and_answers_a_proposal`; `cargo test -p il_app --lib the_turn_report_gathers_what_touches_the_player` | `tests/app_scripts/campaign_report.json5`: the tree `report` |
| §4n.2 | Accept in the report is an order for the turn's end, shown as ordered and withdrawn until then | `cargo test -p il_app --test script campaign_report_opens_the_turn_and_answers_a_proposal`; `cargo test -p il_ui --test campaign the_turn_report_and_the_loading_screen_draw_and_answer` | the tree `answered` |
| §4n.3 | Continue gives the map back; the turn after, the treaty is reported and stands | `cargo test -p il_app --test script campaign_report_opens_the_turn_and_answers_a_proposal`; `cargo test -p il_app --lib a_proposal_is_accepted_in_the_report_and_the_treaty_stands` | the tree `signed`; the final hash equals that of the same commands with no window |
| §4n.4 | A declined proposal costs nothing | `cargo test -p il_app --lib a_declined_proposal_moves_no_attitude` | the same attitude after a decline as after a lapse |
| §4n.5 | A turn that brought nothing to report shows no window | `cargo test -p il_app --lib the_turn_report_gathers_what_touches_the_player` | `Dialog::None` after a turn of routine events |
| §4n.6 | Fight shows what is coming before the battle is built | `cargo test -p il_app --test script campaign_battle_is_fought_and_continued` | `tests/app_scripts/campaign_battle.json5`: the tree `loading` |
| §4n.7 | A campaign battle of 10,000 soldiers and more stands in Deployment in under ten seconds on the target machine | `cargo run --release -q -p il_app -- --mod tests/mods/campaign_load --campaign cl:two_hosts --faction rome:rome --script tests/app_scripts/campaign_load.json5 --offscreen --perf-report target/perf/load.json --assert "load_ms <= 10000"`; `cargo test -p il_app --test script campaign_load_is_timed_and_held_to_its_threshold` | exit 0; `docs/evidence/phase5/load_time.md` |
| §4o.1 | The main menu has its music from the first frame | `cargo test -p il_app --test script the_music_follows_a_battle_and_two_runs_log_the_same` | `tests/app_scripts/battle_music.json5`: the sound log's first `music` line, frame 0, `menu` |
| §4o.2 | Starting a campaign fades the campaign's theme in | `cargo test -p il_app --test script campaign_battle_is_fought_and_continued` | `tests/app_scripts/campaign_battle.json5`: `menu`, then `campaign` |
| §4o.3 | A battle is calm in Deployment and on the march, and turns to the fight when two hundred are engaged | `cargo test -p il_app --test script the_music_follows_a_battle_and_two_runs_log_the_same`; `cargo test -p il_audio --lib the_states_follow_the_scene_and_the_fight_with_its_hold` | `battle_fight` in the frame the mix first says 200 engaged |
| §4o.4 | The fight's music stays through a lull and turns calm only after eight quiet seconds; the pursuit changes nothing | `cargo test -p il_audio --lib the_states_follow_the_scene_and_the_fight_with_its_hold`; `cargo test -p il_audio --lib a_defeat_a_draw_and_the_pursuit` | the hold, to the millisecond |
| §4o.5 | A battle won plays the victory's theme and one lost the defeat's; leaving the result gives the campaign's music, or the menu's, back | `cargo test -p il_app --test script campaign_battle_is_fought_and_continued`; `cargo test -p il_app --test script the_music_follows_a_battle_and_two_runs_log_the_same` | `victory` then `campaign`; `defeat` then `menu`, the defeat's sound in the same frame |
| §4o.6 | A faction that names its own music set is heard through it | `cargo test -p il_app --test script a_factions_own_music_set_is_heard_in_place_of_the_first`; `cargo test -p il_audio --test library a_faction_that_names_a_set_is_heard_through_it` | `tests/mods/score_own`: Greece's campaign plays `score_own:greece` |
| §4o.7 | The six tracks are what their recipes make, and each wraps without a click | `cargo test -p il_assets --test flagship_samples the_recipes_make_the_committed_music_and_it_passes_the_lints` | the committed bytes; the seam, the level and the length of each |

The application scripts are under `tests/app_scripts/`; `crates/il_app/tests/script.rs` and `crates/il_app/tests/walkthroughs.rs` run them and read what they leave. A script holds a walkthrough's "expect" as a relation (somebody fell, the weaker side lost more, the regiment that fled is gone), not as a number, so a blessed change to a battle's results (§5l) moves the numbers and leaves the checks standing.

What a command cannot say is left to a person, and gates nothing: how the samples sound, whether the sprites please, whether a battle reads well at a glance. Those are the spot checks of part two.

## 5. Headless tools (`il_cli`)

```
cargo run -p il_cli -- run tests/scenarios/idle_1000.json5 --ticks 10000 --hash-every 1000
cargo run -p il_cli -- run tests/scenarios/move_reform_2000.json5 --ticks 10000 --hash-every 1000 --threads 8
cargo run -p il_cli -- validate game/ --deny-warnings --verbose
cargo run --release -p il_cli -- bench --soldiers 2000 --baseline benches/baseline.json
cargo run --release -p il_cli -- bench --scenario tests/scenarios/perf_10k.json5 --baseline benches/baseline.json
cargo run --release -p il_cli -- bench --scenario tests/scenarios/large/perf_20k.json5 --ticks 6000 --threads 8 --baseline benches/baseline.json
cargo run --release -p il_cli -- bands tests/scenarios/bands --seeds 50 --jobs 8
cargo run -p il_cli -- autoresolve tests/scenarios/phases_all_four.json5
cargo run --release -p il_cli -- autoresolve tests/scenarios/ai_skirmish_300.json5 --record-replay target/skirmish.ilrp
cargo run --release -p il_cli -- replay target/skirmish.ilrp --verify --threads 8
cargo run -p il_cli -- genmap
cargo run -p il_cli -- genmap --preset plains --size 1600 1200 --id rome:wide_field --seed 20
cargo run -p il_cli -- genart
cargo run -p il_cli -- gensound
cargo run -p il_cli -- validate game/ --json
cargo run -p il_cli -- explain content.unknown_reference
cargo run -p il_cli -- explain --list
```

**For an agent: `--json` and the exit codes (T4-010, Agent Interface Spec §5.1).** Every subcommand takes `--json`. With it, standard output holds exactly one JSON document, `{ ok, command, engine_version, exit_code, data, diagnostics }` (`docs/schemas/cli-output.schema.json`), and the text described below goes to standard error. Each diagnostic has a stable `code` (`schema.out_of_range`, `content.unknown_reference`), a `file` that opens from the working directory, `line`, `column`, `field`, `message`, `expected` and a fix `hint`; `il_cli explain <code>` prints the paragraph behind a code and `explain --list` every code. The exit codes are the same for every subcommand, with or without `--json`: **0** nothing wrong; **1** a fault in the game's files (content that does not load, a scenario or band file that does not read, a refused setup, a band that did not hold, a replay that diverged, a `--strict` bench regression); **2** anything else that stopped the command (a path that does not exist, a flag value the command refuses, a command line that does not parse, a tick cap reached before the battle ended, a file that is not a replay or was recorded with other content); **3** a capability the machine lacks. Without `--json` every line of text is what it was before; only the exit code of the wrong-invocation failures moved from 1 to 2.

- `run` prints `tick,hash` lines; two runs, or one thread against eight, must print identical hashes. A setup warning (T3-040: a mixed regiment whose unit groups share no formation) prints on stderr as `warning: side S: regiment R: ...` before the first line; `autoresolve` prints the same, and the app lists it in the event panel (`F12`) when the battle opens. `--snapshot-at N` writes `snapshot.bin` next to the scenario and `--restore-from` continues from it.
- `validate` loads the mod roots you list and prints every diagnostic with file, line and column; exit code 1 on errors. It then reads each root's scenarios and bands (those its `accept.json5` names, else `scenarios/` and `scenarios/bands/`) and warns of a battle that will not be the one meant (T5-084, docs/10 §5.5): a scripted regiment that arrives tired by its walk, a missile that reaches the place an AI-led line rests, a regiment two deaths break, a charge window shorter than a unit's blows, a tick limit shorter than an AI-led side's march. A scenario that means it says so in its own `lint_allow: [{ code, reason }]`, and the finding becomes a note. `--verbose` prints the notes and, for every AI-led side, the ticks it needs to reach its enemy beside the file's limit.
- `bench` steps a generated move/reform battle (`--soldiers 2000|10000|20000`, `--ticks 600`) or, with `--scenario <file>`, any scenario file (`tests/scenarios/perf_10k.json5` is the Phase 2 profile: 10,000 soldiers fighting, `--ticks 1200` by default; a run stops early at `Ended`), and prints mean, p95 and max per schedule stage. `--baseline` compares against the checked-in numbers (a scenario is keyed by its file stem), `--strict` fails at +20 %, `--record-baseline` writes a new one. Always run it in release; `docs/evidence/phase2/bench_perf_10k.md` holds the 10k table (T2-111). `--memory` (T3-025) adds the process's peak working set at the end of the run (exact on Windows through `GetProcessMemoryInfo`, a sampled maximum elsewhere), the REQ-PERF-007 figure of `docs/evidence/phase3/memory_32k.md`.
- `bands` runs the Simulation Spec §15.3 outcome bands (`tests/scenarios/bands/*.json5`; with `--content-root games/<id>` and no folder named, that game's own `scenarios/bands/`, T4-012) over many seeds and prints one row per assertion (`held/seeds`, the required fraction, `pass`/`FAIL`/`skip`); `--seeds` and `--max-ticks` shrink a run, `--report F` writes the full report as JSON (spelled `--json F` before T4-010), exit code 1 when an active assertion fails. The clause `autoresolve_matches` (T5-025; the four `autoresolve_*.json5`) fights each seed's battle itself with the engine on both sides and holds the campaign's formula to those battles: its row shows the attacker's wins by the formula and simulated, and the line under it each side's mean loss by both. Under a file with rejected commands it prints a line per side, `first rejected, side 0: tick 7, AttackRegiment: NotVisible(RegimentId(1)) (a scripted order; seed 10, 2 of 2 seeds)`: the first of the lowest seed that had one, and whether it was scripted or the AI's own (T5-081). A band file may say `scenario: "../fight.json5"` in place of repeating a battle, with the fields it changes, and the clause kind `before` orders two events or an event and a tick (Simulation Spec §15.3). Run it in release; the `casualties` and `routed_before_loss` clauses count the dead only; soldiers that fled the field (T2-042) are neither survivors nor casualties. A band file may load its own rules override through `bands.mods` (`volley_statistical.json5` runs with `projectile_cap: 0`), hold the morale of whole sides at 100 through `bands.pin_morale` (the volley rows: their hastati would otherwise break and run north, T2-042), kill a side's general at a tick through `bands.harness: [{ tick, kill_general }]` (row 7, T2-043), and a `mean_loss_matches` or `mean_loss_below` row compares two files' mean losses after both have run (`volley_testudo.json5` must lose at most 60 % of `volley_velites_vs_hastati.json5`, T2-050). `melee_mixed_cohort.json5` (T3-041) is the mixed cohort of velites and hastati against a phalanx; its winner clause was measured before it was pinned (Simulation Spec §15.3).
- `autoresolve <scenario.json5>` runs the scenario to its end (or `--max-ticks`) with the engine AI commanding every side (`--ai all`, the default; the file's scripted commands are dropped with a note) and prints the `BattleResult` as JSON (`--report F` writes it to a file); `--ai none` replays the scripted commands instead, `--ai 1` hands over player 1 only; exit code 2 when the battle did not end (T2-082). The AI band rows `ai_vs_passive` and `ai_vs_charge` (50 seeds each since T3-011; the passive row is the Phase 2 exit criterion, at least 70 % of seeds since the owner's decision of 2026-09-10) run with the others under `bands`. The summary line counts the rejected commands; a file with an engine-owned side may reject a few (the one-tick race of SIM-CMD-005), a file whose commands are all scripted must reject none, and the nightly checks both.
- `autoresolve --record-replay <file>` also writes the battle's replay; `replay <file> --verify` re-simulates a replay (from the app or from `autoresolve`) with the loaded content and prints `verified N ticks`, or the first divergent tick with both hashes and exit code 1 (T2-101). Without `--verify` it prints the file's header (engine and schema versions, mods, content hash, time written, tick count). A replay written by different content is refused unless `--force`; `--threads 8` proves the recording on the parallel executor; `--verify` also prints the recording's `final hash` (T3-070), which `il_cli run --ticks N --hash-every N` of the same file must print on its last line. The nightly workflow records `ai_skirmish_300` and the 20k fight `large/perf_20k` (`--ai none`, so the file's scripted attacker stays; two engine armies never meet on the wide field) to their ends, verifies both on eight threads and compares the 20k recording's final hash with a second run.
- `genmap`, `genart` and `gensound` regenerate the test map, the sprite sheets (since T4-041 from the recipes under `game/assets_src/sprites/`, as `assets gen` does: each unit's sheet, team mask, card icon and sprite set, and the one-frame block sheet `rome:sprites_blocks` the far zoom tier draws, T3-031) and the battle sounds (T2-100; since T4-042 `gensound` renders the recipes under `game/assets_src/sounds/`, as `assets gen` does, and leaves the sound set alone); commit the output. `genmap --preset plains --size W H` (T3-024) writes a flat field with gentle rises and no river or zones at any size, one deployment band per side along the south and north edges; `rome:wide_field` (1600 × 1200 m, seed 20) is the committed one for the 20k and 32k runs. The default preset `test_field` is fixed at 800 × 600 m and regenerates the Phase 1 map byte for byte (a test checks it).
- The large scenarios live under `tests/scenarios/large/` (`perf_20k.json5`, the 20,000-soldier fight on `rome:wide_field`, side 0 attack-moving by script into the engine AI's side 1, and `cap_32768.json5`, T3-025): the push-time corpora that walk `tests/scenarios/` do not descend into it (the result and determinism tests would take an hour on them in debug), the schema test does, and the 20k determinism test names its file (T3-026). `bench --scenario tests/scenarios/large/perf_20k.json5 --ticks 6000 --threads 8` times the whole battle to its end (the baseline key `perf_20k`); `docs/evidence/phase3/bench_perf_20k.md` holds the table.

Criterion micro-benches:

```
cargo bench -p il_benches --benches
```

### 5a. Captures (`il_app shot`, T4-030; `--ui`, T4-031)

A picture of a battle at a tick, drawn with no window, and a sidecar JSON beside it that says what was drawn (Agent Interface Spec §7.1). It runs on Windows and on Linux, on a GPU or on the software adapter (WARP ships with Windows; on Linux `sudo apt install mesa-vulkan-drivers` gives lavapipe).

```
cargo run -p il_app -- shot --list game/shots.json5 --out target/shots
cargo run -p il_app -- shot --list game/shots.json5 --out target/shots --adapter software --json
cargo run -p il_app -- shot tests/scenarios/ai_skirmish_300.json5 --tick 2200 --out target/shots --camera "{center: {x: 415, y: 148}, zoom: 26}" --overlay morale
cargo run -p il_app -- shot tests/scenarios/valley_crossing_skirmish.json5 --tick 6800 --out target/shots --observer 0 --camera "{fit: 'armies', margin_m: 40, max_zoom: 24}"
cargo run -p il_app -- shot --replay target/skirmish.ilrp --tick 1200 --out target/shots --size 1920x1080
cargo run -q -p il_app -- shot --campaign rome:mediterranean --faction rome:rome --hover etruria --select latium --out target/shots
cargo run -q -p il_app -- shot --campaign rome:mediterranean --turn 20 --camera "{center: {x: 420, y: 640}, zoom: 2.2}" --name italy --out target/shots
cargo run -q -p il_app -- shot --campaign c30:generated --turn 12 --mod tests/mods/campaign_30 --out target/shots
```

- Each shot writes `<name>.png` and `<name>.json` under `--out` and prints one line: the size, the tick, the detail tier, the soldiers and blocks drawn, the coverage (the fraction of the image that is not the field's clear colour) and the image's path. `--name` sets the stem (default the source's stem and the tick, `ai_skirmish_300_t2200`).
- The camera is JSON5: a placement `{center: {x, y}, zoom, rotation}` or a fit, `{fit: "map" | "armies" | "army" | "regiment", side, regiment, margin_m, max_zoom, rotation}`; the default is `{fit: "armies"}`. `--observer SIDE` draws under that side's fog. `--overlay` (repeatable) takes the debug overlays by name: `nav_grid`, `slots`, `paths`, `anchors`, `spatial`, `morale`, `flow`, `los`, `ai`. `--ai 1` (or `all`) hands players to the engine as `autoresolve` does. `--ui` is refused until T4-031 draws the battle UI offscreen.
- The command checks every capture against the simulation and exits 1 when one does not hold, with the files written: the image is not blank, the soldiers drawn are the soldiers the battle has inside the camera's bounds, a far capture has at least one regiment block. Exit 2 is a line or a shot that cannot be drawn as asked (nothing is written), exit 3 a machine without the adapter asked for. `il_cli explain capture.bad_camera` and the like say more.
- The sidecar's `battle.state_hash` is the hash `il_cli run` prints for that tick, so a picture names its state; `battle.bounds` is the world rectangle in the image, `drawn.by_side` says how much of each army is in it.
- `--campaign <map>` draws a campaign map in place of a battle (T5-050): the campaign after `--turn` turns the engine played alone (default 0), as `--faction` sees it (its own provinces and their neighbours lit, the rest dimmed and without armies) or, with no faction, with every army shown. `--hover` and `--select` draw a province as under the pointer and as selected. The camera is `{fit: "map", margin}` or `{center: {x, y}, zoom}` in pixels a map unit (0.4 to 16); the map is flat, north up. The line says the map, the turn, the provinces and the armies drawn. The sidecar's `campaign.provinces` lists each province with its owner, the colour it was filled in and the pixel read back there; a province that does not show its colour is `check.capture_province_tint` and exit 1. `campaign.state_hash` is the hash `il_cli campaign run` prints for that turn.
- `game/shots.json5` is the flagship's list: the skirmish from far out (blocks) and close up in its melee (sprites, the fallen, morale rings), Valley Crossing with both armies and the bridge, and the two armies at the river as side 0 sees them.

### 5b. The performance report (`il_app --perf-report`, T4-032)

Tick time and frame rate of a battle, measured by a command and written as JSON (Agent Interface Spec §7.3, `docs/schemas/perf-report.schema.json`). In a window on the target machine it is the measurement of the game; this replaces reading the profiler by eye.

```
cargo run --release -p il_app -- tests/scenarios/perf_2k.json5 --threads 8 --size 1920x1080 --perf-report docs/evidence/phase3/perf_2k.json --from-tick 300 --ticks 1200 --zoom-sweep 96,24,12,8,4,2 --stages --assert "fps.mean >= 60" --assert "tick_ms.mean <= 10"
cargo run --release -p il_app -- tests/scenarios/perf_10k.json5 --threads 8 --size 1920x1080 --perf-report docs/evidence/phase3/perf_10k.json --from-tick 300 --ticks 1200 --zoom-sweep 96,24,12,8,4,2 --stages --assert "fps.mean >= 60" --assert "tick_ms.mean <= 25"
cargo run --release -p il_app -- tests/scenarios/large/perf_20k.json5 --threads 8 --size 1920x1080 --perf-report docs/evidence/phase3/lod_20k_threaded.json --from-tick 2100 --ticks 1200 --zoom-sweep 96,24,12,8,4,2 --stages --assert "fps.mean >= 30" --assert "fps.low >= 30" --assert "fps.mean@<=4 >= 60" --assert "tick_ms.mean <= 50"
cargo run -p il_app -- tests/scenarios/ai_skirmish_300.json5 --offscreen --adapter software --perf-report target/perf.json --from-tick 2000 --ticks 20 --zoom-sweep 24,2 --assert "tick_ms.p95 <= 50" --json
cargo run --release -q -p il_app -- --perf-report target/perf/campaign_mediterranean.json --campaign rome:mediterranean --turn 20 --frames 600 --zoom-sweep 0.7,2,8 --offscreen --assert "fps.low >= 60"
cargo run --release -q -p il_app -- --perf-report target/perf/campaign_30.json --campaign c30:generated --mod tests/mods/campaign_30 --turn 12 --frames 600 --zoom-sweep 0.9,2,8 --offscreen --assert "fps.low >= 60"
```

- The battle is stepped to `--from-tick` with no window, then the window opens and `--ticks` ticks are measured at normal speed, shared equally among the zooms of `--zoom-sweep` (pixels per metre, in the order given); the window then closes by itself. Leave it visible and the machine alone while it runs: a hidden or minimised window draws nothing and the command fails instead of reporting. Vsync is off, sound is muted, the profiler is hidden, keys and the mouse do nothing, and the settings file is not read (`--settings <file>` to use one).
- The text names the run, the tick (mean, 95th percentile, maximum), each zoom step (frames, skipped frames, FPS mean, low and minimum, what the last frame drew) and each assertion; the report holds the same with frame, build and render times, the machine and the adapter, and with `--stages` the tick by schedule stage.
- `--assert "<metric>[@[<=|>=]<zoom>] <op> <number>"` (repeatable) is a threshold: `tick_ms.mean|p95|max`, `fps.mean|low|min`, `frame_ms.mean|p95|max`; `fps.low` is the rate of the slowest twentieth of frames. `@<=4` limits a frame threshold to the steps at zoom 4 and below. A threshold that does not hold exits 1 (`check.perf_threshold`). On a software adapter a frame threshold is not evaluated and the command exits 3; tick thresholds are evaluated everywhere.
- `--offscreen` measures with no window on any machine, Linux included: tick times mean what they mean in a window, frame times measure drawing without a display. `--adapter software` asks for WARP or lavapipe. CI runs this form.
- The first three commands are the evidence of the 2k, 10k and 20k tiers (PRD §6.1); their reports are in `docs/evidence/phase3/`.
- The last two measure a campaign map (T5-050): `--campaign <map>` with `--offscreen`, the plan counted in frames (`--frames`, default 600, shared among the zooms of `--zoom-sweep`, here pixels a map unit from 0.4 to 16), after `--turn` turns the engine played alone. Only the frame metrics can be asserted. The report is `docs/schemas/campaign-perf-report.schema.json`; the two runs on the target machine are `docs/evidence/phase5/campaign_fps.md`.
- With `--script`, `--perf-report` writes the load report instead (T5-054, `docs/schemas/load-report.schema.json`): how long each battle the script opened took from the choice of Fight (or the load of a save with a battle in it) to the battle's first frame, and `load_ms`, the longest, which is the one metric `--assert` takes there. The script's own outcome holds no time. The run of the 12,000-soldier test campaign on the target machine is `docs/evidence/phase5/load_time.md`.

### 5c. Play a battle over the protocol (`il_cli play`, T4-020..022)

`il_cli play` holds one battle and plays it by lines: one JSON request per line on standard input, one JSON response per line on standard output (Agent Interface Spec §6, `docs/schemas/play.schema.json`). It is what an agent uses to give orders during a battle and see what comes of them; a person can type the lines too.

```
cargo run -q -p il_cli -- play
{"request": "load", "scenario": "tests/scenarios/phases_all_four.json5"}
{"request": "command", "player": 0, "kind": "ConfirmDeployment"}
{"request": "command", "player": 1, "kind": "ConfirmDeployment"}
{"request": "step", "until": {"phase": "Battle"}}
{"request": "command", "player": 0, "kind": {"SetSpeedMode": {"regiments": [0, 1], "mode": "Run"}}}
{"request": "command", "player": 0, "kind": {"AttackMove": {"regiments": [0, 1], "target": [400, 480]}}}
{"request": "step", "until": {"event": "Engaged"}, "max_ticks": 4000}
{"request": "step", "until": {"phase": "Ended"}, "max_ticks": 20000}
{"request": "result"}
{"request": "quit"}
```

- This session confirms both deployments, sends player 0's two regiments across the field at a run, steps until they are engaged (tick 3,564) and then to the end (tick 4,313), and prints the result.
- Every response starts `{ "v": 1, "id", "ok", "request", "tick", "hash", "phase", "fair" }`: where the battle stands after the request. The hash is the one `il_cli run` prints for that tick.
- `load` takes a scenario file (or `setup`, the same content inline), and optionally `seed`, `threads`, `ai` (`"none"`, the default; `"all"`; or a list of players the engine AI plays) and `script: true` to have the file's own commands fed. Its response lists the players and who controls each.
- `command` queues one Command for the next tick and answers how it was stamped (`queued: { tick, seq }`). The simulation judges a command when its tick is stepped: the `step` that runs that tick lists a refused command in `rejected` with its `command.*` code.
- `step` takes `ticks`, or `until` a `tick`, a `phase` or an `event` (bounded by `max_ticks`, 12,000 unless given). It returns what happened: regiment- and battle-level events in full, the per-soldier ones as counts (`events: "all"` lists those too, `"none"` returns the counts alone), filtered to what the player may know; `as: "debug"` lists everything and ends the session's `fair` mark.
- A line that cannot be carried out is answered `ok: false` with `error: { code, message, hint }` and the session goes on; `il_cli explain play.bad_field` explains a code. The end of the input or `quit` ends the session with exit code 0.
- `observe` returns the state at the session's tick without advancing it: `{"request": "observe", "as": 0}` is what the UI may show player 0 (its own regiments as their cards show them, the enemy regiments its side sees, a last-known mark for each one it saw and lost), `"as": "debug"` is everything with exact values, each regiment's waypoints and the engine AI's plans, and ends the session's `fair` mark. `detail` is `summary`, `regiments` (the default) or `soldiers` (capped by `max_soldiers`, 2,000 unless given). Positions are `[x, y]` in metres and angles radians, as a Command takes them (`docs/schemas/observation.schema.json`).
- `snapshot` keeps the moment under a name and `restore` goes back to it (the world, the queued commands and the recording), so two orders can be tried from one moment: `{"request": "snapshot", "name": "before_charge"}`, and later `{"request": "restore", "name": "before_charge"}`. A session keeps sixteen names. With `"path": "saves/quick.ilsv"` the snapshot is also written as a battle save: `{"request": "restore", "path": "saves/quick.ilsv"}` continues it in any session, without a `load` before it, and in the window `Ctrl+L` continues that file (§4g).
- `record` writes the session so far: `{"request": "record", "replay": "target/play/x.ilrp", "scenario": "target/play/x.json5"}`. `cargo run -p il_cli -- replay target/play/x.ilrp --verify` re-simulates the replay, and `cargo run -p il_cli -- run target/play/x.json5 --ticks N --hash-every N` prints the session's hash for its last tick N, so a playtest becomes a test scenario by copying the file. A restore or a debug view ends the session's `fair` mark, and both files say which mark they had.
- A session from a file: `cargo run -q -p il_cli -- play --script session.jsonl --out responses.jsonl` (add `--json` for one envelope with the number of requests answered and refused). `docs/schemas/examples/play.session.jsonl` is such a session with its responses, line by line.
- The timing limits of the agent tools are measured on the target PC, in release, and never at push time: `cargo test --release -p il_cli --test timing -- --ignored --nocapture` (an observation of the 20k fight under 50 ms and a plot of it under a second; about four minutes each, most of it stepping to the fight). The figures go to `target/timing/`; the recorded ones are in `docs/evidence/phase4/`.

### 5d. Look inside a battle (`il_cli inspect`, `il_cli plot`, T4-013)

Two commands show what happens inside a battle without a window or a GPU. Both step the scenario as `il_cli run` does (`--ai all` or `--ai 1,2` to let the engine AI play, as in `autoresolve`) and stop at `--at-tick`; a battle that ends first is looked at where it ended.

```
cargo run -q -p il_cli -- inspect tests/scenarios/valley_crossing_skirmish.json5 --at-tick 2000 --every 500 --events --trace regiment 0
cargo run -q -p il_cli -- plot tests/scenarios/valley_crossing_skirmish.json5 --at-tick 2000 --out target/plot/valley.png
cargo run -q -p il_cli -- plot tests/scenarios/phases_all_four.json5 --at-tick 3600 --strip 3 --width 600 --path 0 --fog 1 --out target/plot/strip.png
```

- `inspect` writes into `target/inspect/<scenario>/` (or `--out DIR`): `observations.jsonl`, one line per observed tick (every `--every` ticks and the last), each the debug observation of §5c (`docs/schemas/observation.schema.json`): every regiment with exact morale, fatigue, order, path and who sees it, and the engine AI's plans; `events.jsonl` with `--events`, every event with its tick; `trace_regiment_0.jsonl` with `--trace regiment 0`, that regiment's row tick by tick and, under `morale`, what the tick did to its morale: each factor's signed rate per second, the shocks, the status effects, and whether the sum was cut at 0 or 100 (T5-080). It prints `tick,hash` for each observation, the hashes `il_cli run --hash-every` prints.
- `--summary` (T5-080) prints, under those lines, a table a tick: a row per regiment with its id, side, unit, place, men of how many, morale and its state, fatigue and its state, order, and whether it is engaged; the same rows go to `summary.jsonl`. And each of the engine AI's plans in an observation says, in `line.advance` and `line.holding_for`, whether its line steps, has arrived, charges or holds and for what (`not_dressed`, `waiting_for_missiles`, `resting`), and in `standoff` how long it has stood at its approach distance.
- `--detail summary` keeps only the side totals, `--detail soldiers` adds the soldiers (capped by `--max-soldiers`, 2,000 unless given).
- `plot` writes a PNG and, beside it, a `.json` sidecar (`docs/schemas/plot.schema.json`). North is up. The ground is each zone in its colour, the rivers, and the height as light and dark; each regiment is the rectangle of its formation in its side's colour (side 0 blue, side 1 red) with a tick ahead of its front and its id beside it; routing soldiers are dots; a general is a ringed disc; the tick is in the corner.
- `--strip 3` puts three moments side by side (here ticks 1,200, 2,400 and 3,600); `--path 0` draws regiment 0's path (under a fog, only while the viewer sees it); `--fog 1` draws what player 1's sides know (their own regiments, the enemies they see, a grey diamond where they last saw one) and shades the ground beyond their sight. `--width` is a frame's width in pixels, 1,024 unless given, up to 4,096 for a large map.
- The sidecar says where each regiment is in the picture: its position, facing and strength as `inspect` prints them, how it was drawn, and its pixel bounds. Read it when the picture cannot be looked at.
- The same state gives the same PNG, byte for byte, on Windows and Linux; the sidecar's `checksum` names the bytes.

### 5e. Try a change over many seeds (`il_cli sweep`, T4-023)

`sweep` runs one scenario for many seeds and for every combination of the values you give, and prints a row per combination: who won how often, each side's losses, when the armies met.

```
cargo run -q -p il_cli -- sweep tests/scenarios/sweep/hastati_advance.json5 --seeds 10 --jobs 8 --set rome:hastati.speed_walk=1.6,2.4,3.2
cargo run -q -p il_cli -- sweep tests/scenarios/bands/melee_cavalry_rear_charge.json5 --set rules.combat.projectile_cap=0,100 --set rome:hastati.speed_run=4.0,5.0
```

- `--set <content id>.<field>=<v1,v2,…>` changes a field of a content item (`rome:hastati.speed_walk`), `--set rules.<file>.<field>=…` a field of a rules file (`rules.combat.projectile_cap`), `--set scenario.<path>=…` a field of the scenario file itself, a list's element by its position from 0 (`scenario.sides.0.regiments.1.count=40,80`; a list in square brackets is one value, `scenario.sides.0.regiments.0.position=[400,150],[400,300]`). Several `--set` multiply: the second command runs four combinations. Without `--set` there is one row, the scenario as written.
- A row reads `combination | content hash | seeds | side 0 win … lost mean±spread fled mean±spread routed … | side 1 … | draw | contact | end | rejected`: the fraction of seeds each side won, the dead and the fled per side, how many of its regiments routed, the mean tick of first contact and of the end, and the commands the simulation refused (not 0 on a scripted scenario means its orders did not run).
- A scenario file runs `--seeds` seeds (10 unless given) from its own seed; a band file brings its own seeds, tick limit and mods. `--seed-base`, `--max-ticks` and `--jobs` (seeds in parallel) change that.
- Each combination is a small mod generated for the run. `--keep target/sweep` keeps them: a combination that works can be copied into the game as it is.
- A field or an item that does not exist stops the command before anything runs (`cli.unknown_override`, exit code 2). `--json` gives the table with every seed's outcome.
- A campaign band file (§5q) is swept in a scenario's place, over content and rules: `sweep game/campaign_bands/steady.json5 --jobs 8 --set rules.diplomacy.accept_threshold.peace=-25,-45`. A row then reads `combination | content hash | seeds | turn | <faction> alive … provinces mean±spread treasury … soldiers … | … | wars | captures | rebellions | destroyed | won | rejected | bands H/J`: what each faction has at the last turn, how often each event came about a seed, and how many of the file's clauses held. `--turns T` cuts the seeds short, as `--max-ticks` does a battle's.

### 5f. Ask the engine what it has (`il_cli describe`, `il_cli schema`, T4-011)

```
cargo run -q -p il_cli -- describe kinds                                   # every content kind: folder, schema, SDK section
cargo run -q -p il_cli -- describe registry --kind units --id rome:hastati # a loaded item, after every mod
cargo run -q -p il_cli -- describe rules                                   # every tunable: value, unit, the rules that read it
cargo run -q -p il_cli -- describe commands                                # every Command: fields, phases, rejections, an example
cargo run -q -p il_cli -- describe ai-inputs                               # what an AI consideration can read
cargo run -q -p il_cli -- describe diagnostics                             # every diagnostic code with its fix
cargo run -q -p il_cli -- describe interface                               # the engine's strings (il.*) and default keys, which a game inherits and names only to change
cargo run -q -p il_cli -- schema unit-type                                 # a JSON Schema; --list names them
```

- `describe registry` and `describe rules` read the game (`--content-root`, `game` unless given) and any `--mod` after it. A registry item is shown as one object after every override; a tunable shows the value in force and, when a mod changed it, the game's own.
- A tunable's name is what `sweep --set` takes: `rules.combat.projectile_cap`. Its unit is in square brackets (`ticks` are simulation ticks, 20 a second; `fraction` is a share, 0.15 for 15 %; `turns` are campaign turns and `gold` the campaign's money).
- Three rules files are a game's only when it uses them (T5-010): `campaign` and `diplomacy` when it has a campaign map, `weather` when it has one or when a battle names rain or fog. In a game without them their tunables read `(not set)`, `validate` asks for nothing, and a scenario whose `weather` is `rain` or `fog` is refused with `setup.no_weather_rules`. `describe kinds` lists the kinds `technologies`, `buildings`, `campaign` and `music` like any other; `validate --verbose` counts one only when the game has items of it.
- `--kind` takes the folder under `content/` (`units`, `maps`, `ai/profiles`); `describe kinds` lists them.
- `schema` takes the schema's name (`unit-type`, `scenario`, `cli-output`) or the kind's (`units`, `rules/combat`) and prints the file under `docs/schemas/` as it is written. Every field in every schema has a description.
- Add `--json` to any of them for the table as data.

### 5g. The sound log (`--audio-log`, T4-033)

What a player would hear, written down: every decision of the sound router as a JSON line (Agent Interface Spec §7.4, `docs/schemas/audio-log.schema.json`). It needs no audio device.

```
cargo run -q -p il_app -- shot tests/scenarios/ai_skirmish_300.json5 --tick 3000 --camera "{center: {x: 420, y: 150}, zoom: 12}" --out target/shots --adapter software --audio-log target/sound.jsonl
cargo run -p il_app -- tests/scenarios/ai_skirmish_300.json5 --offscreen --adapter software --perf-report target/perf.json --from-tick 1940 --ticks 40 --zoom-sweep 12,2 --audio-log target/sound_perf.jsonl
cargo run --release -p il_app -- tests/scenarios/ai_skirmish_300.json5 --threads 8 --audio-log target/sound_window.jsonl
cargo run -q -p il_app -- --script tests/app_scripts/battle_music.json5 --offscreen --adapter software --audio-log target/sound_music.jsonl   # the application's log, the music in it (T5-060)
cargo test -p il_app --test audio_log
cargo test -p il_assets --test flagship_samples -- --nocapture
```

- The first line is a `header` (the sound set, whether a device was open, the observer's side); an application writes one of its own first, with no sound set, and one at the start of each battle. After it: `play` (a sound started: the event, the battle event that caused it, where, the sample, the gain and the pan), `drop` (a sound that was asked for and not started, with the reason: `no_sample`, `culled`, `zoom`, `interval`, `event_voices`, `set_voices`, `frame_cap`) and `mix` (the zoom, the engaged soldiers, the gains of the effects and of the roar; written when a gain moves).
- `shot --audio-log` is the quick way to hear a whole battle: it is stepped to `--tick` as fast as the machine goes, heard each tick from where the shot's camera would stand at that tick, and drawn once. The text names the number of records. `--observer <side>` listens as that side (its victory or defeat at the end). It takes one shot, not a `--list`.
- `--offscreen --perf-report … --audio-log` hears the measured ticks, each under its zoom step's zoom. Both forms count three frames to a tick and read no clock, so the same line writes the same file every time.
- `--script … --offscreen --audio-log` (T5-060) hears everything the script does, and writes a `music` line each time the music changes: the state it follows (`menu`, `campaign`, `battle_calm`, `battle_fight`, `victory`, `defeat`), the music set, the track that fades in, the crossfade. `frame` counts the application's frames, a sixtieth of a second each, and no device is opened, so two runs of one script write the same file. "Did the music turn when the lines met?" is the `battle_fight` line and the `mix` line of the same frame.
- In a window the log follows the frames as they are drawn (`frame_ms` is null in the headers) and two runs differ; it says what you heard in that run, the music included.
- Read it with any JSON Lines tool. "Was every charge heard?" is the lines whose `source` is `Charge`: each is a `play`, or a `drop` whose `reason` says why not.
- The last command prints what each flagship sample measures (length, peak, loudness, silence at its ends, DC offset, the loop's seam) and fails when one is outside the bounds of the sample lints; the six tracks of music are in it too, each held to what its recipe makes.

### 5h. Maps without the editor's window (`il_cli map`, T4-043)

A battle map made, checked and drawn by commands (Agent Interface Spec §8.4, Modding SDK §6.3). A map script is the list of editor operations that make a map; the command runs them through the editor's own code, with no window and no GPU.

```
cargo run -q -p il_cli -- map apply game/maps_src/valley_crossing.json5 --out game
cargo run -q -p il_cli -- map check game/maps_src/valley_crossing.json5 --target game --deny-warnings
cargo run -q -p il_cli -- map check rome:test_field
cargo run -q -p il_cli -- map plot rome:valley_crossing --out target/plot/valley_map.png
cargo run -q -p il_cli -- schema map-script
cargo test -p il_tests --test map_script
cargo test -p il_cli --test map
```

- **`map apply <script> --out <mod dir>`** writes `content/maps/<item>.json5` and `assets/maps/<item>.hgt` under the mod folder, exactly as the editor's Save does, and prints the two paths and how many operations it applied. An error among the editor's diagnostics saves nothing and exits 1. The first line above rewrites the flagship's Valley Crossing from its script; nothing changes unless the script did. It records what it made in `maps_src/made.json` of the mod folder; with `--prune` it also deletes the map and heightmap a script of that folder had made when the script is gone or now makes a map of another id, and prints a `pruned` line for each.
- **`map check <script or map id>`** prints the editor's diagnostics and saves nothing: `warning[map.river_without_crossing] …`, then `<id>: <errors> errors, <warnings> warnings`. Errors exit 1, and so do warnings with `--deny-warnings`. `--target <mod dir>` adds the check of the map's namespace against the mod it would be saved into. `warning[map.high_ground_on_edge]` says the highest ground near a side's deployment zone is within 40 m of the map's edge, where an army the engine plays would form its defending line with its back to the edge: move the crest inside. `il_cli explain <code>` says what a code means.
- **`map plot <script or map id> --out <png>`** draws the map from above (north up): the ground as `il_cli plot` draws it, cells no soldier can enter darkened, costly ground (forest, marsh, a ford) tinted yellow, a magenta dot in every cell of a corridor narrower than 12 m, each deployment zone outlined and each reinforcement edge a band in its side's colour. The `.json` beside it (`docs/schemas/map-plot.schema.json`) says where each of those is in pixels and counts the nav cells. `--width` takes 64 to 4096.
- A script names its map (`map: { new: { id, size } }` for a blank one, `map: { open: "<id>" }` to edit one of the content) and lists `ops`: `height` and `zone_paint` strokes, `river`, `road`, `polygon`, `deployment`, `edge`, `structure`, `siege_point`, `meta`, the vertex edits, and `hill`, `ridge` and `noise`, which only scripts have. `docs/schemas/examples/map-script.valley_crossing.json5` is the flagship's, with a comment per step.
- A fault in a script exits 1 and names the operation: `map.script_op` with its number, its name, the reason and its line; `map.script_invalid` when the schema refuses the file.
- The ground of a map is never below 0 m and a new map lies at 0: to dig a hollow or roll the ground with `noise`, raise the map first (`{ op: "hill", at: [0, 0], radius: 16000, height: 10, falloff: "constant" }`).

### 5i. What a game is seen and heard through (`il_cli assets`, T4-040, T4-042)

Sheets and samples are made from sources under the game's `assets_src/` and checked by a command (Agent Interface Spec §8). Nothing here needs a window, a GPU or an audio device.

```
cargo run -q -p il_cli -- assets import my_frames/ --game games/mine --sprites mine:sprites_spearmen --frame 64x64 --origin 32,52 --anims idle:1,walk:4@8
cargo run -q -p il_cli -- assets import horn.wav --game games/mine --sound horn
cargo run -q -p il_cli -- assets import theme.wav --game games/mine --music theme
cargo run -q -p il_cli -- assets pack games/mine
cargo run -q -p il_cli -- assets gen game
cargo run -q -p il_cli -- assets gen game --only clash
cargo run -q -p il_cli -- assets lint game
cargo run -q -p il_cli -- assets sheet game --unit rome:hastati --faction persia:persia --out target/sheets
```

- **`import`** brings in frames (one PNG laid out as the sheet is, or a folder of `<state>_<facing>_<n>.png` files, the facing one of `e ne n nw w sw s se`) and writes their recipe, `assets_src/sprites/<name>.json5`, which is the source from then on; or a sample, converted to one channel of 16-bit PCM at 22,050 Hz where that is possible (any channels, 8 to 32-bit integer PCM, 44,100 Hz) and refused where it is not.
- **`pack`** makes `assets/sprites/…png` and `content/sprites/<name>.json5` from every `frames` recipe and copies the samples into `assets/sounds/`. It writes only what changed and ends with a line such as `games/mine: 4 files packed, 1 written, 3 unchanged, 0 errors`.
- **`gen`** renders the recipes. A sprite recipe, `assets_src/sprites/<name>.json5`, describes a soldier by what he wears and carries (Agent Interface Spec §8.2; `game/assets_src/sprites/` has ten to copy from, two of them mounted) and makes `assets/sprites/<name>.png` with eight facings and the states `idle`, `walk`, `attack` and `die`, `<name>.mask.png` (where the side's colour goes), a card icon under `assets/sprites/icons/` and `content/sprites/<name>.json5`; `--only hastati` makes one. A sound recipe, `assets_src/sounds/<name>.json5`, makes `assets/sounds/<name>.wav` (or `<name>_1.wav`, `<name>_2.wav` with `variations: 2`). A recipe is layers of tones and noise with levels over time (Agent Interface Spec §8.3; `game/assets_src/sounds/` has sixteen to copy from). It writes only what changed and ends with `game: 60 files generated, 0 written, 60 unchanged, 0 errors`; the same recipe gives the same bytes on every machine. A recipe that does not read is `asset.recipe_invalid` with its line, and makes no file. After a change, run `assets lint`: it measures the new sample (too quiet, clipped, a click where a loop wraps) and the new figure (lost on some ground under some side's colour, two facings or two units alike, a weapon cut by the frame's edge), and `assets sheet` to look at it.
- **Music** (T5-060) is made the same way. A music recipe, `assets_src/music/<name>.json5`, is a tempo, a scale, instruments built from the layers of a sound recipe, patterns of notes and the order they are played in (Agent Interface Spec §8.9; `game/assets_src/music/` has six to copy from, `docs/schemas/examples/music-recipe.march.json5` is a short one), and `gen` renders it to `assets/music/<name>.wav`, a loop of up to two minutes that wraps without a seam. A finished piece from outside comes in with `import --music` and `pack`. A music set, `content/music/<name>.json5`, names the tracks of each of the six states (Modding SDK §4.16), and `il_app --script … --audio-log` says which one plays when (§5g).
- **`lint`** checks every sheet, every sample and every track of music the content names and prints a line per finding, `error[asset.low_contrast] game/assets/sprites/cavalry.png: …`, then a summary. It exits 1 on an error. `il_cli explain asset.low_contrast` says what a code means and how to fix it; `--json` adds every measurement. On the flagship it finds nothing: `game: 11 sprite sets, 24 samples: 0 errors, 0 warnings, 0 waived` (the six tracks of music are counted with the samples).
- **`sheet`** writes pictures to look at: `<out>/hastati.png` has a row per facing and a column per state, and `<out>/persia_roster.png` has the faction's units on every ground of the game. Each has a `.json` beside it that says which cell is what.

A lint that is wrong for your game is waived in the recipe that makes the file, with the reason: `lint_allow: [{ code: "asset.units_alike", reason: "the same men, with and without a shield" }]`. The finding is then printed as a `note`. The structural lints (a sheet of the wrong size, seven facings, a missing sample) cannot be waived.

### 5j. A new game (`il_cli new game`, T4-012)

```
cargo run -q -p il_cli -- new game demo                      # writes games/demo/
cargo run -q -p il_cli -- new game demo --namespace dm       # content ids start with dm:
cargo run -q -p il_cli -- new game trial --out target/trial    # somewhere else
cargo run -q -p il_cli -- new game empty --bare              # no placeholder factions, units, map or battle
```

The command writes a whole game folder (Agent Interface Spec §4) and refuses a folder that exists. What it writes works at once: two placeholder factions (north and south) with a spearman, an archer and a captain each, drawn from sprite recipes and heard through sound recipes; the rules, zones, formations and key bindings, copied from the flagship as they stand; a small map made from a map script; one scenario, one outcome band, a capture list of two pictures, the acceptance manifest, and three documents to fill in (`BRIEF.md`, `BUILD_REPORT.md`, `CLAUDE.md`, which lists the commands below with the game's own paths).

```
cargo run -q -p il_cli -- validate games/demo --deny-warnings
cargo run -q -p il_cli -- assets lint games/demo
cargo run -q -p il_cli -- run games/demo/scenarios/first_battle.json5 --content-root games/demo --ticks 3000 --hash-every 500
cargo run -q -p il_cli -- bands --content-root games/demo --jobs 8
cargo run -q -p il_app -- shot --list games/demo/shots.json5 --out target/shots/demo
cargo run -p il_app -- --content-root games/demo             # the window, with the game's own scenarios in the menu
```

**Building a game from a brief is `docs/11-agent-guide.md`**: the whole path with its commands, of which this section and the ones after it are the detail. A scaffold's `playtests/first_session.jsonl` is a worked play session (§5c): `il_cli play --content-root games/demo --script games/demo/playtests/first_session.jsonl --out target/play/canaan.jsonl`. The game an agent built this way is `games/canaan/` (the proof, Agent Interface Spec §12): its own page `games/canaan/CLAUDE.md` lists its lines, and `cargo run -p il_app -- --content-root games/canaan` opens it in a window with its two battles in the menu.

Every `il_cli` subcommand reads another game through `--content-root <folder>` (the asset commands and `validate` take the folder itself). Work on the game by changing its sources and running their tool again: a recipe under `assets_src/` then `assets gen`, the script under `maps_src/` then `map apply`; the files those tools write (`assets/`, `content/sprites/`, `content/maps/`) are overwritten the next time. Each tool keeps a record of what it made (`assets_src/made.json`, `maps_src/made.json`; commit them): after removing or renaming a recipe or a map script, `assets gen <game> --prune` or `map apply <script> --out <game> --prune` deletes what the old one had made and nothing else, and without `--prune` the tool names those files and leaves them. A game that will keep nothing of the placeholders can start from `new game <id> --bare`: the rules, the terrain, the formations, the sounds and the manifest, 62 files, which validates and which acceptance fails on its minimums alone until the game is built.

### 5k. Is the game complete? (`il_cli accept`, T4-050)

```
cargo run -q -p il_cli -- accept games/canaan                  # every check, a report under target/accept/canaan/
cargo run -q -p il_cli -- accept games/canaan --quick          # between edits: 200 ticks a scenario, one seed a band, the first capture
cargo run -q -p il_cli -- accept games/canaan --only strings --only minimums   # one or two checks; such a report accepts nothing
cargo run -q -p il_cli -- accept games/canaan --brief-manifest docs/briefs/canaan.accept.json5   # held to a brief's minimums too (a further brief the game's `accept.json5` names under `briefs` is held without the flag)
cargo run --release -q -p il_cli -- accept game --only campaign_map --only campaign_determinism --only campaign_ai --only campaign_battle --only campaign_bands   # the campaign's five checks alone
cargo run -q -p il_cli -- accept game --quick                  # the flagship, what every push runs
```

The command reads the game's `accept.json5` and runs, in this order and each to its end: `validate` (warnings denied), `assets` (the lints, warnings denied), `scenarios` (every scenario and band file fits the schema and sets up a battle), `determinism` (each of them twice on one thread, on eight and through a restore, to equal hashes), `bands` (the outcome bands over the manifest's seeds), `result` (every result adds up), `strings` (no locale key without a string), `captures` (the capture list drawn and checked), `app_scripts` (the application played by each script of the game), the five checks of a campaign and `minimums` (the game holds what its manifest asks for). The campaign's five run for a game whose `accept.json5` names its campaign maps under `campaigns` (T5-073) and are skipped rows for any other: `campaign_map` (each campaign map script builds with no diagnostic and the committed map is what it makes), `campaign_determinism` (the engine as every faction for `campaign_turns` turns, twice and through a restore at the midpoint, to equal hashes), `campaign_ai` (in those turns no order of the engine's refused), `campaign_battle` (a power's army marched into a defended province and the battle resolved by the formula, simulated, and fought in a play session, each with the turn after it) and `campaign_bands` (the files under `campaign_bands/` hold). The flagship's five take about 40 seconds in release, nearly all of it the battle fought to its end. It prints a line a check as each finishes, with the seconds the check took, and writes `report.json`, `report.md` and a detail file a check; where it had to build the application for the captures, a line `build` above them says how long that took, and the checks' own seconds hold none of it (T5-088); read `report.md` first, it lists every failure with its file and a hint. Exit code 0 means every check that ran passed; a game is accepted only by a full run (not `--quick`, nothing left out).

The captures are drawn by `il_app`, which the command starts itself: the one beside `il_cli` under `target/`, always built first so that it is never older than the sources, or the file `--app` names. On a machine with no graphics adapter the command exits 3; `--allow-no-adapter` records the captures as skipped instead, and `--adapter software` draws on WARP or lavapipe. A fresh scaffold takes about a minute in full, nearly all of it the band's fifty seeds; `--quick` a few seconds. Agent Interface Spec §10 has every check's exact rule and the report's fields.

### 5l. Is the engine still whole? (`il_cli guard`, T4-051)

```
cargo run --release -q -p il_cli -- guard                       # everything CI runs: fmt, clippy, the rules, the tests, the hash goldens, the band smoke (battles and the campaign), every game's quick acceptance, the bench comparison
cargo run -q -p il_cli -- guard --quick                         # between edits: fmt, clippy on what changed, the dependency and docs rules, a determinism smoke
cargo run -q -p il_cli -- guard --only dep_rules --only docs_rule    # one or two steps
cargo run --release -q -p il_cli -- guard --profile headless    # the packages that need no GPU, window or audio (a bare Linux machine)
cargo run --release -q -p il_cli -- guard --only hash_goldens --bless-hashes "spears reach further (SIM-CMBT-012)"   # results were meant to change: record the goldens
```

Run it from the repository's root. It prints a line a step as each finishes (`pass`, `fail` or `skipped`, what was found, the seconds), with `cargo`'s own output above the line, and exits 1 when a step failed; `target/guard/report.json` is the same result as a document, and `--json` prints it. Every CI job is this command, so a green guard here is a green push. The whole of it takes about 34 minutes on the target PC, nearly all of it the workspace's tests; `--quick` under a minute.

Two steps speak about what changed. `docs_rule` fails when a source file of a simulation crate (`crates/il_core`, `il_data`, `il_ai`, `il_sim_*`, under `src/`) differs from the merge base with `origin/main` and nothing under `docs/` does: change the document that describes the rule in the same commit. `hash_goldens` runs five battles on one thread and on eight and compares the hashes with the logs committed under `tests/golden/hash_logs/`; when it names a scenario and a tick, the simulation's results changed. If that was meant, bless (the last line above; once, on either system), commit the new logs, and put `Hash-bless: <reason>` on a line of the commit message; the guard refuses moved goldens without it.

The goldens are one set for every system. The simulation's `sin`, `cos` and `atan2` are the engine's own (T4-053), so a battle hashes alike on Windows and on Linux, and the first line the guard prints names the fingerprint of those three functions: `1076cd804de2fc58` on every machine. A machine that prints another gets the warning `guard.golden_other_maths` beside whatever the comparison finds: its arithmetic differs, not the tree. Agent Interface Spec §9 has every step's exact rule.

### 5m. The application without a hand on it (`il_app --script`, T4-031)

```
cargo run -q -p il_app -- tests/scenarios/move_reform_2000.json5 --script tests/app_scripts/drag_formation.json5 --out target/app_script/drag_formation --offscreen --adapter software
cargo run -q -p il_app -- --script tests/app_scripts/mouse_only_battle.json5 --offscreen --adapter software --json    # --out defaults to target/app_script/<the script's stem>
cargo run -q -p il_app -- --script tests/app_scripts/rebind.json5 --offscreen --adapter software
cargo run -q -p il_app -- --show-keys --script tests/app_scripts/show_keys.json5 --offscreen --adapter software
cargo run -q -p il_app -- --campaign rome:mediterranean --faction rome:rome --script tests/app_scripts/campaign_turn.json5 --offscreen --adapter software   # a campaign: a turn by clicks (T5-051)
cargo run -q -p il_app -- --ai 0 --script tests/app_scripts/campaign_battle.json5 --offscreen --adapter software   # a campaign's battle fought and continued from (T5-052)
cargo run -q -p il_app -- --campaign rome:mediterranean --faction rome:rome --ai 0 --script tests/app_scripts/campaign_saves.json5 --offscreen --adapter software   # a campaign saved and loaded, in a battle too (T5-041)
cargo run -q -p il_app -- --campaign rome:mediterranean --faction rome:rome --script tests/app_scripts/campaign_affairs.json5 --offscreen --adapter software   # a campaign's diplomacy, research and overview screens (T5-053)
cargo run -q -p il_app -- --campaign rome:mediterranean --faction rome:rome --script tests/app_scripts/campaign_report.json5 --offscreen --adapter software   # the turn report and a proposal answered in it (T5-054)
cargo run -q -p il_app -- --script tests/app_scripts/battle_music.json5 --offscreen --adapter software --audio-log target/sound_music.jsonl   # the music through a battle, read in the sound log (T5-060)
cargo run --release -q -p il_app -- --mod tests/mods/campaign_load --campaign cl:two_hosts --faction rome:rome --script tests/app_scripts/campaign_load.json5 --offscreen --perf-report target/perf/load.json --assert "load_ms <= 10000"   # how long a campaign battle of 12,000 takes to open (T5-054)
cargo run -q -p il_app -- --content-root games/<id> --script games/<id>/app_scripts/first_battle.json5 --offscreen
cargo run -q -p il_app -- --script tests/app_scripts/mouse_only_battle.json5      # in a window (Windows): watch it; its shots are skipped
cargo run -q -p il_app -- shot tests/scenarios/ai_skirmish_300.json5 --tick 900 --ui --out target/shots --adapter software   # one tick of a battle with its panels
```

A script (`docs/schemas/app-script.schema.json`, Agent Interface Spec §7.2) is a list of steps: `open` a menu screen, `click` a widget, a point of the ground, or on a campaign map a `province` by its id or an `army` by its number, `drag` on the ground, `set` a widget's value, `key` a bound action, `wait` for ticks, an event, a phase, a state, a campaign's `turn` or a widget, `shot` the frame, write its widget `tree`, `assert`, `quit`. The run prints a line a step (`step 4 click: ok`) and stops at the first that fails with exit code 1, its index and why (`step 12 (drag): the ground point (200, 280) is outside the camera's view, which shows x 232 to 568, y 90 to 510`); `il_cli explain app.point_out_of_view` says more. Widgets are named by id (`menu.custom_battle`, `cards.0`, `settings.binding.pause.key.0`) or by the locale key of what they show (`il.menu.custom_battle`): put a `tree` step where you are and read `<name>.tree.json` for the ids the screen has, with each widget's text, value, rectangle and whether it is enabled.

Without a window (`--offscreen`) frames last a sixtieth of a second by count, not by the clock, the battle steps inside the frame, and the same script gives the same trees, tick and state hash every time; only the frames a `shot` captures are drawn, so a long battle takes seconds. The settings are the defaults unless `--settings` names a file, and what the run saves (a settings file, replays, a quick save) goes under `--out`.

Two things a script's author meets (the campaign proof did, T5-072). A `ground` point is in the field's metres, `x` east and `y` north: a larger `y` is further up the screen, the other way from a picture's rows. And `wait` for a `state` returns when the application has changed state, which is before the new state's first frame is drawn: a `tree`, a `shot` or an `assert` straight after `{ op: "wait", state: "battle" }` still sees the loading screen, so wait for a widget of the battle first (`{ op: "wait", widget: { id: "cards.0" } }`).

The scripts under `tests/app_scripts/` are the checks of this document (§1a has the table). Five needed hands: `drag_formation` is §4, `mouse_only_battle` is §4f, `rebind` is §2a, `editor_map` is §2b and §4i (it takes `--mod <a mod folder>` to save into; the script's head says what the folder holds), `show_keys` is the last line of §4f; `cargo test -p il_app --test script` runs them all twice and reads what they wrote. Two are the campaign's (T5-051, §4j), started with `--campaign rome:mediterranean --faction rome:rome`: `campaign_turn` plays a turn by clicks and `campaign_keys`, with `--show-keys`, takes a tree of every campaign panel. Two more start in the main menu (T5-052, §4k): `campaign_battle` (with `--ai 0`) starts a campaign from the form, attacks, fights the battle and continues, and `campaign_screens_keys` (with `--show-keys`) takes a tree of every screen that waits over the campaign's map. `campaign_saves` (with `--campaign`, `--faction` and `--ai 0`, T5-041, §4l) saves a campaign by name, quick-saves inside its battle, loads that, and opens the first save from the list. Eight needed eyes (T4-052): `melee_check` (§4a), `volley_check` (§4b), `rout_check` (§4c), `hill_check` (§4d), `ai_check` (§4e), `battle_panels` (the rest of §4f), `save_load` and `replay_playback` (§4g); each names in its head the scenario it is run with, and `cargo test -p il_app --test walkthroughs` runs them and reads their trees, captures, saves and replays. A double click rests two thirds of a second before its first press: the UI library counts a third click within 0.6 s of the first as a triple, wherever the first landed. A game's own scripts are in its `app_scripts/` and start at the main menu; `il_cli accept` plays each (§5k, the row `app_scripts`).

### 5n. Campaign maps from a script (`il_cli campaign map`, T5-013)

A campaign map made, checked and drawn by commands (Agent Interface Spec §8.8, Modding SDK §4.15). A campaign map script names the land and a site for each province; the command cuts the land among the sites, finds the neighbours and writes the map file.

```
cargo run -q -p il_cli -- campaign map check docs/schemas/examples/campaign-map-script.island.json5
cargo run -q -p il_cli -- campaign map plot docs/schemas/examples/campaign-map-script.island.json5 --out target/plot/island.png
cargo run -q -p il_cli -- campaign map apply docs/schemas/examples/campaign-map-script.island.json5 --out target/island_game
cargo run -q -p il_cli -- schema campaign-map-script
cargo test -p il_mapedit campaign_script
cargo test -p il_cli --test campaign_map
```

- **`campaign map apply <script> --out <game dir>`** writes `content/campaign/<item>.json5` under the folder and prints the path and `<id>: <n> provinces, <m> edges`. An error among the diagnostics writes nothing and exits 1. A script kept in the game's `maps_src/campaign/` is recorded in `maps_src/campaign/made.json`; `--prune` deletes the map a script that is gone had made.
- **`campaign map check <script or map id>`** prints `error[campaign.site_off_land] <script>:13 provinces[1].at: …` lines, then `<id>: <errors> errors, <warnings> warnings`. Errors exit 1, and so do warnings with `--deny-warnings`. A script is held to its own rules and then to the loader's (the start block, a province no other can reach, a terrain no battle map carries); a map of the content is checked for outlines that overlap.
- **`campaign map plot <script or map id> --out <png>`** draws the provinces in their starting owners' colours with the edges, the settlements and the provinces' ids, and writes a sidecar that lists each province's centre, area, neighbours, coast and owner. A script with errors is drawn as far as it goes, which is how to see where a site fell in the sea.
- A province is the land nearer to its `at` (and to its `also` points) than to any other province's. When a border falls badly, or `check` warns of land no province reaches, give the province that should have it a point there: `also: [[x, y]]`.
- Two provinces that share a border are neighbours by a `land` edge; `edges` in the script changes one (`river_crossing`, `mountain_pass`, `road: true`, `none`) or adds a `sea` edge with its `cost`.
- Like every command these read the flagship unless told otherwise: `--content-root games/<id>` for another game.
- **A built campaign map that no longer loads** does not stop the tools that make maps (T5-075). Take a terrain tag off a battle map and the built campaign map that names it fails the content's load; `map apply` and `campaign map apply`, given a script, then load the content without the built campaign maps that fail (those on the record `maps_src/campaign/made.json`, and only where nothing else fails), and print for each one that they did not write themselves: `<game>/content/campaign/land.json5 no longer loads beside the game's maps as they are now: apply its script again (…)`. `validate` and every other command still refuse the content until the script is applied.

### 5o. A campaign played by the engine (`il_cli campaign run`, T5-027)

A campaign's turns ended one after another with no window, every faction the engine's: the campaign's twin of `il_cli run` (Agent Interface Spec §5.6). Since T5-026 the engine's factions give their own orders (they build, recruit, research, treat with each other and march), so this is a campaign that plays itself; the lines below say that it is the same campaign every time, and the campaign bands (T5-031) will say whether it is a good one.

```
cargo run -q -p il_cli -- campaign run rome:mediterranean --turns 20
cargo run -q -p il_cli -- campaign run c30:generated --mod tests/mods/campaign_30 --turns 20   # the 30-power test campaign
cargo run -q -p il_cli -- gencampaign --id c30 --provinces 90 --factions 30 --seed 30 --out tests/mods/campaign_30   # writes that mod again, the same bytes (T5-012)
cargo run -q -p il_cli -- campaign run rome:mediterranean --turns 20 --table target/campaign/table.jsonl
cargo run -q -p il_cli -- campaign run rome:mediterranean --turns 20 --snapshot-at 10
cargo run -q -p il_cli -- campaign run rome:mediterranean --turns 20 --restore-from target/campaign/snapshot.bin
cargo run -q -p il_cli -- campaign run rome:mediterranean --turns 4 --commands target/play/mediterranean.json5
cargo test -p il_sim_campaign
cargo test -p il_tests --test campaign_determinism
cargo test -p il_cli --test campaign_run
```

- **What it prints.** A `turn,hash` line after each turn: the turn the campaign has reached and the world's hash there, sixteen hex digits. The same content, map and `--seed` (1 unless given) print the same lines on every system; `--hash-every K` prints every K-th, `--hash-log F` writes them to a file. A faction destroyed and a campaign won are named on standard error (`# won turn=31 faction=rome:rome`). With `--json`, `data.events` counts the run's events by name (`WarDeclared`, `ProvinceCaptured`, `TechResearched`…) and `data.ai_rejected` lists every command an engine faction gave itself that the rules refused, each also a `# ai_rejected` line on standard error: the list is empty in a sound run, and an entry is a fault of the engine to report, not of the game.
- **`--time`** measures every turn (T5-029): a `# turn_ms turn=T ms=M` line a turn on standard error, and after the hash lines the mean, the 95th percentile and the longest. **`--assert "turn_ms.max <= 5000"`** (also `turn_ms.mean`, `turn_ms.p95`; `<`, `<=`, `>`, `>=`; repeatable) holds the run to it: `assert …, holds`, or `FAILED` with `check.perf_threshold` and exit code 1. The thirty powers of `tests/mods/campaign_30` play a hundred turns this way in the nightly, and on the target PC in `docs/evidence/phase5/campaign_30.md`: `cargo run --release -q -p il_cli -- campaign run c30:generated --mod tests/mods/campaign_30 --turns 100 --hash-every 100 --time --assert "turn_ms.max <= 5000"`.
- **`--turns N`** is the turn to play to, as `run --ticks` is a battle's tick: a run restored at turn 10 with `--turns 20` plays ten turns.
- **`--snapshot-at T`** writes the world when it stands at turn `T` (`target/campaign/snapshot.bin`, or `--snapshot-out F`) and goes on; **`--restore-from F`** starts from such a file, with its seed, and prints the lines of the unbroken run from there. The map named on the line must be the snapshot's.
- **`--table F`** writes a row a faction a turn as JSON Lines, the start first: `turn`, `season`, `year`, `faction`, `rebels`, `destroyed`, `provinces`, `treasury`, `income`, `expenses` (what the next turn's end pays and costs it as things stand), `armies`, `regiments`, `soldiers`, `wars` (the powers it fights; the rebels, who fight everyone, are not counted). The columns grow with the campaign's systems.
- **`--commands F`** plays a campaign recording, the file a campaign session's `record` writes (§5p; the line above plays the one §5p's session wrote): its seed, the factions it played and each command in its turn, and prints the session's hashes. The engine ends a turn the recording says no more of, and resolves by the formula a battle the recording does not answer; a battle the session fought is in the recording with its whole result and is applied, not fought again. A recording that no longer plays (a command refused, a province the map has not) ends the command with exit code 1 and the command's number.
- A map the content has not stops the command with exit code 2 and the list of the maps it has.
- The twenty turns of the flagship's campaign are one of the guard's hash goldens (§5l): a task that changes what a turn does records them again with `--bless-hashes`.

### 5p. Play a campaign over the protocol (`il_cli play`, T5-028)

The same `il_cli play` holds a campaign when its `load` names a campaign map: a request per line in, a response per line out, a turn where a battle has a tick (Agent Interface Spec §6.9, `docs/schemas/campaign-observation.schema.json`). It is how a campaign is played before it has a window, and how each of the campaign's systems is tried as it is built.

```
cargo run -q -p il_cli -- play
{"request": "load", "campaign": "rome:mediterranean", "faction": "rome:rome"}
{"request": "observe", "as": "rome:rome"}
{"request": "command", "faction": "rome:rome", "kind": {"SetTax": {"province": "latium", "level": 0}}}
{"request": "command", "faction": "rome:rome", "kind": {"MoveArmy": {"army": 0, "to": "etruria"}}}
{"request": "end_turn"}
{"request": "end_turn", "turns": 3}
{"request": "record", "campaign": "target/play/mediterranean.json5"}
{"request": "quit"}
```

```
cargo run -q -p il_cli -- describe commands
cargo test -p il_cli --test play_campaign
```

- **`load`** takes the campaign map's Content ID, the faction you play (`factions` for several; neither, and the engine plays them all) and a `seed` (1). The response lists the campaign's factions and who gives each its orders, and `waiting` says whose move it is.
- Every response has `turn`, `campaign_phase` and the campaign's `hash`; `tick` and `phase` are null. This session ends at turn 4, and its last `hash` is the last line `campaign run --commands` prints for its recording (§5o). It taxes Latium low for a reason: the army that marches away was the capital's garrison, and at the default tax or above Latium's public order falls below zero, rebels rise at the third turn's end and the next `end_turn` stops at their attack (`waiting` says `battle`; §5q). `docs/schemas/examples/play.campaign.jsonl` is a longer session with its responses, requests and responses on alternate lines.
- **`command`** is answered at once: `applied`, or `ok: false` with the reason's code (`order.not_your_province`, `order.in_debt`; `il_cli explain <code>`). `describe commands` lists the campaign's commands after the battle's, and would mark one whose rule is not built yet: today every one is carried out. Since T5-023 a faction researches (`Research`, from its `researchable`; `research_points` a turn) and recruits (`Recruit`, from a province's `recruit_pool` while a slot is free; the regiment joins the faction's army there or forms one), a damaged regiment standing in a province of its own faction is refilled for gold at each turn's end, a general gains a rank at every second win, and the last turn of a year is winter, when an army standing in land that is neither its own faction's nor an ally's loses a twentieth of each regiment. Since T5-024 `Diplomacy` declares war, breaks a treaty, proposes peace, trade or an alliance (with `gold`, or asking for it with a negative `gold`) and answers a proposal; it is checked at once and takes effect when the turn is resolved. For each other faction the observation's `relations` say what a proposal would take, for example `"offers_ab": [{ "action": "ProposeTrade", "accepted_now": false, "gold_needed": 500 }]`: Greece takes a trade for 500 gold. What two factions think of each other (`attitude_ab`, `attitude_ba`) moves each turn with their border, their treaties, their wars and their strength, and a broken treaty costs its breaker 20 points with everyone. `docs/schemas/examples/play.campaign-treaty.jsonl` is a session that builds, researches, offers that trade and is paid for it. Since T5-022 a turn's end pays and costs: the observation shows the faction's `budget` and, for each of its provinces, the `income`, the `growth`, the public `order` term by term and what is `buildable` there, all as the next turn's end would have them. A province whose order stays below zero for three turns raises a rebel army, which attacks it on the turn after.
- **An army moves when the turn ends** (T5-021). `MoveArmy` takes the provinces to walk as `path`, or the destination as `to`; the response's `march` gives the path, how many of its steps this turn covers and the turns all of it takes, and the army's row of the observation has the same under `own` (`path`, `reach`, `turns`). An army has 300 points a turn (`campaign.base_movement`); an edge costs its length, half as much again off a road or over a river, twice over a pass, and a sea crossing what the map says. A march into a province that is defended stops the turn at a battle: `waiting` names it and the observation's `pending_battle` shows the map, the weather and every regiment of both sides, the settlement's garrison and the armies that will arrive as reinforcements included. The battle's answer is the next task's (T5-025), so until then try such a march from a `snapshot`.
- **`end_turn`** ends the turn for your factions and lets the engine's play; with `turns` it ends that many. `events` lists what happened that your factions may know, each with its turn.
- **`observe`** with a faction you play is what that faction may know: the whole map and its owners, its own books, provinces and armies in full, and other armies only in its own provinces, its allies' and the ones next to them. `"as": "debug"` is everything, and ends the session's `fair` mark.
- **`snapshot`**, **`restore`** and **`record`** work as in a battle. The recording is a JSON5 file of the session's commands with their turns, which `campaign run --commands` plays to the same hashes (§5o).
- **A battle** (T5-025). A march into a defended province stops the turn: `waiting` is `{ for: "battle", battle }`, and the observation's `pending_battle` shows every regiment of both sides, the map, the weather and the odds (`strength_attacker`, `strength_defender`, `attacker_chance`). Answer it with `resolve`, one of three ways; there is no withdrawal:

  ```
  {"request": "resolve", "mode": "Statistical"}
  {"request": "resolve", "mode": "Simulated"}
  {"request": "resolve", "mode": "Play"}
  ```

  `Statistical` takes the formula's result, at the odds shown. `Simulated` has the engine fight it for both sides (for at most `autoresolve.max_ticks`; a battle that ends at the limit exactly went to the defender by the clock, which the engine's two sides no longer let happen on the flagship's maps, T5-032; it takes some seconds, most of the battle being the march). Both apply the result and run the turn on, and the response has the `result`, the events (`BattleResolved`, `ProvinceCaptured`, a general's death or ransom, an army destroyed) and the next `waiting`. `Play` opens the battle inside the session: from then on `step`, `command`, `observe`, `snapshot` and `record` are the battle's, as in §5c, and every response has the battle's `tick` and `phase` beside the campaign's `turn`; `end_turn` and `resolve` are refused (`play.battle_open`). When the battle has ended, `result` applies it and the session is the campaign's again. A battle between two factions the engine plays does not stop the turn: the formula resolves it and its events are in the `end_turn`'s list. `docs/schemas/examples/play.campaign-battle.jsonl` is a session with a battle, and `cargo test -p il_cli --test play_campaign_battle` fights one to its end.
- `step` and `result` are a battle's requests and are refused in a campaign that has no battle open (`play.not_a_battle`).

### 5q. What must hold over a campaign's seeds (`il_cli campaign bands`, T5-031)

A campaign's numbers are tuned as a battle's are: a campaign band file states what must hold when the engine plays every faction over many seeds, and `campaign bands` plays the seeds and says whether it does (Agent Interface Spec §5.7; the clauses are in Simulation Spec §15.3.1).

```
cargo run --release -q -p il_cli -- campaign bands --jobs 8                 # the game's own: game/campaign_bands/
cargo run -q -p il_cli -- campaign bands --seeds 1 --turns 6                # a smoke run: one seed, six turns
cargo run -q -p il_cli -- campaign bands tests/campaign_bands --jobs 3      # the two test campaigns: four clauses fail, exit code 1
cargo run --release -q -p il_cli -- sweep game/campaign_bands/steady.json5 --jobs 8 --set rules.diplomacy.accept_threshold.peace=-25,-45
cargo test -p il_cli --test campaign_bands
cargo test -p il_tests --test campaign_bands                               # the flagship's, in full, on every push
```

- **A file** names a `campaign` and has a `bands` block: `seeds`, `seed_base`, `turns` and `assertions`. A clause is `alive_at`, `value_at`, `happens_by`, `not_before` or `no_rejected_commands`; `faction: "*"` is every power, never the rebels; "at turn T" is the world standing at turn T. `il_cli schema campaign-bands` prints the schema, and `game/campaign_bands/steady.json5` is the worked example.
- **What it prints.** A row a clause: the file, the clause, the seeds it held in, the fraction it needs, `pass`, `FAIL` or `skip`; under a failing clause the seeds it missed; under each file a line of what the seeds came to (wars, captures, rebellions, powers destroyed, seeds won, each faction's provinces at the end).
- **Exit code 1** when a clause does not hold (`check.band_not_held`) or a file cannot be run (a map or a faction the content has not, a clause about a turn the file does not play to, a misspelt field).
- **Tuning with it.** Change a number in the game's files and run it again; or sweep the number over values (the fourth line above) and read `bands H/J` at the end of each row. The flagship's twenty seeds of sixty turns take about a second, two hundred seeds two.

### 5r. A campaign for a game (`il_cli new campaign`, T5-074)

```
cargo run -q -p il_cli -- new campaign games/demo                         # a game with two factions: both are its powers
cargo run -q -p il_cli -- new campaign games/canaan --factions israel,canaan   # the two powers named
cargo run -q -p il_cli -- accept games/demo --quick                       # the five campaign checks run now
```

The command adds a campaign to a game that has none (Agent Interface Spec §4) and overwrites nothing: the campaign, diplomacy and weather rules and the campaign action set, the flagship's under the game's namespace; a faction `<ns>:free_towns` with a militia, a captain and their sprite recipes, for the provinces no power starts with; for each power an AI profile `<ns>:<faction>_campaign_ai` that plays a campaign and two technologies of its tree; two building chains of two levels; the map script `maps_src/campaign/land.json5` (six provinces, the first power in the west, the second in the east, on the terrains the game's battle maps carry) and the map built from it; a music recipe with the set that names its track; `campaign_bands/first_years.json5`; the play session `playtests/first_campaign.jsonl`; and `app_scripts/first_campaign.json5`. It prints a `wrote` line a file.

Four kinds of file the game already had are changed, each a `changed` line: the two powers' faction files (their `ai_profile`), `locale/en.json5` (the campaign's strings, into the namespace's block), `accept.json5` (`campaigns`, and the campaign's minimums where `minimums` stands on one line) and `shots.json5` (a campaign capture). A file with another shape than a scaffold's is left as it is and a `todo:` line says what to write by hand. When such a line leaves the content unable to load, the map is not built: the command exits 1 with the diagnostics and names the `campaign map apply` line to run after.

It refuses, writing nothing (exit 2): a folder that is no game; a game that already has a campaign map or one of the files; a game with other than two factions when `--factions` names no two; a faction with no general or nothing but one; and a game with no battle map that carries a terrain tag and has a reinforcement edge for both sides, with what each of its maps lacks.

A scaffold with its campaign passes `il_cli accept` in full with no edit (`crates/il_app/tests/accept.rs`). **Building a campaign from a brief is `docs/12-campaign-guide.md`**: the path with its commands, of which §5n to §5q are the detail.

## 6. Mods

A mod is a folder with a `mod.json5` and a `content/` tree (Modding SDK, `docs/06-modding-sdk-spec.md`). `tests/mods/speed_override/` is the smallest example: it changes one number of the hastati; `tests/mods/velites_wedge_only/` (T3-040) leaves the velites only the wedge so a mixed cohort's groups share no formation and the setup warning shows.

```
cargo run --release -p il_app -- tests/scenarios/move_reform_2000.json5 --threads 8 --mod tests/mods/speed_override
cargo run -p il_cli -- validate game/ tests/mods/speed_override --verbose
```

With the mod loaded the hastati walk at the overridden speed; the validate output lists both mods in load order and a different content hash.

## 7. Hot reload

In `dev` builds the app watches every loaded mod folder. Edit a number in `game/content/units/hastati.json5` or `game/content/rules/movement.json5` while a battle runs and save: the new value applies at the next tick and the terminal you launched from prints `hot reload: Swapped { .. }`. A file that fails validation keeps the old values and prints the diagnostics there. New content ids (a new unit) need a restart; manifests are read only at startup. A file that another program only opened or read is no change (Linux reports those to a watcher too), and a run driven by a script (§5m) does not hot reload at all, so that it is the same run every time.

## 8. Tests and checks

```
cargo run --release -q -p il_cli -- guard                # everything below and what CI runs, in one command (§5l); --quick between edits
cargo test --workspace                                   # everything, including the determinism corpus (about 8 minutes)
cargo test -p il_tests --test determinism                # just determinism: the classic scenarios (10,000 ticks), the band files (1,500), the 10k fight (800) and the 20k fight (400), four tests side by side
cargo test --release -p il_tests --test scenarios -- --ignored --nocapture   # the 50-seed outcome bands, the two AI files run twice (nightly; minutes)
cargo test --release -p il_cli --test campaign_battles -- --ignored --nocapture   # the battle of every province of the flagship's campaign, on each map and in each weather, the engine on both sides: each decided by arms (nightly; about ten minutes)
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

The headless half, as the Linux job and an agent's sandbox run it (T4-014, REQ-PLAT-006). No GPU, window, UI or audio crate is built, so a bare Linux machine with the Rust toolchain is enough:

```
cargo clippy -p il_core -p il_data -p il_ai -p il_sim_battle -p il_sim_campaign -p il_save -p il_assets -p il_mapedit -p il_cli -p il_tests --no-default-features --all-targets -- -D warnings
cargo test   -p il_core -p il_data -p il_ai -p il_sim_battle -p il_sim_campaign -p il_save -p il_assets -p il_mapedit -p il_cli -p il_tests --no-default-features
```

`--no-default-features` turns off the `editor` feature of `il_tests` (the map editor's end-to-end tests, which link the renderer). Off Windows a test that compares with bytes recorded on Windows through the platform's maths library reports as ignored and has a twin that checks repeatability everywhere; since T4-053 that is only the old map generator's (TDD §17), the simulation's own goldens being held on every system.

CI (`.github/workflows/ci.yml`) starts on a push to `main` or to a game's branch `game/<id>`, on a pull request and on demand, and runs `il_cli guard` and nothing else (T4-051, §5l): the whole workspace on Windows, the headless profile and the graphics profile on Linux. Among the guard's steps are the release double-run of `idle_1000`, `move_reform_2000`, the AI skirmish, the 10k fight `perf_10k` (T2-112) and the 20k fight `large/perf_20k` (1,000 ticks every 100, T3-026; its in-process test runs 400 ticks with the snapshot at 200), each compared with its committed hash golden, and the bench comparisons at 2k, on the 10k fight and on the 20k fight; `nightly.yml` runs the outcome bands every night and on demand, holds the flagship, a freshly scaffolded game and the same scaffold given a campaign (`new campaign`, §5r) to their acceptance manifests in full on Windows and on Linux (`il_cli accept`, T4-050, §5k), then records and verifies the AI skirmish and the 20k fight (T3-070: the 20k recording's final hash must equal a fresh run's to the same tick; about half an hour). The nightly also accepts every game under `games/` in full and runs the two guides' examples to their full acceptance (`cargo test --release -p il_cli --test guide -- --ignored`). Besides the Windows job `ci.yml` has `linux-headless` (`guard --profile headless` on `ubuntu-latest`: the ten packages that need no GPU, window or audio, with nothing installed) and `hash-compare`, which writes into the run's summary whether the Windows and the Linux hash logs of those scenarios are equal, and never fails (the answer is information, PRD OQ-12; since T4-053 it is expected to be `equal`, and the two guard jobs, held to one golden set, are what fails when it is not). A fourth job, `linux-graphics` (T4-030), installs lavapipe (`mesa-vulkan-drivers`, the software Vulkan adapter) and runs `guard --profile graphics`: clippy and the tests of `il_render`, `il_ui`, `il_audio`, `il_editor` and `il_app`, and the quick acceptance with its capture. The renderer's tests draw into the offscreen target and read it back, `crates/il_app/tests/shot.rs` runs the capture command as an agent does, and the application scripts are played without a window. Every job keeps the guard's report and its acceptance reports as an artifact of the run. To do the same on a Linux machine of your own: `sudo apt install mesa-vulkan-drivers`, then `cargo test -p il_render -p il_ui -p il_audio -p il_editor -p il_app`. The application builds there with nothing else installed, but `il_app` without a subcommand exits 3 on Linux: the window is Windows-only, and sound plays on Windows only. On Windows those tests need nothing (WARP ships with the system). The workflow can also be started by hand (`workflow_dispatch`).

## 9. Where things are

- `docs/07-tasks-phase-0-2.md`: the task list and exit checklists.
- `docs/evidence/phase1/`: the target machine spec and the profiler screenshot.
- `docs/evidence/phase2/`: the machine delta, the 10k fight's stage table before and after T2-111, the band table at the close-out and the owner's 10k profiler screenshot.
- `docs/evidence/phase3/`: the performance reports of the three tiers made by `il_app --perf-report` (T4-032: `perf_2k.json`, `perf_10k.json`, `lod_20k_threaded.json`), the machine notes and bench deltas, the 20k fight's stage table, the 32k memory figure and the report of the cap battle's 3,000 ticks in the application (`cap_32768_app.json`, T3-025's command twin), the mixed-regiment band, and the owner's screenshots: `profiler_20k.png` (the 20k fight), `profiler_10k_threaded.png` (the 10k fight with the render thread, T3-030), `lod_20k.md` (the 20k fight's frame rate at every zoom tier, T3-031).
- `benches/baseline.json`: stage timings on the target machine.
- `replays/` and `saves/` under the working directory (ignored by git): every battle's replay and the quick save (T2-101), and a campaign's saves (T5-041, §4l): `campaign_quick.ilsv`, `autosave_1.ilsv` to `autosave_3.ilsv` and the ones you name.
- `settings.json5` in the user's config directory (§2): the UI scale, video and audio values, the rebound keys (T2-091).
- `game/`: the flagship game as a mod; `game/content/rules/*.json5` hold every engine tunable.
- `games/<id>/`: any other game, made by `il_cli new game <id>` (§5j); `templates/game/` holds what a new game starts from, `templates/campaign/` what `il_cli new campaign` adds (§5r).

## Part two: optional spot checks for a person

How to run the application, its keys, and the walkthroughs a person can watch. None of them gates a task: each walkthrough names, under its heading, the command of §1a that holds the same check. They are kept whole because they say what the game should look like, which is also what the commands were written from.

## 2. Run the app

```
cargo run --release -p il_app -- tests/scenarios/move_reform_2000.json5 --threads 8
```

- The positional argument is a scenario file. Without it the main menu opens (T2-091): **New campaign** (when the game has a campaign, T5-052) asks for the campaign, your faction and a seed, and Start opens it (§4j, §4k), **Custom battle** builds a battle in the menu (map, weather, seed, time limit, two to four sides with a faction, a controller, a general and roster rows; Start opens it in Deployment; Save writes it as a scenario file so it appears in the list), **Scenario file** lists every `*.json5` under `tests/scenarios/` (change the folder with `--scenarios-dir`; with `--content-root games/<id>` it is that game's own `scenarios/`, T4-012), **Load a save** lists the saves under `saves/`, battles' and campaigns', the newest first (§4l), **Map editor** opens the map editor (§2b), **Settings** opens the settings screen (§2a).
- `--settings <file>` points at a settings file; without it the app reads `%APPDATA%\IronLegion\settings.json5` (Windows), `$XDG_CONFIG_HOME/IronLegion/settings.json5` or `~/.config/IronLegion/settings.json5` elsewhere, and `./settings.json5` when none of those variables is set. A missing file means the defaults.
- `--threads 8` runs the sim on eight workers; the default is one thread.
- `--mod <folder>` loads an extra mod after the game, repeatable (see §6).
- `--ai <player>` hands that player's sides to the engine AI at tick 1, repeatable (T2-081): `--ai 1` turns any two-player scenario into a fight against the AI. The engine's sides deploy and confirm by themselves; the AI's commands join the command count in the title.
- `--campaign <map> --faction <id>` starts a campaign on that campaign map with that faction yours and every other the engine's (T5-051, §4j): `--campaign rome:mediterranean --faction rome:rome`. `--seed <n>` seeds it (default 1); `--debug-view` lets the engine factions' choices be shown (`Ctrl+F6`). In a battle fought from a campaign the attacker is player 0 and the defender player 1, so `--ai 0` hands your own attacks to the engine too.
- `--show-keys` shows localisation keys instead of text, to spot a label that bypasses the locale.
- `--content-root <folder>` points at a different game root (default `game`).
- `--replay <file.ilrp>` watches a recorded battle instead of playing one (T2-101): no orders are taken, the camera, pause and speed still work, and the title shows `replay 120/600`, then `replay OK` or `replay MISMATCH at tick N`.
- `--replays-dir <folder>` (default `replays`) is where every battle's replay lands, `--saves-dir <folder>` (default `saves`) where the quick save lives (§4g) and a campaign's saves (§4l).
- `--mute` starts with the master volume at 0 (T2-100); the settings file is untouched. Without an audio device the terminal prints `audio disabled: …` once and everything else works.
- `--single-thread-render` keeps the renderer on the main thread (T3-030). By default the GPU work runs on a render thread: the main thread builds the frame and hands it over, then waits until it was picked up, at most one display period; if the GPU falls behind, the newest frame replaces the waiting one (the profiler counts it as dropped). The flag exists for debugging and for a machine whose surface must stay on the main thread; nothing but the profiler's render row changes.
- `--single-thread-sim` steps the battle on the main thread (T3-032). By default the sim runs on a thread of its own and the main thread draws the newest tick it published, moving the soldiers smoothly between ticks, so a slow tick (the 20k fight's 41 ms) no longer slows the frame rate. With the flag the sim steps inside the frame as before Phase 3's T3-032; use it for debugging or to compare. Hashes, replays and saves are the same either way: a replay the threaded application writes verifies with `il_cli replay <file> --verify` and ends on the hash `il_cli run` prints for that tick (checked at T3-032's close on 595 ticks of the 10k fight). The 20k fight's frame rates with the sim thread are in `docs/evidence/phase3/lod_20k_threaded.json` (§5b).

A regiment with a `position` in the file starts deployed there; a side whose every regiment has one skips the deployment phase, and when every side does the battle opens in the Battle phase (that is every file under `tests/scenarios/` except `phases_all_four.json5`). Leave the positions out and the battle opens in Deployment: the regiments stand in a battle line at their zone centre, right-click or right-drag moves the selection inside the zone (a red `OutsideDeploymentZone` in the event panel otherwise), the command card's "Deploy the army as…" picker re-lays the whole army in a group formation, `Enter` or the Confirm button next to the phase label starts the battle. A battle ends in a result window (winner, duration, per side survivors, killed, fled, the general's fate, loot) with a button back to the menu; the sim stops stepping then (T2-070).

The battle screen (T2-090): a column of regiment cards down the left edge, one per regiment of yours (the unit's icon in your side's colour when its sprite set has one, else a square of that colour, T4-044; the unit, strength bar, a morale dot coloured like the `F10` overlay, fatigue, volleys left for ranged units, an "engaged" mark, the control group); the casualties line at the top (alive, killed, fled per side); the command card at the bottom for the selection (the regiment rows, then Halt, Attack-move, Withdraw, the fire and run toggles, the unit's formations, its abilities and the group-formation picker); the minimap bottom right (terrain, fog outside your regiments' sight, regiment blocks, the camera's viewport); the clock, speed and phase top right. Everything a key does, a button does too, so a battle can be fought with the mouse alone (§4f). Text scales with the window height (1440p rows give 1.33 × the 1080p size).

`move_reform_2000.json5` starts with ten regiments north of the river and a scripted command stream: at one second everyone runs south over the bridge and the ford, later some change formation, wheel, form a battle line and march back. `idle_1000.json5` is a thousand soldiers standing still. The band files under `tests/scenarios/bands/` are small fights (§4a, §4b).

The scenario file format is in the Modding SDK §4.13.

The window title is the quick telemetry line: tick, soldiers drawn, sim milliseconds per tick, speed, selection size, commands recorded, zoom, rotation.

### 2a. Settings

*Optional. The command that holds this check: `cargo test -p il_app --test script rebind_passes_and_repeats` (§1a has every item's).*

The settings screen (main menu → Settings, or the pause menu's Settings during a battle; T2-091) has three tabs. (Run without hands: `tests/app_scripts/rebind.json5` changes a key, saves and reads it back, §5m.) **Video**: the UI scale (multiplied by the window height over 1080, so 1440p text is a third larger by itself), vertical sync, borderless fullscreen, the simulation thread count for the next battle, and the two level-of-detail thresholds (T3-031) in camera pixels per metre: from the first value up (24 by default) every soldier is drawn and animated; between the two, soldiers are drawn without animation and only every fourth corpse; below the second (8 by default) each regiment is one block tinted by its side and shaded by how full it is, routing soldiers still stream out as sprites, and projectiles and corpses are not drawn. The default zoom is 12, so a battle opens in the middle tier; zoom in twice for the animation. Apply keeps the first value above the second. **Audio**: the three volumes, applied at once (T2-100): master, effects (the battle sounds) and music (the menu's, the campaign's and the battle's, T5-060). **Bindings**: every action with its keys; click a key and press the new key or mouse button (`+` adds a second chord, `−` removes one, Reset restores the mod's default); a chord bound to two actions is shown in red with the other action's name. Apply takes effect at once; Save writes `settings.json5` (the path is shown). The file holds only the bindings you changed, on top of the mods' bindings, plus the video and audio values and the replay and save folders.

### 2b. The map editor (T3-060)

*Optional. The command that holds this check: `cargo test -p il_app --test script editor_map_passes_and_repeats` (§1a has every item's).*

Main menu → **Map editor** lists every map the loaded mods define; click one to open it, or fill the **New map** form (id, width, height, metres per height sample, base zone; 800 × 600 at 4 m by default, the id defaulting to `<namespace>:new_map` from the last `--mod` folder) and press Create. The editor shows the map's terrain with its zones, rivers, deployment polygons and reinforcement edges drawn as outlines; the camera keys are the battle's (§3).

The top bar shows the map's id (marked when there are unsaved changes), Undo and Redo, the **target folder** and Save, and the Menu button. The target folder is the mod folder Save writes into: it starts as the last `--mod` folder (empty when there is none), the buttons beside it fill in each loaded mod's folder and `tests/mods/editor_out`, and the field takes any path (relative paths are from where the app was started). Save writes `content/maps/<item>.json5` and `assets/maps/<item>.hgt` into that folder exactly as `il_cli genmap` does and prints both paths; a folder without `mod.json5` is refused, and nothing is written into `game/` unless you pick it. A save into a loaded mod is picked up by hot reload (§7). `Escape` opens the editor menu (Resume, Save, Quit); Quit with unsaved changes asks once, the second Quit goes back to the main menu. **Height brush** (T3-061): pick Raise, Lower, Smooth or Flatten (to the height where the stroke began), the falloff, the radius and the strength in the tool panel; left-click for one dab or left-drag to paint, `]` / `[` grow and shrink the brush; the white ring on the ground is the brush. **Zone brush**: pick a zone type and a radius and paint; the paint shows at once and becomes zone polygons when you Save (each patch one polygon following the 2 m cells, later paint over earlier). A stroke is one Undo step. **River**, **Road**, **Zone polygon**, **Deployment**, **Structure** (T3-062): left-click adds a point, right-click or Finish commits, `Escape` or Cancel drops it. A river takes the width set in the panel; a road becomes a road polygon of that width and slides under any bridge or ford; a zone polygon takes the type picked in the panel (pick `rome:bridge` or `rome:ford` and draw it across a river for a crossing; 8 m is the narrowest bridge the 4 m nav grid keeps open); Deployment redraws the chosen side's zone and toggles its reinforcement edges; a structure is a wall polyline or a gate or tower point. **Siege point**: click the point, then the way it faces. **Select**: click a corner to select its feature, drag it to move, right-click it to delete, click an edge to add a corner; Delete in the panel removes the feature. The **Map** fields (id, name key, size, terrain tags, weather, ground) change on Apply, one Undo step. **Checks** (T3-063, top right): `F5` or its checkbox shows the nav preview over the map: impassable cells crossed out in red, costly ground outlined in orange, and a pink ring in every cell of a corridor narrower than 12 m (a line regiment turns to a column there); it rebuilds a few frames after you stop editing. Below it every problem with the map, errors first, as `severity · field · message`; click one to centre on that feature. Save stays disabled while an error stands; warnings (an edge its side's zone does not reach, an id outside the target mod's namespaces, a river with no crossing) do not stop it.

## 3. Controls

Every key comes from the engine's default bindings (`crates/il_data/engine/input/bindings.json5`; `il_cli describe interface` prints them), which every game inherits; a game's or a mod's `content/input/bindings.json5` may rebind any of them, and the settings screen (§2a) rebinds them for you alone.

| Action | Keys |
|---|---|
| Pan | `W A S D`, arrow keys, mouse at the window edge, middle-drag |
| Zoom | mouse wheel (around the cursor), `=` / `-` |
| Rotate a quarter turn | `Q` / `E` |
| Select a regiment | left-click a soldier |
| Add to the selection | `Shift` + left-click |
| Box select | left-drag (`Shift` adds) |
| Select every regiment of that type on screen | double left-click |
| Select all | `Ctrl+A` |
| Save / recall control group | `Ctrl+0`..`Ctrl+9` / `0`..`9` |
| Move the selection | right-click on the ground |
| Attack a regiment | right-click on an enemy soldier you can see (T2-090) |
| Attack-move | `T` (or the command card's button) arms the cursor, then left-click the ground; `Escape` or a right-click cancels (T2-090) |
| Withdraw the selection | `Shift+H` (T2-090) |
| Drag a formation line | right-drag: the line's width is the drag, the regiments face away from where they stand; hold `Alt` to face the other way |
| Halt | `H` |
| Run toggle for new orders | `R` (the HUD shows `running` or `walking`) |
| Fire toggle for the selected ranged regiments | `F` (hold fire / fire at will; regiments start at fire at will) |
| Formation templates of the selected unit type | `F1`..`F4` in the order the unit lists them (hastati: line, column, loose, square) |
| Confirm the deployment (Deployment phase) | `Enter`, or the Confirm button beside the phase label |
| Select a regiment from its card | left-click the card, `Shift` adds, double-click centres the camera on it (T2-090) |
| Minimap | left-click or drag moves the camera there, right-click orders the selection there (T2-090) |
| Abilities of the selected regiments | `Z`, `X`, `C` for the first three slots (the unit's abilities, then its general's; T2-050): hastati testudo, hoplites shield wall, Persian cavalry war cry on the nearest enemy regiment within 60 m |
| Pause | `Space`, or the HUD button |
| Speed | `Ctrl+=` / `Ctrl+-` or the numpad `+` / `-`, or the HUD buttons |
| Pause menu: resume, surrender, quit to the menu | `Escape`, or the HUD's Menu button (T2-090; the battle pauses while it is open) |
| Quick save / quick load | `Ctrl+S` writes `saves/quick.ilsv`, `Ctrl+L` continues from it (T2-101; the event panel confirms the write). In a battle of a campaign both are the campaign's: `saves/campaign_quick.ilsv`, with the battle in it (T5-041) |
| Map editor (§2b) | `Ctrl+S` saves into the target folder, `Ctrl+Z` undo, `Ctrl+Y` or `Ctrl+Shift+Z` redo, `Escape` the editor menu, `F5` the nav preview (T3-063, in every build); left-click or left-drag paints or places and right-click finishes or deletes (`editor_paint`, `editor_alt`), `]` / `[` grow and shrink the brush (T3-061) |

On the campaign map (T5-051) the pointer and the camera work as in a battle, with north always up:

| Action | Keys |
|---|---|
| Pan, zoom | as in a battle (`W A S D`, the window's edge, middle-drag; the wheel, `=` / `-`); no rotation |
| Select an army, or the province under the pointer | left-click its banner, or the province |
| Send the selected army | right-click a province: it takes the cheapest way; the way and its turns are shown while the pointer is over a province. A right-click on the province it stands in halts it |
| Select your next army | `Tab` (the camera goes to it) |
| Diplomacy, research, overview | `F1`, `F2`, `F3`, or the three buttons of the top bar; the same key or `Escape` closes the screen. One is open at a time, and none while a turn is played |
| End the turn | `Enter`, or the End turn button. The marches you can see are then shown one after the other; a click on the map or `Enter` passes over them |
| Pause menu: resume, save (under a name), load, settings, quit to the menu | `Escape` (with a screen open it closes the screen first) |
| Quick save / quick load of the campaign | `Ctrl+S` writes `saves/campaign_quick.ilsv` (the log says so), `Ctrl+L` opens it |
| What the engine's factions chose (`--debug-view` only) | `Ctrl+F6` |

Only your own regiments (player 0 in the scenarios) can be selected. A single selected regiment that is right-dragged gets its rank count from the drag width; two or more get a battle line. The selection card at the bottom lists each selected regiment's soldiers, formation, order, morale (value and state), fatigue state (fresh, active, tired, exhausted; T2-040), the ability slots with their cooldowns and the active status effects with their remaining seconds (T2-050). A refused ability (on cooldown, engaged, out of range) shows in the event panel.

Developer keys (`dev` feature, on by default):

| Key | Overlay |
|---|---|
| `F12` | profiler window and the event panel. The second line of the profiler (T3-030) is the two threads: `main: build X ms` is the main thread's frame build from the end of the sim step to the hand-over (the sim ticks themselves are the tick figures on the first line), then the render side (`render thread`, or `render on the main thread` with `--single-thread-render`) with its frame time, the presented FPS and the dropped jobs. The third line (T3-032) says where the sim steps (`sim thread`, or `sim on the main thread` with `--single-thread-sim`) and how old the tick on screen is (under one tick period, 50 ms, when the sim keeps up; it grows when a tick runs long). The counts line ends with the level-of-detail tier in use (`detailed`, `reduced`, `aggregation`; T3-031) and the number of regiment blocks drawn |
| `F5` | nav grid (impassable cells) |
| `F6` | formation slots |
| `F7` | regiment paths |
| `F8` | regiment anchors |
| `F9` | spatial grid cells |
| `F10` | morale: a ring per regiment coloured by state (green steady, yellow unsettled, orange shaken, red-orange broken, red routing, grey shattered), one extra ring per fatigue state above fresh, and a morale bar (T2-041) |
| `F11` | escape flow field of the selected regiment's side (side 0 with nothing selected): one arrow per nav cell toward that side's escape edge (T2-042) |
| `Ctrl+F5` | line of sight (T2-060): a ring at each regiment's `los_radius` for the selected regiment's side and a red X on every enemy anchor that side cannot see |
| `Ctrl+F6` | the engine AI's plans (T2-081): each AI side's battle line with a facing tick, a faint link from every regiment to its planned slot, an orange line to its charge or commit target; the title shows the stance per AI side (`no plan` until the army AI of T2-082 decides) |

## 4. The M4 check: drag ten regiments into a line

*Optional. The command that holds this check: `cargo test -p il_app --test script drag_formation_passes_and_repeats` (§1a has every item's).*

This was the in-window checkpoint for a person. Since T4-031 `tests/app_scripts/drag_formation.json5` does it without a window (§5m), and its test reads the `GroupFormation` command and where the ten regiments stand in the end; the steps below are for watching it yourself.

1. Start `move_reform_2000.json5` as in §2 and press `Space` immediately to pause, before the scripted move at one second fires. Zoom out with the wheel until all ten regiments are in view.
2. Press `Ctrl+A` to select all ten. The selection card at the bottom lists them with their unit, soldier count, formation and order.
3. Unpause with `Space`. Right-drag a line about 300 m long on open ground south of the river (the bridge is the tan road crossing in the middle). Release.
4. Expected: every regiment turns and moves to its own place along the line, side by side, facing away from where the selection stood. Holding `Alt` while dragging flips the facing. The event panel (`F12`) shows the `GroupFormation` command; the title shows the command count going up.
5. Press `F6` to see the slots snap into place as they arrive, and `F7` for the paths they took.

Things that would be wrong: regiments overlapping, a regiment facing the opposite way from its neighbours, anyone stuck in the river or the forest polygon to the south-west.

### 4a. The melee check (Phase 2, T2-022)

*Optional. The command that holds this check: `cargo test -p il_app --test walkthroughs the_melee_check` (§1a has every item's).*

```
cargo run --release -p il_app -- tests/scenarios/bands/melee_hastati_vs_velites.json5
```

The hastati line attack-moves into the velites on its own (the file scripts it). Expect: the line advances, the two regiments lock together with a ragged front, soldiers fall and stay on the ground as darkened sprites for thirty seconds, and the weaker side thins out first. Since T2-041/042 the losing regiment breaks before it is wiped out: its soldiers turn and run for their own map edge (side 0 south, side 1 north on the test map) and vanish when they reach it.

### 4b. The volley check (Phase 2, T2-031)

*Optional. The command that holds this check: `cargo test -p il_app --test walkthroughs the_volley_check` (§1a has every item's).*

```
cargo run --release -p il_app -- tests/scenarios/bands/volley_velites_vs_hastati.json5
```

Nobody moves: the velites throw at will from 35 m. Expect: every four seconds a volley of pale javelins arcs from the loose line into the hastati, a few of them fall each time and stay as corpses, and after eight volleys the velites are out of javelins and stop. Select the velites and press `F` to make them hold fire, `F` again to resume; their card counts the volleys they have left (the mean a living man still carries, rounded up). Under the arrows the hastati's morale drains (`F10`); if they break they run north.

### 4c. The rout check (Phase 2, T2-042)

*Optional. The command that holds this check: `cargo test -p il_app --test walkthroughs the_rout_check` (§1a has every item's).*

```
cargo run --release -p il_app -- tests/scenarios/bands/melee_cavalry_rear_charge.json5
```

The file scripts a hastati line fighting velites and, forty seconds in, Persian cavalry charging the hastati from behind. Expect: the charge shock and the rear attacks turn the hastati's `F10` ring red within a few seconds, the line dissolves and the soldiers run south for their edge, the cavalry chase them at the gallop and cut some down, and any hastati that get clear of the enemy by fifty metres with their morale back above thirty stop, turn to face the enemy and reform. `F11` draws the escape field the routers follow. Each side's general rides inside its first regiment (or the one named by `general.bodyguard` in the file, T2-043); `F10` also draws the general's aura circle.

### 4d. The hill check (Phase 2, T2-060)

*Optional. The command that holds this check: `cargo test -p il_app --test walkthroughs the_hill_check` (§1a has every item's).*

The window shows your side's fog of war: enemy regiments you cannot see are not drawn, and one you saw earlier leaves a grey diamond with a facing tick at its last known anchor for twenty seconds (`visibility.memory_ticks`). Run any scenario and march a regiment behind the south-east hill of `rome:test_field` (around x 600, y 460) or into the forest in the south-west: the enemy vanishes as the crest or the trees come between you, and reappears within half a second of cresting the hill or closing to 25 m of the trees. `Ctrl+F5` draws your regiments' sight rings and marks the enemies you cannot see; an attack or fire order on a hidden regiment is refused (`NotVisible` in the event panel), and archers at will do not shoot what they cannot see.

### 4e. The AI check (Phase 2, T2-081)

*Optional. The command that holds this check: `cargo test -p il_app --test walkthroughs the_ai_check` (§1a has every item's).*

```
cargo run --release -p il_app -- tests/scenarios/bands/melee_hoplites_vs_cavalry.json5 --ai 0
```

The Persian cavalry (yours, player 1) charge on their own from the file; the hoplites are the engine's now. Expect: as the wedge closes to about 40 m the hoplites switch from phalanx to square (`F6` shows the slots re-lay), take the charge, and the AI hoplites throw nothing they do not have. With `melee_hoplites_vs_hastati.json5 --ai 1` the hastati are the engine's: they raise the testudo when the hoplites are still out of reach only if javelins fly, engage the phalanx once it is within about 25 m, and their general's regiment (the first one) hangs back. `Ctrl+F6` draws the plan: the AI's battle line with its facing tick, each regiment's link to its slot, the cavalry's flank slot beyond your line and, once the lines are within 60 m, the orange charge line to your rear-most regiment (T2-082); against a static line the AI's archers stand off and shoot at the enemy's infantry while the army rests 100 m out until its legs are fresh, its velites step out in front, then the whole line marches together at one wing of the enemy line with the cavalry beside it, runs only the last stretch, and never chases the routers (T3-010); the title shows the stance (`attack` against an even enemy, `defend` when outmatched, `retreat` when beaten). A refused AI command would show in the event panel and never should. `cargo run -p il_cli -- autoresolve tests/scenarios/ai_skirmish_300.json5` fights the same kind of battle headless, AI against AI, and prints the result.

### 4f. The mouse-only battle (Phase 2, T2-090)

*Optional. The command that holds this check: `cargo test -p il_app --test script mouse_only_battle_passes_and_repeats` and `cargo test -p il_app --test walkthroughs the_battle_panels_check` (§1a has every item's).*

```
cargo run --release -p il_app -- tests/scenarios/bands/melee_hoplites_vs_hastati.json5 --ai 1
```

Put the keyboard aside. Expect, in order (`tests/app_scripts/mouse_only_battle.json5` does items 2, 3, 7 and 8 without a hand, from the custom battle form to the result screen, and `show_keys.json5` the `--show-keys` check, §5m):

1. The card down the left edge (the file gives you one regiment of hoplites; the hastati are the engine's) shows a full strength bar and a green morale dot; the casualties line at the top shows both sides alive with nothing lost; the minimap bottom right shows the field, your block in your side's colour, the hastati's block in theirs where you can see it, the terrain dark outside your regiments' sight, and the white viewport rectangle.
2. Click a card: it gets a yellow outline, the regiment's soldiers get the selection ring, and the command card appears at the bottom with the regiment's row and the buttons. Shift-click a second card adds it. Double-click a card: the camera jumps to that regiment.
3. Click Attack-move: the button turns red and the cursor becomes a crosshair; left-click the ground ahead of the hastati and the regiment attack-moves there (`AttackMove` in the event panel). Right-click on a hastatus you can see: the selection attacks that regiment (`AttackRegiment`); the enemy's card is not needed.
4. Right-click on the minimap: the selection moves there. Left-click the minimap: the camera goes there.
5. Click Hold fire on a velites regiment if the file had one (this one has none: the fire button is absent for units without missiles), Run/Walk to toggle the run flag, a formation button (`F2: Line` …) to reform, the ability button (`1: Shield wall (ready)`) to raise the shield wall.
6. As soldiers fall the strength bars shrink, the morale dots turn yellow, orange, red, the casualties line counts the dead and the fled, and an engaged regiment shows "engaged" in orange.
7. Click Menu (top right) or press nothing at all: the pause menu opens and the clock stops. Resume continues. Open it again and click Surrender: the battle ends against you and the result screen appears (T2-091): the winner, the duration, per side the general's fate, the loot and a row per regiment with its initial strength, survivors, killed, fled, experience and ammo, the replay's path, and two buttons. Rematch starts the same battle with the next seed; Back to the menu returns.
8. From the menu, without a scenario file (`cargo run --release -p il_app`): Custom battle, pick the map and two factions, set one side to You and one to Engine AI, add a regiment row or two (`+ unit` under a row adds a second unit group to that regiment, T3-041: a cohort of hastati and velites shows on its card as "Hastati 100 · Velites 40" and on the result screen as one row with a sub-row per group), Start. The battle opens in Deployment with your regiments in a line at your zone; pick a deployment preset or place them, Confirm, fight. Back in the builder, Save writes the setup under `tests/scenarios/<name>.json5` (the list under Scenario file shows it at once, and `il_cli autoresolve` runs it headless).

Things that would be wrong: a button that does nothing visible, a click on a card that also orders a move, an attack-move that goes off on the first click of the button, a minimap block for an enemy regiment you cannot see, a builder that lets you Start with two sides marked You, and a `--show-keys` run (`cargo run -p il_app -- <scenario> --show-keys`, or the menu with `--show-keys`) that shows any English word instead of an `il.*` key.

### 4g. Save, load and replay (Phase 2, T2-101)

*Optional. The command that holds this check: `cargo test -p il_app --test walkthroughs the_save_load_and_replay_check` (§1a has every item's).*

```
cargo run --release -p il_app -- tests/scenarios/bands/melee_hoplites_vs_hastati.json5 --ai 1
```

1. A minute in, press `Ctrl+S`: the event panel (`F12`) prints `Quick save written to saves\quick.ilsv`. Fight on for a while, then press `Ctrl+L`: the battle jumps back to the saved moment with the same clock, cards and casualties, and continues; the replay of the battle you left is written to `replays/` first (the terminal prints its path).
2. Let the battle end (or Surrender from the pause menu): the result window names the replay file it wrote, `replays/melee_hoplites_vs_hastati-<date>-<time>.ilrp`.
3. Verify it headless and watch it:

```
cargo run --release -p il_cli -- replay replays/<file>.ilrp --verify --threads 8
cargo run --release -p il_app -- --replay replays/<file>.ilrp
```

Expect `verified N ticks` from the first, and the same battle unfolding on its own in the second with `replay N/N` counting up in the title and `replay OK` at the end; a `MISMATCH` would mean the simulation no longer reproduces its own recording, which is a determinism bug. The replay of a battle you quick-loaded verifies from tick 0 too: the save carries the commands and hashes up to the save point.

Things that would be wrong: a quick load that changes the clock, the casualties line or any soldier's place compared with the moment of the save; a replay that verifies headless but shows `MISMATCH` in the app (or the reverse); an order accepted during a playback.

4. The replay at scale (T3-070, the Phase 3 exit criterion): record the 20k fight headless to its end, verify it on eight threads and watch it in the app.

```
cargo run --release -p il_cli -- autoresolve tests/scenarios/large/perf_20k.json5 --ai none --threads 8 --record-replay target/perf_20k.ilrp
cargo run --release -p il_cli -- replay target/perf_20k.ilrp --verify --threads 8
cargo run --release -p il_app -- --replay target/perf_20k.ilrp --threads 8
```

Expect `verified 6000 ticks` (or the tick the battle ended on) and a `final hash` line from the verifier, and `replay OK` in the app's title at the end of the playback (about five minutes at speed 1; the speed keys work in a playback). The nightly runs the first two commands every night and compares the final hash with a fresh `il_cli run` of the same file to the same tick (§8); the app playback is the check owed to your eyes.

### 4h. The audio check (Phase 2, T2-100)

*Optional. The command that holds this check: `cargo test -p il_app --test audio_log` (§1a has every item's).*

```
cargo run --release -p il_app -- tests/scenarios/ai_skirmish_300.json5 --threads 8
```

Two AI armies fight on their own. Expect: at the default zoom, as the lines close, a shout for each charge, clashes when they meet, whooshes for the volleys and thuds for the arrows, short cries for the dead, a falling tone when a regiment routs and a rising one when it rallies, a gong if a general dies, a drum at each phase change and a fanfare at the end. Zoom in (mouse wheel) and the individual sounds get louder and pan toward where they happen; zoom all the way out and they fade until only a low roar is left, whose loudness follows how many soldiers are fighting. The settings screen's Audio tab (from the pause menu) changes the volumes while the battle runs; `--mute` starts silent; `cargo run -p il_cli -- gensound` regenerates the placeholder samples under `game/assets/sounds/`.

Things that would be wrong: a charge still audible at the strategic zoom (only the roar belongs there), the roar playing with nobody engaged, a sound for a fight off the edge of the screen, a machine-gun of clashes (the intervals cap them), or an `audio:` warning naming a missing sample.

The command that checks all of this without ears (T4-033): `cargo test -p il_app --test audio_log` reads the sound log of this battle heard from a ladder of cameras and holds each of the five; §5g shows how to write and read such a log yourself. Listening is left as a spot check of how the samples sound, which no log says.

### 4i. Make a map in the editor (Phase 3, T3-063; the walkthrough for T3-064)

*Optional. The command that holds this check: `cargo test -p il_app --test script editor_map_passes_and_repeats` and `cargo test -p il_tests --test map_script` (§1a has every item's).*

```
cargo run --release -p il_app -- --mod path/to/mymod --threads 8
```

`path/to/mymod` is a mod folder with a `mod.json5` that declares its namespace (copy `tests/mods/sdk_example/mymod/`; a mod's namespace is its `id`, so a map named `mymod:river_valley` saves there without a warning); to put the map in the game itself, use `game` as the target folder at the end instead.

1. Main menu → **Map editor** → **New map**: id `mymod:river_valley`, size 1200 × 900, height cell 4, ground `rome:open` → Create. The map opens framed, with a deployment band per side along the south and north edges.
2. **Height brush**, Raise, radius about 120 m, strength 4: drag a ridge across the north-west; Smooth over it once; Flatten (click on the valley floor first) where the river will run.
3. **Zone brush**, `rome:forest`, radius about 40 m: paint the ridge's top. `rome:marsh` on a low corner if you like.
4. **River**, width 12: click from the west edge across the valley to the east edge, right-click to finish.
5. **Zone polygon**, `rome:bridge`: four corners 8 m wide across the river where the road will cross, the long side running across the water (at least the river's width plus a few metres). `rome:ford`: a wider box elsewhere on the river (30 m is the test field's).
6. **Road**, `rome:road`, width 8: click from the south edge over the bridge to the north edge, right-click. It slides under the bridge by itself.
7. **Deployment**: side 0, draw the south zone (four corners); side 1, the north zone; toggle each side's reinforcement edge (side 0 South, side 1 North) if they are not on already.
8. **Map** fields: terrain tags `river` (add `hills` or `forest` if they fit), weather as you like → Apply.
9. `F5`: the bridge shows as an open corridor with pink rings (narrower than 12 m); paint `rome:rock` on it to see it close, then Undo.
10. Checks must list no errors. Target folder: your mod folder (or `game`), **Save**. The top bar names the two files written (`content/maps/river_valley.json5`, `assets/maps/river_valley.hgt`).
11. `cargo run -p il_cli -- validate game/ path/to/mymod` reports no errors. Restart the app with the same `--mod`, **Custom battle** → the map picker lists `mymod:river_valley`; start a battle on it and fight it to a result.

The game ships one map made this way, `rome:valley_crossing` (**Valley Crossing** in the custom battle picker, T3-064). Since T4-043 the steps above are written down as a map script, `game/maps_src/valley_crossing.json5`, one operation per step (§5h), and `cargo run -q -p il_cli -- map apply game/maps_src/valley_crossing.json5 --out game` makes the committed files from it through the same session calls the tool panel makes; the push-time test `cargo test -p il_tests --test map_script` fails if they drift from the script. The check that the map loads and is fought on needs no window (T3-064's Done when): `cargo test -p il_tests --test editor` (the map opens clean and is crossed at its crossings; a battle on it ends with a winner), `cargo run -p il_cli -- validate game/ --deny-warnings`, and `cargo test -p il_app --test shot`, whose `valley_bridge` capture (§5a; `docs/evidence/phase3/valley_bridge.png` is the picture) must hold both armies and the bridge. To look at it by hand: Main menu → **Map editor** → pick `rome:valley_crossing` (Checks lists nothing; `F5` shows the bridge corridor), then **Custom battle** → map Valley Crossing → start, deploy, and fight to the result screen.

Things that would be wrong: Save enabled with an error listed, a painted forest whose edge moved after Save, a bridge that a regiment walks around instead of crossing (narrower than 8 m, or not covering the river's width), or a road drawn over a bridge hiding the bridge's colour.

### 4j. A turn of the campaign (Phase 5, T5-051)

*Optional. The command that holds this check: `cargo test -p il_app --test script campaign_turn_passes_and_repeats` and `cargo test -p il_app --test script campaign_panels_show_only_keys` (§1a has every item's).*

```
cargo run --release -p il_app -- --campaign rome:mediterranean --faction rome:rome
```

Expect, in order (`tests/app_scripts/campaign_turn.json5` does all of it without a hand, §5m):

1. The map of the Mediterranean, flat and north up, with Latium selected and Rome's army beside its settlement. Top bar: `Rome`, `Spring, 280 BC · turn 1`, `Treasury 2000` and what a turn brings. Left: the province with its people, public order, taxes, buildings and recruitment. Right: the armies in it and the selected army's regiments. Bottom: the turn log and **End turn**.
2. Click **high** beside Taxes: public order drops, the income line rises, the log says so.
3. Click **Market**: the treasury falls by its price at once and a **Call off** button stands beside the building; click it and the gold is back. Click **Farms**.
4. Click **Velites** under Recruitment: paid at once, one turn to train.
5. Click Campania: its panel. Click Thrace: only its owner, settlement, ground and goods, since it is not yours. Click the banner in Latium: the army is selected again. Move the pointer over Etruria: a line shows the way and `turns: 1`. Right-click: the army's panel says `Marching to Etruria`, with **Halt** to call it off.
6. Click **End turn** (or `Enter`): the date is `Summer, 280 BC · turn 2`, the army stands in Etruria, the log lists the velites trained and what was seen of the other factions, and Latium's farms have one turn left.
7. Start again with `--show-keys`: every label is a key (`il.campaign.end_turn`), with numbers and punctuation only.

A battle of yours stops the turn at its choice (§4k). `--debug-view` lets `Ctrl+F6` show what each engine faction chose at its last turn; the window's title then says the view is not what a player may know.

### 4k. A battle from the campaign (Phase 5, T5-052)

*Optional. The command that holds this check: `cargo test -p il_app --test script campaign_battle_is_fought_and_continued` and `cargo test -p il_app --test script campaign_screens_show_only_keys` (§1a has every item's).*

```
cargo run --release -p il_app -- --threads 8
```

Expect, in order (`tests/app_scripts/campaign_battle.json5` does items 1 to 4 without a hand, with `--ai 0` so that the engine commands your side of the battle too, §5m):

1. Main menu → **New campaign**: the campaign (`Mediterranean`), your faction (`Rome`) and a seed → **Start**. The campaign opens as in §4j.
2. Select the army, right-click Samnium, which the rebels hold, and end the turn. The army is shown marching, then the turn stops: `Rome attacks Rebels in Samnium`, the battle map and the weather, each side's strength and the attacker's chances in a hundred by the formula, and both forces regiment by regiment, the garrison included. The panels take no order while the battle waits.
3. **Fight the battle**: the battle opens in Deployment with you on the attacker's side and the engine on the other. Fight it (or surrender from the pause menu, which is a defeat the campaign takes). The result screen has **Continue the campaign** and no rematch.
4. **Continue**: the campaign map is back where you left it, the log says who won and that `Rome took Samnium from Rebels` if you did, and the turn plays on to the next one's orders.
5. At another battle choose **Let the engine fight it**: a bar shows the tick the battle has reached and each side's soldiers; **Stop waiting** takes the formula's result in its place. Either way the result is shown before the campaign takes it. **Take the formula's result** shows it at once.
6. End a turn with armies of others in sight: each march is shown in the order it was made; click the map to pass over them.
7. `Escape` on the campaign map: Resume, Settings, Quit to the menu. Quitting from a battle of the campaign leaves the campaign too.

Things that would be wrong: an order taken while a battle waits; a result applied before it was shown; the campaign back at turn 1 after a battle; a rematch offered on a campaign's battle.

### 4l. Saving and loading a campaign (Phase 5, T5-041)

*Optional. The command that holds this check: `cargo test -p il_app --test script campaign_saves_are_written_listed_and_loaded` and `cargo test -p il_app --lib a_campaign_saved_inside_a_battle_loads_and_goes_on_to_the_same_hashes` (§1a has every item's).*

```
cargo run --release -p il_app -- --campaign rome:mediterranean --faction rome:rome --threads 8
```

Expect, in order (`tests/app_scripts/campaign_saves.json5` does items 1, 3 and 4 without a hand):

1. `Escape` → **Save**: a name is offered (`rome_280_bc_spring`); type another and **Save**. The log says `Saved as <name>.ilsv`, and the file is under `saves/`. A name with a `/` or a dot, or an autosave's or a quick save's name, shows why it cannot be used and Save is greyed. A name that exists says that it will be replaced.
2. Play a few turns. Under `saves/` there are `autosave_1.ilsv` (the newest), `autosave_2.ilsv` and `autosave_3.ilsv`, never more: one is taken each time a turn has been played, and one when the turn stops at a battle of yours, before you choose.
3. March into a hostile province and choose **Fight the battle**. In the battle press `Ctrl+S` (the event panel, `F12`, prints `Quick save written to saves\campaign_quick.ilsv`), fight on, press `Ctrl+L`: the battle is back at the saved moment, and it goes on to the campaign as before. The battle's pause menu has **Save** and **Load** too.
4. `Escape` → **Load** (or the main menu's **Load a save**, or **Load a save** on the defeat screen): every save, the newest first, with its kind, its turn, the battle's clock for one made in a battle, and what it holds. **Load** opens a campaign's save on its map, or in its battle with the campaign behind it; the log begins `Loaded <file>`.
5. Change a number in a unit's file and load a save made in a battle: the list says `Loads with a warning: the game's files have changed since the save was written`, the load opens the campaign at the battle's choice and not in the battle, and the log says the battle is not continued.

Things that would be wrong: a fourth autosave; a campaign that loads at another turn than its row says; a battle that loads at tick 0; a load under changed content that drops you into the old battle.

### 4m. Diplomacy, research and the overview (Phase 5, T5-053)

*Optional. The command that holds this check: `cargo test -p il_app --test script campaign_affairs_are_ordered_from_the_screens` and `cargo test -p il_app --lib every_campaign_command_is_given_from_the_window` (§1a has every item's).*

```
cargo run --release -p il_app -- --campaign rome:mediterranean --faction rome:rome
```

Expect, in order (`tests/app_scripts/campaign_affairs.json5` does all of it without a hand):

1. Above **End turn** a line says `No research chosen`. Click it: the research tree opens, a row a category (Economic, Military, Political), a column a step of prerequisites. Its first line says that nothing is being researched and no points are gathered.
2. Click **Roads**: its line says `under way`, the note above End turn is gone, the log says `Research turned to Roads`. Click **Manipular drill**: it switches at once, since no point was gathered. `Escape` closes the screen and leaves the campaign as it was.
3. `F1`: the diplomacy screen, a block a power. Each says what stands between you, how it regards you with the turn's change, and why that moves (`its character`, `time`). Beside **Propose trade** a gold field holds 500 and the line says `needs 500 gold`.
4. Click **Declare war** on Persia: nothing happens yet. The block says `Ordered for the turn's end: a declaration of war` with a **Withdraw** button, and takes no second order. Click **Withdraw**: the order is gone and the button is back.
5. Click **Propose trade** on the Greek city-states with the 500 in the field, then **Close**.
6. `F3` (or **Overview** in the top bar): the treasury, a turn's gold term by term down to `In all +720`, your provinces, your army. `F3` again closes it.
7. **End turn**. The log says the trade was signed. `F2`, click **Roads**: now a point is gathered, and the screen asks `Abandon Manipular drill for Roads? Its 1 of 6 points will be lost.` **Keep it** changes nothing; click **Roads** again and **Abandon it**.
8. `F3`: the budget has a row `Trade with Greek city-states`. `F1`: Greece is `trading`, and Persia's block may hold a proposal of its own with **Accept** and **Decline**.

Things that would be wrong: a war that starts the moment it is clicked; a research switch that loses points without asking; a screen that stays open while the turn's marches are shown; a number in the overview that differs from the top bar's.

### 4n. The turn report and the loading screen (Phase 5, T5-054)

*Optional. The command that holds this check: `cargo test -p il_app --test script campaign_report_opens_the_turn_and_answers_a_proposal` and `cargo test -p il_app --test script campaign_battle_is_fought_and_continued` (§1a has every item's).*

```
cargo run --release -p il_app -- --campaign rome:mediterranean --faction rome:rome
```

Expect, in order (`tests/app_scripts/campaign_report.json5` does items 1 to 4 without a hand, `campaign_battle.json5` item 5):

1. `F1`, **Propose trade** on the Greek city-states with the 500 in the field, `Escape`, **End turn**. The second turn opens with one window headed `Summer, 280 BC · turn 2: what the turn brought`. Under **Proposals to answer**: `Persia proposes a trade agreement`, what accepting brings, **Accept** and **Decline**. Under **The powers**: Greece accepted, and the treaty was signed. The march you saw and Persia's conquest are in the turn log only. Beside End turn it says `The turn's report waits`, and the map takes no click.
2. Click **Accept**: the line becomes `Ordered for the turn's end: acceptance` with **Withdraw**. Click **Withdraw**: the two buttons are back. Click **Accept** again.
3. **Continue**: the map is yours again, and no note says a proposal is unanswered.
4. **End turn**: the third turn's report has `Persia and Rome signed a trade agreement` under The powers. `F1` after **Continue**: Persia is `trading`.
5. Send your army into Samnium, **End turn**, **Fight the battle**: for a moment a window says `Marching to the field in Samnium` and `Rome against Rebels`, then the battle stands in Deployment. After the battle and **Continue**, the next turn's report has `Rome took Samnium from Rebels` under **Your lands**.
6. Play a turn in which nothing of note happens to you (no proposal, no treaty, nothing won or lost): the new turn opens on the map, with no report.
7. Start the test campaign of two hosts, `cargo run --release -p il_app -- --mod tests/mods/campaign_load --campaign cl:two_hosts --faction rome:rome`: right-click the province to the east, **End turn**, **Fight the battle**. More than 10,000 soldiers stand in Deployment within a moment of the click; the requirement allows ten seconds (§5b measures it: `--script` with `--perf-report`).

Things that would be wrong: a window for every event; a report on a turn that brought nothing; a proposal accepted the moment it is clicked; a frozen window with nothing drawn between **Fight the battle** and Deployment.

### 4o. The music (Phase 5, T5-060)

*Optional. The command that holds this check: `cargo test -p il_app --test script the_music_follows_a_battle_and_two_runs_log_the_same` (§1a has every item's).*

```
cargo run --release -p il_app
```

Expect, in order (`tests/app_scripts/battle_music.json5` and `campaign_battle.json5` walk it without a hand and read the sound log, §5g):

1. The main menu plays its theme at once: a slow plucked line and a pipe over a drone, with no drum.
2. **New campaign**, **Start**: over two and a half seconds the menu's theme gives way to the campaign's, a longer piece in another mode with a hand drum under it.
3. Send your army into Samnium, **End turn**, **Fight the battle**: Deployment and the march are a low drone with a quiet drum. When the lines meet, the drums and a faster line come forward.
4. Pull your regiments out of the fight: the fight's music stays for eight seconds with nobody engaged, then the calm returns. In the pursuit nothing changes.
5. Win: a short bright theme with a horn. **Continue**: the campaign's music is back. Lose a custom battle (the pause menu's Surrender): a slow lament, and the menu's theme after **Back to the menu**.
6. `cargo run --release -p il_app -- --mod tests/mods/score_own --campaign rome:mediterranean --faction greece:greece`: the map plays another piece than Rome's does (the test set puts the lament there), since Greece names a music set of its own in that mod.
7. `cargo run -q -p il_cli -- assets gen game` writes nothing (`0 written`): the six tracks under `game/assets/music/` are what the recipes under `game/assets_src/music/` make.

Things that would be wrong: silence on the menu or the map; the music cutting from one piece to the next with no fade; the fight's music coming and going with every small skirmish; a click each time a piece wraps; the music still playing with its slider at zero (Settings, Audio: it follows the slider at once).

Whether the pieces please is what a command cannot say: they are a synthesiser's, built from the layers of the battle sounds.
