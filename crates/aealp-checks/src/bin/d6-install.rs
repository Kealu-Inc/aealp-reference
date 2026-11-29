//! D6 install: runs the four installer steps of D6 through `install.sh` under an empty HOME and an
//! empty `CLAUDE_CONFIG_DIR`.
//!
//! Exit 0: all four steps pass. Exit 1: a step fails: it ran and did not hold. Exit 2: unmeasured:
//! the installer cannot be started, the source cannot be read or a temporary directory cannot be
//! made, and no failure was observed.
//!
//! The repository root is the current directory, or the directory given with `--root`.

use std::process::ExitCode;

use aealp_checks::{d6, escape_controls, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let root = match d6::root_from_args(std::env::args_os().skip(1).collect()) {
        Ok(root) => root,
        Err(reason) => {
            println!("{}", escape_controls(&format!("unmeasured: {reason}")));
            return ExitCode::from(2);
        }
    };
    let report = d6::run(&root);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}
