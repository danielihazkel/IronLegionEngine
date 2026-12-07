//! `il_app`: the Iron Legion application. The command line and the exit
//! codes live in `il_app::cli` (TDD §15, Agent Interface Spec §5.1).

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(il_app::main_from(std::env::args_os()))
}
