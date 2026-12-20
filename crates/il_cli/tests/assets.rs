//! `il_cli assets` on the built binary (T4-040, REQ-AGT-030, Agent
//! Interface Spec §8.5 to §8.7): every sheet of the flagship, imported as
//! a grid and packed, is the committed sheet and sprite set byte for byte,
//! and so is one cut into frame files; a pack that changes nothing writes
//! nothing; a sample from another tool is converted or refused; the corpus
//! of broken inputs under `tests/assets/broken/` yields each lint's code;
//! a written waiver turns a perceptual lint into a note and a structural
//! one refuses it; a unit's contact sheet has one cell per state and
//! facing, where its sidecar says.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use il_assets::png_io;
use il_assets::recipe::FACINGS;
use il_assets::wav::{self, Wav};
use il_data::json5::{FileId, parse_json5};
use serde_json::Value;

const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");
const SIDECAR_SCHEMA: &str = include_str!("../../../docs/schemas/contact-sheet.schema.json");

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("assets_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if src.is_dir() {
            copy_tree(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

/// A copy of the flagship with the files of one corpus entry laid over it.
fn game_with(test: &str, broken: Option<&str>) -> PathBuf {
    let dir = scratch(test);
    for part in ["mod.json5", "content", "assets", "rules", "locale", "input"] {
        let from = root().join("game").join(part);
        if from.is_dir() {
            copy_tree(&from, &dir.join(part));
        } else if from.is_file() {
            std::fs::copy(&from, dir.join(part)).unwrap();
        }
    }
    if let Some(name) = broken {
        copy_tree(&root().join("tests/assets/broken").join(name), &dir);
    }
    dir
}

fn il_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .output()
        .expect("il_cli runs")
}

/// Runs `args` with `--json`: the envelope, checked against the schema and
/// the exit code.
fn envelope(args: &[&str], exit: i32) -> Value {
    envelope_of(args, Some(exit))
}

/// As [`envelope`], whatever the exit code is.
fn envelope_of(args: &[&str], exit: Option<i32>) -> Value {
    let mut line = args.to_vec();
    line.push("--json");
    let out = il_cli(&line);
    let stdout = String::from_utf8(out.stdout).unwrap();
    let value: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("{line:?}: not one JSON document ({e}):\n{stdout}"));
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "{line:?}: {problems:?}\n{stdout}");
    if exit.is_some() {
        assert_eq!(out.status.code(), exit, "{line:?}\n{stdout}");
    }
    assert_eq!(value["command"], args[..2].join(" "));
    value
}

