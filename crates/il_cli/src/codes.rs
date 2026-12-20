//! Diagnostic codes of the tools themselves (T4-010, Agent Interface Spec
//! §5.1, TDD §3.5): the areas `check` (a check that ran and did not hold;
//! exit code 1), `cli` (the invocation and the environment; exit code 2, or
//! 3 for a missing capability) and `capture` (a capture that cannot be made
//! as asked, T4-030; `il_app shot` reports them, and they live here so that
//! `il_cli explain` knows every code) and `play` (a request of the play
//! protocol that was not carried out, T4-020; reported in the response's
//! `error`, never through the exit code) and `guard` (a step of `il_cli
//! guard` that did not hold, T4-051: the engine's own checks, where `check`
//! is a game's). [`all`] chains every table of the engine.

use il_data::codes::CodeInfo;

il_data::codes! {
    // ----------------------------------------------------------------- check
    BAND_NOT_HELD = "check.band_not_held", "An outcome band that did not hold",
        "A band file asserts how often something must happen over its seeds (a side wins, a regiment routs early, casualties stay within a range), and it happened less often than the assertion needs. The command's `data` lists every file, assertion and seed. A campaign band file (`il_cli campaign bands`) asserts the same of a campaign the engine plays alone: a power is alive at a turn, a column of the campaign table is within bounds, an event has or has not come about by a turn.",
        "Read the assertion and the per-seed outcomes in `data`, then change the content the battle reads (unit stats, rules) or, if the expectation was wrong, the band. For a campaign, the line under the failing row names the seeds it was not true in: play one with `il_cli campaign run <map> --seed S --turns T --table F` and read the table, then change the campaign's numbers (the rules files, the AI's action set and profiles); `il_cli sweep <band file> --set …` tries a number over values.";
    REPLAY_DIVERGED = "check.replay_diverged", "A replay that no longer reproduces",
        "Re-simulating the recording gave a different state hash at some tick: the simulation is not deterministic for this input, or the content or the engine changed since it was recorded.",
        "Run the scenario twice with `il_cli run` at one and at eight threads to tell a determinism fault from a changed rule; `data.verify.divergence` names the first differing tick.";
    BENCH_REGRESSION = "check.bench_regression", "A stage slower than the baseline allows",
        "With `--strict` a stage whose mean time is more than 20 % over the recorded baseline fails the command. Timings only mean something on the machine the baseline was recorded on.",
        "Profile the stage the message names; if the slowdown is intended, record a new baseline on the target machine.";
    WARNINGS_DENIED = "check.warnings_denied", "Warnings, with warnings denied",
        "The check found no error, but it was asked to treat warnings as failures and there are some.",
        "Fix the warnings listed beside this entry, or run without `--deny-warnings`.";
    PERF_THRESHOLD = "check.perf_threshold", "A performance threshold that did not hold",
        "A measured run (`il_app <scenario> --perf-report`) was given `--assert` thresholds on tick time or frame rate, and the value measured is on the wrong side of one. The report was written; its `asserts` list every threshold with the value measured. `il_cli campaign run --assert` raises it too, for a threshold on a campaign turn's time (`turn_ms.mean`, `turn_ms.p95`, `turn_ms.max`); the run's `data` has `turn_ms` and `asserts`.",
        "Read the report: `tick_ms` and `stages` say where a tick's time goes, `sweep` which zoom step is slow and what it drew. Frame rates only mean something on the target machine's GPU; a report from another machine does not close a criterion. For a campaign's turns, `campaign run --time` prints each turn's milliseconds, which says which turns are slow.";
    CAPTURE_BLANK = "check.capture_blank", "A capture with nothing in it",
        "Every pixel of the image is the clear colour (`coverage` is 0): the renderer drew no terrain, no soldier and no line. The image and its sidecar were still written.",
        "Check that the camera looks at the map (the sidecar's `battle.camera` and `battle.bounds`) and that the map and the sprite sheets loaded; `--camera '{fit: \"map\"}'` frames the whole field.";
    CAPTURE_COUNTS = "check.capture_counts", "A capture that drew a different number of soldiers than the battle holds",
        "The soldiers drawn as sprites (`drawn.soldiers`) differ from the simulation's own count of living soldiers the observer may see inside the camera's bounds (`world.in_view_soldiers`, less those standing in formation where blocks are drawn). The renderer dropped soldiers or drew some twice.",
        "This is a fault of the renderer, not of the game's files: compare `drawn` and `world` in the sidecar, then look at `build_snapshot` for the tier the sidecar names.";
    CAPTURE_NO_BLOCKS = "check.capture_no_blocks", "A far capture without a single regiment block",
        "At the aggregation tier soldiers in formation are drawn as one block per regiment. The simulation has such soldiers inside the camera's bounds (`world.in_view_in_formation`), yet no block was drawn.",
        "Check that the block sheet (`sprites_blocks`) loads and that the regiments' formations have ranks and files; a camera closer than the second detail threshold draws sprites instead.";
    CAPTURE_PROVINCE_TINT = "check.capture_province_tint", "A campaign capture with a province in the wrong colour",
        "A campaign shot fills every province in a colour its sidecar states (`campaign.provinces[].tint`: the owner's colour, shaded by the terrain, dimmed out of the viewer's sight, lightened when hovered or selected). The image was read back at the centres of the province's triangles (`sample`), and none of them shows that colour (`pixel`). The image and its sidecar were still written.",
        "Look at the image at the `sample` point: a marker, a name or another province's fill covers the province everywhere it was read. If the map is drawn so small that a province is a few pixels, move the camera closer (`camera: {center, zoom}`); otherwise this is a fault of the renderer, not of the game's files.";
    CAPTURE_CAMPAIGN_COUNTS = "check.capture_campaign_counts", "A campaign capture that drew other armies or names than the view holds",
        "A campaign shot draws a banner for every army the viewer's view holds and a name for every province whose settlement is on the screen. The sidecar's `campaign.drawn` (what was drawn) and `campaign.world` (what the view and the map hold) disagree, or an army was drawn in a province the viewer does not see into.",
        "This is a fault of the renderer or of the interface, not of the game's files: compare `drawn` and `world` in the sidecar. A name is missing when two frames of the interface did not show it; an army is missing when `build_campaign_snapshot` dropped it.";
    NOT_DETERMINISTIC = "check.not_deterministic", "A scenario that does not reproduce itself",
        "The scenario was run four times: twice on one thread, once on eight, and once from a snapshot taken on the way and restored into a fresh world. The state hash, or the commands rejected, differed between two of the runs at the tick the message names. A battle that is not reproducible cannot be replayed, saved or balanced.",
        "This is a fault of the engine or of the game's rules code, not of data files: report the scenario and the tick. `il_cli run <scenario> --hash-every 1 --threads 1` and `--threads 8` show the first differing tick; `il_cli inspect --at-tick` shows the state around it.";
    COMMAND_REJECTED = "check.command_rejected", "A scripted command the battle refused",
        "A scenario that no engine AI drives gives its orders in its `commands` list, and the simulation rejected one of them at the tick the message names: it names a regiment that does not exist or is not the player's, or asks for something the regiment cannot do then.",
        "Read the rejection's reason in the message, then fix the command in the scenario file: `il_cli describe commands` lists every command with its fields.";
    RESULT_MISMATCH = "check.result_mismatch", "A battle result that does not add up",
        "After the battle, every regiment's initial strength must equal its survivors, its fled and its killed, every side's regiments must sum to the soldiers of the setup, and the summary must be the sums. One of these did not hold for the scenario the message names.",
        "This is a fault of the engine's result accounting, not of data files: report the scenario. `il_cli autoresolve <scenario> --json` prints the result that does not add up.";
    MISSING_STRING = "check.missing_string", "A text the game never wrote",
        "The content names a locale key (a field ending in `_key`) and the game's English locale has no string for it. On screen the key itself would be shown. The engine's own keys (`il.*`) are never missing: every game inherits the engine's strings.",
        "Add the key to the game's `locale/en.json5`.";
    MINIMUM_UNMET = "check.minimum_unmet", "Less in the game than its manifest asks for",
        "The game's `accept.json5` says under `minimums` how much the game must contain at least, counting only what the game folder itself defines, and the game holds less of the thing the message names.",
        "Add what is missing to the game. Lower the minimum only if it was wrong, and never below a brief's.";
    BRIEF_UNMET = "check.brief_unmet", "A game's manifest that asks for less than its brief",
        "`--brief-manifest` names the minimums a brief sets. The game's own `accept.json5` must ask for at least as much of each, so that passing its own minimums means reaching the brief's, and for the thing the message names it asks for less or for nothing.",
        "Raise that minimum in the game's `accept.json5` to the brief's, then build what it asks for.";
    CAMPAIGN_MAP_STALE = "check.campaign_map_stale", "A campaign map that is not what its script makes",
        "The game keeps a campaign map script under `maps_src/campaign/` and the map it made under `content/campaign/`. Acceptance builds the script again, and the map file in the game is not those bytes: the script was edited and never applied, or the map file was edited by hand, or it was never written.",
        "Run `il_cli campaign map apply <game>/maps_src/campaign/<name>.json5 --out <game>` and commit the map it writes. Change the script, never the map file: the next apply would overwrite a hand edit.";
    CAMPAIGN_NOT_DETERMINISTIC = "check.campaign_not_deterministic", "A campaign that does not reproduce itself",
        "The campaign was played three times with the engine as every faction: twice from its start, and once from a snapshot taken at the midpoint and restored into a fresh world. The state hash after the turn the message names differed between two of them.",
        "This is a fault of the engine, not of data files: report the campaign map and the turn. `il_cli campaign run <map> --turns N` prints a hash a turn, and `--snapshot-at T` with `--restore-from F` repeats the restore.";
    CAMPAIGN_ORDER_REFUSED = "check.campaign_order_refused", "An order of the engine's own that the campaign refused",
        "With the engine playing every faction, the campaign's rules refused an order the engine's campaign AI gave, in the turn and for the reason the message names. The AI decides only among what it believes the rules take, so a refusal means the content leads it astray (a unit it may recruit by its profile but not by the rules, a building it cannot afford the way it counts) or the engine has a fault.",
        "Run `il_cli campaign run <map> --turns N`: each refusal is a line on standard error with its turn, faction and reason, and `il_cli explain <reason>` says what the reason means. Then look at that faction's AI profile and at what the reason names.";
    CAMPAIGN_NO_BATTLE = "check.campaign_no_battle", "A campaign in which no power can reach a battle",
        "Acceptance plays one power of the campaign itself to see a battle resolved each way. At the start no army of a power can march into a province that something defends and that its faction does not hold: every power is alone on its land, has no army, or borders only another power, whose land an army may not enter in peace.",
        "Give a power a starting army in a province that borders a province held by the rebels (the `start` block of the campaign map script: a province no power is given is theirs), and apply the script again.";
    CAMPAIGN_BATTLE_UNRESOLVED = "check.campaign_battle_unresolved", "A campaign battle that one way of resolving did not carry through",
        "Acceptance marched a power's army into a defended province and, from a snapshot of the moment the battle waits, resolved it three ways: by the formula, by a battle simulated with the engine on both sides, and by a battle fought inside a play session. For the way the message names, the march was refused, the battle never came to wait, it did not end, its result was not applied, or the turn after it did not play.",
        "The message carries the play protocol's own error. Repeat it by hand in `il_cli play`: `load { campaign, faction }`, the `MoveArmy` the detail file names, `end_turn`, then `resolve { mode }` (docs/08 §5p). A battle that does not end within the tick cap usually means two sides that cannot reach each other on the battle map.";

    // -------------------------------------------------------------- scenario
    SCENARIO_TIRED_ON_ARRIVAL = "scenario.tired_on_arrival", "A regiment that reaches the enemy already tired",
        "A scripted order sends the regiment at the enemy, and by the walk alone (the fatigue rates, its armour, the distance to its nearest enemy) it arrives Tired or worse. A tired regiment strikes and defends worse, and fatigue above `morale.fatigue_start` drains its morale: it may rout with hardly a man dead, and the battle measured is the walk, not the fight. A side led by the engine's AI is not judged: its line rests at its approach distance.",
        "Start the regiments closer, lower the unit's `armour` or `fatigue_rate_mult` or the rules' `rate_walk` and `armour_rate`, or, if the tired arrival is what the scenario is about, say so in its `lint_allow`.";
    SCENARIO_MISSILE_OUTRANGES_APPROACH = "scenario.missile_outranges_approach", "A missile that reaches the place the AI's line rests",
        "A side led by the engine's AI forms its line at its profile's `approach_distance` from the enemy's front and may stand there for `standoff_max_ticks`, while its own missiles shoot or its line rests (SIM-AI-011). An enemy missile unit reaches that place from where it stands, and the stand lasts long enough for it to shoot everything it carries: the line is shot to pieces before the battle is joined.",
        "Give that side an AI profile of its own (`ai_profile` on the side or the faction) with an `approach_distance` beyond the missile's reach or a short `standoff_max_ticks`; or, if the scenario means it, say so in its `lint_allow`.";
    SCENARIO_TWO_DEATHS_BREAK = "scenario.two_deaths_break", "A regiment so small that two deaths are a rout's worth",
        "`morale.casualty_rate_ref` is a fraction of the regiment's strength: the casualty factor is at its full weight when that share has died within five seconds. In a regiment this small the share is under two soldiers, so its second death already drains morale as a massacre would in a large one.",
        "Make the regiment larger, raise `casualty_rate_ref` in the game's `content/rules/morale.json5` for a game of small regiments, or, if the regiment is meant to be this brittle, say so in the scenario's `lint_allow`.";
    SCENARIO_CHARGE_WINDOW_SHORT = "scenario.charge_window_short", "A charge that is over before the regiment has struck",
        "A charge lasts `combat.charge_window_ticks` from the regiment's first contact (SIM-CMBT-015), and each soldier's first blow comes up to one `attack_interval_ticks` after he starts to fight (SIM-CMBT-010). The window is shorter than that interval for a unit with a `charge_bonus`, so part of the regiment never strikes with it.",
        "Lengthen `charge_window_ticks` in the game's `content/rules/combat.json5` to at least the unit's `attack_interval_ticks`, or shorten the interval.";
    SCENARIO_LIMIT_BEFORE_CONTACT = "scenario.limit_before_contact", "A tick limit that ends before the AI can arrive",
        "A side led by the engine's AI has to cross the field: at its slowest line unit's march speed the distance takes at least the ticks the message gives, and the line may stand up to `standoff_max_ticks` more at its approach distance. The band's `tick_limit` (or the scenario's `time_limit_ticks`) is shorter than the least of it, so the battle is over before the lines can meet.",
        "Raise the limit past the ticks the message gives (`il_cli validate --verbose` prints them for every scenario with an AI-led side), start the armies closer, or shorten the profile's `standoff_max_ticks`.";
    SCENARIO_WAIVER_UNUSED = "scenario.waiver_unused", "A `lint_allow` entry that allows nothing",
        "The scenario's `lint_allow` names a code the scenario does not raise: the thing it excused is gone, or the code is misspelt or is not one of the `scenario` warnings.",
        "Remove the entry, so that the allowances that remain are the ones that matter.";

    // ------------------------------------------------------------------- cli
    USAGE = "cli.usage", "A command line that does not parse",
        "The arguments are not a valid invocation: an unknown subcommand or flag, a missing value, or a value of the wrong type.",
        "Run the subcommand with `--help` for its arguments.";
    NOT_FOUND = "cli.not_found", "A path that does not exist",
        "A file or folder named on the command line was not found. Relative paths are read from the directory the command runs in.",
        "Check the path and the working directory.";
    UNREADABLE = "cli.unreadable", "A file that cannot be read or written",
        "The operating system refused to read, create or write a file the command needs, for a reason other than its absence.",
        "Check permissions, that the folder exists and that nothing else holds the file; the message carries the system's reason.";
    BAD_ARGUMENT = "cli.bad_argument", "A flag value the command refuses",
        "The command line parsed, but a value is outside what the command accepts.",
        "Use a value the message names as allowed.";
    TICK_CAP_REACHED = "cli.tick_cap_reached", "The battle did not end within the tick cap",
        "The run stopped at its tick limit before the battle ended, so there is no final result. Either the armies never fight to a finish or the cap is too low.",
        "Raise `--max-ticks`, or look at why the battle stalls (`il_cli run` prints where it stands).";
    NOT_A_REPLAY = "cli.not_a_replay", "A file that is not a replay this build reads",
        "The file is another kind of save, or a replay written with another replay format version.",
        "Give a `.ilrp` file written by this build (`autoresolve --record-replay`, or the application).";
    CONTENT_DIFFERS = "cli.content_differs", "A replay or a save written with other content",
        "The loaded content's hash differs from the one stored in the file: a replay's hashes are not expected to match, and a battle save cannot be continued. A campaign save loads under changed content with warnings; it is refused only when a mod it was written with is missing and an enabled mod depends on it, or when its format is newer than this build reads (Modding SDK §8).",
        "Load the mods the file names; for a replay, `--force` verifies anyway.";
    NOT_A_SAVE = "cli.not_a_save", "A file that is not a battle save this build reads",
        "The file is no save file at all, a replay or another kind of save, or a battle save written with another save format version. Of a campaign: the file is no campaign save and no campaign snapshot, its body does not migrate, or it names a faction or a campaign map the loaded content has not.",
        "Give a `.ilsv` file written by this build: the application's quick save, or the `path` of a play session's `snapshot`.";
    UNKNOWN_OVERRIDE = "cli.unknown_override", "An override of a field or an item that does not exist",
        "`il_cli sweep --set` names a content item the loaded content does not have, a rules file that does not exist, a field the kind's schema does not have, or a path that is not in the scenario file. Nothing was run.",
        "Check the spelling against `il_cli describe` (or the kind's schema under `docs/schemas/`): `<content id>.<field>` for an item, `rules.<file>.<field>` for a rules file. `scenario.<path>` is the scenario file's own fields, an element of a list by its position from 0: `scenario.sides.0.regiments.1.count`.";
    TARGET_EXISTS = "cli.target_exists", "A folder the command would have to overwrite",
        "The command makes something new (`il_cli new game`) and the folder it would write is already there. It overwrites nothing, so that no work is lost to a repeated command.",
        "Choose another id or `--out`, or remove the folder if it is a scaffold you no longer want.";
    UNKNOWN_CODE = "cli.unknown_code", "A diagnostic code that does not exist",
        "`il_cli explain` was asked for a code that is not in the engine's tables.",
        "Run `il_cli explain --list` for every code.";
    CAPABILITY_MISSING = "cli.capability_missing", "This machine cannot do that",
        "The command needs something the machine lacks, such as a graphics adapter or an audio device. Exit code 3: the game is not at fault.",
        "Run the command on a machine that has the capability, or skip the check here.";
    FAILED = "cli.failed", "The command stopped",
        "The command could not go on, for a reason none of the other codes names. The message carries the cause chain.",
        "Read the message; it names what the command was doing and why that failed.";

    // ------------------------------------------------------------------- app
    APP_SCRIPT_INVALID = "app.script_invalid", "An application script that its schema refuses",
        "The file given to `il_app --script` is not a script: a field `app-script.schema.json` does not know, a step without what its `op` needs, an action no binding names, or two `shot` or two `tree` steps that write one name. Nothing ran.",
        "Print the schema with `il_cli schema app-script` and correct the step the message names.";
    APP_STEP_FAILED = "app.step_failed", "A step of an application script that could not be done",
        "The step could not be performed as a player would perform it: the widget is covered by another panel, a press did not land where it was aimed, a widget was given a value of the wrong type or did not take it, an action has no key, or a file could not be written. The message says which.",
        "Read the message, write the widget tree of the frame with a `tree` step before the failing one, and change the step.";
    APP_WIDGET_MISSING = "app.widget_missing", "A widget that is not in the frame",
        "A step names a widget by id or by locale key and the frame has none such, or its panel clips it out of sight and no scrolling brings it back. The message names the application's state and screen.",
        "Put a `tree` step before the failing one and read the ids the screen has; add a `wait` for the widget if the screen opens later.";
    APP_WIDGET_DISABLED = "app.widget_disabled", "A widget that takes no input",
        "A `click` or a `set` names a widget that is drawn disabled, so a player's click would do nothing either.",
        "Do first what enables it (a selection, a changed field), or assert `enabled: false` if that is the point of the step.";
    APP_TIMEOUT = "app.timeout", "A wait that gave up",
        "A `wait` ran past its limit (`timeout_ticks` for a tick, an event or a phase, `timeout_frames` for a state or a widget), or the battle stood still or ended while the script waited. The message names the tick and the phase.",
        "Check that the battle runs (a deployment is confirmed, nothing paused it) and that what is waited for can happen; raise the limit if the battle is only slow.";
    APP_POINT_OUT_OF_VIEW = "app.point_out_of_view", "A ground point the camera does not show",
        "A `click` or a `drag` names a point in world metres that the current camera draws outside the frame. The message gives the bounds the camera shows.",
        "Use a point inside the bounds, or move the camera first with a `key` step.";
    APP_ASSERT_FAILED = "app.assert_failed", "An assertion of an application script that does not hold",
        "An `assert` step named conditions and at least one did not hold in the frame; the message lists each with what was found instead.",
        "The script or the game is wrong: read what was found, and correct the one that is.";

    // --------------------------------------------------------------- capture
    CAPTURE_UI_UNSUPPORTED = "capture.ui_unsupported", "A capture that asks for the battle UI",
        "A shot with `ui: true`, or `--ui`, asks for the battle's panels over the world, and they cannot be drawn as asked: the panels are the local player's (player 0), so a shot whose `observer` is another side, or any side when that player commands none, has no UI to show. Nothing was drawn.",
        "Leave `observer` out of a shot with the UI (the fog is then the local player's), or drop the UI and keep the observer. Any other screen is a `shot` step of an application script (`il_app --script`).";
    CAPTURE_BAD_CAMERA = "capture.bad_camera", "A camera that frames nothing",
        "A fit names something the battle does not have at that tick: a side with no living regiment, a regiment id that does not exist or is gone, or no regiment at all.",
        "Use a side and a regiment id that are in the scenario and alive at that tick, or `{fit: \"map\"}`.";
    CAPTURE_TICK_OUT_OF_REACH = "capture.tick_out_of_reach", "A tick the battle never reaches",
        "The battle ended, or the replay ran out, before the tick asked for. The message names the last tick there is.",
        "Ask for a tick up to the one the message names.";
    CAPTURE_DUPLICATE_NAME = "capture.duplicate_name", "Two captures with one name",
        "Two entries of a capture list share a `name`, so the second would overwrite the first one's image and sidecar.",
        "Give every entry of the list its own name.";
    CAPTURE_UNKNOWN_CAMPAIGN = "capture.unknown_campaign", "A campaign shot that names what the content has not",
        "A shot of a campaign (`campaign` in a capture list, `--campaign` on the line) names a campaign map the loaded content does not have, a `faction` that does not play that campaign, or a `hover` or `select` province that is not on that map. The message says which and lists what there is.",
        "Use a campaign map id as `il_cli validate` counts them (`<namespace>:<name>`), a faction of that map's `start`, and province ids as the map file writes them. `--content-root` names the game whose content is loaded.";
    CAPTURE_BAD_LIST = "capture.bad_list", "A capture list or a shot that the schema refuses",
        "The list (`shots.json5`), or a shot given by flags, does not match `docs/schemas/shots.schema.json`. The message carries the schema's own words and the place in the document.",
        "Fix the field the message names; the schema's descriptions say what each field takes.";

    // ------------------------------------------------------------------ play
    PLAY_BAD_REQUEST = "play.bad_request", "A line that is not a request",
        "A line of a play session is not a JSON object: it is not JSON at all, it is a list or a bare value, it is not UTF-8, or it is longer than 1 MiB. The session goes on with the next line.",
        "Send one JSON object per line, `{ \"request\": \"<name>\", … }`, with no line break inside it.";
    PLAY_UNKNOWN_REQUEST = "play.unknown_request", "A request the protocol does not have",
        "The line is an object, but its `request` is missing or names no request of the play protocol.",
        "The requests are in Agent Interface Spec §6.2 and in `docs/schemas/play.schema.json`.";
    PLAY_BAD_FIELD = "play.bad_field", "A request with a field it cannot take",
        "A field of the request is missing, is not one the request has, has the wrong type or is out of range; or a command's `kind` is not a Command. Nothing was changed.",
        "The message names the field and what it takes; `docs/schemas/play.schema.json` has every request's fields.";
    PLAY_NO_SESSION = "play.no_session", "A request before any battle is loaded",
        "Every request but `load` and `quit` acts on a loaded battle, and no `load` has succeeded yet in this session.",
        "Send a `load` first, and read its response: a `load` that failed leaves no battle.";
    PLAY_UNKNOWN_PLAYER = "play.unknown_player", "A player the battle does not have",
        "The request names a player that owns no side of the loaded setup.",
        "The response to `load` lists the setup's players with the sides each owns.";
    PLAY_NOT_YOUR_PLAYER = "play.not_your_player", "A player the engine AI holds",
        "A command or a fair view was asked for a player the engine AI plays: player 255, or one handed over with `ai` at `load`. The agent gives orders and sees only for the players it kept.",
        "Use a player whose `controller` is `agent` in the response to `load`, or load the battle with another `ai`.";
    PLAY_UNKNOWN_SNAPSHOT = "play.unknown_snapshot", "A snapshot this session never took",
        "`restore` names a snapshot, and the session has none of that name: snapshots live in the session that took them and are gone after a `load` or a `restore` of a file.",
        "Take the snapshot first (`snapshot` with that `name`), or restore a file with `path`.";
    PLAY_NO_RESULT = "play.no_result", "A result asked for before the battle ended",
        "`result` returns the battle's result, and there is none until the phase is Ended.",
        "Step until the phase is Ended (`step` with `until: { phase: \"Ended\" }`), then ask again.";
    PLAY_NOT_A_BATTLE = "play.not_a_battle", "A battle's request in a campaign session",
        "`step` and `result` belong to a battle. The session holds a campaign, which advances by `end_turn` and has no result to ask for.",
        "Use `end_turn` to advance the campaign and `observe` to read it; `load` with a `scenario` or a `setup` starts a battle.";
    PLAY_NOT_A_CAMPAIGN = "play.not_a_campaign", "A campaign's request in a battle session",
        "`end_turn` ends a campaign's turn and `resolve` answers a battle a campaign's turn waits for. The session holds a battle, which advances by `step`.",
        "Use `step` for the battle; `load` with a `campaign` starts a campaign.";
    PLAY_BATTLE_OPEN = "play.battle_open", "A campaign's request while its battle is being fought",
        "`resolve` with the mode `Play` opened the battle the turn waits for inside the campaign's session. Until that battle has ended and `result` has applied it, the session answers the battle's requests (`step`, `command`, `observe`, `snapshot`, `restore` by name, `record`, `result`); `end_turn` and `resolve` are refused.",
        "Step the battle to its end (`step` with `until: { phase: \"Ended\" }`) and send `result`: it applies the result and returns to the campaign.";
    PLAY_UNKNOWN_FACTION = "play.unknown_faction", "A faction the campaign does not have",
        "The request names a faction that is none of the loaded campaign's: its map's start block does not list it.",
        "Use a faction from the `factions` the `load` answered with.";
    PLAY_NOT_YOUR_FACTION = "play.not_your_faction", "A faction the engine plays",
        "A command, an `end_turn` or a fair view was asked for a faction the engine plays: one not named in the `load`'s `faction` or `factions`, or the rebels.",
        "Name the faction in `faction` or `factions` when loading the campaign, or observe with `as: \"debug\"` to see everything.";
    PLAY_BATTLE_ENDED = "play.battle_ended", "A command after the battle ended",
        "Nothing moves after the end of a battle, so a command given then has no tick to run in.",
        "Ask for the `result`, or `load` a battle to play another.";

    // ----------------------------------------------------------------- guard
    GUARD_FMT = "guard.fmt", "Code the formatter would rewrite",
        "`cargo fmt --all --check` found a file whose layout differs from what the formatter writes. The workspace keeps one layout so that a diff shows what changed and nothing else.",
        "Run `cargo fmt --all` and keep what it rewrote.";
    GUARD_CLIPPY = "guard.clippy", "A clippy finding, with warnings denied",
        "`cargo clippy --all-targets -- -D warnings` failed. Among its lints are the determinism rules of TDD §18 (no `HashMap` in a simulation crate, no clock, no float arithmetic outside `il_core::scalar`); each finding names its rule in the reason clippy prints.",
        "Read clippy's output above the guard's result: it names the file, the line and the reason. Fix the code; an `allow` needs a comment that says why the rule does not apply there.";
    GUARD_TESTS = "guard.tests", "A failing test",
        "`cargo test` over the profile's packages failed, or the application no longer builds without its developer tooling. The tests are what holds every earlier task's Done when.",
        "Read the test output above the guard's result for the tests that failed, then run one alone: `cargo test -p <package> --test <file> <name>`.";
    GUARD_DEP_RULE = "guard.dep_rule", "A dependency the architecture forbids",
        "A `Cargo.toml` names a crate its package may not depend on (SAD §5.2): a simulation crate reaching for the GPU, the window, the UI, audio, `rand` or a non-simulation engine crate; an engine crate depending on `game_rules`; a presentation crate reading past the simulation's own crates; a tool crate leaving the CPU; a game's rules crate depending on more than the simulation; or a retired scripting crate.",
        "Remove the dependency from the manifest the entry names. What the crate needed from it belongs on the other side of the boundary: the simulation says what happened in Events and its snapshot, and the presentation side reads those.";
    GUARD_DOCS_RULE = "guard.docs_rule", "A simulation change without a docs change",
        "A source file of a simulation crate (`crates/il_core`, `il_data`, `il_ai`, `il_sim_*`, under `src/`) differs from the base commit, and no file under `docs/` does. The docs are the source of truth: a rule that changes in code and not in its spec leaves the next reader with the wrong rule (REQ-VIS-025).",
        "Change the document that describes what you changed, in the same commit (the Simulation Spec for a rule, the TDD for a mechanism). `--base <commit>` names another commit to compare with.";
    GUARD_HASH_GOLDEN = "guard.hash_golden", "A battle whose hashes left their golden",
        "The guard runs the flagship's determinism scenarios and compares each run's `tick,hash` lines with the log committed under `tests/golden/hash_logs/`. They differ from the tick the message names, or there is no log: the simulation's results changed. The set is one for every system: the simulation's arithmetic is the same on each (T4-053), so a battle hashes alike on Windows and on Linux.",
        "If the change was not meant, find it: `il_cli inspect` at the tick the message names shows the state. If it was meant, record the new logs with `il_cli guard --only hash_goldens --bless-hashes \"<reason>\"` (once, on any system), and put `Hash-bless: <reason>` in the commit message. If the first line of the guard names a `maths` other than `1076cd804de2fc58`, nothing in the tree changed: this machine's arithmetic is not IEEE 754's, and `cargo test -p il_core` says so.";
    GUARD_GOLDEN_OTHER_MATHS = "guard.golden_other_maths", "A machine whose trigonometry is not the engine's",
        "The simulation's `sin`, `cos` and `atan2` are the engine's own, computed from operations IEEE 754 fixes to the last bit, so their fingerprint (the `maths` in the guard's first line) is `1076cd804de2fc58` on every machine and a battle hashes alike on each (T4-053). On this machine the fingerprint is another: its processor or its compiler does not follow the standard, and its hashes cannot be held to the goldens. A warning beside whatever the comparison found; it changes no exit code. From T4-051 to T4-053 the code meant a golden set recorded with another C library, when the three functions were the platform's.",
        "Nothing is wrong with the tree. `cargo test -p il_core scalar` shows which function differs; look for a compiler flag that fuses multiplications and additions or relaxes float arithmetic, or a target without IEEE 754 doubles. Hold the goldens on another machine meanwhile.";
    GUARD_BLESS_REASON = "guard.bless_reason", "Hash goldens that moved without a reason",
        "A golden log under `tests/golden/hash_logs/` differs from the base commit, and no commit since carries a `Hash-bless: <reason>` line in its message. The reason is what tells a later reader that the simulation's results were changed on purpose, and why.",
        "Add `Hash-bless: <reason>` as a line of its own to the message of the commit that carries the new logs.";
    GUARD_BANDS = "guard.bands", "A band file whose scripted commands were rejected",
        "The smoke run plays every band file of `tests/scenarios/bands/` for one seed and 200 ticks with no assertion evaluated, to see that each still loads and that the simulation accepts the commands a scripted file gives. One of them had a command rejected. It also plays the flagship's campaign band files (`game/campaign_bands/`) for one seed and six turns: there an engine faction gave itself a command the campaign's rules refused, or a clause about those first turns did not hold.",
        "Run `il_cli bands --seeds 1 --max-ticks 200` and read the file's row, then fix the command in the band file or the change that made the simulation refuse it. For a campaign band file run `il_cli campaign bands --seeds 1 --turns 6`; `il_cli campaign run <map> --turns 6 --json` lists the refused commands under `ai_rejected`.";
    GUARD_ACCEPT = "guard.accept", "A game no longer passes its quick acceptance",
        "`il_cli accept <game> --quick` holds a game to its own `accept.json5`: validation, the asset lints, every scenario's determinism for 200 ticks, the strings, the first capture and the minimums. The guard runs it on the flagship (`game`) and on every folder of `games/` that has an `accept.json5`, with `docs/briefs/<id>.accept.json5` as the brief's minimums where that file exists. A check failed in the game the message names; its diagnostics follow this entry.",
        "Read the entries beside this one, or the report (`target/guard/accept/report.md` for the flagship, `target/guard/accept/<id>/report.md` for a game); `il_cli accept <game> --quick --only <check>` runs one check again.";
    GUARD_BENCH_SLOWER = "guard.bench_slower", "A stage slower than the bench baseline",
        "A stage's mean time is more than 20 % over `benches/baseline.json`. In the guard this is a warning and never changes the exit code: timings mean something only on the machine the baseline was recorded on.",
        "On the target machine, profile the stage the message names (`il_cli bench --strict` fails on it there); on any other machine, read it as a hint.";
}

