//! D6 sessions: runs 18 agent sessions with the skill and keeps the text of each for a reader. The
//! six scenarios of `trials/sessions/` each run three sessions, one after the other, as the trials of
//! D6 run theirs. The program gives no verdict on what an agent did.
//!
//! Exit 0: all 18 sessions ran and were kept, whether or not each completed. Exit 1: a session holds a
//! possible credential, so nothing of it is kept and the run ends, or a skill file differs from the
//! file that the installer wrote, or an installer step failed, or a token prefix was counted in what
//! an installer step, the login or the probe printed or left, at any stop of the run. Exit 2:
//! unmeasured: an installer step cannot be measured, the login, the probe, `--out` or a folder
//! cannot be used or made, or the scan control did not refuse every fixture, and no token prefix was
//! counted in what an installer step, the login or the probe printed or left.
//!
//! The repository root is the current directory, or the directory given with `--root`. `--claude
//! <path>`, `--checker <file>` and `--time-limit <seconds>` are those of `d6`. `--out <dir>` names
//! the directory that the sessions are kept in, and is required. A run starts 19 agent sessions on
//! the stored login, one of them the probe, and counts against its usage limit. Start this program
//! from the repository root with `cargo run -q -p aealp-checks --bin d6-sessions -- --out <dir>`. It
//! cannot report a failed build of itself: a run that exits with a code that is not 0 or 1 is read
//! as exit 2.

use std::process::ExitCode;

use aealp_checks::{sessions, trials, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let (root, options) = match sessions::arguments(std::env::args_os().skip(1).collect()) {
        Ok(arguments) => arguments,
        Err(reason) => {
            println!("{}", trials::argument_error_line(&reason));
            return ExitCode::from(2);
        }
    };
    let report = sessions::run(&root, &options);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}
