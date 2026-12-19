//! `il_cli guard` (T4-051, Agent Interface Spec §9, REQ-AGT-040): the one
//! command that answers "is the engine still whole?", and what every CI job
//! runs. It runs the steps of [`STEPS`] in order, each to its end whatever
//! the others found: the formatter, clippy with warnings denied, the
//! dependency rules, the docs rule, the workspace's tests, the flagship's
//! hash goldens, a smoke run of its outcome bands, its quick acceptance,
//! and the bench comparison as a warning.
//!
//! The steps that are a `cargo` command start `cargo`; everything else runs
//! in this process, through the same functions the commands and the tests
//! call. A profile narrows the packages as the Linux CI jobs do; `--quick`
//! is the subset for work between edits.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::Context;
use serde::Serialize;
use serde_json::{Value, json};

use crate::codes;
use crate::output::{CliError, DiagnosticOut, ExitClass, Outcome, classify, display_path};

/// The steps in the order they run.
pub const STEPS: [&str; 9] = [
    "fmt",
    "clippy",
    "dep_rules",
    "docs_rule",
    "tests",
    "hash_goldens",
    "bands_smoke",
    "accept_quick",
    "bench",
];

/// The packages that build with no GPU, window, UI or audio crate (T4-014):
/// what an agent's sandbox and the `linux-headless` job can run.
pub const HEADLESS: [&str; 10] = [
    "il_core",
    "il_data",
    "il_ai",
    "il_sim_battle",
    "il_sim_campaign",
    "il_save",
    "il_assets",
    "il_mapedit",
    "il_cli",
    "il_tests",
];

/// The packages the headless set leaves out, the application among them
/// (T4-030): what the `linux-graphics` job runs on the software adapter.
pub const GRAPHICS: [&str; 5] = ["il_render", "il_ui", "il_audio", "il_editor", "il_app"];

/// Which packages the guard looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// The whole workspace: every step.
    Full,
    /// [`HEADLESS`] with `--no-default-features`: every step, the
    /// acceptance without its captures.
    Headless,
    /// [`GRAPHICS`]: clippy, the tests and the acceptance with a capture.
    Graphics,
}

impl Profile {
    pub fn parse(name: &str) -> anyhow::Result<Self> {
        match name {
            "full" => Ok(Self::Full),
            "headless" => Ok(Self::Headless),
            "graphics" => Ok(Self::Graphics),
            other => Err(crate::output::bad_argument(format!(
                "--profile {other}: full, headless or graphics"
            ))),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Headless => "headless",
            Self::Graphics => "graphics",
        }
    }

    /// The `cargo` arguments that select the profile's packages.
    fn packages(self) -> Vec<String> {
        fn of(names: &[&str]) -> Vec<String> {
            names
                .iter()
                .flat_map(|n| ["-p".to_string(), (*n).to_string()])
                .collect()
        }
        match self {
            Self::Full => vec!["--workspace".to_string()],
            Self::Headless => {
                let mut all = of(&HEADLESS);
                all.push("--no-default-features".to_string());
                all
            }
            Self::Graphics => of(&GRAPHICS),
        }
    }

    fn runs(self, step: &str) -> bool {
        match self {
            Self::Full | Self::Headless => true,
            Self::Graphics => ["clippy", "tests", "accept_quick"].contains(&step),
        }
    }
}

/// Options of `il_cli guard`.
#[derive(Clone, Debug)]
pub struct GuardOptions {
    /// The workspace root; the directory the command runs in.
    pub root: PathBuf,
    /// The subset between edits: the formatter, clippy on the crates that
    /// changed, the dependency and docs rules, a determinism smoke.
    pub quick: bool,
    pub only: Vec<String>,
    pub skip: Vec<String>,
    pub profile: Profile,
    /// Rewrite the hash goldens, for this reason.
    pub bless: Option<String>,
    /// The commit the docs rule and the bless check compare with, instead
    /// of the merge base with `origin/main`.
    pub base: Option<String>,
}

impl GuardOptions {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            quick: false,
            only: Vec::new(),
            skip: Vec::new(),
            profile: Profile::Full,
            bless: None,
            base: None,
        }
    }
}

/// One scenario of the hash goldens: run for `ticks`, a hash line every
/// `every`. Four of them are the double-runs CI has always made. The
/// skirmish is the small battle with the engine AI on both sides: its
/// lines meet in melee near tick 2,000, so its 3,000 ticks hash the AI's
/// orders, the march, the missiles and a thousand ticks of melee and
/// morale, and a changed combat constant moves its log (the guard's own
/// test seeds one).
///
/// The sixth is a campaign (T5-027): the flagship's map played by the
/// engine alone for twenty turns from seed 1, a `turn,hash` line a turn,
/// as `il_cli campaign run` prints them. A campaign has no threads, so
/// where a battle is run on one thread and on eight it is played twice.
/// Each task that builds a step of the turn moves this log and blesses it.
#[derive(Clone, Copy, Debug)]
pub struct Golden {
    /// The log's name: `<name>.txt` in a golden set.
    pub name: &'static str,
    /// A battle: the scenario under `tests/scenarios/`, without `.json5`.
    /// A campaign: the Content ID of a campaign map of the content.
    pub scenario: &'static str,
    /// Ticks of a battle, turns of a campaign.
    pub ticks: u32,
    pub every: u32,
    pub kind: GoldenKind,
}

/// What a golden's log is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoldenKind {
    Battle,
    Campaign,
}

impl Golden {
    /// What the log's first column counts: `tick` or `turn`.
    pub const fn unit(&self) -> &'static str {
        match self.kind {
            GoldenKind::Battle => "tick",
            GoldenKind::Campaign => "turn",
        }
    }

    /// The file a finding about this golden points at: the scenario, or
    /// the campaign map's content file.
    pub fn source(&self, root: &Path, content_root: &Path) -> PathBuf {
        match self.kind {
            GoldenKind::Battle => root
                .join("tests/scenarios")
                .join(format!("{}.json5", self.scenario)),
            GoldenKind::Campaign => {
                let item = self.scenario.rsplit(':').next().unwrap_or(self.scenario);
                content_root
                    .join("content/campaign")
                    .join(format!("{item}.json5"))
            }
        }
    }
}

pub const GOLDENS: [Golden; 6] = [
    Golden {
        name: "idle_1000",
        scenario: "idle_1000",
        ticks: 10_000,
        every: 1_000,
        kind: GoldenKind::Battle,
    },
    Golden {
        name: "move_reform_2000",
        scenario: "move_reform_2000",
        ticks: 10_000,
        every: 1_000,
        kind: GoldenKind::Battle,
    },
    Golden {
        name: "ai_skirmish_300",
        scenario: "ai_skirmish_300",
        ticks: 3_000,
        every: 200,
        kind: GoldenKind::Battle,
    },
    Golden {
        name: "perf_10k",
        scenario: "perf_10k",
        ticks: 1_500,
        every: 100,
        kind: GoldenKind::Battle,
    },
    Golden {
        name: "perf_20k",
        scenario: "large/perf_20k",
        ticks: 1_000,
        every: 100,
        kind: GoldenKind::Battle,
    },
    Golden {
        name: "campaign_mediterranean",
        scenario: "rome:mediterranean",
        ticks: 20,
        every: 1,
        kind: GoldenKind::Campaign,
    },
];

