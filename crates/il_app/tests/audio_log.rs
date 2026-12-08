//! The sound log says what a player would hear (T4-033, Agent Interface
//! Spec §7.4, REQ-AGT-023, REQ-AUD-001, 002).
//!
//! These are the checks docs/08 §4h asked an ear for, made from the log of
//! `tests/scenarios/ai_skirmish_300.json5` heard from a ladder of cameras: a
//! charge shout for every charge, no single effect at or beyond the far
//! zoom, the roar following the engaged soldiers and silent with nobody
//! engaged, the rate limits held, and nothing heard from outside the
//! listener's range. The battle is stepped with no window and no renderer
//! (`il_app::audio_log::log_scenario`), so the tests run wherever the
//! simulation does; the last two run the built binary, as an agent does.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex, OnceLock};

use glam::Vec2;
use il_app::audio_log::{self, LogRun};
use il_audio::MAX_PLAYS_PER_FRAME;
use il_cli::session::SessionCore;
use il_data::{Registries, SoundEvent, SoundSet};
use il_render::Camera;
use il_sim_battle::components::MoraleState;
use il_sim_battle::{BattleEvent, BattleWorld, NoopObserver};
use serde_json::Value;

const LOG_SCHEMA: &str = include_str!("../../../docs/schemas/audio-log.schema.json");
const SKIRMISH: &str = "tests/scenarios/ai_skirmish_300.json5";
const SCREEN: (u32, u32) = (1280, 800);
/// The middle of the field the two armies meet on.
const FIELD: [f32; 2] = [420.0, 150.0];
/// More ticks than the battle lasts: every run is of the whole battle.
const WHOLE_BATTLE: u32 = 20_000;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn regs() -> Arc<Registries> {
    static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
    REGS.get_or_init(|| {
        il_cli::load_registries_with_mods(&root().join("game"), &[])
            .expect("the flagship content loads")
    })
    .clone()
}

/// The flagship's one sound set.
fn sound_set() -> SoundSet {
    regs()
        .sound_sets
        .iter()
        .next()
        .expect("a sound set")
        .1
        .clone()
}

fn camera(center: [f32; 2], zoom: f32) -> Camera {
    let mut camera = Camera::new(Vec2::new(center[0], center[1]));
    camera.zoom = zoom;
    camera
}

/// The raw log of the whole battle heard from a camera that does not move.
fn log_bytes(center: [f32; 2], zoom: f32, threads: usize) -> Vec<u8> {
    audio_log::log_scenario(LogRun {
        scenario: &root().join(SKIRMISH),
        content_root: &root().join("game"),
        regs: regs(),
        ai: Vec::new(),
        threads,
        ticks: WHOLE_BATTLE,
        observer: None,
        screen: SCREEN,
        listener: audio_log::fixed(camera(center, zoom)),
    })
    .expect("the battle is heard")
}

/// A log as its lines, every one checked against the schema.
fn parsed(bytes: &[u8]) -> Vec<Value> {
    let text = std::str::from_utf8(bytes).expect("the log is UTF-8");
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{l}: {e}")))
        .collect();
    for line in &lines {
        let problems = il_data::schema::validate_free(LOG_SCHEMA, line);
        assert!(problems.is_empty(), "{line}: {problems:?}");
    }
    assert_eq!(lines[0]["record"], "header", "the header comes first");
    assert_eq!(
        lines.iter().filter(|l| l["record"] == "header").count(),
        1,
        "one battle, one header"
    );
    lines
}

/// The log heard from `center` at `zoom`, made once per camera.
fn heard(center: [f32; 2], zoom: f32) -> Arc<Vec<Value>> {
    static LOGS: OnceLock<Mutex<BTreeMap<String, Arc<Vec<Value>>>>> = OnceLock::new();
    let key = format!("{center:?}@{zoom}");
    let logs = LOGS.get_or_init(Default::default);
    if let Some(log) = logs.lock().unwrap().get(&key) {
        return log.clone();
    }
    // Made outside the lock: two tests may make the same log, and both get
    // the same lines.
    let log = Arc::new(parsed(&log_bytes(center, zoom, 1)));
    logs.lock().unwrap().entry(key).or_insert(log).clone()
}

