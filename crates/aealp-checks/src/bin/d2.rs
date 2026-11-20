//! D2: runs the validator over every accepted and every refused example of each exchange.
//!
//! Exit 0: passes. Exit 1: fails: a failure was observed, even if something else could not be
//! measured. Exit 2: unmeasured: no failure was observed and something could not be measured (the
//! repository cannot be read, a schema does not compile, or a control was refused).
//!
//! The repository root is the current directory, or the directory given with `--root`. The
//! launcher `checks/d2` starts this program from the repository root.

use std::path::PathBuf;
use std::process::ExitCode;

use aealp_checks::{d2, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let root = match arguments().and_then(root_from_args) {
        Ok(root) => root,
        Err(reason) => {
            println!("unmeasured: {reason}");
            return ExitCode::from(2);
        }
    };
    let report = d2::run(&root);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}

fn arguments() -> Result<Vec<String>, String> {
    std::env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|arg| format!("an argument is not valid UTF-8: {arg:?}"))
        })
        .collect()
}

fn root_from_args(args: Vec<String>) -> Result<PathBuf, String> {
    let mut root = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                let dir = args.next().ok_or("--root needs a directory")?;
                root = Some(PathBuf::from(dir));
            }
            other => {
                return Err(format!(
                    "unknown argument {other:?}; the only option is --root <dir>"
                ))
            }
        }
    }
    match root {
        Some(root) => Ok(root),
        None => {
            std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"))
        }
    }
}
