//! D6: runs the four installer steps of D6 install, and then the trials: an agent with the skill that
//! the installer wrote, and an agent without it, on each of the three prompts of `trials/prompts/`,
//! with the checker run on the task that each writes.
//!
//! Exit 0: passes. Exit 1: fails. Exit 2: unmeasured: the login is missing, `claude` cannot be run,
//! the probe, a session arranged like a trial without the skill that is asked which skills it can
//! invoke, could not be run or named the skill, a trial did not complete, the checker gave no
//! judgement on a task, the run without the skill had no task that the checker refused, or something
//! could not be read, started or made; no failure was observed.
//!
//! The repository root is the current directory, or the directory given with `--root`. `--claude
//! <path>` names the program that is started as `claude`, which is `claude` on the `PATH` by default.
//! `--checker <file>` names the checker, which is built from the workspace of the root by default,
//! and `--time-limit <seconds>` the time that each trial and the probe may take, 300 by default. A
//! run starts seven agent sessions on the stored login, and counts against its usage limit. Start
//! this program from the repository root with `cargo run -q -p aealp-checks --bin d6`. It cannot
//! report a failed build of itself: a run that exits with a code that is not 0 or 1 is read as exit 2.

use std::process::ExitCode;

use aealp_checks::{trials, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let (root, options) = match trials::arguments(std::env::args_os().skip(1).collect()) {
        Ok(arguments) => arguments,
        Err(reason) => {
            println!("{}", trials::argument_error_line(&reason));
            return ExitCode::from(2);
        }
    };
    let report = trials::run(&root, &options);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}
