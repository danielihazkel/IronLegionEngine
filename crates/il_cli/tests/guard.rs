//! `il_cli guard` (T4-051, Agent Interface Spec §9): each rule the guard
//! holds is broken once, in a scratch copy, and the step that owns the rule
//! must fail and name the thing broken.
//!
//! - a simulation crate that depends on `il_render` (`dep_rules`);
//! - a simulation source changed with no change under `docs/` (`docs_rule`);
//! - a combat constant changed with the goldens as they were
//!   (`hash_goldens`);
//! - a `HashMap` in a simulation crate (`clippy`; ignored at push time,
//!   since it builds a scratch workspace from nothing: `cargo test -p il_cli
//!   --test guard -- --ignored`).
//!
//! And around them: goldens recorded without a reason are refused, goldens
//! that moved in a commit with no `Hash-bless:` line are found, and the
//! skirmish still hashes to the committed golden, on every system.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use il_cli::guard::{self, GOLDENS, Golden};
use serde_json::Value;

const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");

fn root() -> PathBuf {
    // Not `canonicalize`: a verbatim path on Windows cannot hold the `..`
    // the tools join onto it.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/il_cli lies two levels under the workspace root")
        .to_path_buf()
}

/// A folder under `target/` for one test, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = root().join("target/il_cli_test/guard").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a file in a folder")).unwrap();
    std::fs::write(path, text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

fn copy_file(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().expect("a file in a folder")).unwrap();
    std::fs::copy(from, to).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap_or_else(|e| panic!("{}: {e}", from.display())) {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// `il_cli guard <args> --json` in `dir`, as a process.
fn guard_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(dir)
        .arg("guard")
        .args(args)
        .arg("--json")
        // The scratch workspace builds into its own folder.
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .expect("il_cli runs")
}

/// The envelope of a guard run that must exit with `exit`, checked against
/// the output schema.
fn envelope(dir: &Path, args: &[&str], exit: i32) -> Value {
    let out = guard_in(dir, args);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(exit),
        "guard {args:?}\n{stdout}\n{stderr}"
    );
    let value: Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("guard {args:?}: {e}\n{stdout}"));
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "guard {args:?}: {problems:?}");
    assert_eq!(value["command"], "guard");
    value
}

fn step<'a>(e: &'a Value, id: &str) -> &'a Value {
    e["data"]["steps"]
        .as_array()
        .expect("a guard result has steps")
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("no step {id}"))
}

fn codes(e: &Value) -> Vec<&str> {
    e["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect()
}

/// The manifests of the workspace, laid out as they are, under `to`.
fn copy_manifests(to: &Path) {
    let root = root();
    for path in il_cli::deprules::every_manifest_path(&root) {
        let rel = path.strip_prefix(&root).expect("under the root");
        copy_file(&path, &to.join(rel));
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=guard",
            "-c",
            "user.email=guard@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A scratch repository with a workspace root, a simulation crate, a tool
/// crate, a doc and a golden, committed on `main`.
fn repository(name: &str) -> PathBuf {
    let dir = scratch(name);
    write(&dir.join("Cargo.toml"), "[workspace]\nmembers = []\n");
    write(
        &dir.join("crates/il_sim_battle/src/combat.rs"),
        "// melee\n",
    );
    write(
        &dir.join("crates/il_sim_battle/tests/morale.rs"),
        "// a test\n",
    );
    write(&dir.join("crates/il_cli/src/cli.rs"), "// the tool\n");
    write(&dir.join("docs/05-simulation-spec.md"), "# Simulation\n");
    write(
        &dir.join("tests/golden/hash_logs/idle_1000.txt"),
        "1000,00000000000000aa\n",
    );
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "T0-000: the base"]);
    dir
}

#[test]
fn a_sim_crate_that_depends_on_the_renderer_fails_the_dependency_rules() {
    let dir = scratch("dep_rule");
    copy_manifests(&dir);
    // As they are, the manifests keep every rule.
    let e = envelope(&dir, &["--only", "dep_rules"], 0);
    assert_eq!(step(&e, "dep_rules")["status"], "pass");
    assert_eq!(e["data"]["passed"], true);

    let core = dir.join("crates/il_core/Cargo.toml");
    let mut text = std::fs::read_to_string(&core).unwrap();
    text.push_str("\n[dependencies.il_render]\npath = \"../il_render\"\n");
    write(&core, &text);

    let e = envelope(&dir, &["--only", "dep_rules"], 1);
    assert_eq!(codes(&e), ["guard.dep_rule"]);
    let d = &e["diagnostics"][0];
    assert_eq!(d["file"], "crates/il_core/Cargo.toml");
    let message = d["message"].as_str().unwrap();
    assert!(
        message.contains("il_core depends on il_render"),
        "{message}"
    );
    assert_eq!(step(&e, "dep_rules")["status"], "fail");
    assert_eq!(e["data"]["passed"], false);
    // Every other step was left out, and says so.
    for other in guard::STEPS.iter().filter(|s| **s != "dep_rules") {
        assert_eq!(step(&e, other)["status"], "skipped", "{other}");
    }
    // The result is also on disk, the envelope's data.
    let written = std::fs::read_to_string(dir.join("target/guard/report.json")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&written).unwrap(), e["data"]);
}