/// `(severity, code, file)` of every diagnostic.
fn found(envelope: &Value) -> Vec<(String, String, String)> {
    envelope["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["severity"].as_str().unwrap().to_string(),
                d["code"].as_str().unwrap().to_string(),
                d["file"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

fn has(envelope: &Value, severity: &str, code: &str, file_ends: &str) -> bool {
    found(envelope)
        .iter()
        .any(|(s, c, f)| s == severity && c == code && f.ends_with(file_ends))
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n")
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A committed sprite set of the flagship: its file's name, its comment
/// lines and its fields.
struct Set {
    name: String,
    comment: Vec<String>,
    value: Value,
}

fn flagship_sets() -> Vec<Set> {
    let dir = root().join("game/content/sprites");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        let body = text(&entry.path());
        out.push(Set {
            name: name.trim_end_matches(".json5").to_string(),
            comment: body
                .lines()
                .take_while(|l| l.starts_with("// "))
                .map(|l| l[3..].to_string())
                .collect(),
            value: parse_json5(&body, FileId(0)).unwrap().to_json(),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(
        out.len(),
        11,
        "the flagship has a sheet per unit and the blocks"
    );
    out
}

impl Set {
    fn n(&self, field: &str) -> u64 {
        self.value[field]
            .as_u64()
            .unwrap_or_else(|| panic!("{}: {field}", self.name))
    }

    fn atlas(&self) -> &str {
        self.value["atlas"].as_str().unwrap()
    }

    /// The team mask beside the sheet, when the set has one.
    fn mask(&self) -> Option<&str> {
        self.value["mask"].as_str()
    }

    /// The files a pack of this set makes: the sheet, the set, the mask.
    fn files(&self) -> usize {
        2 + usize::from(self.mask().is_some())
    }

    /// `idle:1@1,walk:4@8`, in the order of the columns.
    fn anims(&self) -> String {
        let mut states: Vec<(u64, String)> = self.value["anims"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, a)| {
                (
                    a["first"].as_u64().unwrap(),
                    format!("{name}:{}@{}", a["count"], a["fps"]),
                )
            })
            .collect();
        states.sort();
        states
            .into_iter()
            .map(|s| s.1)
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The `import` command line that brings `source` in as this set.
    fn import(&self, source: &Path, game: &Path) -> Vec<String> {
        let origin = self.value["origin"].as_array().unwrap();
        [
            "assets",
            "import",
            s(source),
            "--game",
            s(game),
            "--sprites",
            self.value["id"].as_str().unwrap(),
            "--name",
            &self.name,
            "--frame",
            &format!("{}x{}", self.n("frame_w"), self.n("frame_h")),
            "--origin",
            &format!("{},{}", origin[0], origin[1]),
            "--anims",
            &self.anims(),
            "--facings",
            &self.n("facings").to_string(),
            "--atlas",
            self.atlas(),
        ]
        .iter()
        .map(|a| a.to_string())
        .collect()
    }

    /// Gives the imported recipe the committed file's own comment, as a
    /// person does who takes the recipe over as the source.
    fn keep_comment(&self, game: &Path) {
        let path = game.join(format!("assets_src/sprites/{}.json5", self.name));
        let lines: Vec<String> = self.comment.iter().map(|l| format!("{l:?}")).collect();
        let recipe = text(&path).replacen(
            "  kind: \"frames\",\n",
            &format!("  kind: \"frames\",\n  comment: [{}],\n", lines.join(", ")),
            1,
        );
        std::fs::write(&path, recipe).unwrap();
    }

    /// The packed sheet, mask and sprite set are the committed ones. A
    /// grid carries no card icon, so the committed set is compared without
    /// its two icon lines.
    fn assert_packed(&self, game: &Path) {
        for picture in [Some(self.atlas()), self.mask()].into_iter().flatten() {
            assert!(
                std::fs::read(game.join("assets").join(picture)).unwrap()
                    == std::fs::read(root().join("game/assets").join(picture)).unwrap(),
                "{}: the packed {picture} is not the committed one",
                self.name
            );
        }
        let file = format!("content/sprites/{}.json5", self.name);
        let committed: String = text(&root().join("game").join(&file))
            .lines()
            .filter(|l| !l.starts_with("  icon"))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(
            text(&game.join(&file)),
            committed,
            "{}: the packed sprite set is not the committed one",
            self.name
        );
    }
}

fn args(line: &[String]) -> Vec<&str> {
    line.iter().map(String::as_str).collect()
}

/// T4-040 done-when: the flagship's sheets, brought in as they are and
/// packed, are its committed sheets and sprite sets byte for byte; and a
/// second pack writes nothing.
#[test]
fn the_flagships_sheets_packed_from_grids_are_the_committed_ones() {
    let game = scratch("grids");
    let sets = flagship_sets();
    for set in &sets {
        let sheet = root().join("game/assets").join(set.atlas());
        let e = envelope(&args(&set.import(&sheet, &game)), 0);
        assert_eq!(e["data"]["kind"], "sprites");
        // The recipe and the grid, and the mask that lay beside the sheet.
        assert_eq!(
            e["data"]["files"].as_array().unwrap().len(),
            set.files(),
            "{e}"
        );
        set.keep_comment(&game);
    }
    let made: usize = sets.iter().map(Set::files).sum();
    let e = envelope(&["assets", "pack", s(&game)], 0);
    let files = e["data"]["files"].as_array().unwrap();
    assert_eq!(files.len(), made, "a sheet, a sprite set and a mask each");
    assert!(files.iter().all(|f| f["changed"] == true));
    for set in &sets {
        set.assert_packed(&game);
    }
    // Nothing changed: nothing is written, and the text says so.
    let out = il_cli(&["assets", "pack", s(&game)]);
    let printed = String::from_utf8(out.stdout).unwrap();
    assert_eq!(printed.lines().count(), 1, "{printed}");
    assert!(
        printed.contains(&format!("{made} files packed, 0 written")),
        "{printed}"
    );
    // Importing again over a recipe is refused: the recipe is the source now.
    let again = set_line(&sets[0], &game);
    let e = envelope(&args(&again), 2);
    assert!(has(&e, "error", "cli.bad_argument", ""), "{e}");
}

fn set_line(set: &Set, game: &Path) -> Vec<String> {
    set.import(&root().join("game/assets").join(set.atlas()), game)
}

/// The other layout: a sheet cut into one file per frame, imported as a
/// folder and packed, is the sheet again. A frame too few, a frame too
/// many and a frame of the wrong size are each refused with their code.
#[test]
fn a_folder_of_frame_files_packs_into_the_same_sheet() {
    let game = scratch("files");
    let frames = scratch("files_source");
    let sets = flagship_sets();
    let set = sets.iter().find(|s| s.name == "hastati").unwrap();
    let sheet = png_io::read_rgba(&root().join("game/assets").join(set.atlas())).unwrap();
    let mask = png_io::read_rgba(&root().join("game/assets").join(set.mask().unwrap())).unwrap();
    let (fw, fh) = (set.n("frame_w") as u32, set.n("frame_h") as u32);
    let states = set.value["anims"].as_object().unwrap();
    for (state, a) in states {
        let (first, count) = (
            a["first"].as_u64().unwrap() as u32,
            a["count"].as_u64().unwrap() as u32,
        );
        for n in 0..count {
            for (row, facing) in FACINGS.iter().enumerate() {
                let frame = sheet.part((first + n) * fw, row as u32 * fh, fw, fh);
                let png = png_io::encode_png(&frame.pixels, fw, fh).unwrap();
                std::fs::write(frames.join(format!("{state}_{facing}_{n}.png")), png).unwrap();
                // A frame's team mask lies beside it.
                let part = mask.part((first + n) * fw, row as u32 * fh, fw, fh);
                let grey = png_io::encode_grey(&part.as_mask(), fw, fh).unwrap();
                std::fs::write(frames.join(format!("{state}_{facing}_{n}.mask.png")), grey)
                    .unwrap();
            }
        }
    }
    envelope(&args(&set.import(&frames, &game)), 0);
    assert!(
        game.join("assets_src/sprites/hastati/walk_sw_2.png")
            .is_file()
    );
    assert!(text(&game.join("assets_src/sprites/hastati.json5")).contains("layout: \"files\""));
    set.keep_comment(&game);
    envelope(&["assets", "pack", s(&game)], 0);
    set.assert_packed(&game);

    // A frame too few and a file no state names.
    let folder = game.join("assets_src/sprites/hastati");
    std::fs::rename(folder.join("walk_sw_2.png"), folder.join("walk_sw_9.png")).unwrap();
    let e = envelope(&["assets", "pack", s(&game)], 1);
    assert!(
        has(&e, "error", "asset.anim_missing", "hastati/walk_sw_2.png"),
        "{e}"
    );
    assert!(
        has(&e, "error", "asset.anim_missing", "hastati/walk_sw_9.png"),
        "{e}"
    );
    assert_eq!(
        e["data"]["files"],
        serde_json::json!([]),
        "a recipe with a fault makes no file"
    );
    // A frame of another size.
    std::fs::rename(folder.join("walk_sw_9.png"), folder.join("walk_sw_2.png")).unwrap();
    let small = sheet.part(0, 0, 32, 32);
    std::fs::write(
        folder.join("idle_e_0.png"),
        png_io::encode_png(&small.pixels, 32, 32).unwrap(),
    )
    .unwrap();
    let e = envelope(&["assets", "pack", s(&game)], 1);
    assert!(
        has(&e, "error", "asset.sheet_size", "hastati/idle_e_0.png"),
        "{e}"
    );
    // A grid of the wrong size is refused at the door.
    let other = scratch("files_wrong_grid");
    let mut line = set.import(&root().join("game/assets/sprites/blocks.png"), &other);
    line.retain(|a| a != "--name" && a != "hastati");
    let e = envelope(&args(&line), 1);
    assert!(has(&e, "error", "asset.sheet_size", "blocks.png"), "{e}");
    assert!(!other.join("assets_src").exists(), "nothing imported");
}

/// A WAV file with any format.
fn wav_of(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
    let block = channels * (bits / 8);
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    out.extend_from_slice(&block.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

/// A sample from another tool: stereo at 44,100 Hz comes in as the
/// engine's format and packs into `assets/sounds/`; a float file is
/// refused with the code that says why; a file dropped into `assets_src/`
/// in another format is refused by the pack.
#[test]
fn a_sample_is_converted_or_refused() {
    let game = scratch("sound");
    let source = scratch("sound_source");
    let stereo: Vec<u8> = (0..4410u32)
        .flat_map(|i| {
            let v = ((i % 100) as i16 - 50) * 400;
            [v.to_le_bytes(), v.to_le_bytes()].concat()
        })
        .collect();
    std::fs::write(source.join("horn.wav"), wav_of(1, 2, 44_100, 16, &stereo)).unwrap();
    let e = envelope(
        &[
            "assets",
            "import",
            s(&source.join("horn.wav")),
            "--game",
            s(&game),
            "--sound",
            "horn",
        ],
        0,
    );
    assert_eq!(e["data"]["kind"], "sound");
    let brought = Wav::read(&game.join("assets_src/sounds/horn.wav")).unwrap();
    assert!(brought.is_mono_pcm16_at(22_050));
    assert_eq!(brought.frames, 2205, "pairs averaged");
    envelope(&["assets", "pack", s(&game)], 0);
    assert_eq!(
        std::fs::read(game.join("assets/sounds/horn.wav")).unwrap(),
        std::fs::read(game.join("assets_src/sounds/horn.wav")).unwrap()
    );

    std::fs::write(source.join("float.wav"), wav_of(3, 1, 22_050, 32, &[0; 64])).unwrap();
    let e = envelope(
        &[
            "assets",
            "import",
            s(&source.join("float.wav")),
            "--game",
            s(&game),
            "--sound",
            "float",
        ],
        1,
    );
    assert!(has(&e, "error", "asset.sample_format", "float.wav"), "{e}");
    assert!(!game.join("assets_src/sounds/float.wav").exists());

    std::fs::copy(
        source.join("horn.wav"),
        game.join("assets_src/sounds/raw.wav"),
    )
    .unwrap();
    let e = envelope(&["assets", "pack", s(&game)], 1);
    assert!(
        has(
            &e,
            "error",
            "asset.sample_format",
            "assets_src/sounds/raw.wav"
        ),
        "{e}"
    );
    assert!(!game.join("assets/sounds/raw.wav").exists());
}

/// T4-040 done-when: each entry of the corpus of broken inputs yields its
/// lint's code, at the file that is at fault.
#[test]
fn the_broken_corpus_yields_each_code() {
    for (entry, code, file) in [
        (
            "seven_facings",
            "asset.facing_count",
            "assets/sprites/hastati.png",
        ),
        (
            "grass_soldier",
            "asset.low_contrast",
            "assets/sprites/hastati.png",
        ),
        (
            "identical_units",
            "asset.units_alike",
            "assets/sprites/general_rome.png",
        ),
        (
            "clipped_sample",
            "asset.sample_clipped",
            "assets/sounds/clash_1.wav",
        ),
        (
            "loop_click",
            "asset.loop_click",
            "assets/sounds/roar_loop.wav",
        ),
    ] {
        let game = game_with(&format!("broken_{entry}"), Some(entry));
        let e = envelope(&["assets", "lint", s(&game)], 1);
        assert!(
            has(&e, "error", code, file),
            "{entry}: no {code} at {file}:\n{:#?}",
            found(&e)
        );
        let hint = e["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .and_then(|d| d["hint"].as_str())
            .unwrap_or("");
        assert!(!hint.is_empty(), "{code} has a fix hint");
    }
    // The flagship itself has none of the five, nor anything else (T4-041).
    let e = envelope(&["assets", "lint", "game"], 0);
    assert_eq!(found(&e), vec![], "the flagship passes its lint");
    for code in [
        "asset.facing_count",
        "asset.low_contrast",
        "asset.units_alike",
        "asset.sample_clipped",
        "asset.loop_click",
    ] {
        assert!(
            !found(&e).iter().any(|f| f.1 == code),
            "the flagship: {code}"
        );
    }
    // The grass soldier is the colour of the grass under every side: in
    // the worst pairing no pixel stands apart.
    let game = game_with("broken_grass_measure", Some("grass_soldier"));
    let e = envelope(&["assets", "lint", s(&game)], 1);
    let set = e["data"]["sprite_sets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["set"] == "rome:sprites_hastati")
        .unwrap();
    assert_eq!(set["contrast"]["per_mille"], 0, "{set}");
}

/// A recipe for the set `id` that waives `code`.
fn waiver(game: &Path, name: &str, id: &str, code: &str) {
    let dir = game.join("assets_src/sprites");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{name}.json5")),
        format!(
            "{{\n  id: {id:?},\n  kind: \"frames\",\n  frame: [96, 96],\n  origin: [48, 78],\n  frames: {{ layout: \"grid\" }},\n  anims: {{ idle: {{ frames: 1, fps: 1 }}, walk: {{ frames: 4, fps: 8 }} }},\n  lint_allow: [{{ code: {code:?}, reason: \"the general is drawn as his hastati in this test\" }}],\n}}\n"
        ),
    )
    .unwrap();
}

/// A perceptual lint its source waives is a note that carries the reason;
/// a structural one cannot be waived; a waiver nothing needed is a warning.
#[test]
fn a_written_waiver_turns_a_lint_into_a_note() {
    let game = game_with("waiver", Some("identical_units"));
    waiver(
        &game,
        "general_rome",
        "rome:sprites_general",
        "asset.units_alike",
    );
    let e = envelope(&["assets", "lint", s(&game)], 0);
    assert!(
        has(&e, "note", "asset.units_alike", "general_rome.png"),
        "{:#?}",
        found(&e)
    );
    assert!(
        !has(&e, "error", "asset.units_alike", ""),
        "{:#?}",
        found(&e)
    );
    let note = e["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "asset.units_alike")
        .unwrap();
    assert!(
        note["message"]
            .as_str()
            .unwrap()
            .contains("the general is drawn as his hastati"),
        "{note}"
    );
    assert_eq!(e["data"]["waived"], 1);

    let game = game_with("waiver_refused", Some("seven_facings"));
    waiver(
        &game,
        "hastati",
        "rome:sprites_hastati",
        "asset.facing_count",
    );
    waiver(
        &game,
        "general_rome",
        "rome:sprites_general",
        "asset.facings_alike",
    );
    let e = envelope(&["assets", "lint", s(&game)], 1);
    assert!(
        has(&e, "error", "asset.facing_count", "hastati.png"),
        "still an error"
    );
    assert!(
        has(
            &e,
            "error",
            "asset.waiver_refused",
            "assets_src/sprites/hastati.json5"
        ),
        "{:#?}",
        found(&e)
    );
    assert!(
        has(
            &e,
            "warning",
            "asset.waiver_unused",
            "assets_src/sprites/general_rome.json5"
        ),
        "{:#?}",
        found(&e)
    );
}

/// What a sheet or a sample that is not there, or not what its set says,
/// is called.
#[test]
fn the_structural_lints_name_what_is_missing() {
    let game = game_with("structural", None);
    std::fs::remove_file(game.join("assets/sprites/cavalry.png")).unwrap();
    std::fs::remove_file(game.join("assets/sounds/volley.wav")).unwrap();
    std::fs::copy(
        game.join("assets/sprites/blocks.png"),
        game.join("assets/sprites/archer.png"),
    )
    .unwrap();
    std::fs::write(
        game.join("assets/sounds/charge.wav"),
        wav_of(1, 2, 44_100, 16, &[0; 64]),
    )
    .unwrap();
    std::fs::copy(
        game.join("assets/sounds/rally.wav"),
        game.join("assets/sounds/spare.wav"),
    )
    .unwrap();
    let e = envelope(&["assets", "lint", s(&game)], 1);
    assert!(
        has(&e, "error", "asset.sheet_missing", "sprites/cavalry.png"),
        "{:#?}",
        found(&e)
    );
    assert!(
        has(&e, "error", "asset.sheet_size", "sprites/archer.png"),
        "{:#?}",
        found(&e)
    );
    assert!(
        has(&e, "error", "asset.sample_missing", "sounds/volley.wav"),
        "{:#?}",
        found(&e)
    );
    assert!(
        has(&e, "error", "asset.sample_format", "sounds/charge.wav"),
        "{:#?}",
        found(&e)
    );
    assert!(
        has(&e, "warning", "asset.sample_unused", "sounds/spare.wav"),
        "{:#?}",
        found(&e)
    );
}

/// T4-040 done-when: a unit's contact sheet has one cell per state and
/// facing, each where the sidecar says, drawn over the ground it names. A
/// faction's roster has every unit on every ground.
#[test]
fn a_units_contact_sheet_has_a_cell_per_state_and_facing() {
    let out = scratch("sheet");
    let e = envelope(
        &[
            "assets",
            "sheet",
            "game",
            "--unit",
            "rome:hastati",
            "--faction",
            "persia:persia",
            "--out",
            s(&out),
        ],
        0,
    );
    let sheets = e["data"]["sheets"].as_array().unwrap();
    assert_eq!(sheets.len(), 2);
    let sidecar: Value = serde_json::from_str(&text(&out.join("hastati.json"))).unwrap();
    let problems = il_data::schema::validate_free(SIDECAR_SCHEMA, &sidecar);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(sidecar["kind"], "unit");
    assert_eq!(sidecar["id"], "rome:hastati");
    let cells = sidecar["cells"].as_array().unwrap();
    let set = flagship_sets()
        .into_iter()
        .find(|s| s.name == "hastati")
        .unwrap();
    let states: Vec<&String> = set.value["anims"].as_object().unwrap().keys().collect();
    assert_eq!(states.len(), 4, "idle, walk, attack and die");
    assert_eq!(cells.len(), states.len() * 8, "a cell per state and facing");
    for state in &states {
        for facing in FACINGS {
            let cell: Vec<&Value> = cells
                .iter()
                .filter(|c| c["state"] == state.as_str() && c["facing"] == facing)
                .collect();
            assert_eq!(cell.len(), 1, "{state} {facing}");
            assert_eq!(cell[0]["unit"], "rome:hastati");
            assert_eq!(cell[0]["set"], "rome:sprites_hastati");
            assert_eq!(cell[0]["ground"], "rome:open");
            assert_eq!(
                cell[0]["frames"],
                set.value["anims"][state.as_str()]["count"]
            );
        }
    }
    // The picture is where the sidecar says: a cell's corner is the ground
    // (the open ground's colour) and its middle holds the figure.
    let image = png_io::read_rgba(&out.join("hastati.png")).unwrap();
    assert_eq!(sidecar["width"], image.width);
    assert_eq!(sidecar["checksum"], sheets[0]["checksum"]);
    let cell = cells
        .iter()
        .find(|c| c["state"] == "idle" && c["facing"] == "se")
        .unwrap();
    let rect: Vec<u32> = cell["rect"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u32)
        .collect();
    let (fw, fh) = (set.n("frame_w") as u32, set.n("frame_h") as u32);
    assert_eq!(
        (rect[2] - rect[0] + 1, rect[3] - rect[1] + 1),
        (2 * fw, 2 * fh),
        "one frame at twice its size"
    );
    assert_eq!(
        image.get(rect[0], rect[1]),
        [0x6b, 0x8e, 0x3a, 255],
        "rome:open"
    );
    // The figure stands on the frame's origin; his chest is a third of a
    // metre above it.
    let origin = set.value["origin"].as_array().unwrap();
    let (ox, oy) = (
        origin[0].as_u64().unwrap() as u32,
        origin[1].as_u64().unwrap() as u32,
    );
    let middle = image.get(rect[0] + 2 * ox, rect[1] + 2 * (oy - 30));
    assert_ne!(middle, [0x6b, 0x8e, 0x3a, 255], "the figure");

    let roster: Value = serde_json::from_str(&text(&out.join("persia_roster.json"))).unwrap();
    assert!(il_data::schema::validate_free(SIDECAR_SCHEMA, &roster).is_empty());
    let cells = roster["cells"].as_array().unwrap();
    let grounds: std::collections::BTreeSet<&str> = cells
        .iter()
        .map(|c| c["ground"].as_str().unwrap())
        .collect();
    let units: std::collections::BTreeSet<&str> =
        cells.iter().map(|c| c["unit"].as_str().unwrap()).collect();
    assert!(
        grounds.contains("water") && grounds.contains("rome:forest"),
        "{grounds:?}"
    );
    assert_eq!(units.len(), 3, "{units:?}");
    assert_eq!(cells.len(), grounds.len() * units.len());

    // An id nothing has is the command line's fault.
    let e = envelope(
        &[
            "assets",
            "sheet",
            "game",
            "--unit",
            "rome:nobody",
            "--out",
            s(&out),
        ],
        2,
    );
    assert!(has(&e, "error", "cli.bad_argument", ""), "{e}");
    let e = envelope(&["assets", "sheet", "game", "--out", s(&out)], 2);
    assert!(has(&e, "error", "cli.bad_argument", ""), "{e}");
}

/// Writes the corpus of broken inputs from the flagship's own files. Run
/// it when a flagship sheet or sample the corpus is cut from changes:
/// `cargo test -p il_cli --test assets -- --ignored regenerate`.
/// T4-044: a grid with a mask beside it packs into a sheet, a mask and a
/// sprite set that names the mask; the content loads with it; the lint
/// judges the figure as the renderer tints it (only where the mask says)
/// and refuses a mask that is not the size of its sheet.
#[test]
fn a_packed_mask_is_named_by_its_set_and_read_by_the_lint() {
    let game = game_with("mask", None);
    let source = scratch("mask_source");
    let sets = flagship_sets();
    let set = sets.iter().find(|s| s.name == "hastati").unwrap();
    let committed = root().join("game/assets").join(set.atlas());
    let sheet = png_io::read_rgba(&committed).unwrap();
    std::fs::copy(&committed, source.join("hastati.png")).unwrap();
    // A mask that gives the side everything: the whole figure is tinted,
    // as a sheet without a mask is.
    let all = vec![255u8; (sheet.width * sheet.height) as usize];
    std::fs::write(
        source.join("hastati.mask.png"),
        png_io::encode_grey(&all, sheet.width, sheet.height).unwrap(),
    )
    .unwrap();

    envelope(&args(&set.import(&source.join("hastati.png"), &game)), 0);
    envelope(&["assets", "pack", s(&game)], 0);
    let mask_rel = set.atlas().replace(".png", ".mask.png");
    let packed = text(&game.join("content/sprites/hastati.json5"));
    assert!(
        packed.contains(&format!(
            "  atlas: {:?},\n  mask: {mask_rel:?},\n",
            set.atlas()
        )),
        "{packed}"
    );
    let mask = png_io::read_rgba(&game.join("assets").join(&mask_rel)).unwrap();
    assert_eq!((mask.width, mask.height), (sheet.width, sheet.height));
    // The set, mask and all, is content the engine loads.
    let out = il_cli(&["validate", s(&game)]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );

    // The lint judges the figure as the renderer tints it. The flagship's
    // hastati gives the side his tunic, his crest and his shield; under a
    // mask that gives it everything his mail and his skin are tinted too,
    // so what the lint measured is another figure, and a worse one.
    let contrast = |e: &Value| {
        e["data"]["sprite_sets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["set"] == "rome:sprites_hastati")
            .map(|m| m["contrast"].clone())
            .expect("the hastati's measure")
    };
    let own = contrast(&envelope(&["assets", "lint", "game"], 0));
    let whole = contrast(&envelope_of(&["assets", "lint", s(&game)], None));
    assert!(own["per_mille"].is_u64() && whole["per_mille"].is_u64());
    assert!(
        whole["per_mille"].as_u64() < own["per_mille"].as_u64(),
        "tinted whole {whole}, with his own mask {own}"
    );

    // A mask of another size than its sheet is a structural fault.
    std::fs::write(
        game.join("assets").join(&mask_rel),
        png_io::encode_grey(&[255u8; 64 * 64], 64, 64).unwrap(),
    )
    .unwrap();
    let wrong = envelope(&["assets", "lint", s(&game)], 1);
    assert!(
        has(&wrong, "error", "asset.sheet_size", "hastati.mask.png"),
        "{wrong}"
    );
    // And a mask that is not there.
    std::fs::remove_file(game.join("assets").join(&mask_rel)).unwrap();
    let gone = envelope(&["assets", "lint", s(&game)], 1);
    assert!(
        has(&gone, "error", "asset.sheet_missing", "hastati.mask.png"),
        "{gone}"
    );
}

/// `assets gen` (T4-042): the flagship's sound recipes in a scratch game
/// make the committed samples; a second run writes nothing; `--only`
/// narrows to one recipe and refuses a name no recipe has; a recipe that
/// does not read makes no file and the others are made all the same.
#[test]
fn the_sound_recipes_are_generated() {
    let game = scratch("gen");
    copy_tree(
        &root().join("game/assets_src/sounds"),
        &game.join("assets_src/sounds"),
    );
    let e = envelope(&["assets", "gen", s(&game)], 0);
    let files = e["data"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 18);
    assert!(files.iter().all(|f| f["changed"] == true));
    for name in ["clash_1", "clash_2", "death_2", "roar_loop", "victory"] {
        let rel = format!("assets/sounds/{name}.wav");
        assert!(
            std::fs::read(game.join(&rel)).unwrap()
                == std::fs::read(root().join("game").join(&rel)).unwrap(),
            "{rel}"
        );
    }
    let again = envelope(&["assets", "gen", s(&game)], 0);
    assert!(
        again["data"]["files"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["changed"] == false)
    );

    let one = envelope(&["assets", "gen", s(&game), "--only", "death"], 0);
    let paths: Vec<&str> = one["data"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert!(paths[0].ends_with("assets/sounds/death_1.wav"), "{paths:?}");
    assert!(paths[1].ends_with("assets/sounds/death_2.wav"), "{paths:?}");
    let refused = envelope(&["assets", "gen", s(&game), "--only", "trumpet"], 2);
    assert_eq!(refused["diagnostics"][0]["code"], "cli.bad_argument");

    // A level over full, and a recipe named after another file.
    let sounds = game.join("assets_src/sounds");
    let loud = text(&sounds.join("rally.json5")).replace("[20, 1000]", "[20, 2000]");
    std::fs::write(sounds.join("rally.json5"), loud).unwrap();
    std::fs::copy(sounds.join("rout.json5"), sounds.join("flight.json5")).unwrap();
    std::fs::remove_file(game.join("assets/sounds/rally.wav")).unwrap();
    std::fs::remove_file(game.join("assets/sounds/rout.wav")).unwrap();
    let broken = envelope(&["assets", "gen", s(&game)], 1);
    assert!(has(&broken, "error", "asset.recipe_invalid", "rally.json5"));
    assert!(has(
        &broken,
        "error",
        "asset.recipe_invalid",
        "flight.json5"
    ));
    assert_eq!(broken["diagnostics"].as_array().unwrap().len(), 2);
    assert!(!game.join("assets/sounds/rally.wav").exists());
    assert!(!game.join("assets/sounds/flight.wav").exists());
    assert!(game.join("assets/sounds/rout.wav").is_file());
}

#[test]
#[ignore = "writes tests/assets/broken/; run by hand when the flagship's files change"]
fn regenerate_the_broken_corpus() {
    let game = root().join("game");
    let corpus = root().join("tests/assets/broken");
    let write = |entry: &str, file: &str, bytes: Vec<u8>| {
        let path = corpus.join(entry).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    let hastati = png_io::read_rgba(&game.join("assets/sprites/hastati.png")).unwrap();
    let mask = png_io::read_rgba(&game.join("assets/sprites/hastati.mask.png")).unwrap();
    let frame_h = hastati.height / 8;

    // A sheet and its mask with seven facings, and the sprite set that
    // says so.
    let seven = hastati.part(0, 0, hastati.width, 7 * frame_h);
    write(
        "seven_facings",
        "assets/sprites/hastati.png",
        png_io::encode_png(&seven.pixels, seven.width, seven.height).unwrap(),
    );
    let seven_mask = mask.part(0, 0, mask.width, 7 * frame_h).as_mask();
    write(
        "seven_facings",
        "assets/sprites/hastati.mask.png",
        png_io::encode_grey(&seven_mask, seven.width, seven.height).unwrap(),
    );
    let set = std::fs::read_to_string(game.join("content/sprites/hastati.json5"))
        .unwrap()
        .replace("\r\n", "\n");
    let (_, fields) = set.split_once("{\n").unwrap();
    let broken = format!(
        "// Broken on purpose (tests/assets/broken): seven facings.\n{{\n{}",
        fields.replace("  facings: 8,\n", "  facings: 7,\n")
    );
    assert!(broken.contains("  facings: 7,\n"));
    write(
        "seven_facings",
        "content/sprites/hastati.json5",
        broken.into_bytes(),
    );

    // A soldier who is exactly the open ground's #6b8e3a under every side:
    // every pixel that colour, and a mask that gives the side nothing.
    let mut grass = hastati.clone();
    for p in grass.pixels.as_chunks_mut::<4>().0 {
        p[..3].copy_from_slice(&[0x6b, 0x8e, 0x3a]);
    }
    write(
        "grass_soldier",
        "assets/sprites/hastati.png",
        png_io::encode_png(&grass.pixels, grass.width, grass.height).unwrap(),
    );
    let none = vec![0u8; (grass.width * grass.height) as usize];
    write(
        "grass_soldier",
        "assets/sprites/hastati.mask.png",
        png_io::encode_grey(&none, grass.width, grass.height).unwrap(),
    );

    // Two units of one roster with one picture: Rome's general drawn as
    // his hastati.
    for (from, to) in [
        ("hastati.png", "general_rome.png"),
        ("hastati.mask.png", "general_rome.mask.png"),
    ] {
        write(
            "identical_units",
            &format!("assets/sprites/{to}"),
            std::fs::read(game.join("assets/sprites").join(from)).unwrap(),
        );
    }

    // A sample four times too loud, flattened against the rail.
    let clash = Wav::read(&game.join("assets/sounds/clash_1.wav")).unwrap();
    let loud: Vec<i16> = clash
        .pcm
        .iter()
        .map(|v| (i32::from(*v) * 4).clamp(-32_767, 32_767) as i16)
        .collect();
    write(
        "clipped_sample",
        "assets/sounds/clash_1.wav",
        wav::write_mono_pcm16(&loud, 22_050),
    );

    // A loop that ends far from where it starts, so that it clicks where
    // it wraps: half of the roar, and its last sample at the rail across
    // from its first. A roar is noise, whose own steps are large, so the
    // jump is made larger than any of them.
    let roar = Wav::read(&game.join("assets/sounds/roar_loop.wav")).unwrap();
    let mut cut: Vec<i16> = roar.pcm[..roar.pcm.len() / 2]
        .iter()
        .map(|v| v / 4)
        .collect();
    let last = cut.len() - 1;
    cut[last] = if cut[0] > 0 { -30_000 } else { 30_000 };
    write(
        "loop_click",
        "assets/sounds/roar_loop.wav",
        wav::write_mono_pcm16(&cut, 22_050),
    );
}

/// A game scaffolded for one test, in the test's own folder.
fn scaffold(test: &str) -> PathBuf {
    let game = scratch(test).join("lintgame");
    let out = il_cli(&["new", "game", "lintgame", "--out", s(&game)]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    game
}

/// The messages of every diagnostic with `code`.
fn messages(envelope: &Value, code: &str) -> Vec<String> {
    envelope["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == code)
        .map(|d| d["message"].as_str().unwrap().to_string())
        .collect()
}

/// The two numbers after `name: [` in a lint's message.
fn pair_after(message: &str, name: &str) -> [u32; 2] {
    let from = message
        .find(&format!("{name}: ["))
        .unwrap_or_else(|| panic!("no `{name}: [` in: {message}"))
        + name.len()
        + 3;
    let inside = &message[from..from + message[from..].find(']').expect("a closing bracket")];
    let numbers: Vec<u32> = inside
        .split(',')
        .map(|n| n.trim().parse().expect("a number"))
        .collect();
    [numbers[0], numbers[1]]
}

/// T5-090's Done when, first half: `asset.frame_overflow` names the frame
/// that would hold the figure, and that frame, written into the recipe,
/// lints clean.
#[test]
fn frame_overflow_names_the_frame_that_holds_the_figure() {
    let game = scaffold("frame_fits");
    let recipe = game.join("assets_src/sprites/north_spearman.json5");
    let original = text(&recipe);
    let kind = "  kind: \"figure\",\n";
    assert_eq!(original.matches(kind).count(), 1, "{original}");
    let with = |frame: [u32; 2], origin: [u32; 2]| {
        original.replace(
            kind,
            &format!(
                "{kind}  frame: [{}, {}],\n  origin: [{}, {}],\n",
                frame[0], frame[1], origin[0], origin[1]
            ),
        )
    };
    // A frame too small on every side but the bottom.
    std::fs::write(&recipe, with([60, 70], [30, 60])).unwrap();
    envelope(&["assets", "gen", s(&game)], 0);
    let e = envelope(&["assets", "lint", s(&game)], 1);
    let said = messages(&e, "asset.frame_overflow");
    assert_eq!(said.len(), 1, "{e}");
    assert!(
        said[0].contains("in assets_src/sprites/north_spearman.json5"),
        "{}",
        said[0]
    );
    let (frame, origin) = (
        pair_after(&said[0], "frame"),
        pair_after(&said[0], "origin"),
    );
    // It only grows what the recipe had.
    assert!(frame[0] > 60 && frame[1] > 70, "{frame:?}");
    assert!(origin[0] >= 30 && origin[1] >= 60, "{origin:?}");
    // The frame it names holds the figure: the lint has nothing to say.
    std::fs::write(&recipe, with(frame, origin)).unwrap();
    envelope(&["assets", "gen", s(&game)], 0);
    let e = envelope(&["assets", "lint", s(&game)], 0);
    assert_eq!(found(&e), Vec::<(String, String, String)>::new());
    // And it is the least such frame: a pixel less in width is cut again.
    std::fs::write(&recipe, with([frame[0] - 1, frame[1]], origin)).unwrap();
    envelope(&["assets", "gen", s(&game)], 0);
    let e = envelope(&["assets", "lint", s(&game)], 1);
    assert_eq!(messages(&e, "asset.frame_overflow").len(), 1, "{e}");
}

/// T5-090's Done when, second half: `asset.low_contrast` lists every
/// pairing of a side colour and a ground that fails, in one run. The
/// scaffold's northern archer is repainted the green of the woods with his
/// tunic no longer the side's colour: three pairings fail.
#[test]
fn low_contrast_lists_every_failing_pairing() {
    let game = scaffold("every_pairing");
    let recipe = game.join("assets_src/sprites/north_archer.json5");
    let mut painted = String::new();
    let original = text(&recipe);
    let mut rest = original.as_str();
    // Every `#rrggbb` of the recipe becomes one green.
    while let Some(at) = rest.find("\"#") {
        painted.push_str(&rest[..at]);
        painted.push_str("\"#4a6a44\"");
        rest = &rest[at + 9..];
    }
    painted.push_str(rest);
    let tunic = "tunic: \"team\"";
    assert_eq!(painted.matches(tunic).count(), 1, "{painted}");
    std::fs::write(&recipe, painted.replace(tunic, "tunic: \"felt\"")).unwrap();
    envelope(&["assets", "gen", s(&game)], 0);
    let e = envelope(&["assets", "lint", s(&game)], 1);
    let said = messages(&e, "asset.low_contrast");
    assert_eq!(said.len(), 3, "{said:#?}");
    // Each names its own pairing and its place among those that fail.
    let pairings: std::collections::BTreeSet<&str> = said
        .iter()
        .map(|m| &m[..m.find(',').expect("a comma after the pairing")])
        .collect();
    assert_eq!(pairings.len(), 3, "{said:#?}");
    for (n, message) in said.iter().enumerate() {
        assert!(
            message.contains(&format!("pairing {} of the 3", n + 1)),
            "{message}"
        );
    }
    // The worst of them is still the measurement of the set.
    assert!(said.iter().any(|m| m.contains("on lintgame:forest")));
    assert!(said.iter().any(|m| m.contains("on lintgame:marsh")));
}

/// T5-083: the records the flagship and the proof game commit are what
/// their recipes make today, so `assets gen --prune` on either deletes
/// nothing, and what their map records list is there.
#[test]
fn the_committed_records_are_what_the_recipes_make() {
    for game in ["game", "games/canaan"] {
        let dir = root().join(game);
        let generated = il_assets::generate::generate(&dir, &[]).expect("the recipes read");
        assert!(
            generated.faults.is_empty(),
            "{game}: {:?}",
            generated.faults
        );
        let made: std::collections::BTreeMap<String, String> = generated
            .made
            .iter()
            .map(|m| (m.path.clone(), m.source.clone()))
            .collect();
        let record = il_cli::made::read(&dir, il_cli::made::ASSETS_RECORD);
        assert_eq!(record.by, "il_cli assets gen", "{game}");
        assert_eq!(record.files, made, "{game}: run `il_cli assets gen {game}`");
        let maps = il_cli::made::read(&dir, il_cli::made::MAPS_RECORD);
        assert_eq!(maps.by, "il_cli map apply", "{game}");
        // The flagship has two maps from scripts since T5-011; the proof
        // game five since its campaign (T5-072): the Waters of Merom and a
        // map for each terrain of its land.
        let scripted = if game == "game" { 2 } else { 5 };
        assert_eq!(
            maps.files.len(),
            scripted * 2,
            "{game}: a map and its heightmap for each script"
        );
        for (file, script) in &maps.files {
            assert!(dir.join(file).is_file(), "{game}: {file}");
            assert!(dir.join(script).is_file(), "{game}: {script}");
        }
    }
}