/// The system this build runs on, for the report and the list of
/// blessings. It names no golden set: since T4-053 the simulation's
/// trigonometry is the engine's own and a battle hashes alike on every
/// system (PRD OQ-12), so the goldens are one set.
pub fn system() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// The folder of the golden set.
pub fn golden_dir(root: &Path) -> PathBuf {
    root.join("tests/golden/hash_logs")
}

/// Where cargo builds: `CARGO_TARGET_DIR` when it is set, else `target`
/// under the root. The guard's own files go under its `guard/`.
pub fn target_dir(root: &Path) -> PathBuf {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) if !dir.is_empty() => root.join(dir),
        _ => root.join("target"),
    }
}

/// What a step hands back.
struct Done {
    status: &'static str,
    summary: String,
    diagnostics: Vec<DiagnosticOut>,
}

impl Done {
    fn pass(summary: impl Into<String>) -> Self {
        Self {
            status: "pass",
            summary: summary.into(),
            diagnostics: Vec::new(),
        }
    }

    fn fail(summary: impl Into<String>, diagnostics: Vec<DiagnosticOut>) -> Self {
        Self {
            status: "fail",
            summary: summary.into(),
            diagnostics,
        }
    }

    fn skipped(why: impl Into<String>) -> Self {
        Self {
            status: "skipped",
            summary: why.into(),
            diagnostics: Vec::new(),
        }
    }

    fn stopped(err: &anyhow::Error) -> Self {
        let diagnostics = classify(err, &[]).diagnostics;
        Self::fail(format!("did not run: {err:#}"), diagnostics)
    }
}

/// One row of the guard's result.
#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub id: &'static str,
    /// `pass`, `fail` or `skipped`.
    pub status: &'static str,
    pub summary: String,
    /// Whole seconds the step took.
    pub seconds: u64,
    pub diagnostics: Vec<DiagnosticOut>,
}

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string())
}

/// Runs `cargo <args>` in `root`, everything it prints going to standard
/// error (standard output may be the one envelope of `--json`). `Ok(true)`
/// when it exits 0.
fn run_cargo(root: &Path, args: &[String]) -> anyhow::Result<bool> {
    eprintln!("guard: cargo {}", args.join(" "));
    let status = Command::new(cargo())
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::from(std::io::stderr()))
        .status()
        .with_context(|| format!("starting cargo {}", args.join(" ")))?;
    Ok(status.success())
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn git(root: &Path, args: &[&str]) -> anyhow::Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("starting git {}", args.join(" ")))?;
    anyhow::ensure!(
        output.status.success(),
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// What changed, for the rules that look at changes.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    /// The commit compared with.
    pub base: String,
    /// Every file that differs from the base, committed or not, and every
    /// untracked file; forward slashes.
    pub files: Vec<String>,
    /// The files that differ from the base in commits.
    pub committed: Vec<String>,
    /// The messages of the commits since the base.
    pub messages: String,
}

/// The base the work is compared with: the one named, else the merge base
/// with `origin/main` (or `main`); on that branch itself, the commit before
/// (its first parent), so that a merge is judged by what it brought.
fn base_of(root: &Path, named: Option<&str>) -> anyhow::Result<String> {
    if let Some(named) = named {
        return Ok(git(root, &["rev-parse", "--verify", named])?
            .trim()
            .to_string());
    }
    let head = git(root, &["rev-parse", "HEAD"])?.trim().to_string();
    for main in ["origin/main", "main"] {
        if let Ok(base) = git(root, &["merge-base", "HEAD", main]) {
            let base = base.trim().to_string();
            if base != head {
                return Ok(base);
            }
            return Ok(git(root, &["rev-parse", "HEAD^"])?.trim().to_string());
        }
    }
    anyhow::bail!("no `origin/main` or `main` to compare with: name a commit with --base")
}

/// Reads the changes from git.
pub fn changes(root: &Path, base: Option<&str>) -> anyhow::Result<Changes> {
    let base = base_of(root, base)?;
    let lines = |text: String| -> Vec<String> {
        text.lines()
            .map(|l| l.trim().replace('\\', "/"))
            .filter(|l| !l.is_empty())
            .collect()
    };
    let mut files = lines(git(root, &["diff", "--name-only", &base])?);
    files.extend(lines(git(
        root,
        &["ls-files", "--others", "--exclude-standard"],
    )?));
    files.sort();
    files.dedup();
    let committed = lines(git(root, &["diff", "--name-only", &base, "HEAD"])?);
    let messages = git(root, &["log", "--format=%B", &format!("{base}..HEAD")])?;
    Ok(Changes {
        base,
        files,
        committed,
        messages,
    })
}

/// A source file of a simulation crate: `crates/<il_core, il_data, il_ai or
/// il_sim_*>/src/…`. Their tests and benches are not the simulation.
pub fn is_sim_source(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("crates/") else {
        return false;
    };
    let Some((name, inside)) = rest.split_once('/') else {
        return false;
    };
    (["il_core", "il_data", "il_ai"].contains(&name) || name.starts_with("il_sim_"))
        && inside.starts_with("src/")
}

/// The docs rule (REQ-VIS-025, PRD R-9): a change to a simulation crate's
/// sources comes with a change under `docs/`. Returns the simulation
/// sources that changed when nothing under `docs/` did; empty when the
/// rule holds.
pub fn docs_rule(files: &[String]) -> Vec<String> {
    if files.iter().any(|f| f.starts_with("docs/")) {
        return Vec::new();
    }
    files.iter().filter(|f| is_sim_source(f)).cloned().collect()
}

/// The packages whose files changed, for the quick clippy.
pub fn changed_packages(files: &[String]) -> Vec<String> {
    let mut packages: Vec<String> = files
        .iter()
        .filter_map(|f| {
            if let Some(rest) = f.strip_prefix("crates/") {
                rest.split_once('/').map(|(name, _)| name.to_string())
            } else if f.starts_with("tests/tests/") || f.starts_with("tests/src/") {
                Some("il_tests".to_string())
            } else if f.starts_with("benches/") {
                Some("il_benches".to_string())
            } else if f.starts_with("game/rules/") {
                Some("game_rules".to_string())
            } else {
                None
            }
        })
        .collect();
    packages.sort();
    packages.dedup();
    packages
}

/// Whether hash goldens moved in commits whose messages do not say why: a
/// golden under `tests/golden/hash_logs/` differs from the base and no
/// commit since carries a `Hash-bless: <reason>` line.
pub fn bless_reason_missing(committed: &[String], messages: &str) -> bool {
    let moved = committed
        .iter()
        .any(|f| f.starts_with("tests/golden/hash_logs/") && f.ends_with(".txt"));
    let said = messages.lines().any(|l| {
        l.trim()
            .strip_prefix("Hash-bless:")
            .is_some_and(|reason| !reason.trim().is_empty())
    });
    moved && !said
}