#[test]
fn a_sim_change_without_a_docs_change_fails_the_docs_rule() {
    let dir = repository("docs_rule");
    let only = ["--only", "docs_rule"];
    let sim = dir.join("crates/il_sim_battle/src/combat.rs");

    // Nothing changed against the commit: the rule holds.
    let e = envelope(&dir, &[&only[..], &["--base", "HEAD"]].concat(), 0);
    assert_eq!(step(&e, "docs_rule")["status"], "pass");

    // A change to a test of the simulation crate, or to a tool, asks for
    // no document.
    write(
        &dir.join("crates/il_sim_battle/tests/morale.rs"),
        "// another test\n",
    );
    write(
        &dir.join("crates/il_cli/src/cli.rs"),
        "// the tool, changed\n",
    );
    envelope(&dir, &[&only[..], &["--base", "HEAD"]].concat(), 0);

    // The simulation's source changed in the working tree: refused.
    write(&sim, "// melee, harder\n");
    let e = envelope(&dir, &[&only[..], &["--base", "HEAD"]].concat(), 1);
    assert_eq!(codes(&e), ["guard.docs_rule"]);
    let d = &e["diagnostics"][0];
    assert_eq!(d["file"], "crates/il_sim_battle/src/combat.rs");
    assert!(d["message"].as_str().unwrap().contains("docs/"), "{d}");
    assert!(d["hint"].as_str().unwrap().contains("--base"), "{d}");

    // Committed on `main`, with no base named: the commit is compared with
    // the one before it, and is refused as well.
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "T9-001: harder melee"]);
    let e = envelope(&dir, &only, 1);
    assert_eq!(codes(&e), ["guard.docs_rule"]);
    let base = e["data"]["base"].as_str().expect("the base is reported");
    assert_eq!(base.len(), 40, "{base}");

    // A new source file nobody added yet counts too.
    write(&dir.join("crates/il_sim_battle/src/charge.rs"), "// new\n");
    let e = envelope(&dir, &only, 1);
    assert_eq!(codes(&e), ["guard.docs_rule", "guard.docs_rule"]);

    // The spec says what changed: the rule holds.
    write(
        &dir.join("docs/05-simulation-spec.md"),
        "# Simulation\n\nMelee is harder.\n",
    );
    let e = envelope(&dir, &only, 0);
    assert!(codes(&e).is_empty());
    assert_eq!(step(&e, "docs_rule")["status"], "pass");
}

