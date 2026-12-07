//! The timing criteria of the agent tools (T4-021, T4-013; owner's decision
//! of 2026-12-07): measured, with their real limits, on the target PC in
//! release, and never at push time. Every test here is `#[ignore]`:
//!
//! ```text
//! cargo test --release -p il_cli --test timing -- --ignored --nocapture
//! ```
//!
//! Each writes its figures under `target/timing/`; the copies under
//! `docs/evidence/phase4/` are the evidence the task list points at. The
//! nightly runs the same command and only warns: a CI runner is not the
//! target PC.

// A stopwatch around finished work: nothing here feeds a simulation.
#![allow(clippy::disallowed_methods, clippy::float_arithmetic)]

use std::path::PathBuf;
use std::time::Instant;

use il_cli::autoresolve::AiPlayers;
use il_cli::observe::{View, frame_detail};
use il_cli::play::{Line, Protocol};
use il_cli::plot::{Look, draw, terrain};
use il_sim_battle::{BattleEvent, BattleFrame, NoopObserver};
use serde_json::{Value, json};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ask(p: &mut Protocol, request: Value) -> Value {
    let response = serde_json::to_value(p.handle(&Line::Text(request.to_string()))).unwrap();
    assert_eq!(response["ok"], true, "{request}\n{response}");
    response
}

/// Milliseconds of each of `runs` requests, answered and written as the
/// line a session would print: what "returns" means to the caller.
fn time(p: &mut Protocol, request: &Value, runs: usize) -> (Vec<f64>, usize) {
    let line = Line::Text(request.to_string());
    let mut bytes = 0;
    let ms = (0..runs)
        .map(|_| {
            let start = Instant::now();
            let response = p.handle(&line);
            let text = serde_json::to_string(&response).expect("a response is JSON");
            let took = start.elapsed().as_secs_f64() * 1000.0;
            assert!(response.ok, "{text}");
            bytes = text.len();
            took
        })
        .collect();
    (ms, bytes)
}

fn summary(mut ms: Vec<f64>, bytes: usize) -> Value {
    ms.sort_by(f64::total_cmp);
    let round = |x: f64| (x * 100.0).round() / 100.0;
    json!({
        "runs": ms.len(),
        "mean_ms": round(ms.iter().sum::<f64>() / ms.len() as f64),
        "p95_ms": round(ms[(ms.len() * 95).div_ceil(100) - 1]),
        "max_ms": round(ms[ms.len() - 1]),
        "response_bytes": bytes,
    })
}

