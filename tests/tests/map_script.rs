//! Map scripts end to end (T4-043, Agent Interface Spec §8.4, TDD §16,
//! §17): the flagship's `rome:valley_crossing` is, byte for byte, what its
//! script makes (the drift test the Rust builder of `tests/tests/editor.rs`
//! used to be); a script that leaves a side without a deployment zone
//! draws the editor's diagnostic; a fault in a script names its operation
//! and its line; a map of the content can be opened and edited; the three
//! script-only terrain operations shape the ground.
//!
//! Nothing here needs the editor's window, so the headless Linux job runs
//! it: the same script must write the same bytes there.

use std::path::PathBuf;
use std::sync::Arc;

use il_core::Scalar;
use il_data::{Registries, Severity};
use il_mapedit::MapSession;
use il_mapedit::script::{self, ScriptError};

const VALLEY_SCRIPT: &str = "game/maps_src/valley_crossing.json5";

fn regs() -> Arc<Registries> {
    il_tests::game_regs()
}

/// A fresh mod folder under `target/` that builds on the game.
fn scratch_mod(name: &str) -> PathBuf {
    let dir = il_tests::workspace_root()
        .join("target/il_map_script_scratch")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mod.json5"),
        "{\n  id: \"edt\",\n  name_key: \"edt.mod.name\",\n  version: \"0.1.0\",\n  engine_version: \"*\",\n  namespaces: [\"edt\"],\n  dependencies: [{ id: \"rome\", version: \">=0.1.0\" }],\n}\n",
    )
    .unwrap();
    dir
}

fn apply(text: &str) -> Result<MapSession, ScriptError> {
    let parsed = script::parse(text)?;
    script::apply(&parsed, regs(), vec![il_tests::game_root()], "a test")
}

/// A new 400 x 300 map of the scratch mod, with `ops` applied.
fn with_ops(ops: &str) -> Result<MapSession, ScriptError> {
    apply(&format!(
        "{{\n  map: {{ new: {{ id: \"edt:t\", size: [400, 300] }} }},\n  ops: [\n{ops}\n  ],\n}}\n"
    ))
}

fn text_of(path: &str) -> String {
    std::fs::read_to_string(il_tests::workspace_root().join(path))
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .replace("\r\n", "\n")
}

/// The script the game ships is the one the spec shows: an agent that
/// reads `docs/schemas/examples/map-script.valley_crossing.json5` reads
/// the flagship's own.
#[test]
fn the_flagships_script_is_the_specs_worked_example() {
    assert_eq!(
        text_of(VALLEY_SCRIPT),
        text_of("docs/schemas/examples/map-script.valley_crossing.json5"),
        "copy one over the other, then `il_cli map apply {VALLEY_SCRIPT} --out game`"
    );
}

/// T4-043 done-when: the committed map and its heightmap are what the
/// script makes, byte for byte, on this system; and the script's map has
/// no diagnostic.
#[test]
fn valley_crossing_is_what_its_script_makes() {
    let game = il_tests::game_root();
    let mut s = apply(&text_of(VALLEY_SCRIPT)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.diagnostics.is_empty(), "{:?}", s.diagnostics);
    assert_eq!(s.history.undo_len(), 15, "one history step an operation");
    let out = scratch_mod("valley_crossing");
    s.target = out.display().to_string();
    assert!(s.save().is_some(), "{:?}", s.note);
    assert_eq!(
        std::fs::read_to_string(out.join("content/maps/valley_crossing.json5")).unwrap(),
        text_of("game/content/maps/valley_crossing.json5"),
        "run `il_cli map apply {VALLEY_SCRIPT} --out game`"
    );
    assert_eq!(
        std::fs::read(out.join("assets/maps/valley_crossing.hgt")).unwrap(),
        std::fs::read(game.join("assets/maps/valley_crossing.hgt")).unwrap(),
        "run `il_cli map apply {VALLEY_SCRIPT} --out game`"
    );
}

/// A new map has a deployment zone and a reinforcement edge per side.
/// Deleting one zone leaves a side whose reinforcements have nowhere to
/// go: the editor's warning. Deleting both leaves a map that cannot be
/// saved: the editor's error on `deployment`.
#[test]
fn a_missing_deployment_side_draws_the_editors_diagnostic() {
    let s =
        with_ops("    { op: \"delete\", feature: { kind: \"deployment\", index: 1 } },").unwrap();
    let found: Vec<(&str, Severity, &str)> = s
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), d.severity, d.field.as_str()))
        .collect();
    assert_eq!(
        found,
        [(
            "map.no_deployment_zone",
            Severity::Warning,
            "reinforcement_edges[1]"
        )]
    );

    let mut none = with_ops(
        "    { op: \"delete\", feature: { kind: \"deployment\", index: 0 } },\n    { op: \"delete\", feature: { kind: \"deployment\", index: 0 } },",
    )
    .unwrap();
    let errors: Vec<&str> = none
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.field.as_str())
        .collect();
    assert_eq!(errors, ["deployment"], "{:?}", none.diagnostics);
    let out = scratch_mod("no_deployment");
    none.target = out.display().to_string();
    assert!(none.save().is_none(), "Save is refused");
    assert!(!out.join("content/maps/t.json5").exists());
}