#[test]
fn goldens_that_moved_need_a_reason_in_a_commit_message() {
    let dir = repository("bless_reason");
    let golden = dir.join("tests/golden/hash_logs/idle_1000.txt");
    write(&golden, "1000,00000000000000bb\n");
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "T9-002: quicker spears"]);
    let changed = guard::changes(&dir, None).expect("git answers");
    assert_eq!(changed.committed, ["tests/golden/hash_logs/idle_1000.txt"]);
    assert!(guard::bless_reason_missing(
        &changed.committed,
        &changed.messages
    ));

    // The same commit with its reason.
    git(
        &dir,
        &[
            "commit",
            "-q",
            "--amend",
            "-m",
            "T9-002: quicker spears",
            "-m",
            "Hash-bless: spears strike every 30 ticks (SIM-CMB-004)",
        ],
    );
    let changed = guard::changes(&dir, None).expect("git answers");
    assert!(!guard::bless_reason_missing(
        &changed.committed,
        &changed.messages
    ));

    // A golden changed and not committed yet is not asked for a reason:
    // the commit that carries it is.
    write(&golden, "1000,00000000000000cc\n");
    let changed = guard::changes(&dir, Some("HEAD")).expect("git answers");
    assert_eq!(changed.files, ["tests/golden/hash_logs/idle_1000.txt"]);
    assert!(changed.committed.is_empty());
    assert!(!guard::bless_reason_missing(
        &changed.committed,
        &changed.messages
    ));
}

#[test]
fn the_invocation_is_refused_as_such() {
    let dir = scratch("invocation");
    write(&dir.join("Cargo.toml"), "[workspace]\nmembers = []\n");
    // Goldens are recorded with a reason, by the full step.
    for line in [
        &["--only", "hash_goldens", "--bless-hashes", " "][..],
        &["--quick", "--bless-hashes", "faster spears"],
        &["--only", "fmt", "--bless-hashes", "faster spears"],
    ] {
        let e = envelope(&dir, line, 2);
        assert_eq!(codes(&e), ["cli.bad_argument"], "{line:?}");
        assert!(e["data"].is_null());
    }
    assert!(
        !dir.join("tests/golden").exists(),
        "a refused bless wrote nothing"
    );
    // A step and a profile the guard does not have.
    let e = envelope(&dir, &["--only", "hash_golden"], 2);
    assert_eq!(codes(&e), ["cli.bad_argument"]);
    let message = e["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("did you mean hash_goldens?"), "{message}");
    let e = envelope(&dir, &["--profile", "gpu"], 2);
    assert_eq!(codes(&e), ["cli.bad_argument"]);
    // And a folder that is no workspace root.
    let nowhere = scratch("nowhere");
    let e = envelope(&nowhere, &["--only", "dep_rules"], 2);
    assert_eq!(codes(&e), ["cli.not_found"]);
}

fn skirmish() -> Golden {
    *GOLDENS
        .iter()
        .find(|g| g.name == "ai_skirmish_300")
        .expect("the skirmish is a golden")
}

/// The committed golden is what the skirmish hashes to today, on one
/// thread and on eight, on every system: CI runs this on Windows and on
/// Linux against the one set (T4-053; until then a set a system, and a
/// machine with another C library could only warn, PRD OQ-12).
#[test]
fn the_skirmish_keeps_its_golden() {
    let root = root();
    let kept = scratch("golden_kept");
    let dir = guard::golden_dir(&root);
    let (blessed, found) =
        guard::hash_goldens(&root, &root.join("game"), &[skirmish()], None, &dir, &kept);
    assert_eq!(blessed, 0);
    assert!(found.is_empty(), "{found:#?}");
    assert_eq!(
        guard::maths(),
        format!("{:016x}", il_core::scalar::MATHS_FINGERPRINT)
    );
    let log = std::fs::read_to_string(kept.join("ai_skirmish_300.hashlog")).unwrap();
    assert_eq!(log.lines().count(), 15);
    assert_eq!(
        std::fs::read_to_string(kept.join("maths.txt"))
            .unwrap()
            .trim(),
        guard::maths()
    );
}

/// The campaign's golden is what the flagship's campaign hashes to today,
/// played twice, on every system (T5-027): twenty turns, a line a turn.
#[test]
fn the_campaign_keeps_its_golden() {
    let root = root();
    let kept = scratch("campaign_kept");
    let dir = guard::golden_dir(&root);
    let campaign = *GOLDENS
        .iter()
        .find(|g| g.kind == guard::GoldenKind::Campaign)
        .expect("a campaign is a golden");
    assert_eq!(
        (campaign.unit(), campaign.ticks, campaign.every),
        ("turn", 20, 1)
    );
    assert!(campaign.source(&root, &root.join("game")).is_file());
    let (blessed, found) =
        guard::hash_goldens(&root, &root.join("game"), &[campaign], None, &dir, &kept);
    assert_eq!(blessed, 0);
    assert!(found.is_empty(), "{found:#?}");
    let log = std::fs::read_to_string(kept.join("campaign_mediterranean.hashlog")).unwrap();
    assert_eq!(log.lines().count(), 20);
    // A golden of another campaign's hashes is refused by its turn.
    let other = scratch("campaign_other");
    std::fs::write(
        other.join("campaign_mediterranean.txt"),
        log.replacen("\n2,", "\n2,0", 1),
    )
    .unwrap();
    let (_, found) =
        guard::hash_goldens(&root, &root.join("game"), &[campaign], None, &other, &kept);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].code, "guard.hash_golden");
    assert!(
        found[0].message.contains("from turn 2 on"),
        "{}",
        found[0].message
    );
}

