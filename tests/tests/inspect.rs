//! T4-013: `il_cli inspect` on every file the result test walks (every
//! scenario under `tests/scenarios/` and every band file), to its end or
//! 3,000 ticks. The observation of the last tick validates against the
//! observation schema and reconciles with the battle's result at that tick,
//! the `BattleResult` `il_cli autoresolve` prints: per regiment the living
//! soldiers are the result's survivors, per side the dead and the fled are
//! the result's sums, and the totals are the summary's.

use std::path::PathBuf;

use il_cli::autoresolve::AiPlayers;
use il_cli::inspect::{InspectOptions, inspect, inspect_with};
use il_cli::observe::Detail;
use serde_json::Value;

fn options(scenario: PathBuf, out: PathBuf) -> InspectOptions {
    InspectOptions {
        scenario,
        at_tick: 3_000,
        every: Some(1_000),
        ai: AiPlayers::parse("none").unwrap(),
        detail: Detail::Regiments,
        max_soldiers: 2_000,
        events: true,
        trace: vec![0],
        out: Some(out),
        threads: 1,
        content_root: il_tests::game_root(),
        mods: Vec::new(),
    }
}

fn lines(path: &std::path::Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn every_inspection_validates_and_reconciles_with_the_result() {
    let schema = std::fs::read_to_string(
        il_tests::workspace_root().join("docs/schemas/observation.schema.json"),
    )
    .unwrap();
    let files: Vec<_> = il_tests::scenario_files()
        .into_iter()
        .chain(il_tests::band_scenario_files())
        .collect();
    assert!(files.len() >= 10, "{files:?}");
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("inspect");
    let _ = std::fs::remove_dir_all(&scratch);
    let mut ended = 0;
    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let out = scratch.join(&name);
        let mut text = Vec::new();
        let report = inspect(&options(path.clone(), out.clone()), &mut text)
            .unwrap_or_else(|e| panic!("{name}: {e:#}"));
        ended += usize::from(report.ended);
        assert!(report.last_tick <= 3_000, "{name}");
        assert!(report.ended || report.last_tick == 3_000, "{name}");

        // The observations: one per thousand ticks reached, and the last
        // tick whatever it is; each is what the schema says.
        let observations = lines(&out.join("observations.jsonl"));
        assert_eq!(observations.len(), report.observations.len(), "{name}");
        for (o, (tick, hash)) in observations.iter().zip(&report.observations) {
            let problems = il_data::schema::validate_free(&schema, o);
            assert!(problems.is_empty(), "{name} tick {tick}: {problems:?}");
            assert_eq!(o["tick"], *tick, "{name}");
            assert_eq!(o["hash"], hash.to_string(), "{name}");
            assert_eq!(o["view"], "debug", "{name}");
        }
        let last = observations.last().expect("an observation");
        assert_eq!(last["tick"], report.last_tick, "{name}");
        assert_eq!(last["hash"], report.hash.to_string(), "{name}");
        if report.ended {
            assert_eq!(last["phase"], "Ended", "{name}");
        }

        // The last observation against the result at that tick. The two
        // count a soldier that withdrew differently: the result keeps it
        // among the survivors, the observation (as the casualties line of
        // the HUD) among those who left the field.
        let result = &report.result;
        let regiments = last["regiments"].as_array().unwrap();
        let sides = last["sides"].as_array().unwrap();
        assert_eq!(sides.len(), result.sides.len(), "{name}");
        let count = |v: &Value| v.as_u64().unwrap();
        let (mut killed, mut left, mut rows) = (0u64, 0u64, 0usize);
        for (s, side) in result.sides.iter().enumerate() {
            let seen = &sides[s];
            assert_eq!(seen["side"], s, "{name}");
            // A reinforcement group that has not arrived is in the result
            // (in full, as survivors) and not yet in the field.
            let arrived: Vec<_> = side.regiments.iter().filter(|r| r.arrived).collect();
            let sum = |f: fn(&il_sim_battle::RegimentResult) -> u16| -> u64 {
                arrived.iter().map(|r| u64::from(f(r))).sum()
            };
            assert_eq!(
                count(&seen["killed"]),
                sum(|r| r.killed),
                "{name}: side {s} killed"
            );
            assert_eq!(
                count(&seen["alive"]) + count(&seen["fled"]),
                sum(|r| r.survivors) + sum(|r| r.fled),
                "{name}: side {s}, in the field or gone from it"
            );
            let withdrawn = count(&seen["fled"])
                .checked_sub(sum(|r| r.fled))
                .unwrap_or_else(|| panic!("{name}: side {s} fled"));
            assert_eq!(
                count(&seen["alive"]) + withdrawn,
                sum(|r| r.survivors),
                "{name}: side {s} alive"
            );
            killed += count(&seen["killed"]);
            left += count(&seen["fled"]) - withdrawn;
            // Regiment by regiment: the result's rows of a side stand in
            // the order of the battle's regiment ids.
            let mut own: Vec<&Value> = regiments.iter().filter(|o| o["side"] == s).collect();
            own.sort_by_key(|o| count(&o["id"]));
            assert_eq!(own.len(), arrived.len(), "{name}: side {s} regiments");
            for (row, r) in own.iter().zip(&arrived) {
                assert_eq!(row["initial"], r.initial, "{name}: regiment {}", row["id"]);
                assert!(
                    count(&row["strength"]) <= u64::from(r.survivors),
                    "{name}: regiment {}",
                    row["id"]
                );
                if withdrawn == 0 {
                    assert_eq!(
                        row["strength"], r.survivors,
                        "{name}: regiment {}",
                        row["id"]
                    );
                }
                let groups: u64 = row["groups"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|g| count(&g["alive"]))
                    .sum();
                assert_eq!(
                    groups,
                    count(&row["strength"]),
                    "{name}: regiment {}",
                    row["id"]
                );
            }
            rows += own.len();
        }
        assert_eq!(rows, regiments.len(), "{name}: a regiment of no side");
        assert_eq!(killed, u64::from(result.summary.total_killed), "{name}");
        assert_eq!(left, u64::from(result.summary.total_fled), "{name}");

        // The events are the battle's, tick by tick, and the trace has a
        // line for every tick stepped.
        let events = lines(&out.join("events.jsonl"));
        assert_eq!(Some(events.len() as u64), report.events, "{name}");
        let mut at = 0;
        for e in &events {
            let tick = e["tick"].as_u64().unwrap();
            assert!(tick >= at && tick <= u64::from(report.last_tick), "{name}");
            at = tick;
            assert!(
                e["event"].is_object() || e["event"].is_string(),
                "{name}: {e}"
            );
        }
        let trace = lines(&out.join("trace_regiment_0.jsonl"));
        assert_eq!(trace.len() as u32, report.last_tick, "{name}");
        let end = trace.last().expect("a trace line");
        assert_eq!(end["tick"], report.last_tick, "{name}");
        assert_eq!(end["hash"], report.hash.to_string(), "{name}");
        let row = regiments.iter().find(|o| o["id"] == 0).unwrap();
        assert_eq!(&end["regiment"], row, "{name}: the trace's last line");
    }
    assert!(ended >= 3, "only {ended} battles ended within 3,000 ticks");
}