/// T4-021: an `observe` at `regiments` detail of the 20k fight returns in
/// under 50 ms, in the fair view and in the debug view (which also captures
/// every path and the engine side's plan). Taken 1,500 ticks after the first
/// regiments engage, in the general melee.
#[test]
#[ignore = "timing: release, on the target PC (see the file's header)"]
fn an_observation_of_the_20k_fight_returns_in_under_50_ms() {
    const LIMIT_MS: f64 = 50.0;
    let regs = il_cli::load_registries(&root().join("game")).unwrap_or_else(|e| panic!("{e:#}"));
    let mut p = Protocol::new(regs);
    let scenario = root()
        .join("tests/scenarios/large/perf_20k.json5")
        .to_string_lossy()
        .replace('\\', "/");
    ask(
        &mut p,
        json!({ "request": "load", "scenario": scenario, "threads": 8, "script": true }),
    );
    let met = ask(
        &mut p,
        json!({ "request": "step", "until": { "event": "Engaged" }, "max_ticks": 12000, "events": "none" }),
    );
    assert_eq!(met["stopped"], "event", "the armies meet: {met}");
    let at = ask(
        &mut p,
        json!({ "request": "step", "ticks": 1500, "events": "none" }),
    );

    let fair = json!({ "request": "observe", "as": 0, "detail": "regiments" });
    let debug = json!({ "request": "observe", "as": "debug", "detail": "regiments" });
    let soldiers = json!({ "request": "observe", "as": 0, "detail": "soldiers" });
    // One of each first: the frame's buffers are sized by the first capture.
    let first = ask(&mut p, fair.clone());
    ask(&mut p, debug.clone());
    let o = &first["observation"];
    let alive: u64 = o["sides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["alive"].as_u64().unwrap())
        .sum();
    let engaged = o["regiments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["engaged"] == true)
        .count();
    assert!(alive > 15_000, "{alive} alive: this is the 20k fight");
    let killed: u64 = o["sides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["killed"].as_u64().unwrap())
        .sum();
    assert!(
        engaged >= 3 && killed > 0,
        "the fight is on: {engaged} own regiments engaged, {killed} dead"
    );

    let (fair_ms, fair_bytes) = time(&mut p, &fair, 40);
    let (debug_ms, debug_bytes) = time(&mut p, &debug, 40);
    let (soldiers_ms, soldiers_bytes) = time(&mut p, &soldiers, 40);
    let report = json!({
        "scenario": "tests/scenarios/large/perf_20k.json5",
        "tick": at["tick"],
        "first_engaged_tick": met["tick"],
        "soldiers_alive": alive,
        "soldiers_killed": killed,
        "own_regiments": o["regiments"].as_array().unwrap().len(),
        "own_regiments_engaged": engaged,
        "enemies_in_view": o["enemies"].as_array().unwrap().len(),
        "limit_ms": LIMIT_MS,
        "fair_regiments": summary(fair_ms.clone(), fair_bytes),
        "debug_regiments": summary(debug_ms.clone(), debug_bytes),
        // Not under the limit's criterion; kept for the reader.
        "fair_soldiers_sampled_2000": summary(soldiers_ms, soldiers_bytes),
    });
    let text = serde_json::to_string_pretty(&report).unwrap();
    println!("{text}");
    let dir = root().join("target/timing");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("observe_20k.json"), format!("{text}\n")).unwrap();

    let worst = |ms: &[f64]| ms.iter().copied().fold(0.0, f64::max);
    assert!(
        worst(&fair_ms) < LIMIT_MS,
        "a fair observation took {} ms",
        worst(&fair_ms)
    );
    assert!(
        worst(&debug_ms) < LIMIT_MS,
        "a debug observation took {} ms",
        worst(&debug_ms)
    );
}

/// T4-013: a plot of the 20k fight takes under a second: the ground, every
/// regiment and the PNG's bytes, at the default 1,024 pixels, from a state
/// already stepped to (stepping is the simulation's time, measured
/// elsewhere). Taken at the moment of the observation timing above, 1,500
/// ticks after the first regiments engage; once plain and once under a
/// player's fog, which shades every pixel against every regiment's sight.
#[test]
#[ignore = "timing: release, on the target PC (see the file's header)"]
fn a_plot_of_the_20k_fight_takes_under_a_second() {
    const LIMIT_MS: f64 = 1000.0;
    const WIDTH: u32 = 1024;
    let regs = il_cli::load_registries(&root().join("game")).unwrap_or_else(|e| panic!("{e:#}"));
    let (mut core, _) = il_cli::inspect::open(
        &root().join("tests/scenarios/large/perf_20k.json5"),
        regs,
        8,
        &AiPlayers::parse("none").unwrap(),
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    let mut met = None;
    while met.is_none() && core.world.tick().0 < 12_000 {
        let out = core.step(&mut NoopObserver);
        if out
            .events
            .iter()
            .any(|e| matches!(e, BattleEvent::Engaged { .. }))
        {
            met = Some(core.world.tick().0);
        }
    }
    let met = met.expect("the armies meet");
    for _ in 0..1500 {
        core.step(&mut NoopObserver);
    }
    let frame = BattleFrame::capture(&core.world, frame_detail(View::Debug));
    let hash = core.world.hash();
    let living = frame.regiments().filter(|r| r.soldier_count > 0).count();
    assert!(frame.soldier_count() > 15_000, "this is the 20k fight");
    let player = frame.setup().expect("a setup").sides[0].player;

    let time = |look: &Look| -> (Vec<f64>, usize, usize) {
        let (mut bytes, mut drawn) = (0, 0);
        let ms = (0..10)
            .map(|_| {
                let start = Instant::now();
                let ground = terrain(&frame, WIDTH);
                let picture = draw(&frame, hash, look, &ground);
                let png = il_cli::genart::encode_png(
                    picture.canvas.rgba(),
                    picture.canvas.width(),
                    picture.canvas.height(),
                )
                .expect("a PNG");
                let took = start.elapsed().as_secs_f64() * 1000.0;
                bytes = png.len();
                drawn = picture
                    .regiments
                    .iter()
                    .filter(|r| r["drawn"] == "rect" || r["drawn"] == "dots")
                    .count();
                took
            })
            .collect();
        (ms, bytes, drawn)
    };
    let plain = Look::default();
    let fogged = Look {
        fog: Some(player),
        ..Look::default()
    };
    let (plain_ms, plain_bytes, plain_drawn) = time(&plain);
    let (fog_ms, fog_bytes, fog_drawn) = time(&fogged);
    assert_eq!(plain_drawn, living, "every living regiment is drawn");
    assert!(fog_drawn <= plain_drawn && fog_drawn > 0);

    let report = json!({
        "scenario": "tests/scenarios/large/perf_20k.json5",
        "tick": core.world.tick().0,
        "first_engaged_tick": met,
        "soldiers_alive": frame.soldier_count(),
        "regiments_living": living,
        "width": WIDTH,
        "limit_ms": LIMIT_MS,
        "plain": summary(plain_ms.clone(), plain_bytes),
        "fog": summary(fog_ms.clone(), fog_bytes),
        "regiments_drawn_under_fog": fog_drawn,
    });
    let text = serde_json::to_string_pretty(&report).unwrap();
    println!("{text}");
    let dir = root().join("target/timing");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plot_20k.json"), format!("{text}\n")).unwrap();

    let worst = |ms: &[f64]| ms.iter().copied().fold(0.0, f64::max);
    assert!(
        worst(&plain_ms) < LIMIT_MS,
        "a plot took {} ms",
        worst(&plain_ms)
    );
    assert!(
        worst(&fog_ms) < LIMIT_MS,
        "a plot under a fog took {} ms",
        worst(&fog_ms)
    );
}
