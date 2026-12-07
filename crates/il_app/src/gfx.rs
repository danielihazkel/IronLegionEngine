//! The graphics flags the offscreen commands share (T4-030, Agent Interface
//! Spec §7): `--adapter`, `--size`, and the renderer they open.

use anyhow::anyhow;
use il_cli::codes;
use il_cli::output::{CliError, ExitClass, bad_argument};
use il_render::{AdapterChoice, AdapterRequest, HideAdapters, RenderError, Renderer};

/// The default image size.
pub const DEFAULT_SIZE: (u32, u32) = (1280, 800);
/// The sizes `shots.schema.json` allows, per side.
pub const SIZE_RANGE: std::ops::RangeInclusive<u32> = 64..=4096;

/// The environment variable that hides adapters from the offscreen
/// commands: `gpu` (as if the machine had no hardware adapter) or `all`
/// (as if it had none). It exists for the tests of the missing-adapter
/// path, exit code 3; nothing else reads it.
pub const HIDE_ADAPTERS_ENV: &str = "IL_HIDE_ADAPTERS";

/// `--adapter`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum AdapterArg {
    /// A hardware adapter when the machine has one, else the software one.
    #[default]
    Auto,
    /// A hardware adapter, or exit code 3.
    Gpu,
    /// The software adapter (WARP on Windows, lavapipe on Linux), or exit
    /// code 3.
    Software,
}

impl From<AdapterArg> for AdapterChoice {
    fn from(arg: AdapterArg) -> Self {
        match arg {
            AdapterArg::Auto => AdapterChoice::Auto,
            AdapterArg::Gpu => AdapterChoice::Gpu,
            AdapterArg::Software => AdapterChoice::Software,
        }
    }
}

/// `WxH` in pixels, each side within [`SIZE_RANGE`].
pub fn parse_size(text: &str) -> anyhow::Result<(u32, u32)> {
    let refused = || {
        bad_argument(format!(
            "--size: {text:?} is not WIDTHxHEIGHT with each side from {} to {} (1280x800)",
            SIZE_RANGE.start(),
            SIZE_RANGE.end()
        ))
    };
    let (w, h) = text.trim().split_once(['x', 'X']).ok_or_else(refused)?;
    let side = |s: &str| {
        s.trim()
            .parse::<u32>()
            .ok()
            .filter(|n| SIZE_RANGE.contains(n))
    };
    match (side(w), side(h)) {
        (Some(w), Some(h)) => Ok((w, h)),
        _ => Err(refused()),
    }
}

/// What [`HIDE_ADAPTERS_ENV`] says; anything but `gpu` and `all` hides
/// nothing.
pub fn hidden_adapters(value: Option<&str>) -> HideAdapters {
    match value.map(str::trim) {
        Some("gpu") => HideAdapters::Gpu,
        Some("all") => HideAdapters::All,
        _ => HideAdapters::None,
    }
}

/// Opens the offscreen renderer. A machine without the adapter asked for
/// lacks a capability (exit code 3, `cli.capability_missing`): the game is
/// not at fault and nothing is drawn.
pub fn open_offscreen(size: (u32, u32), adapter: AdapterArg) -> anyhow::Result<Renderer> {
    let request = AdapterRequest {
        choice: adapter.into(),
        hide: hidden_adapters(std::env::var(HIDE_ADAPTERS_ENV).ok().as_deref()),
    };
    Renderer::offscreen(size.0, size.1, request).map_err(|e| match e {
        RenderError::NoAdapter(_) => CliError::new(
            ExitClass::CapabilityMissing,
            codes::CAPABILITY_MISSING,
            format!("{e}; a capture needs one (`--adapter software` asks for WARP on Windows, lavapipe on Linux)"),
        )
        .into(),
        other => anyhow!(other).context("opening the offscreen renderer"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_cli::output::classify;

    #[test]
    fn sizes_parse_within_the_schemas_range() {
        assert_eq!(parse_size("1280x800").unwrap(), (1280, 800));
        assert_eq!(parse_size(" 64X4096 ").unwrap(), (64, 4096));
        for bad in [
            "",
            "1280",
            "1280x",
            "x800",
            "63x800",
            "1280x4097",
            "ax b",
            "1280x800x2",
        ] {
            let err = parse_size(bad).expect_err(bad);
            assert_eq!(classify(&err, &[]).class, ExitClass::Stopped, "{bad}");
            assert!(err.to_string().contains("--size"), "{bad}");
        }
    }

    #[test]
    fn the_hide_variable_knows_two_words() {
        assert_eq!(hidden_adapters(None), HideAdapters::None);
        assert_eq!(hidden_adapters(Some("")), HideAdapters::None);
        assert_eq!(hidden_adapters(Some("yes")), HideAdapters::None);
        assert_eq!(hidden_adapters(Some("gpu")), HideAdapters::Gpu);
        assert_eq!(hidden_adapters(Some(" all ")), HideAdapters::All);
        assert_eq!(
            AdapterChoice::from(AdapterArg::Software),
            AdapterChoice::Software
        );
        assert_eq!(
            AdapterChoice::from(AdapterArg::default()),
            AdapterChoice::Auto
        );
    }
}