/// The hash log of one golden: `tick,hash` lines, as `il_cli run
/// --hash-every` prints them, or the `turn,hash` lines of `il_cli campaign
/// run`, which takes no threads.
pub fn hash_log(
    root: &Path,
    content_root: &Path,
    golden: &Golden,
    ticks: u32,
    threads: usize,
) -> anyhow::Result<String> {
    if golden.kind == GoldenKind::Campaign {
        let mut opts = crate::campaign::CampaignRunOptions::new(golden.scenario, ticks);
        opts.hash_every = golden.every;
        opts.content_root = content_root.to_path_buf();
        let mut text = Vec::new();
        crate::campaign::run(&opts, &mut text).with_context(|| golden.name.to_string())?;
        return Ok(String::from_utf8_lossy(&text).into_owned());
    }
    let scenario = golden.source(root, content_root);
    let mut opts = crate::RunOptions::new(scenario, ticks);
    opts.hash_every = golden.every;
    opts.threads = threads;
    opts.content_root = content_root.to_path_buf();
    let mut text = Vec::new();
    crate::run_report(&opts, &mut text).with_context(|| golden.name.to_string())?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// The first line at which two logs differ, as its tick; the tick after
/// the shorter log when one is a prefix of the other.
pub fn first_difference(a: &str, b: &str) -> Option<String> {
    let (mut x, mut y) = (a.lines(), b.lines());
    loop {
        match (x.next(), y.next()) {
            (None, None) => return None,
            (Some(l), Some(r)) if l.trim_end() == r.trim_end() => {}
            (l, r) => {
                let line = l.or(r).unwrap_or_default();
                return Some(line.split(',').next().unwrap_or(line).to_string());
            }
        }
    }
}

fn golden_fault(message: String, file: &Path) -> DiagnosticOut {
    DiagnosticOut::error(codes::GUARD_HASH_GOLDEN, message).file(file)
}

/// The fingerprint of the simulation's trigonometry on this machine, as
/// sixteen hex digits (`il_core::scalar::maths_fingerprint`). Since T4-053
/// it is `il_core::scalar::MATHS_FINGERPRINT` everywhere, which a test of
/// `il_core` holds; the guard prints it so that a machine where it is not
/// shows at the first line.
pub fn maths() -> String {
    crate::output::hash_text(il_core::scalar::maths_fingerprint())
}

/// The warning of a machine whose trigonometry is not the engine's: its
/// `fingerprint` is not `il_core::scalar::MATHS_FINGERPRINT`, so its
/// arithmetic is not the standard's and what the goldens find on it says
/// nothing of the tree. `None` on every machine that follows IEEE 754.
pub fn other_maths(fingerprint: u64) -> Option<DiagnosticOut> {
    (fingerprint != il_core::scalar::MATHS_FINGERPRINT).then(|| {
        DiagnosticOut::warning(
            codes::GUARD_GOLDEN_OTHER_MATHS,
            format!(
                "this machine computes the simulation's sin, cos and atan2 to the fingerprint {} where every machine gives {}: its arithmetic is not IEEE 754's, and its hashes cannot be held to the goldens",
                crate::output::hash_text(fingerprint),
                crate::output::hash_text(il_core::scalar::MATHS_FINGERPRINT)
            ),
        )
    })
}

/// The flagship's hash goldens: each scenario of `goldens` run on one
/// thread and on eight with the content of `content_root`; the two logs
/// must be equal, and equal to the log of the golden set `dir`
/// (`<name>.txt`; [`golden_dir`] for the committed set, which is one for
/// every system). With a `bless` reason the set is rewritten instead, and
/// the reason is added to `blessings.md` in the set's folder. The
/// one-thread logs are kept in `kept` as `<name>.hashlog`, with the
/// machine's fingerprint as `maths.txt` (the guard's own are under
/// `target/guard/hashlogs/`, which CI uploads). Returns how many goldens
/// were recorded and what was found; a machine whose fingerprint is not
/// the engine's adds the warning of [`other_maths`].
pub fn hash_goldens(
    root: &Path,
    content_root: &Path,
    goldens: &[Golden],
    bless: Option<&str>,
    dir: &Path,
    kept: &Path,
) -> (usize, Vec<DiagnosticOut>) {
    let _ = std::fs::create_dir_all(kept);
    let _ = std::fs::write(kept.join("maths.txt"), format!("{}\n", maths()));
    let mut found: Vec<DiagnosticOut> = other_maths(il_core::scalar::maths_fingerprint())
        .into_iter()
        .collect();
    let mut blessed = 0usize;
    // The one-thread runs side by side, a core each; the eight-thread runs
    // one after another, each with the cores to itself.
    let ones: Vec<anyhow::Result<String>> = std::thread::scope(|scope| {
        let runs: Vec<_> = goldens
            .iter()
            .map(|g| scope.spawn(move || hash_log(root, content_root, g, g.ticks, 1)))
            .collect();
        runs.into_iter()
            .map(|run| {
                run.join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("the run panicked")))
            })
            .collect()
    });
    for (golden, one) in goldens.iter().zip(ones) {
        let file = dir.join(format!("{}.txt", golden.name));
        let scenario = golden.source(root, content_root);
        let unit = golden.unit();
        let logs =
            one.and_then(|one| Ok((one, hash_log(root, content_root, golden, golden.ticks, 8)?)));
        let (one, eight) = match logs {
            Ok(logs) => logs,
            Err(e) => {
                found.extend(classify(&e, std::slice::from_ref(&scenario)).diagnostics);
                continue;
            }
        };
        let _ = std::fs::write(kept.join(format!("{}.hashlog", golden.name)), &one);
        if let Some(tick) = first_difference(&one, &eight) {
            found.push(
                DiagnosticOut::error(
                    codes::NOT_DETERMINISTIC,
                    match golden.kind {
                        GoldenKind::Battle => format!(
                            "{}: the 1-thread and the 8-thread run differ at tick {tick}",
                            golden.name
                        ),
                        GoldenKind::Campaign => format!(
                            "{}: two runs of the campaign differ at turn {tick}",
                            golden.name
                        ),
                    },
                )
                .file(&scenario),
            );
            continue;
        }
        let lines = one.lines().count();
        if lines != (golden.ticks / golden.every.max(1)) as usize {
            found.push(
                DiagnosticOut::error(
                    codes::FAILED,
                    format!(
                        "{}: {lines} hash lines where {} {unit}s every {} make {}",
                        golden.name,
                        golden.ticks,
                        golden.every,
                        golden.ticks / golden.every.max(1)
                    ),
                )
                .file(&scenario),
            );
            continue;
        }
        if bless.is_some() {
            let written = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, &one));
            match written {
                Ok(()) => blessed += 1,
                Err(e) => found.push(golden_fault(format!("{}: {e}", display_path(&file)), &file)),
            }
            continue;
        }
        let Ok(committed) = std::fs::read_to_string(&file) else {
            found.push(golden_fault(
                format!(
                    "{}: no golden ({}): `il_cli guard --only hash_goldens --bless-hashes \"<reason>\"` records the set",
                    golden.name,
                    display_path(&file)
                ),
                &file,
            ));
            continue;
        };
        if let Some(tick) = first_difference(&committed, &one) {
            found.push(golden_fault(
                format!(
                    "{}: the hashes differ from the golden from {unit} {tick} on: the simulation's results changed. If that was meant, record them with `il_cli guard --only hash_goldens --bless-hashes \"<reason>\"` (once: the set is the same on every system), and put `Hash-bless: <reason>` in the commit message",
                    golden.name
                ),
                &file,
            ));
        }
    }
    if let Some(reason) = bless
        && blessed > 0
    {
        let list = dir.join("blessings.md");
        let mut text = std::fs::read_to_string(&list).unwrap_or_else(|_| {
            "# Hash golden blessings\n\nEvery time the golden set in this folder was rewritten (`il_cli guard --bless-hashes \"<reason>\"`, T4-051): when, on which system, with which fingerprint of the simulation's trigonometry (one on every machine since T4-053), and why the simulation's results changed. The commit that carries the new set repeats the reason in a `Hash-bless:` line.\n\n| When (UTC) | System | Maths | Scenarios | Reason |\n|---|---|---|---|---|\n".to_string()
        });
        // The wall clock, for the list of blessings only.
        #[allow(clippy::disallowed_methods)]
        let now = std::time::SystemTime::now();
        let day = il_save::utc_timestamp(now);
        text.push_str(&format!(
            "| {} | {} | {} | {blessed} | {} |\n",
            day.split('T').next().unwrap_or(&day),
            system(),
            maths(),
            reason.replace('|', "/").replace('\n', " ")
        ));
        if let Err(e) = std::fs::write(&list, text) {
            found.push(golden_fault(format!("{}: {e}", display_path(&list)), &list));
        }
    }
    (blessed, found)
}