/// The golden set under `tests/golden/hash_logs/` is whole: one log a
/// golden, each with a line every `every` ticks or turns, nothing else but
/// the list of blessings, whose last row names the fingerprint every
/// machine has.
#[test]
fn the_committed_set_is_whole() {
    let dir = guard::golden_dir(&root());
    for golden in GOLDENS {
        let file = dir.join(format!("{}.txt", golden.name));
        let text =
            std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let ticks: Vec<u32> = text
            .lines()
            .map(|l| l.split(',').next().unwrap().parse().expect("a tick"))
            .collect();
        let want: Vec<u32> = (1..=golden.ticks / golden.every)
            .map(|k| k * golden.every)
            .collect();
        assert_eq!(ticks, want, "{}", file.display());
    }
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut want: Vec<String> = GOLDENS.iter().map(|g| format!("{}.txt", g.name)).collect();
    want.push("blessings.md".to_string());
    want.sort();
    assert_eq!(names, want, "a set a system went with T4-053");
    let list = std::fs::read_to_string(dir.join("blessings.md")).unwrap();
    let row = list.lines().last().unwrap();
    assert!(
        row.contains(&format!("{:016x}", il_core::scalar::MATHS_FINGERPRINT)),
        "{row}"
    );
}

/// A golden set recorded from the flagship as it is, then the flagship with
/// one combat constant changed: the step fails, names the scenario, the
/// set and the first tick that differs, and says how results that were
/// meant to change are recorded. The set is the test's own.
#[test]
fn a_changed_combat_constant_fails_the_hash_goldens() {
    let root = root();
    let set = scratch("combat_constant_set");
    let kept = scratch("combat_constant_logs");
    let golden = [skirmish()];

    // A bless writes the log and a row of the list.
    let (blessed, found) = guard::hash_goldens(
        &root,
        &root.join("game"),
        &golden,
        Some("the test's own set"),
        &set,
        &kept,
    );
    assert_eq!(blessed, 1);
    assert!(found.is_empty(), "{found:#?}");
    assert!(!set.join("maths.txt").exists());
    let list = std::fs::read_to_string(set.join("blessings.md")).unwrap();
    let row = list.lines().last().unwrap();
    assert!(row.contains(guard::system()), "{row}");
    assert!(row.contains(&guard::maths()), "{row}");
    assert!(row.ends_with("| 1 | the test's own set |"), "{row}");

    // Unchanged, the flagship keeps the set.
    let (blessed, found) =
        guard::hash_goldens(&root, &root.join("game"), &golden, None, &set, &kept);
    assert_eq!(blessed, 0);
    assert!(found.is_empty(), "{found:#?}");

    let game = scratch("combat_constant");
    for part in ["content", "assets", "locale"] {
        copy_tree(&root.join("game").join(part), &game.join(part));
    }
    copy_file(&root.join("game/mod.json5"), &game.join("mod.json5"));
    let combat = game.join("content/rules/combat.json5");
    let text = std::fs::read_to_string(&combat).unwrap();
    assert_eq!(text.matches("base_hit: 0.5,").count(), 1, "{text}");
    write(&combat, &text.replace("base_hit: 0.5,", "base_hit: 0.6,"));

    let (_, found) = guard::hash_goldens(&root, &game, &golden, None, &set, &kept);
    assert_eq!(found.len(), 1, "{found:#?}");
    let d = &found[0];
    assert_eq!(d.code, "guard.hash_golden");
    assert_eq!(d.severity, "error");
    assert!(d.message.contains("ai_skirmish_300"), "{}", d.message);
    assert!(d.message.contains("the golden from tick "), "{}", d.message);
    assert!(d.message.contains("--bless-hashes"), "{}", d.message);
    let file = d.file.as_deref().expect("the golden is named");
    assert!(file.ends_with("/ai_skirmish_300.txt"), "{file}");
}