fn of<'a>(log: &'a [Value], record: &str) -> Vec<&'a Value> {
    log.iter().filter(|l| l["record"] == record).collect()
}

fn text<'a>(line: &'a Value, key: &str) -> &'a str {
    line[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} of {line}"))
}

fn int(line: &Value, key: &str) -> u64 {
    line[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} of {line}"))
}

fn num(line: &Value, key: &str) -> f64 {
    line[key]
        .as_f64()
        .unwrap_or_else(|| panic!("{key} of {line}"))
}

/// The kind of a battle event that asks for a sound (the log's `source`);
/// `None` for the events that are silent by design (TDD §12).
fn asks_for_a_sound(e: &BattleEvent) -> Option<&'static str> {
    Some(match e {
        BattleEvent::Charge { .. } => "Charge",
        BattleEvent::Engaged { .. } => "Engaged",
        BattleEvent::VolleyFired { .. } => "VolleyFired",
        BattleEvent::ProjectileLanded { hit: true, .. } => "ProjectileLanded",
        BattleEvent::SoldierDied { .. } => "SoldierDied",
        BattleEvent::MoraleChanged {
            to: MoraleState::Routing,
            ..
        } => "MoraleChanged",
        BattleEvent::Rallied { .. } => "Rallied",
        BattleEvent::Shattered { .. } => "Shattered",
        BattleEvent::GeneralDied { .. } => "GeneralDied",
        BattleEvent::AbilityUsed { .. } => "AbilityUsed",
        BattleEvent::PhaseChanged { .. } => "PhaseChanged",
        BattleEvent::Ended { .. } => "Ended",
        _ => return None,
    })
}