fn step_fmt(opts: &GuardOptions) -> Done {
    match run_cargo(&opts.root, &strings(&["fmt", "--all", "--check"])) {
        Ok(true) => Done::pass("formatted"),
        Ok(false) => Done::fail(
            "cargo fmt --all --check found differences",
            vec![DiagnosticOut::error(
                codes::GUARD_FMT,
                "the code is not formatted: `cargo fmt --all` rewrites it",
            )],
        ),
        Err(e) => Done::stopped(&e),
    }
}

fn step_clippy(opts: &GuardOptions, changed: &anyhow::Result<Changes>) -> Done {
    let mut args = strings(&["clippy"]);
    if opts.quick {
        let packages = match changed {
            Ok(changed) => changed_packages(&changed.files),
            Err(e) => return Done::stopped(&anyhow::anyhow!("{e:#}")),
        };
        if packages.is_empty() {
            return Done::skipped("no crate's files changed");
        }
        for p in &packages {
            args.extend(["-p".to_string(), p.clone()]);
        }
    } else {
        args.extend(opts.profile.packages());
    }
    args.extend(strings(&["--all-targets", "--", "-D", "warnings"]));
    let line = format!("cargo {}", args.join(" "));
    match run_cargo(&opts.root, &args) {
        Ok(true) => Done::pass("no warning"),
        Ok(false) => Done::fail(
            "clippy has findings, and warnings are denied",
            vec![DiagnosticOut::error(
                codes::GUARD_CLIPPY,
                format!(
                    "`{line}` failed: its output above names each lint and the rule behind it (TDD §18)"
                ),
            )],
        ),
        Err(e) => Done::stopped(&e),
    }
}

fn step_dep_rules(opts: &GuardOptions) -> Done {
    match crate::deprules::violations(&opts.root) {
        Ok(found) if found.is_empty() => Done::pass("every manifest keeps the rules of SAD §5.2"),
        Ok(found) => Done::fail(
            format!("{} broken dependency rules", found.len()),
            found
                .iter()
                .map(|v| {
                    DiagnosticOut::error(
                        codes::GUARD_DEP_RULE,
                        format!("{}: {}", v.rule.title(), v.message),
                    )
                    .file(&v.manifest)
                })
                .collect(),
        ),
        Err(e) => Done::stopped(&e),
    }
}

fn step_docs_rule(changed: &anyhow::Result<Changes>) -> Done {
    let changed = match changed {
        Ok(changed) => changed,
        Err(e) => return Done::stopped(&anyhow::anyhow!("{e:#}")),
    };
    let sources = docs_rule(&changed.files);
    if sources.is_empty() {
        return Done::pass(format!(
            "{} files changed against {}",
            changed.files.len(),
            &changed.base[..changed.base.len().min(10)]
        ));
    }
    Done::fail(
        format!(
            "{} simulation sources changed and nothing under docs/ did",
            sources.len()
        ),
        sources
            .iter()
            .map(|f| {
                DiagnosticOut::error(
                    codes::GUARD_DOCS_RULE,
                    format!(
                        "{f} changed against {} and no file under docs/ did: the docs are the source of truth, so a change to the simulation changes them in the same commit (REQ-VIS-025)",
                        &changed.base[..changed.base.len().min(10)]
                    ),
                )
                .file(Path::new(f))
            })
            .collect(),
    )
}

fn step_tests(opts: &GuardOptions) -> Done {
    let mut args = strings(&["test"]);
    args.extend(opts.profile.packages());
    let mut lines = vec![args];
    if opts.profile == Profile::Full {
        // The application without its developer tooling still builds.
        lines.push(strings(&["build", "-p", "il_app", "--no-default-features"]));
    }
    for args in &lines {
        match run_cargo(&opts.root, args) {
            Ok(true) => {}
            Ok(false) => {
                return Done::fail(
                    format!("`cargo {}` failed", args.join(" ")),
                    vec![DiagnosticOut::error(
                        codes::GUARD_TESTS,
                        format!(
                            "`cargo {}` failed: its output above names the tests that did",
                            args.join(" ")
                        ),
                    )],
                );
            }
            Err(e) => return Done::stopped(&e),
        }
    }
    Done::pass("every test passed")
}

