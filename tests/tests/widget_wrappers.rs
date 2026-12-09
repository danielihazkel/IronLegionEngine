//! Every widget of the application is drawn through `il_ui::widgets`
//! (T4-031, Agent Interface Spec §7.2, TDD §11): the wrapper is what records
//! the widget for the tree and what a script's `set` reaches, so a widget
//! drawn straight through the UI library is one an agent can neither see
//! nor use. This test reads the sources of the three crates that draw
//! panels and fails on a direct call. No file is exempt but the wrappers'
//! own.

use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .unwrap()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Methods of `egui::Ui` that draw or sense a widget. Layout (`horizontal`,
/// `add_space`, `separator`, a scroll area, a grid) is not in the list: it
/// draws nothing a player uses.
const UI_METHODS: [&str; 31] = [
    "button",
    "small_button",
    "label",
    "heading",
    "strong",
    "weak",
    "monospace",
    "small",
    "code",
    "colored_label",
    "checkbox",
    "radio",
    "radio_value",
    "selectable_label",
    "selectable_value",
    "toggle_value",
    "text_edit_singleline",
    "text_edit_multiline",
    "hyperlink",
    "link",
    "image",
    "menu_button",
    "collapsing",
    "interact",
    "allocate_exact_size",
    "allocate_response",
    "allocate_rect",
    "allocate_painter",
    "add",
    "add_enabled",
    "add_sized",
];

/// Widget and container types of the UI library.
const EGUI_TYPES: [&str; 18] = [
    "Window",
    "Area",
    "SidePanel",
    "TopBottomPanel",
    "CentralPanel",
    "CollapsingHeader",
    "Button",
    "Label",
    "Checkbox",
    "RadioButton",
    "SelectableLabel",
    "Slider",
    "DragValue",
    "ComboBox",
    "TextEdit",
    "ProgressBar",
    "Image",
    "Hyperlink",
];

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The direct widget calls in a source text, as `line: call`. A file's unit
/// tests (from `#[cfg(test)]` on) may build a bare UI to test against.
fn direct_calls(src: &str) -> Vec<String> {
    let src = src.split("#[cfg(test)]").next().unwrap_or(src);
    let mut found = Vec::new();
    for (n, line) in src.lines().enumerate() {
        let code = line.split("//").next().unwrap_or(line);
        for method in UI_METHODS {
            let call = format!("ui.{method}(");
            for (i, _) in code.match_indices(&call) {
                // `ui.` itself, not the tail of another name (`menu_ui.`).
                if !code[..i].chars().next_back().is_some_and(is_word) {
                    found.push(format!("{}: {call}", n + 1));
                }
            }
        }
        for ty in EGUI_TYPES {
            let name = format!("egui::{ty}");
            for (i, _) in code.match_indices(&name) {
                if !code[i + name.len()..].chars().next().is_some_and(is_word) {
                    found.push(format!("{}: {name}", n + 1));
                }
            }
        }
    }
    found
}

#[test]
fn every_widget_is_drawn_through_the_wrappers() {
    let root = workspace_root();
    let wrappers = root.join("crates/il_ui/src/widgets.rs");
    let mut files = Vec::new();
    for dir in [
        "crates/il_ui/src",
        "crates/il_editor/src",
        "crates/il_app/src",
    ] {
        rust_files(&root.join(dir), &mut files);
    }
    assert!(files.len() > 40, "{} sources were read", files.len());
    assert!(files.contains(&wrappers), "the wrappers are among them");
    let mut direct = Vec::new();
    let mut wrapped = 0;
    for file in &files {
        let src = std::fs::read_to_string(file).unwrap();
        if *file == wrappers {
            // The one place that may: it is where the calls are.
            assert!(!direct_calls(&src).is_empty());
            continue;
        }
        wrapped += src.matches("widgets::").count();
        for call in direct_calls(&src) {
            let file = file.strip_prefix(&root).unwrap_or(file);
            direct.push(format!("{}:{call}", file.display()));
        }
    }
    assert!(
        direct.is_empty(),
        "widgets drawn without `il_ui::widgets` (no tree record, no `set`):\n{}",
        direct.join("\n")
    );
    assert!(wrapped > 250, "{wrapped} wrapper calls were seen");
}

/// The scan sees what it is for and leaves layout and text styling alone.
#[test]
fn the_scan_knows_a_widget_from_a_layout() {
    let seen = direct_calls(
        "ui.horizontal(|ui| {\n\
         if ui.button(\"x\").clicked() {}\n\
         ui.add(egui::Slider::new(&mut v, 0..=1));\n\
         menu_ui.label(text);\n\
         });\n\
         // ui.label(\"a comment\")\n\
         egui::Window::new(\"w\").show(ctx, |ui| {});\n\
         let t = RichText::new(s).strong().monospace();\n\
         egui::ScrollArea::vertical().show(ui, |ui| { ui.separator(); });\n\
         let w: egui::WidgetText = t.into();\n\
         #[cfg(test)]\n\
         mod tests { fn f(ui: &mut egui::Ui) { ui.label(\"t\"); } }\n",
    );
    assert_eq!(
        seen,
        [
            "2: ui.button(",
            "3: ui.add(",
            "3: egui::Slider",
            "7: egui::Window"
        ]
    );
}