/// The battle played on its own, with no router: how many events of each
/// kind asked for a sound in each tick.
fn asked() -> &'static BTreeMap<(u64, &'static str), u64> {
    static ASKED: OnceLock<BTreeMap<(u64, &'static str), u64>> = OnceLock::new();
    ASKED.get_or_init(|| {
        let scenario = il_cli::load_scenario(&root().join(SKIRMISH)).expect("the scenario loads");
        let world = BattleWorld::new(&scenario.setup, regs()).expect("the battle sets up");
        let mut core = SessionCore::new(world, scenario.script(), Vec::new());
        let mut asked = BTreeMap::new();
        while !core.ended() && core.world.tick().0 < WHOLE_BATTLE {
            let out = core.step(&mut NoopObserver);
            let tick = u64::from(core.world.tick().0);
            for source in out.events.iter().filter_map(asks_for_a_sound) {
                *asked.entry((tick, source)).or_insert(0) += 1;
            }
        }
        assert!(
            core.ended(),
            "the skirmish ends inside {WHOLE_BATTLE} ticks"
        );
        asked
    })
}

/// The decisions of a log counted as [`asked`] counts the events.
fn decided(log: &[Value]) -> BTreeMap<(u64, &'static str), u64> {
    let sources: Vec<&'static str> = asked().keys().map(|(_, s)| *s).collect();
    let mut decided = BTreeMap::new();
    for line in log
        .iter()
        .filter(|l| l["record"] == "play" || l["record"] == "drop")
    {
        let source = text(line, "source");
        let known = sources
            .iter()
            .find(|s| **s == source)
            .unwrap_or_else(|| panic!("a decision for {source}, which the battle never emitted"));
        *decided.entry((int(line, "tick"), *known)).or_insert(0) += 1;
    }
    decided
}

/// REQ-AUD-001: every event that asks for a sound gets exactly one decision,
/// in its own tick, from any camera: nothing is lost without a reason, and
/// nothing is invented.
#[test]
fn every_asking_event_is_a_play_or_a_reasoned_drop() {
    let asked = asked();
    for (center, zoom) in [
        (FIELD, 2.0),
        (FIELD, 6.0),
        (FIELD, 24.0),
        ([60.0, 560.0], 24.0),
    ] {
        let log = heard(center, zoom);
        assert_eq!(
            &decided(&log),
            asked,
            "the decisions heard from {center:?} at zoom {zoom}"
        );
        for line in of(&log, "play").into_iter().chain(of(&log, "drop")) {
            assert_eq!(
                int(line, "frame"),
                int(line, "tick") * audio_log::FRAMES_PER_TICK,
                "a tick is heard in its first counted frame: {line}"
            );
        }
    }
}

/// docs/08 §4h: "a charge shout per charge". With the whole field in view
/// every charge is a shout, or was dropped because a shout of the same kind
/// was still inside its interval or its voices.
#[test]
fn every_charge_is_a_shout() {
    let charges: u64 = asked()
        .iter()
        .filter(|((_, source), _)| *source == "Charge")
        .map(|(_, n)| n)
        .sum();
    assert!(charges >= 2, "the skirmish has charges to hear: {charges}");
    let log = heard(FIELD, 6.0);
    let from_charges: Vec<&Value> = log
        .iter()
        .filter(|l| l.get("source").is_some_and(|s| s == "Charge"))
        .collect();
    assert_eq!(from_charges.len() as u64, charges);
    let mut shouts = 0;
    for line in from_charges {
        let event = text(line, "event");
        assert!(
            event == "charge" || event == "cavalry_charge",
            "a charge is a charge shout: {line}"
        );
        assert!(
            line["regiment"].is_u64() && line["pos"].is_object(),
            "{line}"
        );
        if line["record"] == "play" {
            shouts += 1;
            let sample = text(line, "sample");
            assert!(sample.contains("charge"), "{line}");
            assert!(num(line, "gain") > 0.0, "{line}");
        } else {
            let reason = text(line, "reason");
            assert!(
                ["interval", "event_voices", "set_voices", "frame_cap"].contains(&reason),
                "the whole field is in view and near enough: {line}"
            );
        }
    }
    assert!(shouts >= 2, "{shouts} of {charges} charges were heard");
}

/// REQ-AUD-002, docs/08 §4h: "at the far zoom only the roar". At the far
/// zoom (3 pixels a metre) and beyond it no single sound starts; every one
/// asked for is dropped for the zoom, unless it had no place to be heard
/// from or no sample at all. A step inside the far zoom they play.
#[test]
fn nothing_single_plays_at_or_beyond_the_far_zoom() {
    let far = f64::from(sound_set().zoom.far);
    assert_eq!(far, 3.0);
    for zoom in [2.0, 3.0] {
        let log = heard(FIELD, zoom);
        assert!(of(&log, "play").is_empty(), "plays at zoom {zoom}");
        let drops = of(&log, "drop");
        assert!(!drops.is_empty());
        for line in &drops {
            let reason = text(line, "reason");
            assert!(
                ["zoom", "culled", "no_sample"].contains(&reason),
                "at zoom {zoom}: {line}"
            );
        }
        assert!(
            drops.iter().any(|l| l["reason"] == "zoom"),
            "the far zoom is the reason given"
        );
        for line in of(&log, "mix") {
            assert_eq!(num(line, "zoom"), f64::from(zoom));
            assert_eq!(num(line, "effects_gain"), 0.0, "{line}");
        }
        // The roar is what is left to hear.
        assert!(of(&log, "mix").iter().any(|l| num(l, "roar_gain") > 0.0));
    }
    let inside = heard(FIELD, 3.5);
    assert!(
        !of(&inside, "play").is_empty(),
        "plays just inside the far zoom"
    );
    assert!(of(&inside, "drop").iter().all(|l| l["reason"] != "zoom"));
    for line in of(&inside, "mix") {
        assert!(num(line, "effects_gain") > 0.0, "{line}");
    }
}

/// REQ-AUD-002, docs/08 §4h: "the roar rises with the fighting and is
/// silent with nobody engaged". Every `mix` record carries the engaged
/// soldiers and the roar's gain: the gain is the formula's, it never falls
/// while the engaged count rises, and it is 0 at 0.
#[test]
fn the_roar_follows_the_engaged_count() {
    let set = sound_set();
    for zoom in [2.0f32, 12.0] {
        let log = heard(FIELD, zoom);
        let mixes = of(&log, "mix");
        assert!(mixes.len() >= 3, "the mix moved: {} records", mixes.len());
        assert_eq!(int(mixes[0], "engaged"), 0, "nobody fights at tick 1");
        assert_eq!(num(mixes[0], "roar_gain"), 0.0);
        let near = il_audio::near_weight(zoom, set.zoom.far, set.zoom.near);
        let mut by_engaged: Vec<(u64, f64)> = Vec::new();
        for line in &mixes {
            let engaged = int(line, "engaged");
            let gain = num(line, "roar_gain");
            let formula = il_audio::roar_gain(engaged as u32, set.roar.ref_engaged, near);
            assert!(
                (gain - f64::from(formula)).abs() < 0.001,
                "{line}: the formula gives {formula}"
            );
            if engaged == 0 {
                assert_eq!(gain, 0.0, "{line}");
            }
            if engaged >= 10 {
                assert!(gain > 0.0, "{line}");
            }
            assert!((num(line, "near") - f64::from(near)).abs() < 0.001);
            by_engaged.push((engaged, gain));
        }
        by_engaged.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for pair in by_engaged.windows(2) {
            assert!(pair[0].1 <= pair[1].1, "more engaged, less roar: {pair:?}");
        }
        let loudest = by_engaged.last().expect("mix records");
        assert!(loudest.0 > 50 && loudest.1 > 0.02, "{loudest:?}");
        // A record is written only when a gain has moved by more than 0.01.
        for pair in mixes.windows(2) {
            let moved = (num(pair[0], "roar_gain") - num(pair[1], "roar_gain")).abs()
                + (num(pair[0], "effects_gain") - num(pair[1], "effects_gain")).abs();
            assert!(moved > 0.009, "{} then {}", pair[0], pair[1]);
        }
    }
}

/// The limits of one sound event, by its name in the log.
fn limits(set: &SoundSet) -> BTreeMap<&'static str, (u64, usize)> {
    SoundEvent::ALL
        .iter()
        .filter_map(|e| {
            let sounds = set.events.get(e)?;
            Some((
                e.key(),
                (
                    u64::from(sounds.min_interval_ms),
                    usize::from(sounds.max_voices),
                ),
            ))
        })
        .collect()
}