fn step_hash_goldens(opts: &GuardOptions, changed: &anyhow::Result<Changes>) -> Done {
    let content = opts.root.join("game");
    let dir = golden_dir(&opts.root);
    if opts.quick {
        // The determinism smoke: the idle battle's first thousand ticks
        // against the first line of its golden.
        let golden = &GOLDENS[0];
        let file = dir.join(format!("{}.txt", golden.name));
        let log = match hash_log(&opts.root, &content, golden, golden.every, 1) {
            Ok(log) => log,
            Err(e) => return Done::stopped(&e),
        };
        let committed = std::fs::read_to_string(&file).unwrap_or_default();
        let first = committed.lines().next().unwrap_or_default().trim_end();
        let mut done = if first == log.trim_end() {
            Done::pass(format!(
                "{} to tick {} equals its golden",
                golden.name, golden.every
            ))
        } else {
            Done::fail(
                format!("{} differs from its golden", golden.name),
                vec![golden_fault(
                    format!(
                        "{}: tick {} hashes to `{}`, the golden says `{first}`: the simulation's results changed (run the guard in full for every scenario)",
                        golden.name,
                        golden.every,
                        log.trim_end()
                    ),
                    &file,
                )],
            )
        };
        done.diagnostics
            .extend(other_maths(il_core::scalar::maths_fingerprint()));
        return done;
    }
    let (blessed, mut found) = hash_goldens(
        &opts.root,
        &content,
        &GOLDENS,
        opts.bless.as_deref(),
        &dir,
        &target_dir(&opts.root).join("guard/hashlogs"),
    );
    if opts.bless.is_none()
        && let Ok(changed) = changed
        && bless_reason_missing(&changed.committed, &changed.messages)
    {
        found.push(DiagnosticOut::error(
            codes::GUARD_BLESS_REASON,
            format!(
                "hash goldens changed since {} and no commit message since carries a `Hash-bless: <reason>` line",
                &changed.base[..changed.base.len().min(10)]
            ),
        ));
    }
    let errors = found.iter().filter(|d| d.severity == "error").count();
    if errors > 0 {
        return Done::fail(
            format!("{errors} findings over {} goldens", GOLDENS.len()),
            found,
        );
    }
    let mut done = if blessed > 0 {
        Done::pass(format!(
            "{blessed} goldens recorded: commit them with a `Hash-bless:` line"
        ))
    } else {
        Done::pass(format!(
            "{} goldens: one thread equals eight (a campaign: two runs), and both the goldens",
            GOLDENS.len()
        ))
    };
    done.diagnostics = found;
    done
}

/// The turns a campaign band file is played in the smoke run.
const SMOKE_TURNS: u32 = 6;

fn step_bands_smoke(opts: &GuardOptions) -> Done {
    let mut bands = crate::bands::BandOptions::new(opts.root.join("tests/scenarios/bands"));
    bands.content_root = opts.root.join("game");
    bands.seeds = Some(1);
    bands.max_ticks = Some(200);
    bands.jobs = std::thread::available_parallelism().map_or(4, usize::from);
    // The flagship's campaign bands too (T5-031): one seed and a few
    // turns, to see that each file loads, its campaign plays and the
    // engine's factions give no command the rules refuse.
    let mut campaign = crate::campaign_bands::CampaignBandOptions::new(
        opts.root.join("game").join(crate::campaign_bands::FOLDER),
    );
    campaign.content_root = opts.root.join("game");
    campaign.seeds = Some(1);
    campaign.turns = Some(SMOKE_TURNS);
    campaign.jobs = bands.jobs;
    let campaigns = match crate::campaign_bands::run_bands(&campaign, &mut std::io::sink()) {
        Ok(report) if report.rejected == 0 && report.failed == 0 => report.files.len(),
        Ok(report) => {
            return Done::fail(
                "a campaign band file did not play its first turns cleanly",
                vec![DiagnosticOut::error(
                    codes::GUARD_BANDS,
                    format!(
                        "the campaign band files' smoke run ({SMOKE_TURNS} turns, one seed): {} commands of the engine's factions were refused, {} assertions did not hold",
                        report.rejected, report.failed
                    ),
                )],
            );
        }
        Err(e) => return Done::stopped(&e),
    };
    match crate::bands::run_bands(&bands, &mut std::io::sink()) {
        Ok(report) if report.rejected_scripted == 0 => Done::pass(format!(
            "{} band files ran one seed for 200 ticks, {campaigns} campaign band {} one seed for {SMOKE_TURNS} turns",
            report.files.len(),
            if campaigns == 1 { "file" } else { "files" }
        )),
        Ok(report) => Done::fail(
            "a scripted band file had commands rejected",
            vec![DiagnosticOut::error(
                codes::GUARD_BANDS,
                format!(
                    "{} commands of scripted band files were rejected in the smoke run: {}",
                    report.rejected_scripted,
                    report
                        .files
                        .iter()
                        .filter(|f| !f.ai_driven && f.outcomes.iter().any(|o| o.rejected > 0))
                        .map(|f| f.file.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )],
        ),
        Err(e) => Done::stopped(&e),
    }
}

/// A game the guard accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldGame {
    /// The folder as a command names it: `game`, `games/<id>`.
    pub name: String,
    pub dir: PathBuf,
    /// The brief's minimums, `docs/briefs/<id>.accept.json5`, where a brief
    /// shipped them (Agent Interface Spec §4).
    pub brief: Option<PathBuf>,
    /// The game's further briefs that it has not taken up (T5-075):
    /// `docs/briefs/<id>-*.accept.json5` in name order, less those its own
    /// `accept.json5` names under `briefs`. A brief stands in the
    /// repository before the work it asks for is done, so the guard says
    /// that such a file waits and does not hold the game to it; a brief
    /// the game names, acceptance holds it to by itself.
    pub pending_briefs: Vec<PathBuf>,
}

/// The games of the repository: the flagship, then every folder of `games/`
/// that holds an `accept.json5`, by name. A game an agent adds is held from
/// its first push with no workflow edited.
pub fn held_games(root: &Path) -> Vec<HeldGame> {
    let mut games = vec![HeldGame {
        name: "game".to_string(),
        dir: root.join("game"),
        brief: None,
        pending_briefs: Vec::new(),
    }];
    let mut ids: Vec<String> = std::fs::read_dir(root.join("games"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("accept.json5").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    ids.sort();
    for id in ids {
        let briefs = root.join("docs/briefs");
        let brief = briefs.join(format!("{id}.accept.json5"));
        let prefix = format!("{id}-");
        let dir = root.join("games").join(&id);
        // A manifest that does not load names nothing: acceptance itself
        // reports it.
        let taken: Vec<PathBuf> = crate::accept::load_manifest(&dir.join("accept.json5"))
            .map(|m| crate::accept::taken_up(&dir, &m))
            .unwrap_or_default()
            .iter()
            .filter_map(|p| p.canonicalize().ok())
            .collect();
        let mut pending_briefs: Vec<PathBuf> = std::fs::read_dir(&briefs)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                // `<id>-<name>.accept.json5`, unless that whole name is
                // a game of its own (its first brief, not this one's).
                p.is_file()
                    && !p.canonicalize().is_ok_and(|c| taken.contains(&c))
                    && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.starts_with(&prefix)
                            && n.strip_suffix(".accept.json5")
                                .is_some_and(|stem| !root.join("games").join(stem).is_dir())
                    })
            })
            .collect();
        pending_briefs.sort();
        games.push(HeldGame {
            name: format!("games/{id}"),
            dir,
            brief: brief.is_file().then_some(brief),
            pending_briefs,
        });
    }
    games
}

