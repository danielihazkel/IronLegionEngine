//! `il_cli accept` with the captures drawn (T4-050, Agent Interface Spec
//! §10). `il_cli` has no renderer: its capture check starts `il_app shot
//! --list`, so the runs that draw live here, where the application is
//! built. A freshly scaffolded game is accepted in full; the flagship
//! passes the quick checks; each broken game under `tests/games/` fails on
//! exactly its check with every other check run, the captures included;
//! and a machine without an adapter is exit code 3, or a skipped row with
//! `--allow-no-adapter`.
//!
//! Everything is drawn on the software adapter (WARP on Windows, lavapipe
//! on Linux), so the tests run wherever the shot tests do.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use il_cli::accept::{AcceptOptions, accept};
use il_cli::output::{ExitClass, Outcome};
use serde_json::Value;

const REPORT_SCHEMA: &str = include_str!("../../../docs/schemas/accept-report.schema.json");

/// The workspace root as a plain absolute path: `game/accept.json5` names
/// `../tests/scenarios`, which a canonical (verbatim) Windows path cannot
/// hold.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/il_app lies two levels under the workspace root")
        .to_path_buf()
}

/// A fresh folder under the test's own temporary directory.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("accept")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// A scaffold of the game `broken` (namespace `bk`, which the corpus under
/// `tests/games/` is written for), made once and copied for each test.
fn scaffold_into(game: &Path) {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    let base = BASE.get_or_init(|| {
        let dir = scratch("base").join("broken");
        let opts = il_cli::newgame::NewGameOptions {
            id: "broken".to_string(),
            namespace: Some("bk".to_string()),
            out: Some(dir.clone()),
        };
        il_cli::newgame::new_game(&opts, &mut Vec::new()).expect("the scaffold is written");
        dir
    });
    copy_tree(base, game);
}

/// A scaffold of the game `broken` with the campaign `new campaign` adds
/// (T5-074), which the corpus under `tests/games/campaigns/` is written
/// for; made once and copied for each test.
fn scaffold_with_a_campaign_into(game: &Path) {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    let base = BASE.get_or_init(|| {
        let dir = scratch("campaign_base").join("broken");
        let opts = il_cli::newgame::NewGameOptions {
            id: "broken".to_string(),
            namespace: Some("bk".to_string()),
            out: Some(dir.clone()),
        };
        il_cli::newgame::new_game(&opts, &mut Vec::new()).expect("the scaffold is written");
        let opts = il_cli::newcampaign::NewCampaignOptions {
            game: dir.clone(),
            factions: Vec::new(),
        };
        let made = il_cli::newcampaign::new_campaign(&opts, &mut Vec::new())
            .expect("the campaign is written");
        assert_eq!(made.class, ExitClass::Ok, "{}", made.data);
        assert_eq!(made.data["todo"], serde_json::json!([]));
        dir
    });
    copy_tree(base, game);
}

/// The options every run here shares: this build's application, the
/// software adapter, the report under `out`.
fn options(game: &Path, out: &Path) -> AcceptOptions {
    let mut opts = AcceptOptions::new(game);
    opts.out = Some(out.to_path_buf());
    opts.app = Some(PathBuf::from(env!("CARGO_BIN_EXE_il_app")));
    opts.adapter = Some("software".to_string());
    opts
}

/// Runs the acceptance; the report is checked against its schema.
fn run(opts: &AcceptOptions) -> (Outcome, String) {
    let mut text = Vec::new();
    let outcome = accept(opts, &mut text).expect("accept runs");
    let text = String::from_utf8(text).unwrap();
    let problems = il_data::schema::validate_free(REPORT_SCHEMA, &outcome.data);
    assert!(problems.is_empty(), "{problems:?}\n{text}");
    (outcome, text)
}

fn rows_with<'a>(report: &'a Value, status: &str) -> Vec<&'a str> {
    report["checks"]
        .as_array()
        .expect("a report has checks")
        .iter()
        .filter(|r| r["status"] == status)
        .map(|r| r["id"].as_str().unwrap())
        .collect()
}

fn row<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