/// docs/08 §4h: "no machine-gun of identical sounds". The plays are
/// replayed from the records alone, on the header's frame length: no event
/// starts inside its minimum interval or twice in a frame, never more
/// voices of an event or of the set than their caps, never more than eight
/// starts in a frame; and every drop that names a limit names the one that
/// was full.
#[test]
fn the_rate_limits_hold_when_the_log_is_replayed() {
    let set = sound_set();
    let limits = limits(&set);
    let mut reasons_seen: BTreeMap<String, u64> = BTreeMap::new();
    for zoom in [6.0, 24.0] {
        let log = heard(FIELD, zoom);
        let frame_ms = num(&log[0], "frame_ms");
        assert_eq!(frame_ms, 1000.0 / 60.0);
        // (event, start, end) of every voice still sounding.
        let mut voices: Vec<(String, u64, u64)> = Vec::new();
        let mut last_start: BTreeMap<String, u64> = BTreeMap::new();
        let (mut frame, mut started_in_frame) = (0, 0);
        for line in log
            .iter()
            .filter(|l| l["record"] == "play" || l["record"] == "drop")
        {
            if int(line, "frame") != frame {
                frame = int(line, "frame");
                started_in_frame = 0;
            }
            let now = (frame as f64 * frame_ms).round() as u64;
            voices.retain(|v| v.2 > now);
            let event = text(line, "event").to_string();
            let (min_interval, max_voices) = limits[event.as_str()];
            let of_event = voices.iter().filter(|v| v.0 == event).count();
            let since = last_start.get(&event).map(|at| now - at);
            let inside_interval =
                since.is_some_and(|d| d < min_interval || (d == 0 && min_interval > 0));
            if line["record"] == "play" {
                assert!(!inside_interval, "inside the interval: {line}");
                assert!(of_event < max_voices, "over the event's voices: {line}");
                assert!(
                    voices.len() < usize::from(set.max_voices),
                    "over the set's voices: {line}"
                );
                assert!(started_in_frame < MAX_PLAYS_PER_FRAME, "{line}");
                let length = int(line, "length_ms");
                assert!(length > 0, "{line}");
                voices.push((event.clone(), now, now + length));
                last_start.insert(event, now);
                started_in_frame += 1;
            } else {
                let reason = text(line, "reason");
                *reasons_seen.entry(reason.to_string()).or_insert(0) += 1;
                match reason {
                    "interval" => assert!(inside_interval, "{line}"),
                    "event_voices" => assert_eq!(of_event, max_voices, "{line}"),
                    "set_voices" => {
                        assert_eq!(voices.len(), usize::from(set.max_voices), "{line}");
                    }
                    "frame_cap" => assert_eq!(started_in_frame, MAX_PLAYS_PER_FRAME, "{line}"),
                    "culled" | "no_sample" => {}
                    other => panic!("{other} at zoom {zoom}: {line}"),
                }
            }
        }
    }
    assert!(
        reasons_seen.get("interval").is_some_and(|n| *n > 10),
        "the skirmish has deaths closer together than their interval: {reasons_seen:?}"
    );
}