fn step_accept_quick(opts: &GuardOptions) -> Done {
    let app = if opts.profile == Profile::Headless {
        None
    } else {
        // The application the captures need, built as the tests build it.
        match run_cargo(&opts.root, &strings(&["build", "-p", "il_app"])) {
            Ok(true) => {}
            Ok(false) => {
                return Done::fail(
                    "`cargo build -p il_app` failed",
                    vec![DiagnosticOut::error(
                        codes::GUARD_ACCEPT,
                        "the application that draws the captures does not build",
                    )],
                );
            }
            Err(e) => return Done::stopped(&e),
        }
        Some(
            target_dir(&opts.root)
                .join("debug")
                .join(format!("il_app{}", std::env::consts::EXE_SUFFIX)),
        )
    };
    let games = held_games(&opts.root);
    let (found, stopped) = accept_quick_each(&opts.root, &games, app.as_deref());
    if let Some(e) = stopped {
        return Done::stopped(&e);
    }
    let named = match games.as_slice() {
        [_flagship] => "`accept game --quick`".to_string(),
        all => format!(
            "`accept --quick` of {} games ({})",
            all.len(),
            all.iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    // A brief nobody has taken up yet is said, never failed for.
    let pending: Vec<String> = games
        .iter()
        .flat_map(|g| {
            g.pending_briefs.iter().map(|b| {
                format!(
                    "{} ({})",
                    b.file_name().unwrap_or_default().to_string_lossy(),
                    g.name
                )
            })
        })
        .collect();
    let waits = if pending.is_empty() {
        String::new()
    } else {
        format!("; a brief not taken up: {}", pending.join(", "))
    };
    if found.is_empty() {
        Done::pass(format!("{named} passes{waits}"))
    } else {
        Done::fail(format!("{named} fails{waits}"), found)
    }
}

/// `il_cli accept <game> --quick` for each game, every one to its end
/// whatever the others found: what did not hold, and the error that stopped
/// a run before its checks. With no application (`app`), the checks that
/// draw are left out, as the headless profile leaves them.
pub fn accept_quick_each(
    root: &Path,
    games: &[HeldGame],
    app: Option<&Path>,
) -> (Vec<DiagnosticOut>, Option<anyhow::Error>) {
    let mut found = Vec::new();
    let mut stopped = None;
    for (at, game) in games.iter().enumerate() {
        let mut accept = crate::accept::AcceptOptions::new(game.dir.clone());
        accept.quick = true;
        accept.brief_manifest = game.brief.clone();
        // The flagship's report where it has always been; a game's beside it.
        let reports = target_dir(root).join("guard/accept");
        accept.out = Some(if at == 0 {
            reports
        } else {
            reports.join(game.name.trim_start_matches("games/"))
        });
        // The adapter every machine has: WARP on Windows, lavapipe on Linux.
        accept.adapter = Some("software".to_string());
        match app {
            Some(app) => accept.app = Some(app.to_path_buf()),
            None => accept.skip = vec!["captures".to_string(), "app_scripts".to_string()],
        }
        let mut text = Vec::new();
        let outcome = crate::accept::accept(&accept, &mut text);
        eprint!("{}", String::from_utf8_lossy(&text));
        match outcome {
            Ok(outcome) if outcome.class == ExitClass::Ok => {}
            Ok(outcome) => {
                let message = if at == 0 {
                    "`il_cli accept game --quick` does not pass: the flagship is the first game the engine is held to".to_string()
                } else {
                    format!(
                        "`il_cli accept {} --quick` does not pass: every game of the repository is held to its own manifest",
                        game.name
                    )
                };
                found.push(DiagnosticOut::error(codes::GUARD_ACCEPT, message));
                found.extend(outcome.diagnostics);
            }
            Err(e) => {
                stopped.get_or_insert(e);
            }
        }
    }
    (found, stopped)
}

/// The bench runs: (what, the arguments after `bench`).
///
/// A run against the baseline steps the ticks its key was recorded over (the
/// command's defaults: 600 for a generated battle, 1,200 for a scenario), so
/// that a stage is compared with itself over the same battle. A shorter
/// window read slower than a whole run's mean whatever the code did (SAD
/// T-21, closed 2026-12-13).
fn bench_lines(profile: Profile) -> Vec<Vec<String>> {
    if profile == Profile::Headless {
        // The peak-memory path off Windows is exercised here (T3-025); no
        // baseline, which was recorded on the Windows target machine.
        return vec![strings(&[
            "--soldiers",
            "2000",
            "--ticks",
            "100",
            "--memory",
        ])];
    }
    let against =
        |first: &[&str]| strings(&[first, &["--baseline", "benches/baseline.json"][..]].concat());
    vec![
        against(&["--soldiers", "2000"]),
        against(&["--scenario", "tests/scenarios/perf_10k.json5"]),
        against(&["--soldiers", "20000"]),
    ]
}

fn step_bench(opts: &GuardOptions) -> Done {
    let mut warnings = Vec::new();
    let mut runs = 0usize;
    for line in bench_lines(opts.profile) {
        let mut args = strings(&["run", "--release", "-q", "-p", "il_cli", "--", "bench"]);
        args.extend(line.clone());
        args.push("--json".to_string());
        eprintln!("guard: cargo {}", args.join(" "));
        let output = Command::new(cargo())
            .args(&args)
            .current_dir(&opts.root)
            .stdin(Stdio::null())
            .stderr(Stdio::inherit())
            .output();
        let output = match output {
            Ok(output) => output,
            Err(e) => return Done::stopped(&anyhow::Error::from(e).context("starting cargo")),
        };
        let envelope: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
        if !output.status.success() || envelope.is_null() {
            return Done::fail(
                format!("`il_cli bench {}` did not run", line.join(" ")),
                vec![DiagnosticOut::error(
                    codes::FAILED,
                    format!("`cargo {}` failed", args.join(" ")),
                )],
            );
        }
        runs += 1;
        for r in envelope
            .pointer("/data/regressions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let number = |name: &str| r.get(name).and_then(Value::as_f64).unwrap_or_default();
            warnings.push(DiagnosticOut::warning(
                codes::GUARD_BENCH_SLOWER,
                format!(
                    "bench {}: {} took {:.3} ms against {:.3} ms in the baseline (+{:.0} %)",
                    line.join(" "),
                    r.get("name").and_then(Value::as_str).unwrap_or("?"),
                    number("now_ms"),
                    number("baseline_ms"),
                    number("change_pct")
                ),
            ));
        }
    }
    let mut done = Done::pass(if opts.profile == Profile::Headless {
        format!("{runs} bench run with peak memory, against no baseline")
    } else if warnings.is_empty() {
        format!("{runs} bench runs within the baseline")
    } else {
        format!(
            "{runs} bench runs, {} stages slower than the baseline (a warning: timings mean something only on the machine the baseline was recorded on)",
            warnings.len()
        )
    });
    done.diagnostics = warnings;
    done
}

fn wanted(opts: &GuardOptions) -> anyhow::Result<Vec<&'static str>> {
    for name in opts.only.iter().chain(&opts.skip) {
        if !STEPS.contains(&name.as_str()) {
            let nearest = il_data::text::nearest(name, STEPS.iter().copied())
                .map_or(String::new(), |n| format!("; did you mean {n}?"));
            return Err(crate::output::bad_argument(format!(
                "no step {name:?}{nearest} (the steps: {})",
                STEPS.join(", ")
            )));
        }
    }
    Ok(STEPS
        .into_iter()
        .filter(|s| opts.only.is_empty() || opts.only.iter().any(|o| o == s))
        .filter(|s| !opts.skip.iter().any(|k| k == s))
        .collect())
}

/// The steps `--quick` runs.
const QUICK: [&str; 5] = ["fmt", "clippy", "dep_rules", "docs_rule", "hash_goldens"];

/// Whether a step that will run starts a cargo build that may put a new
/// `il_cli` where this one is: the tests (the workspace's features are
/// unified differently from `cargo run -p il_cli`'s, so `il_cli.exe` is
/// linked again) and the bench runs (`cargo run --release -p il_cli`).
pub fn builds_il_cli(opts: &GuardOptions) -> bool {
    let Ok(steps) = wanted(opts) else {
        return false;
    };
    !opts.quick
        && ["tests", "bench"]
            .iter()
            .any(|s| steps.contains(s) && opts.profile.runs(s))
}

/// The program's own file, moved out of cargo's way: where it was and
/// where it is now.
#[derive(Debug)]
pub struct Aside {
    was: PathBuf,
    now: PathBuf,
}

/// On Windows a program that runs can be neither overwritten nor deleted,
/// and cargo, having linked a new `il_cli.exe`, removes the old one: the
/// guard's own `cargo test` would fail on the guard ("failed to remove
/// file … Access is denied"). A running program can be renamed, though.
/// So the guard moves its own file to `target/guard/il_cli-aside-<pid>.exe`
/// before its first step and cargo finds the place free. Only a program
/// that is cargo's own output under this workspace's target folder is
/// moved; anything else (an installed copy, a test's scratch folder) is
/// left alone. `None` when nothing was moved.
pub fn step_aside(root: &Path) -> Option<Aside> {
    if !cfg!(windows) {
        return None;
    }
    let was = std::env::current_exe().ok()?;
    let target = target_dir(root).canonicalize().ok()?;
    let profile_dir = was.parent()?;
    if profile_dir.parent()?.canonicalize().ok()? != target
        || was.file_stem()?.to_str()? != "il_cli"
    {
        return None;
    }
    let dir = target_dir(root).join("guard");
    std::fs::create_dir_all(&dir).ok()?;
    // What earlier runs left: a program cannot delete itself either.
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("il_cli-aside-")
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let now = dir.join(format!("il_cli-aside-{}.exe", std::process::id()));
    std::fs::rename(&was, &now).ok()?;
    Some(Aside { was, now })
}

/// Puts the program's file back where it was, unless cargo has put a new
/// one there; then the old one stays aside until the next guard clears it.
pub fn step_back(aside: Option<Aside>) {
    if let Some(aside) = aside
        && !aside.was.exists()
    {
        let _ = std::fs::rename(&aside.now, &aside.was);
    }
}

/// Runs the guard and returns the envelope: exit code 0 when every step
/// that ran passed, 1 when one failed.
pub fn guard(opts: &GuardOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let steps = wanted(opts)?;
    let manifest = opts.root.join("Cargo.toml");
    let is_workspace = std::fs::read_to_string(&manifest).is_ok_and(|t| t.contains("[workspace]"));
    if !is_workspace {
        return Err(CliError::new(
            ExitClass::Stopped,
            codes::NOT_FOUND,
            format!(
                "{} is not the workspace root (no Cargo.toml with a [workspace]): run the guard from the repository's root",
                opts.root.display()
            ),
        )
        .file(&manifest)
        .into());
    }
    if let Some(reason) = &opts.bless
        && reason.trim().is_empty()
    {
        return Err(crate::output::bad_argument(
            "--bless-hashes takes the reason the simulation's results changed, in words",
        ));
    }
    if opts.bless.is_some() && (opts.quick || !steps.contains(&"hash_goldens")) {
        return Err(crate::output::bad_argument(
            "--bless-hashes records the logs the full `hash_goldens` step makes: run it without --quick and with that step",
        ));
    }
    writeln!(
        out,
        "guard ({}{}, {}, maths {})",
        opts.profile.name(),
        if opts.quick { ", quick" } else { "" },
        system(),
        maths()
    )?;
    // What changed, read once for the steps that ask; a step that needs it
    // says so when git has no answer.
    let needs_changes = steps
        .iter()
        .any(|s| ["docs_rule", "hash_goldens"].contains(s) || (opts.quick && *s == "clippy"));
    let changed = if needs_changes {
        changes(&opts.root, opts.base.as_deref())
    } else {
        Ok(Changes::default())
    };

    let mut rows: Vec<Step> = Vec::new();
    for id in STEPS {
        // The wall clock, for the line a step prints and the report.
        #[allow(clippy::disallowed_methods)]
        let started = Instant::now();
        let done = if !steps.contains(&id) {
            Done::skipped("left out (--only, --skip)")
        } else if opts.quick && !QUICK.contains(&id) {
            Done::skipped("not part of --quick")
        } else if !opts.profile.runs(id) {
            Done::skipped(format!("not part of --profile {}", opts.profile.name()))
        } else {
            match id {
                "fmt" => step_fmt(opts),
                "clippy" => step_clippy(opts, &changed),
                "dep_rules" => step_dep_rules(opts),
                "docs_rule" => step_docs_rule(&changed),
                "tests" => step_tests(opts),
                "hash_goldens" => step_hash_goldens(opts, &changed),
                "bands_smoke" => step_bands_smoke(opts),
                "accept_quick" => step_accept_quick(opts),
                _ => step_bench(opts),
            }
        };
        let row = Step {
            id,
            status: done.status,
            summary: done.summary,
            seconds: started.elapsed().as_secs(),
            diagnostics: done.diagnostics,
        };
        writeln!(
            out,
            "  {:<13} {:<8} {} ({} s)",
            row.id, row.status, row.summary, row.seconds
        )?;
        for d in &row.diagnostics {
            writeln!(out, "      {} {}: {}", d.severity, d.code, d.message)?;
        }
        out.flush()?;
        rows.push(row);
    }

    let failed: Vec<&'static str> = rows
        .iter()
        .filter(|r| r.status == "fail")
        .map(|r| r.id)
        .collect();
    let ran = rows.iter().filter(|r| r.status != "skipped").count();
    let seconds: u64 = rows.iter().map(|r| r.seconds).sum();
    let data = json!({
        "profile": opts.profile.name(),
        "quick": opts.quick,
        "system": system(),
        "maths": maths(),
        "base": changed.as_ref().ok().map(|c| c.base.clone()).filter(|b| !b.is_empty()),
        "passed": failed.is_empty(),
        "seconds": seconds,
        "steps": rows,
    });
    let report = target_dir(&opts.root).join("guard/report.json");
    if std::fs::create_dir_all(target_dir(&opts.root).join("guard")).is_ok() {
        let mut text = serde_json::to_string_pretty(&data)?;
        text.push('\n');
        let _ = std::fs::write(&report, text);
    }
    if failed.is_empty() {
        writeln!(out, "guard: {ran} steps passed in {seconds} s")?;
    } else {
        writeln!(
            out,
            "guard: {} of {ran} steps failed ({}) in {seconds} s",
            failed.len(),
            failed.join(", ")
        )?;
    }
    let diagnostics: Vec<DiagnosticOut> = rows
        .iter()
        .flat_map(|r| r.diagnostics.iter().cloned())
        .collect();
    Ok(Outcome {
        class: if failed.is_empty() {
            ExitClass::Ok
        } else {
            ExitClass::GameFault
        },
        data,
        diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fingerprint_that_is_not_the_engines_is_a_warning() {
        assert!(other_maths(il_core::scalar::MATHS_FINGERPRINT).is_none());
        let found = other_maths(0xaa).expect("another machine's arithmetic");
        assert_eq!(found.code, "guard.golden_other_maths");
        assert_eq!(found.severity, "warning");
        assert!(
            found.message.contains("00000000000000aa"),
            "{}",
            found.message
        );
        assert!(found.message.contains(&maths()), "{}", found.message);
    }

    fn files(names: &[&str]) -> Vec<String> {
        strings(names)
    }

    #[test]
    fn the_docs_rule_looks_at_simulation_sources_only() {
        assert!(is_sim_source("crates/il_core/src/scalar.rs"));
        assert!(is_sim_source("crates/il_sim_battle/src/systems/combat.rs"));
        assert!(is_sim_source("crates/il_sim_campaign/src/lib.rs"));
        assert!(is_sim_source("crates/il_data/src/schema.rs"));
        assert!(is_sim_source("crates/il_ai/src/lib.rs"));
        // Tests and benches of a sim crate, and every other crate, are not.
        assert!(!is_sim_source("crates/il_sim_battle/tests/morale.rs"));
        assert!(!is_sim_source("crates/il_core/benches/hash.rs"));
        assert!(!is_sim_source("crates/il_core/Cargo.toml"));
        assert!(!is_sim_source("crates/il_cli/src/guard.rs"));
        assert!(!is_sim_source("crates/il_render/src/lib.rs"));
        assert!(!is_sim_source("game/content/rules/combat.json5"));

        let sim = "crates/il_sim_battle/src/systems/combat.rs";
        assert_eq!(docs_rule(&files(&[sim, "crates/il_cli/src/cli.rs"])), [sim]);
        assert!(docs_rule(&files(&[sim, "docs/05-simulation-spec.md"])).is_empty());
        assert!(docs_rule(&files(&["crates/il_cli/src/cli.rs", "README.md"])).is_empty());
        assert!(docs_rule(&[]).is_empty());
    }

    #[test]
    fn a_moved_golden_needs_its_reason_in_a_commit() {
        let moved = files(&[
            "tests/golden/hash_logs/windows/perf_10k.txt",
            "docs/04-tdd.md",
        ]);
        assert!(bless_reason_missing(
            &moved,
            "T9-001: faster spears\n\nBody.\n"
        ));
        assert!(bless_reason_missing(&moved, "Hash-bless:\n"));
        assert!(!bless_reason_missing(
            &moved,
            "T9-001: faster spears\n\nHash-bless: spears reach further (SIM-CMB-004)\n"
        ));
        // The list of blessings is not a golden, and nothing moved is fine.
        assert!(!bless_reason_missing(
            &files(&["tests/golden/hash_logs/blessings.md"]),
            ""
        ));
        assert!(!bless_reason_missing(&files(&["docs/04-tdd.md"]), ""));
    }

    #[test]
    fn logs_differ_at_the_first_tick_that_does() {
        let a = "100,aa\n200,bb\n300,cc\n";
        assert_eq!(first_difference(a, a), None);
        assert_eq!(first_difference(a, "100,aa\r\n200,bb\r\n300,cc\r\n"), None);
        assert_eq!(
            first_difference(a, "100,aa\n200,xx\n300,cc\n").as_deref(),
            Some("200")
        );
        assert_eq!(
            first_difference(a, "100,aa\n200,bb\n").as_deref(),
            Some("300")
        );
        assert_eq!(first_difference("", a).as_deref(), Some("100"));
    }

    #[test]
    fn changed_files_name_their_packages() {
        assert_eq!(
            changed_packages(&files(&[
                "crates/il_cli/src/guard.rs",
                "crates/il_cli/tests/guard.rs",
                "crates/il_core/src/lib.rs",
                "tests/tests/content.rs",
                "game/rules/src/lib.rs",
                "docs/04-tdd.md",
                "game/content/units/hastati.json5",
            ])),
            ["game_rules", "il_cli", "il_core", "il_tests"]
        );
        assert!(changed_packages(&files(&["docs/04-tdd.md"])).is_empty());
    }

    #[test]
    fn a_profile_narrows_the_packages_and_the_steps() {
        assert_eq!(Profile::Full.packages(), ["--workspace"]);
        let headless = Profile::Headless.packages();
        assert_eq!(headless.len(), HEADLESS.len() * 2 + 1);
        assert_eq!(
            headless.last().map(String::as_str),
            Some("--no-default-features")
        );
        assert!(!headless.iter().any(|p| GRAPHICS.contains(&p.as_str())));
        assert_eq!(Profile::Graphics.packages().len(), GRAPHICS.len() * 2);
        assert!(STEPS.iter().all(|s| Profile::Headless.runs(s)));
        assert!(Profile::Graphics.runs("tests") && !Profile::Graphics.runs("hash_goldens"));
        assert!(Profile::parse("graphic").is_err());
        // The bench lines of CI: three on the whole workspace, one headless.
        assert_eq!(bench_lines(Profile::Full).len(), 3);
        assert_eq!(bench_lines(Profile::Headless).len(), 1);
        assert!(bench_lines(Profile::Headless)[0].contains(&"--memory".to_string()));
        // Against the baseline a run keeps the command's default length,
        // the one its key was recorded over.
        for line in bench_lines(Profile::Full) {
            assert!(!line.contains(&"--ticks".to_string()), "{line:?}");
        }
    }

    #[test]
    fn only_the_steps_that_build_il_cli_move_it_aside() {
        let mut opts = GuardOptions::new(".");
        assert!(builds_il_cli(&opts));
        opts.quick = true;
        assert!(!builds_il_cli(&opts));
        opts.quick = false;
        opts.only = vec!["dep_rules".to_string(), "hash_goldens".to_string()];
        assert!(!builds_il_cli(&opts));
        opts.only = vec!["bench".to_string()];
        assert!(builds_il_cli(&opts));
        // The graphics profile has no bench step.
        opts.profile = Profile::Graphics;
        assert!(!builds_il_cli(&opts));
        opts.only = vec!["tests".to_string()];
        assert!(builds_il_cli(&opts));
        opts.skip = vec!["tests".to_string()];
        assert!(!builds_il_cli(&opts));
        // A program outside this workspace's target folder stays put.
        assert!(step_aside(Path::new("no/such/workspace")).is_none());
    }

    #[test]
    fn only_and_skip_choose_among_the_steps() {
        let mut opts = GuardOptions::new(".");
        assert_eq!(wanted(&opts).unwrap(), STEPS.to_vec());
        opts.skip = vec!["tests".to_string(), "bench".to_string()];
        assert_eq!(wanted(&opts).unwrap().len(), STEPS.len() - 2);
        opts.only = vec!["dep_rule".to_string()];
        let err = wanted(&opts).unwrap_err().to_string();
        assert!(err.contains("did you mean dep_rules?"), "{err}");
    }
}
