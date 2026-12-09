//! `cargo run -q -p il_tests --bin session_export -- <session.jsonl> --out <file>`
//!
//! Writes the reduced export of an agent session's transcript
//! (`il_tests::session`): a line a message with its role, the text of what
//! was typed and said, the tools called and whether each call held. The raw
//! transcript stays where it is. Prints the count of each role.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (raw, out) = match args.as_slice() {
        [raw, flag, out] if flag == "--out" => (raw, out),
        _ => {
            eprintln!("usage: session_export <session.jsonl> --out <file>");
            return ExitCode::from(2);
        }
    };
    let text = match std::fs::read_to_string(raw) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("{raw}: {e}");
            return ExitCode::from(2);
        }
    };
    let export = match il_tests::session::reduce(&text) {
        Ok(export) => export,
        Err(e) => {
            eprintln!("{raw}: {e}");
            return ExitCode::from(1);
        }
    };
    if let Some(folder) = std::path::Path::new(out).parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    if let Err(e) = std::fs::write(out, il_tests::session::to_lines(&export)) {
        eprintln!("{out}: {e}");
        return ExitCode::from(2);
    }
    println!("{out}: {} messages", export.len() - 1);
    println!("roles: {}", export[0]["roles"]);
    println!("left out: {}", export[0]["left_out"]);
    ExitCode::SUCCESS
}
