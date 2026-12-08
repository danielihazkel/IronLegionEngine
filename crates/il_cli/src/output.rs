//! The output contract (T4-010, Agent Interface Spec §5.1): the JSON
//! envelope every subcommand prints under `--json`, the four exit classes,
//! and the classification of errors into a class and coded diagnostics.
//!
//! The text output of the commands does not come through here: it is
//! written by the command functions exactly as before. This module only
//! decides the exit code and, in JSON mode, what the envelope says.

use core::fmt;
use std::path::{Path, PathBuf};

use il_data::codes::Code;
use il_data::{Diagnostic, Diagnostics, Severity};
use il_sim_battle::SetupError;
use serde::Serialize;

use crate::codes;

/// The process exit code, the same for every subcommand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExitClass {
    /// The command did its job and found nothing wrong.
    Ok = 0,
    /// A fault in the game's files: what was checked is wrong.
    GameFault = 1,
    /// Anything else that stopped the command.
    Stopped = 2,
    /// A capability is missing on this machine.
    CapabilityMissing = 3,
}

impl ExitClass {
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// An error that knows its exit class and diagnostic code. Its `Display` is
/// the message alone, so the text an `anyhow!` of the same words printed is
/// unchanged.
#[derive(Debug)]
pub struct CliError {
    pub class: ExitClass,
    pub code: Code,
    pub message: String,
    /// The file the problem is in, when known.
    pub file: Option<PathBuf>,
    /// 1-based position in `file`, when known.
    pub position: Option<(u32, u32)>,
    pub source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl CliError {
    pub fn new(class: ExitClass, code: Code, message: impl Into<String>) -> Self {
        Self {
            class,
            code,
            message: message.into(),
            file: None,
            position: None,
            source: None,
        }
    }

    #[must_use]
    pub fn file(mut self, file: impl Into<PathBuf>) -> Self {
        self.file = Some(file.into());
        self
    }

    #[must_use]
    pub fn at(mut self, line: u32, column: u32) -> Self {
        self.position = Some((line, column));
        self
    }

    #[must_use]
    pub fn caused_by(mut self, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.source = Some(Box::new(source));
        self
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CliError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_ref().map(|s| &**s as _)
    }
}

/// A fault in the game's files (exit code 1).
pub fn game_fault(code: Code, message: impl Into<String>) -> anyhow::Error {
    CliError::new(ExitClass::GameFault, code, message).into()
}

/// Anything else that stops the command (exit code 2).
pub fn stopped(code: Code, message: impl Into<String>) -> anyhow::Error {
    CliError::new(ExitClass::Stopped, code, message).into()
}

/// A flag value the command refuses (exit code 2, `cli.bad_argument`).
pub fn bad_argument(message: impl Into<String>) -> anyhow::Error {
    stopped(codes::BAD_ARGUMENT, message)
}

/// A fault in the game file `file` (exit code 1).
pub fn file_fault(code: Code, file: &Path, message: impl Into<String>) -> anyhow::Error {
    CliError::new(ExitClass::GameFault, code, message)
        .file(file)
        .into()
}

/// Names the file of a [`CliError`] at the root of `err` that has none yet.
pub fn in_file(mut err: anyhow::Error, file: &Path) -> anyhow::Error {
    if let Some(e) = err.downcast_mut::<CliError>()
        && e.file.is_none()
    {
        e.file = Some(file.to_path_buf());
    }
    err
}

/// Content that did not load: every diagnostic of the data pipeline, and the
/// roots that were given so that file names can be resolved. `Display` is the
/// text `load_registries` has always printed.
#[derive(Debug)]
pub struct ContentError {
    pub content_root: PathBuf,
    pub roots: Vec<PathBuf>,
    pub diagnostics: Diagnostics,
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "content errors in {}:\n{}",
            self.content_root.display(),
            self.diagnostics
        )
    }
}

impl std::error::Error for ContentError {}

/// One entry of the envelope's `diagnostics`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiagnosticOut {
    pub code: String,
    pub severity: &'static str,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub field: Option<String>,
    pub message: String,
    pub expected: Option<String>,
    pub hint: Option<String>,
}

