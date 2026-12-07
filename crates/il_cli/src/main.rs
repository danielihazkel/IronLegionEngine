//! `il_cli`: headless scenario runner and tools (REQ-TOOL-001). The command
//! line and the exit codes live in `il_cli::cli` (Agent Interface Spec §5.1).

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(il_cli::cli::main_from(std::env::args_os()))
}