/// T4-050's Done when: a freshly scaffolded game passes, in full: every
/// check run, the band over its fifty seeds, both captures drawn and
/// checked.
#[test]
fn a_freshly_scaffolded_game_is_accepted_in_full() {
    let dir = scratch("fresh");
    let game = dir.join("broken");
    scaffold_into(&game);
    let out = dir.join("report");
    let (outcome, text) = run(&options(&game, &out));
    assert_eq!(outcome.class, ExitClass::Ok, "{text}");
    assert!(outcome.diagnostics.is_empty(), "{text}");
    let report = &outcome.data;
    assert_eq!(report["passed"], true);
    assert_eq!(report["quick"], false);
    assert_eq!(report["partial"], false);
    // A scaffold has no campaign: every check but those five ran.
    let without_a_campaign: Vec<&str> = il_cli::accept::CHECKS[..15]
        .iter()
        .copied()
        .filter(|c| !il_cli::accept::CAMPAIGN_CHECKS.contains(c))
        .collect();
    assert_eq!(rows_with(report, "pass"), without_a_campaign);
    assert_eq!(
        rows_with(report, "skipped"),
        il_cli::accept::CAMPAIGN_CHECKS
    );
    assert_eq!(row(report, "bands")["counts"]["seeds"], 50);
    assert_eq!(row(report, "bands")["counts"]["held"], 1);
    let captures = row(report, "captures");
    assert_eq!(captures["counts"]["shots"], 2);
    assert_eq!(captures["counts"]["drawn"], 2);
    assert!(captures["note"].is_null());
    for name in ["field.png", "field.json", "armies.png", "armies.json"] {
        assert!(out.join("shots").join(name).is_file(), "{name}");
    }
    // The capture check's own detail holds what the application said.
    let detail: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("captures.json")).unwrap()).unwrap();
    assert_eq!(detail["exit_code"], 0);
    assert_eq!(detail["envelope"]["data"]["adapter"]["kind"], "software");
    // The scaffold's one application script was played to its last step
    // (T4-031): the battle begun from the menu, drawn at first contact with
    // its panels, its widget tree written, the result screen reached.
    let scripts = row(report, "app_scripts");
    assert_eq!(scripts["counts"]["scripts"], 1);
    assert_eq!(scripts["counts"]["passed"], 1);
    assert!(scripts["counts"]["steps"].as_u64() >= Some(10));
    let played = out.join("app_scripts/first_battle");
    for name in [
        "first_contact.png",
        "first_contact.json",
        "first_contact.tree.json",
        "result.png",
    ] {
        assert!(played.join(name).is_file(), "{name}");
    }
    let detail: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("app_scripts.json")).unwrap())
            .unwrap();
    assert_eq!(detail["scripts"][0]["exit_code"], 0);
    assert_eq!(
        detail["scripts"][0]["envelope"]["data"]["state"],
        "main_menu"
    );
    assert!(text.trim_end().ends_with(": accepted"), "{text}");
    let summary = std::fs::read_to_string(out.join("report.md")).unwrap();
    assert!(summary.contains("**Accepted.** Every check that ran passed."));
    assert!(!summary.contains("quick run") && !summary.contains("--skip"));
}