/// docs/08 §4h: "nothing from off the screen". A placed event is heard only
/// inside the camera's view plus the set's pad, and one outside it is
/// dropped as `culled`, whatever else would have held.
#[test]
fn nothing_is_heard_from_outside_the_listeners_range() {
    let pad = sound_set().cull_pad_m;
    let screen = Vec2::new(SCREEN.0 as f32, SCREEN.1 as f32);
    let mut culled = 0;
    // A close view of the middle of the fight, and one of an empty corner.
    for (center, zoom) in [(FIELD, 24.0), ([60.0, 560.0], 24.0)] {
        let (min, max) = camera(center, zoom).visible_bounds(screen, 0.0);
        let log = heard(center, zoom);
        let mut plays_placed = 0;
        for line in log
            .iter()
            .filter(|l| (l["record"] == "play" || l["record"] == "drop") && l["pos"].is_object())
        {
            let (x, y) = (num(&line["pos"], "x") as f32, num(&line["pos"], "y") as f32);
            // The log rounds a position to a millimetre: leave the edge's
            // own centimetre to neither side.
            let outside = |slack: f32| {
                x < min.x - pad - slack
                    || x > max.x + pad + slack
                    || y < min.y - pad - slack
                    || y > max.y + pad + slack
            };
            let is_culled = line["record"] == "drop" && line["reason"] == "culled";
            if outside(0.01) {
                assert!(is_culled, "outside the range and not culled: {line}");
                culled += 1;
            } else if !outside(-0.01) {
                assert!(!is_culled, "inside the range and culled: {line}");
                if line["record"] == "play" {
                    plays_placed += 1;
                    assert!(num(line, "pan").abs() <= 1.0);
                }
            }
        }
        if center == FIELD {
            assert!(plays_placed > 20, "the fight is heard from its middle");
        } else {
            assert_eq!(plays_placed, 0, "an empty corner hears no placed sound");
            // What has no place is heard everywhere: the battle's phases.
            assert!(
                of(&log, "play").iter().any(|l| l["pos"].is_null()),
                "the phase drum has no place to be out of range of"
            );
        }
    }
    assert!(culled > 100, "{culled} events were out of range");
}

/// The log is the same on every run and with any number of simulation
/// threads: it hangs on ticks, never on a clock.
#[test]
fn two_runs_write_the_same_bytes() {
    let first = log_bytes(FIELD, 12.0, 1);
    assert!(first.len() > 10_000, "{} bytes", first.len());
    assert_eq!(first, log_bytes(FIELD, 12.0, 1));
    assert_eq!(first, log_bytes(FIELD, 12.0, 4), "four threads");
    let header = &parsed(&first)[0];
    assert_eq!(header["sound_set"], "rome:battle");
    assert_eq!(header["device"], "none");
    assert_eq!(header["seed"], 300);
    assert!(header["observer"].is_null(), "both sides are the engine's");
    assert!(text(header, "scenario").ends_with(SKIRMISH));
}

fn app(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_app"))
        .current_dir(root())
        .args(args)
        .env_remove("IL_HIDE_ADAPTERS")
        .output()
        .expect("il_app runs")
}