impl DiagnosticOut {
    /// An entry with the code's standing hint and nothing located.
    pub fn new(code: Code, severity: Severity, message: impl Into<String>) -> Self {
        Self {
            code: code.as_str().to_string(),
            severity: match severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            },
            file: None,
            line: None,
            column: None,
            field: None,
            message: message.into(),
            expected: None,
            hint: codes::lookup(code.as_str()).map(|info| info.hint.to_string()),
        }
    }

    pub fn error(code: Code, message: impl Into<String>) -> Self {
        Self::new(code, Severity::Error, message)
    }

    pub fn warning(code: Code, message: impl Into<String>) -> Self {
        Self::new(code, Severity::Warning, message)
    }

    /// Something worth saying that is neither wrong nor doubtful: a lint
    /// its source waived, with the reason (T4-040). A note never changes
    /// the exit code.
    pub fn note(code: Code, message: impl Into<String>) -> Self {
        Self {
            severity: "note",
            ..Self::new(code, Severity::Warning, message)
        }
    }

    #[must_use]
    pub fn file(mut self, file: &Path) -> Self {
        self.file = Some(display_path(file));
        self
    }

    /// A data-pipeline diagnostic. `mods` maps a mod id to its root, which
    /// turns the pipeline's `<mod id>/<relative path>` into a path that opens.
    pub fn from_data(d: &Diagnostic, mods: &[(String, PathBuf)]) -> Self {
        let mut out = Self::new(d.code, d.severity, d.message.clone());
        out.file = Some(display_path(&real_path(&d.file, mods)));
        out.line = Some(d.line);
        out.column = Some(d.col);
        out.field = (!d.field.is_empty()).then(|| d.field.clone());
        out.expected = d.expected.clone();
        if let Some(hint) = &d.hint {
            out.hint = Some(hint.clone());
        }
        out
    }
}

/// `<mod id>/<rest>` with the id replaced by that mod's root; any other path
/// unchanged (manifest diagnostics already carry real paths).
pub fn real_path(file: &Path, mods: &[(String, PathBuf)]) -> PathBuf {
    let mut parts = file.components();
    if let Some(first) = parts.next() {
        let first = first.as_os_str().to_string_lossy();
        if let Some((_, root)) = mods.iter().find(|(id, _)| *id == first) {
            let rest = parts.as_path();
            if root.join(rest).exists() || !file.exists() {
                return root.join(rest);
            }
        }
    }
    file.to_path_buf()
}

/// The mod ids under `roots` with their folders (best effort: empty when the
/// manifests themselves do not read).
pub fn mod_roots(roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    il_data::discover(roots)
        .map(|found| found.into_iter().map(|m| (m.manifest.id, m.root)).collect())
        .unwrap_or_default()
}

/// A path as the envelope prints it: forward slashes, relative to the
/// working directory when the file lies under it, absolute otherwise.
pub fn display_path(path: &Path) -> String {
    let shown = match std::env::current_dir() {
        Ok(cwd) if path.is_absolute() => path.strip_prefix(&cwd).unwrap_or(path),
        _ => path,
    };
    let text = shown.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("./").unwrap_or(&text);
    // `game/` on the command line is the folder `game`.
    let trimmed = text.trim_end_matches('/');
    if trimmed.is_empty() {
        ".".to_string()
    } else {
        trimmed.to_string()
    }
}

/// A 64-bit hash as the contract prints it: sixteen lower-case hex digits.
pub fn hash_text(hash: u64) -> String {
    format!("{hash:016x}")
}

/// What a command hands back to the dispatcher.
#[derive(Debug)]
pub struct Outcome {
    pub class: ExitClass,
    /// The command's `data`; `Null` when it stopped before it had any.
    pub data: serde_json::Value,
    pub diagnostics: Vec<DiagnosticOut>,
}

impl Outcome {
    pub fn ok(data: serde_json::Value) -> Self {
        Self {
            class: ExitClass::Ok,
            data,
            diagnostics: Vec::new(),
        }
    }

