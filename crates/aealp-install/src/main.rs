//! `aealp-install`: copies `skill/aealp/` of the repository into the directories that Claude Code and
//! Cursor read skills from, or with `--uninstall` removes what an earlier run recorded. It is
//! started from the repository root with `cargo run -q -p aealp-install --`. See the library for the
//! rules.
//!
//! Exit 0: done. Exit 1: refused or failed, with a message on standard error.

use std::io;
use std::process::ExitCode;

use aealp_install::{run, Environment};

fn main() -> ExitCode {
    let root = match std::env::current_dir() {
        Ok(root) => root,
        Err(e) => {
            eprintln!("aealp-install: cannot read the current directory: {e}");
            return ExitCode::from(1);
        }
    };
    let code = run(
        std::env::args_os().skip(1).collect(),
        &Environment::from_process(),
        &root,
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    );
    ExitCode::from(code)
}