fn out_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("audio_log")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// `il_app shot --audio-log`: the battle is heard on its way to the shot's
/// tick from the shot's camera, and the file is what the library writes for
/// that camera.
#[test]
fn a_shot_writes_the_log_of_the_battle_up_to_its_tick() {
    let dir = out_dir("shot");
    let file = dir.join("sound.jsonl");
    let output = app(&[
        "shot",
        SKIRMISH,
        "--tick",
        "2000",
        "--camera",
        "{center: {x: 420, y: 150}, zoom: 12}",
        "--out",
        dir.to_str().unwrap(),
        "--adapter",
        "software",
        "--audio-log",
        file.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        said(&output).contains("sound log: ") && said(&output).contains("records to tick 2000"),
        "{}",
        said(&output)
    );
    let written = std::fs::read(&file).expect("the log is written");
    let lines = parsed(&written);
    assert_eq!(lines[0]["scenario"], SKIRMISH);
    assert!(lines.len() > 50, "{} lines", lines.len());
    assert!(lines[1..].iter().all(|l| int(l, "tick") <= 2000));
    assert!(
        lines
            .iter()
            .any(|l| l["record"] == "play" && l["event"] == "charge"),
        "the first charges are before tick 2,000"
    );
    let library = audio_log::log_scenario(LogRun {
        scenario: &root().join(SKIRMISH),
        content_root: &root().join("game"),
        regs: regs(),
        ai: Vec::new(),
        threads: 1,
        ticks: 2000,
        observer: None,
        screen: SCREEN,
        listener: audio_log::fixed(camera(FIELD, 12.0)),
    })
    .expect("the battle is heard");
    // The header names the scenario as each was given it; the rest is equal.
    assert_eq!(parsed(&library)[1..], lines[1..]);

    let refused = app(&[
        "shot",
        "--list",
        "game/shots.json5",
        "--out",
        dir.to_str().unwrap(),
        "--audio-log",
        file.to_str().unwrap(),
    ]);
    assert_eq!(refused.status.code(), Some(2), "a list has many battles");
}

/// `il_app --offscreen --perf-report --audio-log`: the measured ticks are
/// heard, each under its zoom step's camera (the cavalry's first charges
/// are in these forty ticks), and two runs write the same file although
/// their frames are drawn on the wall clock.
#[test]
fn an_offscreen_run_writes_the_log_of_its_measured_ticks() {
    let run = |name: &str| {
        let dir = out_dir(name);
        let file = dir.join("sound.jsonl");
        let report = dir.join("report.json");
        let output = app(&[
            SKIRMISH,
            "--offscreen",
            "--adapter",
            "software",
            "--perf-report",
            report.to_str().unwrap(),
            "--from-tick",
            "1940",
            "--ticks",
            "40",
            "--zoom-sweep",
            "12,2",
            "--audio-log",
            file.to_str().unwrap(),
        ]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        assert!(said(&output).contains("sound log: "), "{}", said(&output));
        std::fs::read(&file).expect("the log is written")
    };
    let first = run("offscreen_a");
    let lines = parsed(&first);
    assert_eq!(lines[0]["frame_ms"], 1000.0 / 60.0);
    assert_eq!(
        lines[1]["record"], "mix",
        "the first heard tick reports the mix"
    );
    assert_eq!(int(&lines[1], "tick"), 1941);
    for line in &lines[1..] {
        let tick = int(line, "tick");
        assert!((1941..=1980).contains(&tick), "{line}");
        if line["record"] == "mix" {
            // Twenty ticks at zoom 12, then twenty at the far zoom.
            let zoom = if tick <= 1959 { 12.0 } else { 2.0 };
            assert_eq!(num(line, "zoom"), zoom, "{line}");
        }
        if line["record"] == "play" {
            assert!(tick <= 1959, "nothing single plays at zoom 2: {line}");
        }
    }
    assert!(lines.iter().any(|l| l["record"] == "play"));
    assert!(lines.iter().any(|l| l["reason"] == "zoom"));
    assert_eq!(first, run("offscreen_b"), "two runs, one log");
}
