//! Diagnostic codes of the tool itself (T4-010, Agent Interface Spec §5.1,
//! TDD §3.5): the areas `check` (a check that ran and did not hold; exit
//! code 1) and `cli` (the invocation and the environment; exit code 2, or 3
//! for a missing capability). [`all`] chains every table of the engine.

use il_data::codes::CodeInfo;

il_data::codes! {
    // ----------------------------------------------------------------- check
    BAND_NOT_HELD = "check.band_not_held", "An outcome band that did not hold",
        "A band file asserts how often something must happen over its seeds (a side wins, a regiment routs early, casualties stay within a range), and it happened less often than the assertion needs. The command's `data` lists every file, assertion and seed.",
        "Read the assertion and the per-seed outcomes in `data`, then change the content the battle reads (unit stats, rules) or, if the expectation was wrong, the band.";
    REPLAY_DIVERGED = "check.replay_diverged", "A replay that no longer reproduces",
        "Re-simulating the recording gave a different state hash at some tick: the simulation is not deterministic for this input, or the content or the engine changed since it was recorded.",
        "Run the scenario twice with `il_cli run` at one and at eight threads to tell a determinism fault from a changed rule; `data.verify.divergence` names the first differing tick.";
    BENCH_REGRESSION = "check.bench_regression", "A stage slower than the baseline allows",
        "With `--strict` a stage whose mean time is more than 20 % over the recorded baseline fails the command. Timings only mean something on the machine the baseline was recorded on.",
        "Profile the stage the message names; if the slowdown is intended, record a new baseline on the target machine.";
    WARNINGS_DENIED = "check.warnings_denied", "Warnings, with warnings denied",
        "The check found no error, but it was asked to treat warnings as failures and there are some.",
        "Fix the warnings listed beside this entry, or run without `--deny-warnings`.";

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
    CONTENT_DIFFERS = "cli.content_differs", "A replay recorded with other content",
        "The loaded content's hash differs from the one stored in the replay, so its hashes are not expected to match.",
        "Load the mods the replay names, or pass `--force` to verify anyway.";
    UNKNOWN_CODE = "cli.unknown_code", "A diagnostic code that does not exist",
        "`il_cli explain` was asked for a code that is not in the engine's tables.",
        "Run `il_cli explain --list` for every code.";
    CAPABILITY_MISSING = "cli.capability_missing", "This machine cannot do that",
        "The command needs something the machine lacks, such as a graphics adapter or an audio device. Exit code 3: the game is not at fault.",
        "Run the command on a machine that has the capability, or skip the check here.";
    FAILED = "cli.failed", "The command stopped",
        "The command could not go on, for a reason none of the other codes names. The message carries the cause chain.",
        "Read the message; it names what the command was doing and why that failed.";
}

/// Every code of the engine with its explain entry, sorted by code:
/// `il_data`'s, `il_sim_battle`'s and this crate's tables.
pub fn all() -> Vec<CodeInfo> {
    let mut out: Vec<CodeInfo> = il_data::codes::ALL
        .iter()
        .chain(il_sim_battle::codes::ALL)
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
    const AREAS: [&str; 10] = [
        "schema", "content", "merge", "mod", "locale", "map", "setup", "command", "check", "cli",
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
                ["check", "cli"].contains(&info.code.area()),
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