    /// A check that ran and did not hold, or a command that stopped: `data`
    /// is still reported.
    pub fn failed(class: ExitClass, data: serde_json::Value, diagnostic: DiagnosticOut) -> Self {
        Self {
            class,
            data,
            diagnostics: vec![diagnostic],
        }
    }

    #[must_use]
    pub fn with(mut self, more: impl IntoIterator<Item = DiagnosticOut>) -> Self {
        self.diagnostics.extend(more);
        self
    }
}

/// The one JSON document of `--json` (`docs/schemas/cli-output.schema.json`).
#[derive(Clone, Debug, Serialize)]
pub struct Envelope {
    pub ok: bool,
    pub command: String,
    pub engine_version: &'static str,
    pub exit_code: u8,
    pub data: serde_json::Value,
    pub diagnostics: Vec<DiagnosticOut>,
}

impl Envelope {
    pub fn new(command: &str, outcome: Outcome) -> Self {
        Self {
            ok: outcome.class == ExitClass::Ok,
            command: command.to_string(),
            engine_version: env!("CARGO_PKG_VERSION"),
            exit_code: outcome.class.code(),
            data: outcome.data,
            diagnostics: outcome.diagnostics,
        }
    }

    /// Pretty-printed with a trailing newline.
    pub fn to_text(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("an envelope is plain JSON");
        text.push('\n');
        text
    }
}

