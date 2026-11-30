//! The stand-in for the second program that the tests of D5 (`d5.rs` and `launcher_d5.rs`) share. It
//! is a small Rust package of its own: its binary starts the executable that the variable
//! `AEALP_FIRST_BIN` names with its own arguments and passes the output and the exit code through,
//! so it gives the verdicts of the first program, and it refers to no source of the first crate. A
//! test file takes it with `mod second_stand_in;`.
#![expect(
    clippy::unwrap_used,
    reason = "a helper shared by the test files reports a failure by panicking"
)]

use std::fs;
use std::path::Path;

const MANIFEST: &str = r#"[package]
name = "aealp-second-stand-in"
version = "0.1.0"
edition = "2021"
publish = false

[workspace]

[[bin]]
name = "aealp-second-stand-in"
path = "src/main.rs"
"#;

/// The marker of the one place where a test puts a fault.
const FAULT: &str = "    // FAULT\n";

const MAIN: &str = r#"//! A second program for the tests of D5. It starts the executable that the variable AEALP_FIRST_BIN
//! names with its own arguments, and passes the output and the exit code through.

use std::io::Write;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // FAULT
    let Some(first) = std::env::var_os("AEALP_FIRST_BIN") else {
        eprintln!("AEALP_FIRST_BIN is not set");
        return ExitCode::from(2);
    };
    let output = match Command::new(first).args(&args).output() {
        Ok(output) => output,
        Err(e) => {
            eprintln!("cannot start the first program: {e}");
            return ExitCode::from(2);
        }
    };
    let _ = std::io::stdout().write_all(&output.stdout);
    let _ = std::io::stderr().write_all(&output.stderr);
    ExitCode::from(output.status.code().map_or(2, |code| code as u8))
}
"#;

/// Writes the stand-in package into `dir`. A `fault` that is not empty is put in the program before
/// it starts the first one, as statements that can use `args`: the program then does something
/// else for the case that the statements name.
pub fn write(dir: &Path, fault: &str) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), MANIFEST).unwrap();
    let fault = if fault.is_empty() {
        String::new()
    } else {
        format!("    {fault}\n")
    };
    fs::write(dir.join("src/main.rs"), MAIN.replace(FAULT, &fault)).unwrap();
}
