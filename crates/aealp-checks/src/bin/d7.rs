//! D7: runs the checks of D3 to D6 in that order and passes when all four exit 0.
//!
//! Exit 0: passes. Exit 1: fails: a check exited 1. Exit 2: unmeasured: a check cannot be started,
//! does not end within the time limit, ends by a signal or exits with a code or output that is no
//! verdict, or an argument is bad.
//!
//! The repository root is the current directory, or the directory given with `--root`. Each check
//! is started with `cargo run -q -p aealp-checks --bin d<n>` and may take 3600 seconds, or the whole
//! number of seconds given with `--time-limit`. Start this program from the repository root with
//! `cargo run -q -p aealp-checks --bin d7`. It cannot report a failed build of itself: a run that
//! exits with a code that is not 0 or 1 is read as exit 2.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use aealp_checks::d7::{self, Options};
use aealp_checks::{arguments, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let (root, options) = match arguments().and_then(from_args) {
        Ok(arguments) => arguments,
        Err(reason) => {
            println!("unmeasured: {reason}");
            return ExitCode::from(2);
        }
    };
    let report = d7::run(&root, &options);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}

/// The options are named in the message, and the argument that was not understood is not: the
/// line is made before any check has run, and what a caller typed does not belong in it.
fn from_args(args: Vec<String>) -> Result<(PathBuf, Options), String> {
    let mut root = None;
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ));
            }
            "--time-limit" => {
                let seconds = args.next().ok_or("--time-limit needs a number of seconds")?;
                match seconds.parse::<u64>() {
                    Ok(seconds) if seconds >= 1 => options.time_limit = Duration::from_secs(seconds),
                    _ => return Err("--time-limit needs a whole number of seconds, 1 or more".into()),
                }
            }
            _ => {
                return Err(
                    "an argument is not one of the options, which are --root <dir> and --time-limit <seconds>"
                        .into(),
                )
            }
        }
    }
    let root = match root {
        Some(root) => root,
        None => std::env::current_dir()
            .map_err(|e| format!("cannot read the current directory: {e}"))?,
    };
    Ok((root, options))
}