/// Classifies an error into an [`Outcome`] with no data: content errors and
/// refused setups are faults of the game's files; a [`CliError`] says what it
/// is; a missing or unreadable file and everything else stop the command.
/// `inputs` are the paths the command was given: when the cause is a file
/// that was not found, the first of them that does not exist is named.
pub fn classify(err: &anyhow::Error, inputs: &[PathBuf]) -> Outcome {
    for cause in err.chain() {
        if let Some(content) = cause.downcast_ref::<ContentError>() {
            let mods = mod_roots(&content.roots);
            let diagnostics = content
                .diagnostics
                .0
                .iter()
                .map(|d| DiagnosticOut::from_data(d, &mods))
                .collect();
            return Outcome {
                class: ExitClass::GameFault,
                data: serde_json::Value::Null,
                diagnostics,
            };
        }
        if let Some(e) = cause.downcast_ref::<CliError>() {
            let mut d = DiagnosticOut::error(e.code, format!("{err:#}"));
            if let Some(file) = &e.file {
                d = d.file(file);
            }
            if let Some((line, column)) = e.position {
                d.line = Some(line);
                d.column = Some(column);
            }
            return Outcome::failed(e.class, serde_json::Value::Null, d);
        }
        if let Some(e) = cause.downcast_ref::<SetupError>() {
            let mut d = DiagnosticOut::error(e.code(), format!("{err:#}"));
            if let Some(scenario) = inputs.first() {
                d = d.file(scenario);
            }
            return Outcome::failed(ExitClass::GameFault, serde_json::Value::Null, d);
        }
        if let Some(e) = cause.downcast_ref::<std::io::Error>() {
            let missing = e.kind() == std::io::ErrorKind::NotFound;
            let code = if missing {
                codes::NOT_FOUND
            } else {
                codes::UNREADABLE
            };
            let mut d = DiagnosticOut::error(code, format!("{err:#}"));
            if missing && let Some(path) = inputs.iter().find(|p| !p.exists()) {
                d = d.file(path);
            }
            return Outcome::failed(ExitClass::Stopped, serde_json::Value::Null, d);
        }
    }
    Outcome::failed(
        ExitClass::Stopped,
        serde_json::Value::Null,
        DiagnosticOut::error(codes::FAILED, format!("{err:#}")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn a_cli_error_prints_as_its_message_and_keeps_its_cause() {
        let parse = "x".parse::<u8>().unwrap_err();
        let err: anyhow::Error =
            CliError::new(ExitClass::Stopped, codes::BAD_ARGUMENT, "--ai: bad")
                .caused_by(parse)
                .into();
        assert_eq!(err.to_string(), "--ai: bad");
        assert_eq!(
            format!("{err:?}"),
            "--ai: bad\n\nCaused by:\n    invalid digit found in string"
        );
        let outcome = classify(&err, &[]);
        assert_eq!(outcome.class, ExitClass::Stopped);
        assert_eq!(outcome.diagnostics[0].code, "cli.bad_argument");
        assert_eq!(
            outcome.diagnostics[0].message,
            "--ai: bad: invalid digit found in string"
        );
    }

    #[test]
    fn errors_fall_into_their_classes() {
        // A game fault under a context keeps its class, code and file.
        let err = in_file(
            game_fault(il_data::codes::SYNTAX, "unexpected }"),
            Path::new("a/b.json5"),
        );
        let err = Err::<(), _>(err)
            .context("parsing scenario a/b.json5")
            .unwrap_err();
        let outcome = classify(&err, &[]);
        assert_eq!(outcome.class, ExitClass::GameFault);
        let d = &outcome.diagnostics[0];
        assert_eq!(
            (d.code.as_str(), d.file.as_deref()),
            ("schema.syntax", Some("a/b.json5"))
        );
        assert_eq!(d.message, "parsing scenario a/b.json5: unexpected }");
        assert!(
            d.hint
                .as_deref()
                .is_some_and(|h| h.contains("line and column"))
        );

        // A missing file names the input that does not exist.
        let io = std::fs::read("no/such/file.json5").unwrap_err();
        let err = Err::<(), _>(io)
            .context("reading scenario no/such/file.json5")
            .unwrap_err();
        let outcome = classify(&err, &[PathBuf::from("no/such/file.json5")]);
        assert_eq!(outcome.class, ExitClass::Stopped);
        let d = &outcome.diagnostics[0];
        assert_eq!(
            (d.code.as_str(), d.file.as_deref()),
            ("cli.not_found", Some("no/such/file.json5"))
        );

        // A refused setup is the scenario's fault.
        let err = anyhow::Error::new(SetupError::NoSides);
        let outcome = classify(&err, &[PathBuf::from("s.json5")]);
        assert_eq!(outcome.class, ExitClass::GameFault);
        assert_eq!(outcome.diagnostics[0].code, "setup.no_sides");

        // Anything unclassified stops the command.
        let outcome = classify(&anyhow::anyhow!("odd"), &[]);
        assert_eq!(
            (outcome.class, outcome.diagnostics[0].code.as_str()),
            (ExitClass::Stopped, "cli.failed")
        );
    }

    #[test]
    fn paths_print_with_forward_slashes_from_the_working_directory() {
        assert_eq!(
            display_path(Path::new("game\\content\\units\\x.json5")),
            "game/content/units/x.json5"
        );
        assert_eq!(display_path(Path::new("./game/")), "game");
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(display_path(&cwd.join("src").join("lib.rs")), "src/lib.rs");
        let mods = vec![("rome".to_string(), PathBuf::from("game"))];
        assert_eq!(
            real_path(Path::new("rome/content/units/x.json5"), &mods),
            PathBuf::from("game").join("content/units/x.json5")
        );
        assert_eq!(
            real_path(Path::new("other/mod.json5"), &mods),
            PathBuf::from("other/mod.json5")
        );
        assert_eq!(hash_text(0xff), "00000000000000ff");
    }

    #[test]
    fn the_envelope_is_ok_exactly_at_exit_code_zero() {
        let ok = Envelope::new("run", Outcome::ok(serde_json::json!({ "a": 1 })));
        assert!(ok.ok && ok.exit_code == 0 && ok.diagnostics.is_empty());
        let failed = Envelope::new(
            "bands",
            Outcome::failed(
                ExitClass::GameFault,
                serde_json::json!({}),
                DiagnosticOut::error(codes::BAND_NOT_HELD, "1 assertion did not hold"),
            ),
        );
        assert!(!failed.ok && failed.exit_code == 1);
        let text = failed.to_text();
        assert!(
            text.starts_with(
                "{\n  \"ok\": false,\n  \"command\": \"bands\",\n  \"engine_version\""
            )
        );
        assert!(text.ends_with("}\n"));
    }
}