/// The slow one: a scratch workspace of `il_core` alone, with a `HashMap`
/// and a call of the platform's sine seeded into it, built and linted from nothing (a minute or two). Run
/// by hand and in the nightly: `cargo test -p il_cli --test guard --
/// --ignored`.
#[test]
#[ignore = "builds a scratch workspace from nothing; run with --ignored"]
fn a_hashmap_in_a_sim_crate_fails_clippy() {
    let root = root();
    let dir = scratch("clippy");
    let mut manifest: toml::Table = std::fs::read_to_string(root.join("Cargo.toml"))
        .unwrap()
        .parse()
        .expect("the root manifest parses");
    let workspace = manifest["workspace"]
        .as_table_mut()
        .expect("a workspace table");
    workspace.insert(
        "members".to_string(),
        toml::Value::Array(vec![toml::Value::String("crates/il_core".to_string())]),
    );
    workspace.remove("default-members");
    workspace.remove("exclude");
    write(
        &dir.join("Cargo.toml"),
        &toml::to_string(&manifest).expect("the manifest writes"),
    );
    for file in ["Cargo.lock", "clippy.toml", "rust-toolchain.toml"] {
        if root.join(file).is_file() {
            copy_file(&root.join(file), &dir.join(file));
        }
    }
    copy_tree(&root.join("crates/il_core"), &dir.join("crates/il_core"));
    let lib = dir.join("crates/il_core/src/lib.rs");
    let mut text = std::fs::read_to_string(&lib).unwrap();
    text.push_str(
        "\n/// Seeded by the guard's test.\npub fn seeded() -> std::collections::HashMap<u32, u32> {\n    std::collections::HashMap::new()\n}\n",
    );
    // And a call into the platform's maths library (T4-053).
    text.push_str(
        "\n/// Seeded by the guard's test.\npub fn seeded_sine(x: f32) -> f32 {\n    x.sin()\n}\n",
    );
    write(&lib, &text);

    let out = guard_in(&dir, &["--only", "clippy"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    let e: Value = serde_json::from_str(&stdout).expect("an envelope");
    assert_eq!(codes(&e), ["guard.clippy"]);
    // Clippy's own words name the rule.
    assert!(stderr.contains("SIM-DET-003"), "{stderr}");
    assert!(stderr.contains("std::collections::HashMap"), "{stderr}");
    assert!(stderr.contains("`f32::sin`"), "{stderr}");
    assert!(stderr.contains("T4-053"), "{stderr}");
}

/// Every game of the repository is held, not the flagship alone (decided
/// 2026-12-09 for the proof game): a folder of `games/` with an
/// `accept.json5` is found by name, with its brief's minimums where a brief
/// shipped them, and its quick acceptance is the guard's to pass or fail.
#[test]
fn a_game_under_games_is_held_by_the_guard() {
    let dir = scratch("held_games");
    // No `games/` at all: the flagship alone, as before.
    let alone = guard::held_games(&dir);
    assert_eq!(alone.len(), 1);
    assert_eq!(alone[0].name, "game");
    assert_eq!(alone[0].brief, None);

    for (id, ns) in [("zeta", "zt"), ("alpha", "al")] {
        let out = Command::new(env!("CARGO_BIN_EXE_il_cli"))
            .current_dir(root())
            .args(["new", "game", id, "--namespace", ns, "--out"])
            .arg(dir.join("games").join(id))
            .output()
            .expect("il_cli runs");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    // A folder that is no game (no manifest of acceptance) is not held.
    write(&dir.join("games/notes/readme.md"), "not a game\n");
    // A brief shipped minimums for one of them: more unit types than a
    // scaffold has.
    write(
        &dir.join("docs/briefs/zeta.accept.json5"),
        "{ minimums: { units: 9 } }\n",
    );

    let games = guard::held_games(&dir);
    let names: Vec<&str> = games.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["game", "games/alpha", "games/zeta"]);
    assert_eq!(games[1].brief, None);
    assert_eq!(
        games[2].brief.as_deref(),
        Some(dir.join("docs/briefs/zeta.accept.json5").as_path())
    );
    assert!(games[1].pending_briefs.is_empty() && games[2].pending_briefs.is_empty());
    // A second brief for a game (T5-073: one for its campaign) is found by
    // its name, `<id>-<name>.accept.json5`; a file that is another game's
    // whole name is that game's first brief and nobody's second. Until the
    // game's own manifest names it, it waits (T5-075): the guard says so
    // and holds the game to its first brief alone.
    write(
        &dir.join("docs/briefs/zeta-campaign.accept.json5"),
        "{ minimums: { provinces: 6 } }\n",
    );
    write(
        &dir.join("docs/briefs/zeta-two.accept.json5"),
        "{ minimums: { units: 1 } }\n",
    );
    write(&dir.join("games/zeta-two/readme.md"), "a game to be\n");
    let again = guard::held_games(&dir);
    assert_eq!(
        again[2].pending_briefs,
        [dir.join("docs/briefs/zeta-campaign.accept.json5")]
    );
    assert_eq!(again[2].brief, games[2].brief);
    // The game takes it up: its manifest names the file, and it waits no
    // more (acceptance holds the game to it by itself).
    let manifest = dir.join("games/zeta/accept.json5");
    let before = std::fs::read_to_string(&manifest).unwrap();
    let at = before.rfind('}').expect("the manifest is an object");
    write(
        &manifest,
        &format!(
            "{}  briefs: [\"../../docs/briefs/zeta-campaign.accept.json5\"],\n}}\n",
            &before[..at]
        ),
    );
    assert!(guard::held_games(&dir)[2].pending_briefs.is_empty());
    write(&manifest, &before);
    for extra in ["zeta-campaign", "zeta-two"] {
        std::fs::remove_file(dir.join(format!("docs/briefs/{extra}.accept.json5"))).unwrap();
    }

    // The scaffold as it is passes; the one a brief asks more of does not,
    // and the guard says which game and which minimum. Without the
    // application the checks that draw are left out, as on a bare machine.
    let (found, stopped) = guard::accept_quick_each(&dir, &games[1..2], None);
    assert!(stopped.is_none(), "{stopped:?}");
    assert!(found.is_empty(), "{found:?}");

    let (found, stopped) = guard::accept_quick_each(&dir, &games[1..], None);
    assert!(dir.join("target/guard/accept/zeta/report.json").is_file());
    assert!(stopped.is_none(), "{stopped:?}");
    let codes: Vec<&str> = found.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes[0], "guard.accept", "{found:?}");
    assert!(
        found[0].message.contains("accept games/zeta --quick"),
        "{}",
        found[0].message
    );
    assert!(codes.contains(&"check.brief_unmet"), "{codes:?}");
    assert_eq!(
        codes.iter().filter(|c| **c == "guard.accept").count(),
        1,
        "only the game that fails is named: {found:?}"
    );
}