/// T5-080's Done when, on `ai_skirmish_300`: the summary's rows are the
/// observation's values, a trace's factor rates sum to the morale's change
/// over the tick, and a plan in stand-off names its reason.
#[test]
fn a_battle_reads_as_a_table_with_its_morale_and_its_plan_explained() {
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("inspect_summary");
    let _ = std::fs::remove_dir_all(&scratch);
    let mut opts = options(
        il_tests::scenario_dir().join("ai_skirmish_300.json5"),
        scratch.clone(),
    );
    opts.at_tick = 1_500;
    opts.every = Some(500);
    opts.events = false;
    opts.trace = vec![0, 3];
    let mut text = Vec::new();
    let report = inspect_with(&opts, true, &mut text).unwrap_or_else(|e| panic!("{e:#}"));
    let text = String::from_utf8(text).unwrap();
    let observations = lines(&scratch.join("observations.jsonl"));
    assert_eq!(observations.len(), 3);

    // ---- the summary ----------------------------------------------------
    let rows = lines(&scratch.join("summary.jsonl"));
    assert_eq!(report.summary, Some(rows.len() as u64));
    assert_eq!(il_cli::inspect::data(&opts, &report)["summary"], rows.len());
    let mut next = rows.iter();
    for o in &observations {
        assert!(
            text.contains(&format!("tick {} (Battle)", o["tick"])),
            "{text}"
        );
        for r in o["regiments"].as_array().unwrap() {
            let row = next.next().expect("a row per regiment per observation");
            assert_eq!(row["tick"], o["tick"]);
            for key in [
                "id",
                "side",
                "unit",
                "pos",
                "strength",
                "initial",
                "morale",
                "morale_state",
                "fatigue",
                "fatigue_state",
                "engaged",
            ] {
                assert_eq!(row[key], r[key], "tick {} {key}", o["tick"]);
            }
            assert_eq!(row["order"], r["order"]["kind"]);
            // The printed line carries the same regiment.
            let printed = format!(
                "{:>4} {:>4}  {:<28}",
                r["id"].to_string(),
                r["side"].to_string(),
                r["unit"].as_str().unwrap()
            );
            assert!(text.contains(&printed), "{printed:?} is not in\n{text}");
        }
    }
    assert!(next.next().is_none(), "more rows than regiments");
    // Without the flag nothing of it is written or printed.
    let plain = scratch.join("plain");
    let mut quiet = options(opts.scenario.clone(), plain.clone());
    quiet.at_tick = 20;
    quiet.every = None;
    let mut text = Vec::new();
    let report = inspect(&quiet, &mut text).unwrap();
    assert_eq!(report.summary, None);
    assert!(!plain.join("summary.jsonl").exists());
    assert!(!String::from_utf8(text).unwrap().contains("morale"));

    // ---- the trace ------------------------------------------------------
    for id in [0, 3] {
        let trace = lines(&scratch.join(format!("trace_regiment_{id}.jsonl")));
        assert_eq!(trace.len(), 1_500);
        let (mut moved, mut cut) = (0, 0);
        for line in &trace {
            let m = &line["morale"];
            let number = |v: &Value| v.as_f64().unwrap_or_else(|| panic!("{line}"));
            let factors = m["factors"].as_object().expect("the factors");
            assert_eq!(factors.len(), 14);
            let rate: f64 = factors.values().map(number).sum();
            // The tick's morale is the regiment's own on the same line.
            assert_eq!(
                m["after"], line["regiment"]["morale"],
                "tick {}",
                line["tick"]
            );
            if m["clamped"] == true {
                cut += 1;
                continue;
            }
            let change = number(&m["after"]) - number(&m["before"]);
            let summed = (rate + number(&m["status"])) / 20.0 - number(&m["shocks"]);
            // Sixteen values rounded to four decimals each.
            assert!(
                (change - summed).abs() < 2e-3,
                "regiment {id} tick {}: {change} against {summed}: {m}",
                line["tick"]
            );
            if change.abs() > 1e-3 {
                moved += 1;
            }
        }
        // Morale starts at `morale_base` and climbs to 100 out of danger:
        // ticks that move, then ticks cut at the ceiling.
        assert!(moved > 100, "regiment {id}: {moved} ticks moved");
        assert!(cut > 100, "regiment {id}: {cut} ticks cut");
    }

    // ---- the plan -------------------------------------------------------
    let mut in_standoff = 0;
    for o in &observations {
        for plan in o["plans"].as_array().unwrap() {
            assert_eq!(plan["stance"], "Attack", "{plan}");
            let line = &plan["line"];
            let why: Vec<&str> = line["holding_for"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| w.as_str().unwrap())
                .collect();
            match line["advance"].as_str() {
                Some("holding") => assert!(!why.is_empty(), "{plan}"),
                _ => assert!(why.is_empty(), "{plan}"),
            }
            if why.contains(&"not_dressed") {
                assert!(line["lag"].as_f64() > line["lag_limit"].as_f64(), "{plan}");
                assert!(line["to_strike"].as_f64() > line["goal"].as_f64(), "{plan}");
            }
            let Some(standoff) = plan["standoff"].as_object() else {
                continue;
            };
            in_standoff += 1;
            // A line in stand-off says how long and why.
            let since = standoff["since"].as_u64().unwrap();
            assert_eq!(
                standoff["ticks"].as_u64().unwrap(),
                o["tick"].as_u64().unwrap() - since
            );
            assert_eq!(standoff["max_ticks"], 2_400);
            assert_eq!(line["advance"], "holding", "{plan}");
            assert!(
                why.iter()
                    .all(|w| ["waiting_for_missiles", "resting"].contains(w)),
                "{plan}"
            );
            assert!(
                line["to_strike"].as_f64() <= line["goal"].as_f64(),
                "{plan}"
            );
            if why.contains(&"resting") {
                assert!(line["fatigue"].as_f64().unwrap() > 0.0, "{plan}");
            }
        }
    }
    assert!(in_standoff >= 2, "{in_standoff} plans in stand-off");
}
