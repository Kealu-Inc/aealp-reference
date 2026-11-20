//! D6: runs the four installer steps of D6 install, and then the trials: an agent with the skill that
//! `install.sh` wrote, and an agent without it, on each of the three prompts of `trials/prompts/`,
//! with the checker run on the task that each writes.
//!
//! Exit 0: passes. Exit 1: fails. Exit 2: unmeasured: the login is missing, `claude` cannot be run, a
//! trial did not complete, the run without the skill was accepted 3 of 3, or something could not be
//! read, started or made; no failure was observed.
//!
//! The repository root is the current directory, or the directory given with `--root`. `--claude
//! <path>` names the program that is started as `claude`, which is `claude` on the `PATH` by default.
//! `--checker <file>` names the checker, which is built from the workspace of the root by default,
//! and `--time-limit <seconds>` the time that each trial may take, 300 by default. A run starts six
//! agent sessions on the stored login, and counts against its usage limit.

use std::process::ExitCode;

use aealp_checks::{trials, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let (root, options) = match trials::arguments(std::env::args_os().skip(1).collect()) {
        Ok(arguments) => arguments,
        Err(reason) => {
            println!("unmeasured: {reason}");
            return ExitCode::from(2);
        }
    };
    let report = trials::run(&root, &options);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}