/// Every code of the engine with its explain entry, sorted by code:
/// `il_data`'s, `il_sim_battle`'s, `il_sim_campaign`'s and this crate's
/// tables.
pub fn all() -> Vec<CodeInfo> {
    let mut out: Vec<CodeInfo> = il_data::codes::ALL
        .iter()
        .chain(il_sim_battle::codes::ALL)
        .chain(il_sim_campaign::codes::ALL)
        .chain(il_assets::codes::ALL)
        .chain(ALL)
        .copied()
        .collect();
    out.sort_by_key(|info| info.code);
    out
}

/// The entry of `code`, if the engine has one.
pub fn lookup(code: &str) -> Option<CodeInfo> {
    all().into_iter().find(|info| info.code.as_str() == code)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The areas of Agent Interface Spec §5.1 that have shipped codes.
    const AREAS: [&str; 18] = [
        "schema", "content", "merge", "mod", "locale", "map", "setup", "command", "asset", "check",
        "cli", "capture", "play", "guard", "app", "scenario", "campaign", "order",
    ];

    #[test]
    fn the_whole_registry_is_unique_well_formed_and_explained() {
        let all = all();
        let mut seen = std::collections::BTreeSet::new();
        for info in &all {
            let code = info.code.as_str();
            assert!(il_data::codes::is_well_formed(code), "{code}");
            assert!(seen.insert(code), "{code} appears in two tables");
            assert!(AREAS.contains(&info.code.area()), "{code}: unknown area");
            assert!(
                !info.title.is_empty() && !info.title.ends_with('.'),
                "{code} title"
            );
            assert!(
                info.explain.len() > 20 && info.explain.ends_with('.'),
                "{code} explain"
            );
            assert!(
                info.hint.len() > 5 && info.hint.ends_with('.'),
                "{code} hint"
            );
        }
        for area in AREAS {
            assert!(
                all.iter().any(|i| i.code.area() == area),
                "no code in {area}"
            );
        }
        for info in ALL {
            assert!(
                [
                    "app", "check", "cli", "capture", "play", "guard", "scenario"
                ]
                .contains(&info.code.area()),
                "{}",
                info.code
            );
        }
        assert!(
            all.windows(2).all(|w| w[0].code < w[1].code),
            "sorted by code"
        );
        assert_eq!(lookup("cli.usage").map(|i| i.code), Some(USAGE));
        assert!(lookup("cli.nope").is_none());
    }
}