/// A stand-in for `cargo` that takes two seconds and succeeds: the build
/// of a known duration that T5-088's test needs. The real one would write
/// over the application the other tests here are running.
fn slow_cargo(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        let path = dir.join("slow_cargo.cmd");
        std::fs::write(&path, "@ping -n 3 127.0.0.1 > nul\r\n@exit /b 0\r\n").unwrap();
        path
    } else {
        let path = dir.join("slow_cargo.sh");
        std::fs::write(&path, "#!/bin/sh\nsleep 2\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }
}

/// The seconds a line of the text report ends with: `… (12.3 s)`.
fn seconds_of(text: &str, id: &str) -> f64 {
    let line = text
        .lines()
        .find(|l| l.split_whitespace().next() == Some(id))
        .unwrap_or_else(|| panic!("no line `{id}` in:\n{text}"));
    let open = line.rfind('(').expect("a time in brackets");
    line[open + 1..]
        .trim_end_matches(" s)")
        .parse()
        .unwrap_or_else(|e| panic!("{line}: {e}"))
}

/// T5-088's Done when: where acceptance has to build the application, the
/// build has a line of its own with the time it took, and none of that time
/// is the time of the check that asked for it. The build here is a stand-in
/// that takes two seconds; the application it "builds" is this build's own,
/// found beside the test.
#[test]
fn the_build_has_a_line_of_its_own_and_is_no_part_of_a_checks_time() {
    let dir = scratch("build_line");
    let game = dir.join("broken");
    scaffold_into(&game);
    let mut opts = options(&game, &dir.join("report"));
    opts.app = None;
    opts.cargo = Some(slow_cargo(&dir));
    opts.quick = true;
    opts.only = vec!["captures".to_string(), "app_scripts".to_string()];
    let started = std::time::Instant::now();
    let (outcome, text) = run(&opts);
    let whole = started.elapsed().as_secs_f64();
    assert_eq!(outcome.class, ExitClass::Ok, "{text}");
    // One build for the run, before the first check that draws.
    let lines: Vec<&str> = text.lines().map(str::trim_start).collect();
    assert_eq!(
        lines.iter().filter(|l| l.starts_with("build ")).count(),
        1,
        "{text}"
    );
    let at = |id: &str| lines.iter().position(|l| l.starts_with(id)).unwrap();
    assert!(at("build ") < at("captures "), "{text}");
    assert!(
        lines[at("build ")].contains("cargo build -p il_app"),
        "{text}"
    );
    let build = seconds_of(&text, "build");
    let captures = seconds_of(&text, "captures");
    let scripts = seconds_of(&text, "app_scripts");
    assert!(build >= 1.9, "the stand-in takes two seconds: {text}");
    // The captures' time holds none of the build's: together with the
    // scripts they fit in the run, which they would not with the build
    // counted twice.
    assert!(
        build + captures + scripts <= whole + 0.3,
        "{build} + {captures} + {scripts} against {whole}:\n{text}"
    );
    assert!(captures < 60.0, "one capture of a scaffold: {text}");
    // The report holds no time, so a second run writes the same one; the
    // build is not a check and has no row.
    assert!(
        outcome.data["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["id"] != "build")
    );
}

/// What every push runs through the guard: the flagship's quick checks,
/// the first capture of its list drawn.
#[test]
fn the_flagship_passes_the_quick_checks_with_a_capture_drawn() {
    let out = scratch("flagship");
    let mut opts = options(&root().join("game"), &out);
    opts.quick = true;
    let (outcome, text) = run(&opts);
    assert_eq!(outcome.class, ExitClass::Ok, "{text}");
    let report = &outcome.data;
    assert_eq!(report["id"], "rome");
    assert_eq!(report["partial"], false);
    // The flagship has a campaign (T5-073): its five rows run too.
    assert_eq!(rows_with(report, "pass"), il_cli::accept::CHECKS[..15]);
    let captures = row(report, "captures");
    assert_eq!(captures["counts"]["asked"], 1);
    assert_eq!(captures["counts"]["drawn"], 1);
    assert!(captures["counts"]["shots"].as_u64() >= Some(3));
    assert!(
        captures["note"]
            .as_str()
            .unwrap()
            .contains("the first capture")
    );
    // The flagship keeps its scripts with the engine's tests
    // (`tests/app_scripts/`): its own folder holds none.
    assert_eq!(row(report, "app_scripts")["counts"]["scripts"], 0);
    assert!(text.contains("the quick checks pass"), "{text}");
}

/// T5-074's Done when: `il_cli new campaign` on a fresh `il_cli new game`
/// yields a game that is accepted in full with no edit: every check run,
/// the five of the campaign among them, its capture drawn and the campaign
/// played through the application by its script.
#[test]
fn a_scaffold_given_a_campaign_is_accepted_in_full() {
    let dir = scratch("campaign");
    let game = dir.join("broken");
    scaffold_with_a_campaign_into(&game);
    let out = dir.join("report");
    let (outcome, text) = run(&options(&game, &out));
    assert_eq!(outcome.class, ExitClass::Ok, "{text}");
    assert!(outcome.diagnostics.is_empty(), "{text}");
    let report = &outcome.data;
    assert_eq!(report["passed"], true);
    assert_eq!(report["quick"], false);
    assert_eq!(report["partial"], false);
    assert_eq!(rows_with(report, "pass"), il_cli::accept::CHECKS[..15]);
    assert!(text.ends_with(": accepted\n"), "{text}");
    assert_eq!(row(report, "captures")["counts"]["shots"], 3);
    assert_eq!(row(report, "app_scripts")["counts"]["scripts"], 2);
    assert_eq!(row(report, "campaign_map")["counts"]["scripts"], 1);
    assert_eq!(row(report, "campaign_determinism")["counts"]["turns"], 50);
    assert_eq!(row(report, "campaign_ai")["counts"]["refused"], 0);
    assert_eq!(row(report, "campaign_battle")["counts"]["ways"], 3);
    assert_eq!(row(report, "campaign_bands")["counts"]["not_held"], 0);
    assert_eq!(row(report, "minimums")["counts"]["has_provinces"], 6);
    assert_eq!(row(report, "minimums")["counts"]["has_music_tracks"], 1);
    // The campaign's capture and what its script left.
    assert!(out.join("shots/campaign.png").is_file());
    assert!(
        out.join("app_scripts/first_campaign/next_turn.tree.json")
            .is_file()
    );
}

/// The corpus of `tests/games/`, every check run: each game fails on its
/// own check and on no other, and nothing is skipped. The broken campaigns
/// of `tests/games/campaigns/` are laid over a scaffold with a campaign.
#[test]
fn each_broken_game_fails_on_exactly_its_check_with_the_captures_drawn() {
    let corpus = [
        (
            "missing_locale_key",
            "strings",
            "check.missing_string",
            false,
        ),
        ("failing_band", "bands", "check.band_not_held", true),
        ("unknown_map", "scenarios", "setup.unknown_content", false),
        ("failing_lint", "assets", "asset.low_contrast", false),
        ("too_few_units", "minimums", "check.minimum_unmet", false),
        (
            "campaigns/stale_map",
            "campaign_map",
            "check.campaign_map_stale",
            false,
        ),
        (
            "campaigns/no_battle",
            "campaign_battle",
            "check.campaign_no_battle",
            false,
        ),
        (
            "campaigns/failing_band",
            "campaign_bands",
            "check.band_not_held",
            true,
        ),
        (
            "campaigns/too_few_provinces",
            "minimums",
            "check.minimum_unmet",
            false,
        ),
    ];
    for (name, check, code, full) in corpus {
        let with_a_campaign = name.starts_with("campaigns/");
        let dir = scratch(&name.replace('/', "_"));
        let game = dir.join("broken");
        if with_a_campaign {
            scaffold_with_a_campaign_into(&game);
        } else {
            scaffold_into(&game);
        }
        copy_tree(&root().join("tests/games").join(name), &game);
        let mut opts = options(&game, &dir.join("report"));
        opts.quick = !full;
        let (outcome, text) = run(&opts);
        assert_eq!(outcome.class, ExitClass::GameFault, "{name}\n{text}");
        let report = &outcome.data;
        assert_eq!(rows_with(report, "fail"), vec![check], "{name}\n{text}");
        // Nothing is skipped but the campaign's rows of a game with none.
        let skipped: &[&str] = if with_a_campaign {
            &[]
        } else {
            &il_cli::accept::CAMPAIGN_CHECKS
        };
        assert_eq!(rows_with(report, "skipped"), skipped, "{name}\n{text}");
        assert_eq!(report["partial"], false, "{name}");
        assert!(
            outcome.diagnostics.iter().any(|d| d.code == code),
            "{name}: {:?}",
            outcome.diagnostics
        );
        assert_eq!(row(report, "captures")["status"], "pass", "{name}");
    }
}

/// PRD R-10: a machine without an adapter cannot draw. That is the
/// machine's shortfall, not the game's: exit code 3, unless the caller
/// allows it, and then the row says that nothing was drawn. A game that
/// also fails a check of its own is still exit code 1.
#[test]
fn without_an_adapter_the_captures_are_exit_code_3_or_a_skipped_row() {
    let dir = scratch("hidden");
    let game = dir.join("broken");
    scaffold_into(&game);
    let out = dir.join("report");
    let hidden = |game: &Path| {
        let mut opts = options(game, &out);
        opts.quick = true;
        opts.only = vec![
            "captures".to_string(),
            "app_scripts".to_string(),
            "minimums".to_string(),
        ];
        opts.app_env = vec![("IL_HIDE_ADAPTERS".to_string(), "all".to_string())];
        opts
    };
    let (outcome, text) = run(&hidden(&game));
    assert_eq!(outcome.class, ExitClass::CapabilityMissing, "{text}");
    assert_eq!(
        rows_with(&outcome.data, "fail"),
        vec!["captures", "app_scripts"]
    );
    assert_eq!(outcome.diagnostics[0].code, "cli.capability_missing");
    assert!(!out.join("shots").exists(), "nothing is drawn");

    let mut allowed = hidden(&game);
    allowed.allow_no_adapter = true;
    let (outcome, text) = run(&allowed);
    assert_eq!(outcome.class, ExitClass::Ok, "{text}");
    assert_eq!(outcome.data["passed"], true);
    let captures = row(&outcome.data, "captures");
    assert_eq!(captures["status"], "skipped");
    assert!(
        captures["note"]
            .as_str()
            .unwrap()
            .contains("no graphics adapter"),
        "{captures}"
    );
    let scripts = row(&outcome.data, "app_scripts");
    assert_eq!(scripts["status"], "skipped");
    assert!(
        scripts["note"]
            .as_str()
            .unwrap()
            .contains("no graphics adapter"),
        "{scripts}"
    );
    // No picture to point at: the evidence is what the application said.
    assert!(
        captures["evidence"]
            .as_str()
            .unwrap()
            .ends_with("captures.json"),
        "{captures}"
    );

    // The game's own fault outranks the machine's.
    copy_tree(&root().join("tests/games/too_few_units"), &game);
    let (outcome, text) = run(&hidden(&game));
    assert_eq!(outcome.class, ExitClass::GameFault, "{text}");
    assert_eq!(
        rows_with(&outcome.data, "fail"),
        vec!["captures", "app_scripts", "minimums"]
    );
}