/// A fault names what is wrong and where: the operation's number and name
/// in the message, its line in the script.
#[test]
fn a_fault_names_its_operation_and_its_line() {
    let e = with_ops(
        "    { op: \"hill\", at: [100, 100], radius: 60, height: 5 },\n    { op: \"zone_paint\", zone: \"rome:jungle\", radius: 20, from: [50, 50] },",
    )
    .err()
    .expect("an unknown zone type");
    assert_eq!(e.code.as_str(), "map.script_op");
    assert_eq!(e.line, 5, "{e:?}");
    assert!(
        e.message.contains("operation 2 (`zone_paint`)") && e.message.contains("rome:jungle"),
        "{e}"
    );

    let e = with_ops(
        "    { op: \"delete_vertex\", feature: { kind: \"river\", index: 0 }, vertex: 0 },",
    )
    .err()
    .expect("no river yet");
    assert_eq!((e.code.as_str(), e.line), ("map.script_op", 4));
    assert!(e.message.contains("no river with index 0"), "{e}");

    let e = with_ops("    { op: \"structure\", kind: \"wall\", side: 0, at: [10, 10] },")
        .err()
        .expect("a wall is a line");
    assert!(e.message.contains("a wall is a line"), "{e}");

    let e = with_ops("    { op: \"meta\", size: [0.5, 300] },")
        .err()
        .expect("the schema's minimum");
    assert_eq!(e.code.as_str(), "map.script_invalid");

    let e = with_ops("    { op: \"lake\", at: [10, 10] },")
        .err()
        .unwrap();
    assert_eq!(e.code.as_str(), "map.script_invalid");

    let e = script::parse("{ map: { open: \"rome:test_field\" }, ops: [ }").expect_err("not JSON5");
    assert_eq!(e.code.as_str(), "schema.syntax");
    assert_eq!(e.line, 1);

    let e = apply("{ map: { open: \"rome:atlantis\" }, ops: [] }")
        .err()
        .expect("no such map");
    assert_eq!(e.code.as_str(), "map.script_op");
    assert!(e.message.contains("rome:atlantis"), "{e}");
}

/// A script edits a map of the content as it makes a new one: the test
/// field opened, a ford cut and a corner moved, saved into another mod with
/// the field's own header.
#[test]
fn a_map_of_the_content_is_opened_and_edited() {
    let mut s = apply(
        "{\n  map: { open: \"rome:test_field\" },\n  ops: [\n    { op: \"meta\", id: \"edt:field_two\", tags: [\"plains\", \"edited\"] },\n    { op: \"move_vertex\", feature: { kind: \"deployment\", index: 0 }, vertex: 0, at: [20, 20] },\n    { op: \"edge\", side: 0, edge: \"west\", on: true },\n    { op: \"edge\", side: 0, edge: \"west\", on: true },\n    { op: \"siege_point\", kind: \"ram\", at: [400, 300], facing: 90 },\n  ],\n}\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let d = &s.doc.def;
    assert_eq!(d.id.as_str(), "edt:field_two");
    assert_eq!(d.campaign_terrain_tags, ["plains", "edited"]);
    let corner = d.deployment[0].polygon[0];
    assert_eq!(
        (corner.x, corner.y),
        (il_core::S::from_i32(20), il_core::S::from_i32(20))
    );
    let west: Vec<_> = d
        .reinforcement_edges
        .iter()
        .filter(|e| e.side == 0 && e.edge == il_data::MapEdge::West)
        .collect();
    assert_eq!(west.len(), 1, "saying it twice switches it on once");
    assert_eq!(d.siege_points.len(), 1);
    assert_eq!(d.siege_points[0]["kind"], "ram");
    assert_eq!(
        s.history.undo_len(),
        4,
        "the second `edge` changed nothing and took no step"
    );

    let committed = text_of("game/content/maps/test_field.json5");
    let header: Vec<&str> = committed
        .lines()
        .take_while(|l| l.starts_with("//"))
        .collect();
    assert_eq!(s.doc.header, header, "an opened map keeps its header");
    let out = scratch_mod("field_two");
    s.target = out.display().to_string();
    s.refresh_diagnostics();
    assert!(s.save().is_some(), "{:?}", s.note);
    assert!(out.join("content/maps/field_two.json5").exists());
    assert!(out.join("assets/maps/field_two.hgt").exists());
}

/// `hill`, `ridge` and `noise` shape the ground of a new map, each as one
/// history step, and a brush click is one dab.
#[test]
fn the_terrain_operations_shape_the_ground() {
    let s = with_ops(
        "    { op: \"hill\", at: [200, 150], radius: 4000, height: 20, falloff: \"constant\" },\n    { op: \"hill\", at: [100, 100], radius: 60, height: 8 },\n    { op: \"ridge\", points: [[250, 60], [350, 240]], radius: 30, height: -5, falloff: \"linear\" },\n    { op: \"noise\", seed: 11, amplitude: 1.5, scale: 80, octaves: 2 },\n    { op: \"height\", mode: \"raise\", radius: 20, strength: 10, from: [40, 260] },",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.history.undo_len(), 5);
    let v = |x: i32, y: i32| il_core::V2::new(il_core::S::from_i32(x), il_core::S::from_i32(y));
    let h = |x: i32, y: i32| s.loaded.height_at(v(x, y));
    let m = il_core::S::from_i32;
    // The plateau is 20 m; the noise moves it by at most 1.5 m.
    assert!(h(200, 20) > m(18) && h(200, 20) < m(22), "{:?}", h(200, 20));
    assert!(h(100, 100) > m(26), "the hill's summit: {:?}", h(100, 100));
    assert!(h(300, 150) < m(17), "the valley's floor: {:?}", h(300, 150));
    // One dab of a click: strength 10 for 0.1 s is a metre at the centre.
    let clicked = h(40, 260) - m(20);
    assert!(clicked > m(-1) && clicked < m(3), "{clicked:?}");
    assert!(s.diagnostics.is_empty(), "{:?}", s.diagnostics);
}
