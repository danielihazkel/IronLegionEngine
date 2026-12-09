//! `il_cli`: headless scenario runner and tools (REQ-TOOL-001). The command
//! line and the exit codes live in `il_cli::cli` (Agent Interface Spec §5.1).

fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // `guard` starts cargo, which may link this program again: on Windows
    // the program first moves its own file out of cargo's way (T4-051).
    let aside = il_cli::cli::guard_steps_aside(&args);
    let code = il_cli::cli::main_from(args);
    il_cli::guard::step_back(aside);
    std::process::ExitCode::from(code)
}
