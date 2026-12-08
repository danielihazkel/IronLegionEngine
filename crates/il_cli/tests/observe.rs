//! Observations of a played battle (T4-021; Agent Interface Spec §6.3 to
//! §6.5, REQ-AGT-010, REQ-AGT-012). On the hill of docs/08 §4d: a regiment
//! behind the crest is absent from the fair view and present in the debug
//! view, the fair view is walked key by key against the list of §6.4, what
//! happens out of sight is neither listed, counted nor a reason to stop,
//! and every observation validates against its schema.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use il_cli::play::{Line, Protocol};
use il_core::{S, Scalar, V2};
use il_data::Registries;
use il_sim_battle::visibility::segment_clear;
use il_sim_battle::{BattleFrame, BattleWorld, FrameDetail};
use serde_json::{Value, json};

const PLAY_SCHEMA: &str = include_str!("../../../docs/schemas/play.schema.json");
const OBSERVATION_SCHEMA: &str = include_str!("../../../docs/schemas/observation.schema.json");

/// §6.4, item 4 and the schema's `regiment`: what an own regiment holds in
/// the fair view. Exactly these, so a key added later must be added here.
const OWN_KEYS: [&str; 20] = [
    "abilities",
    "engaged",
    "facing",
    "fatigue_state",
    "files",
    "fire",
    "formation",
    "groups",
    "id",
    "initial",
    "morale",
    "morale_state",
    "order",
    "pos",
    "ranks",
    "side",
    "statuses",
    "strength",
    "unit",
    "volleys",
];
/// What only the debug view adds to a regiment (§6.4, item 4).
const DEBUG_ONLY: [&str; 7] = [
    "energy",
    "fatigue",
    "integrity",
    "los_radius",
    "path",
    "rout_count",
    "seen_by",
];
/// §6.4, item 3: an enemy in view.
const ENEMY_KEYS: [&str; 8] = [
    "facing",
    "id",
    "pos",
    "routing",
    "side",
    "strength",
    "unit",
    "withdrawing",
];
/// §6.4, item 2: a remembered regiment.
const MARK_KEYS: [&str; 6] = ["facing", "id", "pos", "seen_tick", "side", "strength"];
/// §6.4, item 5: a soldier in the fair view.
const SOLDIER_KEYS: [&str; 5] = ["facing", "id", "pos", "regiment", "state"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn regs() -> Arc<Registries> {
    il_cli::load_registries(&root().join("game")).unwrap_or_else(|e| panic!("{e:#}"))
}

/// Sends one request and returns its response, after checking that the
/// response is one the protocol's schema allows and that an observation in
/// it is one the observation schema allows.
fn ask(p: &mut Protocol, request: Value) -> Value {
    let response = serde_json::to_value(p.handle(&Line::Text(request.to_string()))).unwrap();
    let problems = il_data::schema::validate_free(PLAY_SCHEMA, &response);
    assert!(problems.is_empty(), "{request}: {problems:?}\n{response}");
    if let Some(observation) = response.get("observation") {
        let problems = il_data::schema::validate_free(OBSERVATION_SCHEMA, observation);
        assert!(
            problems.is_empty(),
            "{request}: {problems:?}\n{observation}"
        );
    }
    response
}

fn ok(p: &mut Protocol, request: Value) -> Value {
    let response = ask(p, request.clone());
    assert_eq!(response["ok"], true, "{request}\n{response}");
    response
}

fn keys(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .unwrap_or_else(|| panic!("an object: {value}"))
        .keys()
        .map(String::as_str)
        .collect()
}

fn ids(list: &Value) -> Vec<u64> {
    list.as_array()
        .unwrap_or_else(|| panic!("a list: {list}"))
        .iter()
        .map(|row| row["id"].as_u64().expect("an id"))
        .collect()
}

fn v(x: f32, y: f32) -> V2 {
    V2::from_f32_data(x, y)
}

/// Three spots on the test map around the crest of its south-east hill, as
/// `crates/il_sim_battle/tests/visibility.rs` finds its two: `a` on one
/// side of the crest, `b` and `c` on the other, 35 m apart, with every
/// sight line from the ground around `a` to the ground around `b` and `c`
/// blocked. Asserted, not assumed: a changed map fails here.
fn hill_spots(regs: &Arc<Registries>) -> (V2, V2, V2, V2) {
    let probe: Value = json!({
        "map_id": "rome:test_field", "seed": 1,
        "sides": [side(0, 0, &[(300.0, 150.0, 0.0)]), side(1, 1, &[(340.0, 150.0, 180.0)])],
    });
    let scenario: il_sim_battle::Scenario = serde_json::from_value(probe).unwrap();
    let world = BattleWorld::new(&scenario.setup, regs.clone()).unwrap();
    let frame = BattleFrame::capture(&world, FrameDetail::default());
    let (map, nav, vis) = (frame.map(), frame.nav_grid(), &regs.rules.visibility);
    let mut best: Option<(S, V2)> = None;
    for y in (300..=580).step_by(5) {
        for x in (400..=780).step_by(5) {
            let p = V2::new(S::from_i32(x), S::from_i32(y));
            let h = map.height_at(p);
            if best.is_none_or(|(bh, _)| h > bh) {
                best = Some((h, p));
            }
        }
    }
    let (_, crest) = best.expect("a highest point");
    let around = |c: V2| -> Vec<V2> {
        let mut pts = Vec::new();
        for dx in [-12.0, 0.0, 12.0] {
            for dy in [-12.0, 0.0, 12.0] {
                pts.push(c + v(dx, dy));
            }
        }
        pts
    };
    let stands = |c: V2| {
        around(c)
            .iter()
            .all(|p| map.in_bounds(*p) && nav.is_passable_at(*p))
    };
    let hidden = |from: V2, to: V2| {
        around(from)
            .iter()
            .all(|o| around(to).iter().all(|t| !segment_clear(map, *o, *t, vis)))
    };
    for (axis, across) in [(v(1.0, 0.0), v(0.0, 1.0)), (v(0.0, 1.0), v(1.0, 0.0))] {
        for d in [50.0, 60.0, 70.0, 80.0, 90.0] {
            let a = crest - axis * S::from_f32_data(d);
            let b = crest + axis * S::from_f32_data(d);
            for c in [
                b + across * S::from_f32_data(35.0),
                b - across * S::from_f32_data(35.0),
                b + axis * S::from_f32_data(35.0),
            ] {
                if stands(a) && stands(b) && stands(c) && hidden(a, b) && hidden(a, c) {
                    return (a, b, c, crest);
                }
            }
        }
    }
    panic!("no three hill spots found around {crest:?}");
}

/// One side with one twenty-man hastati regiment per position.
fn side(player: u8, zone: u8, at: &[(f32, f32, f32)]) -> Value {
    let regiments: Vec<Value> = at
        .iter()
        .enumerate()
        .map(|(i, (x, y, deg))| {
            json!({
                "id": u32::from(player) * 10 + i as u32 + 1,
                "unit_type": "rome:hastati", "count": 20, "formation": "rome:line",
                "position": [x, y], "facing_deg": deg,
            })
        })
        .collect();
    json!({
        "faction": "rome:rome", "player": player, "deployment_zone": zone,
        "general": { "unit_type": "rome:general", "rank": 1, "name_key": "", "bodyguard": null },
        "regiments": regiments,
    })
}

/// The hill battle: player 0 west of the crest, players 1 and 2 behind it.
fn hill_setup(a: V2, b: V2, c: V2) -> Value {
    let xy = |p: V2| (p.x.to_f32_render(), p.y.to_f32_render());
    let ((ax, ay), (bx, by), (cx, cy)) = (xy(a), xy(b), xy(c));
    json!({
        "map_id": "rome:test_field", "seed": 42,
        "sides": [
            side(0, 0, &[(ax, ay, 0.0)]),
            side(1, 1, &[(bx, by, 180.0)]),
            side(2, 1, &[(cx, cy, 180.0)]),
        ],
    })
}

/// The regiment of `side` in a debug observation.
fn regiment_of(debug: &Value, side: u64) -> &Value {
    debug["regiments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["side"] == side)
        .unwrap_or_else(|| panic!("a regiment of side {side}"))
}

/// The regiment an event is about, wherever the event keeps it.
fn event_regiments(event: &Value) -> Vec<u64> {
    let Some((_, fields)) = event.as_object().and_then(|o| o.iter().next()) else {
        return Vec::new();
    };
    ["regiment", "target", "blocker"]
        .iter()
        .filter_map(|k| fields.get(*k).and_then(Value::as_u64))
        .collect()
}

/// T4-021's first three criteria on one battle.
#[test]
fn the_regiment_behind_the_crest_is_in_the_debug_view_only() {
    let regs = regs();
    let (a, b, c, crest) = hill_spots(&regs);
    let setup = hill_setup(a, b, c);
    let load = json!({ "request": "load", "setup": setup });

    // The truth, from a second session of the same battle: who stands
    // where, who sees whom, and when the two hidden regiments meet.
    let mut truth = Protocol::new(regs.clone());
    ok(&mut truth, load.clone());
    let all = ok(
        &mut truth,
        json!({ "request": "observe", "as": "debug", "detail": "soldiers" }),
    );
    let all = &all["observation"];
    let own = regiment_of(all, 0)["id"].as_u64().unwrap();
    let behind = regiment_of(all, 1)["id"].as_u64().unwrap();
    let beyond = regiment_of(all, 2)["id"].as_u64().unwrap();
    for hidden in [1, 2] {
        let seen_by = regiment_of(all, hidden)["seen_by"].as_array().unwrap();
        assert!(
            !seen_by.contains(&json!(0)),
            "side {hidden}'s regiment is hidden from side 0 behind the crest at {crest:?}: {seen_by:?}"
        );
    }
    assert_eq!(regiment_of(all, 0)["seen_by"], json!([0]));
    for key in DEBUG_ONLY {
        assert!(regiment_of(all, 1).get(key).is_some(), "debug has {key}");
    }
    assert_eq!(all["view"], "debug");
    assert!(all["as"].is_null());
    assert!(all.get("enemies").is_none() && all.get("marks").is_none());
    let every_soldier = all["soldiers"].as_array().unwrap();
    assert!(
        every_soldier.iter().any(|s| s["regiment"] == behind)
            && every_soldier.iter().all(|s| s.get("hp").is_some()),
        "the debug view lists the hidden regiment's soldiers, with their hit points"
    );

    // The fair view of player 0 at the same tick.
    let mut p = Protocol::new(regs.clone());
    let loaded = ok(&mut p, load);
    assert_eq!(loaded["fair"], true);
    let seen = ok(
        &mut p,
        json!({ "request": "observe", "as": 0, "detail": "soldiers" }),
    );
    assert_eq!(seen["fair"], true, "a fair observation keeps the mark");
    let fair = &seen["observation"];
    assert_eq!(
        fair["hash"], all["hash"],
        "the same battle at the same tick"
    );
    assert_eq!(fair["view"], "fair");
    assert_eq!(fair["as"], 0);
    // §6.4 item 1: neither seen nor remembered, so absent everywhere.
    assert_eq!(ids(&fair["regiments"]), [own]);
    assert_eq!(fair["enemies"], json!([]));
    assert_eq!(fair["marks"], json!([]));
    let soldiers = fair["soldiers"].as_array().unwrap();
    assert!(!soldiers.is_empty());
    assert!(soldiers.iter().all(|s| s["regiment"] == own));
    let text = fair.to_string();
    for hidden in [behind, beyond] {
        let pos = regiment_of(all, if hidden == behind { 1 } else { 2 })["pos"].to_string();
        assert!(
            !text.contains(&pos),
            "the hidden regiment's position is nowhere in the fair view"
        );
    }
    // Item 4: an own regiment holds its card's keys and no debug key; its
    // morale is the whole number the card prints.
    let mine = &fair["regiments"][0];
    assert_eq!(keys(mine), OWN_KEYS);
    for key in DEBUG_ONLY {
        assert!(mine.get(key).is_none(), "{key} in the fair view");
    }
    let morale = mine["morale"].as_f64().unwrap();
    assert_eq!(morale, morale.round(), "{morale}");
    assert_eq!(mine["pos"], regiment_of(all, 0)["pos"]);
    assert_eq!(
        mine["order"],
        json!({ "kind": "Idle", "target": null, "target_regiment": null, "speed": "Walk" })
    );
    // Item 5: a soldier holds five keys.
    for s in soldiers {
        assert_eq!(keys(s), SOLDIER_KEYS);
    }
    // Item 6: no plans. Item 7: `own` only for the player's side.
    assert!(fair.get("plans").is_none());
    let own_flags: Vec<bool> = fair["sides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["own"].as_bool().unwrap())
        .collect();
    assert_eq!(own_flags, [true, false, false]);
    // The totals are every side's, hidden regiments included (the HUD's
    // casualties line), and equal the debug view's.
    for (mine, theirs) in fair["sides"]
        .as_array()
        .unwrap()
        .iter()
        .zip(all["sides"].as_array().unwrap())
    {
        for key in ["alive", "killed", "fled", "player", "faction"] {
            assert_eq!(mine[key], theirs[key], "{key}");
        }
    }
    assert!(fair["sides"][1]["alive"].as_u64().unwrap() >= 20);
    // The smaller details hold less, never more.
    let summary = ok(
        &mut p,
        json!({ "request": "observe", "as": 0, "detail": "summary" }),
    );
    assert_eq!(
        keys(&summary["observation"]),
        [
            "as", "detail", "hash", "map", "phase", "sides", "tick", "v", "view"
        ]
    );
    let default = ok(&mut p, json!({ "request": "observe", "as": 0 }));
    assert_eq!(default["observation"]["detail"], "regiments");
    assert!(default["observation"].get("soldiers").is_none());

    // What happens out of sight (§6.5). Side 2 attacks side 1 behind the
    // crest; the truth session steps until they are engaged.
    let attack = json!({
        "request": "command", "player": 2,
        "kind": { "AttackRegiment": { "regiments": [beyond], "target": behind } },
    });
    ok(&mut truth, attack.clone());
    let met = ok(
        &mut truth,
        json!({ "request": "step", "until": { "event": "Engaged" }, "max_ticks": 4000, "as": "debug", "events": "all" }),
    );
    assert_eq!(met["stopped"], "event", "the hidden regiments meet: {met}");
    let more = ok(
        &mut truth,
        json!({ "request": "step", "until": { "event": "SoldierDied" }, "max_ticks": 2000, "as": "debug", "events": "all" }),
    );
    assert_eq!(more["stopped"], "event", "a man dies in the melee: {more}");
    let fought: Vec<&Value> = met["events"]
        .as_array()
        .unwrap()
        .iter()
        .chain(more["events"].as_array().unwrap())
        .collect();
    assert!(fought.iter().any(|e| e["event"].get("Engaged").is_some()));
    assert!(
        fought
            .iter()
            .any(|e| e["event"].get("SoldierDied").is_some()),
        "men died behind the crest"
    );
    let window = more["tick"].as_u64().unwrap();
    let still = ok(&mut truth, json!({ "request": "observe", "as": "debug" }));
    for hidden in [1, 2] {
        assert!(
            !regiment_of(&still["observation"], hidden)["seen_by"]
                .as_array()
                .unwrap()
                .contains(&json!(0)),
            "the fight stayed out of side 0's sight"
        );
    }

    // Player 0 steps over the same ticks, asking to stop at an engagement:
    // it is not told of one, is shown no event and no loss of either hidden
    // regiment, and the battle is the same battle.
    ok(&mut p, attack);
    let blind = ok(
        &mut p,
        json!({ "request": "step", "until": { "event": "Engaged" }, "max_ticks": window, "events": "all" }),
    );
    assert_eq!(
        blind["stopped"], "max_ticks",
        "a hidden event stopped the step: {blind}"
    );
    assert_eq!(blind["tick"], window);
    assert_eq!(
        blind["hash"], more["hash"],
        "both sessions played the same battle"
    );
    assert_eq!(blind["fair"], true);
    for e in blind["events"].as_array().unwrap() {
        let about = event_regiments(&e["event"]);
        assert!(
            !about.contains(&behind) && !about.contains(&beyond),
            "an event of a hidden regiment reached player 0: {e}"
        );
        assert!(e["event"].get("ProjectileLanded").is_none(), "{e}");
    }
    assert_eq!(
        blind["counts"],
        json!({ "regiments": [], "projectiles_hit": 0 })
    );
    // The owner of the attacked regiment does see it: the same step in a
    // third session, as player 1.
    let mut theirs = Protocol::new(regs.clone());
    ok(
        &mut theirs,
        json!({ "request": "load", "setup": hill_setup(a, b, c) }),
    );
    ok(
        &mut theirs,
        json!({ "request": "command", "player": 2, "kind": { "AttackRegiment": { "regiments": [beyond], "target": behind } } }),
    );
    let felt = ok(
        &mut theirs,
        json!({ "request": "step", "until": { "event": "Engaged", "regiment": behind }, "max_ticks": window, "as": 1, "events": "all" }),
    );
    assert_eq!(felt["stopped"], "event", "{felt}");
    assert!(felt["tick"].as_u64() >= met["tick"].as_u64(), "{felt}");
    assert!(
        felt["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["event"]["SoldierDied"]["killer"].is_null()),
        "who struck the blow is never listed in a fair view"
    );

    // Player 0 runs onto the crest: the regiments behind it come into view
    // as enemies, with eight keys each and the values the debug view has.
    let (cx, cy) = (crest.x.to_f32_render(), crest.y.to_f32_render());
    ok(
        &mut p,
        json!({ "request": "command", "player": 0, "kind": { "Move": { "regiments": [own], "target": [cx, cy], "facing": null, "speed": "Run" } } }),
    );
    let mut in_view = Value::Null;
    for _ in 0..80 {
        ok(
            &mut p,
            json!({ "request": "step", "ticks": 20, "events": "none" }),
        );
        let now = ok(&mut p, json!({ "request": "observe", "as": 0 }));
        if !now["observation"]["enemies"].as_array().unwrap().is_empty() {
            in_view = now;
            break;
        }
    }
    let fair = &in_view["observation"];
    assert!(fair.is_object(), "the crest was never reached");
    assert_eq!(fair["regiments"][0]["order"]["kind"], "Move");
    assert_eq!(fair["regiments"][0]["order"]["speed"], "Run");
    assert!(fair["regiments"][0]["order"]["target"].is_array());
    let at_crest = ok(
        &mut p,
        json!({ "request": "observe", "as": "debug", "detail": "soldiers" }),
    );
    assert_eq!(at_crest["fair"], false, "a debug observation ends the mark");
    let all = &at_crest["observation"];
    let enemies = fair["enemies"].as_array().unwrap();
    for e in enemies {
        assert_eq!(keys(e), ENEMY_KEYS);
        let id = e["id"].as_u64().unwrap();
        let full = all["regiments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .expect("the debug view has it");
        assert!(full["seen_by"].as_array().unwrap().contains(&json!(0)));
        for key in ["side", "unit", "pos", "facing", "strength"] {
            assert_eq!(e[key], full[key], "{key}");
        }
    }
    let seen_ids: BTreeSet<u64> = ids(&fair["enemies"]).into_iter().collect();
    let fair_soldiers = ok(
        &mut p,
        json!({ "request": "observe", "as": 0, "detail": "soldiers" }),
    );
    let shown: BTreeSet<u64> = fair_soldiers["observation"]["soldiers"]
        .as_array()
        .unwrap()
        .iter()
        .inspect(|s| assert_eq!(keys(s), SOLDIER_KEYS))
        .map(|s| s["regiment"].as_u64().unwrap())
        .collect();
    assert!(
        shown.iter().all(|r| *r == own || seen_ids.contains(r)),
        "soldiers of {shown:?}, with {seen_ids:?} in view"
    );
    assert!(
        shown.iter().any(|r| seen_ids.contains(r)),
        "an enemy in view has soldiers in view"
    );

    // Back down the slope: what was seen becomes a mark of six keys with
    // the tick it was last seen, and its soldiers are gone from the view.
    let (ax, ay) = (a.x.to_f32_render(), a.y.to_f32_render());
    ok(
        &mut p,
        json!({ "request": "command", "player": 0, "kind": { "Move": { "regiments": [own], "target": [ax, ay], "facing": null, "speed": "Run" } } }),
    );
    let mut remembered = Value::Null;
    for _ in 0..80 {
        ok(
            &mut p,
            json!({ "request": "step", "ticks": 20, "events": "none" }),
        );
        let now = ok(
            &mut p,
            json!({ "request": "observe", "as": 0, "detail": "soldiers" }),
        );
        if !now["observation"]["marks"].as_array().unwrap().is_empty() {
            remembered = now;
            break;
        }
    }
    let fair = &remembered["observation"];
    assert!(fair.is_object(), "nothing was ever lost from sight");
    let tick = fair["tick"].as_u64().unwrap();
    let in_sight: BTreeSet<u64> = ids(&fair["enemies"]).into_iter().collect();
    for mark in fair["marks"].as_array().unwrap() {
        assert_eq!(keys(mark), MARK_KEYS);
        let id = mark["id"].as_u64().unwrap();
        assert!(seen_ids.contains(&id) || id == behind || id == beyond);
        assert!(
            !in_sight.contains(&id),
            "a regiment is a mark or in view, never both"
        );
        let seen_tick = mark["seen_tick"].as_u64().unwrap();
        assert!(
            seen_tick > window && seen_tick < tick,
            "{mark} at tick {tick}"
        );
        assert!(
            fair["soldiers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["regiment"] != id),
            "a remembered regiment has no soldier in the view"
        );
    }
}

/// The debug view of an engine-against-engine battle: every side's plan,
/// paths, a capped soldier sample, and the refusals of `as`.
#[test]
fn the_debug_view_holds_plans_paths_and_a_capped_sample() {
    let mut p = Protocol::new(regs());
    let refused = ask(&mut p, json!({ "request": "observe", "as": "debug" }));
    assert_eq!(refused["error"]["code"], "play.no_session");
    let loaded = ok(
        &mut p,
        json!({ "request": "load", "scenario": root().join("tests/scenarios/ai_skirmish_300.json5").to_string_lossy().replace('\\', "/") }),
    );
    assert!(
        loaded["players"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["controller"] == "engine"),
        "{loaded}"
    );
    for (who, code) in [
        (json!(0), "play.unknown_player"),
        (json!(255), "play.not_your_player"),
        (json!("fair"), "play.bad_field"),
        (json!(1.5), "play.bad_field"),
    ] {
        let r = ask(&mut p, json!({ "request": "observe", "as": who }));
        assert_eq!(r["error"]["code"], code, "{r}");
    }
    for bad in [
        json!({ "request": "observe" }),
        json!({ "request": "observe", "as": "debug", "detail": "everything" }),
        json!({ "request": "observe", "as": "debug", "max_soldiers": 0 }),
        json!({ "request": "observe", "as": "debug", "fog": false }),
    ] {
        let r = ask(&mut p, bad.clone());
        assert_eq!(r["error"]["code"], "play.bad_field", "{bad}: {r}");
        assert_eq!(r["fair"], true, "a refused request changes nothing");
    }

    ok(
        &mut p,
        json!({ "request": "step", "ticks": 200, "events": "none" }),
    );
    let seen = ok(
        &mut p,
        json!({ "request": "observe", "as": "debug", "detail": "soldiers", "max_soldiers": 50 }),
    );
    assert_eq!(seen["fair"], false);
    let o = &seen["observation"];
    assert_eq!(o["tick"], 200);
    assert_eq!(o["hash"], seen["hash"]);
    assert!(
        o["sides"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["own"] == false)
    );
    let regiments = o["regiments"].as_array().unwrap();
    let strength: u64 = regiments
        .iter()
        .map(|r| r["strength"].as_u64().unwrap())
        .sum();
    let alive: u64 = o["sides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["alive"].as_u64().unwrap())
        .sum();
    assert_eq!(strength, alive);
    for r in regiments {
        let groups: u64 = r["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["alive"].as_u64().unwrap())
            .sum();
        assert_eq!(groups, r["strength"].as_u64().unwrap(), "{r}");
        assert!(
            r["seen_by"].as_array().unwrap().contains(&r["side"]),
            "a side sees its own"
        );
    }
    assert!(
        regiments
            .iter()
            .any(|r| !r["path"].as_array().unwrap().is_empty()),
        "an army on the move has a regiment with waypoints ahead"
    );
    let plans = o["plans"].as_array().unwrap();
    assert_eq!(plans.len(), 2, "both sides are the engine's");
    for plan in plans {
        let assignments = plan["assignments"].as_array().unwrap();
        assert!(!assignments.is_empty(), "{plan}");
        for a in assignments {
            let id = a["regiment"].as_u64().unwrap();
            let regiment = regiments
                .iter()
                .find(|r| r["id"] == id)
                .expect("a regiment of the battle");
            assert_eq!(regiment["side"], plan["side"]);
        }
    }
    // The sample: every k-th living soldier in ascending id order, at most
    // the cap.
    let soldiers = o["soldiers"].as_array().unwrap();
    let every = o["sampled_every"].as_u64().unwrap();
    assert_eq!(every, alive.div_ceil(50));
    assert!(soldiers.len() <= 50 && soldiers.len() as u64 == alive.div_ceil(every));
    let listed = ids(&o["soldiers"]);
    assert!(listed.windows(2).all(|w| w[0] < w[1]), "ascending ids");
    let whole = ok(
        &mut p,
        json!({ "request": "observe", "as": "debug", "detail": "soldiers" }),
    );
    assert_eq!(whole["observation"]["sampled_every"], 1);
    let all_ids = ids(&whole["observation"]["soldiers"]);
    assert_eq!(all_ids.len() as u64, alive);
    let expected: Vec<u64> = all_ids.iter().copied().step_by(every as usize).collect();
    assert_eq!(listed, expected);
}
