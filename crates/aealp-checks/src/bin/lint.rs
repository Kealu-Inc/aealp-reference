//! The lint gate: runs the formatting check, clippy and the dependency audit, and passes when all
//! six steps pass.
//!
//! Exit 0: passes. Exit 1: fails: a step exited with a code that is not 0. Exit 2: unmeasured: a
//! step cannot be started, is ended by a signal, does not end within its bound or has output that
//! cannot be read, or an argument is bad.
//!
//! The repository root is the current directory, or the directory given with `--root`. A step may
//! take 1200 seconds, or the whole number of seconds in the variable `AEALP_LINT_BOUND_SECONDS`.
//! Start it from the repository root with `cargo run -q -p aealp-checks --bin lint`. The program
//! cannot report a failed build of itself: a run that exits with a code that is not 0 or 1 is read
//! as exit 2.

use std::path::PathBuf;
use std::process::ExitCode;

use aealp_checks::lint;
use aealp_checks::{arguments, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let (root, options) = match arguments()
        .and_then(root_from_args)
        .and_then(|root| Ok((root, lint::options_from_environment()?)))
    {
        Ok(setup) => setup,
        Err(reason) => {
            println!("unmeasured: {reason}");
            return ExitCode::from(2);
        }
    };
    let report = lint::run(&root, &options);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}

/// The argument that was not understood is not in the message: the line is made before any step
/// has run, and what a caller typed does not belong in it.
fn root_from_args(args: Vec<String>) -> Result<PathBuf, String> {
    let mut root = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ));
            }
            _ => return Err("an argument is not the one option, which is --root <dir>".into()),
        }
    }
    match root {
        Some(root) => Ok(root),
        None => {
            std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::root_from_args;
    use std::path::PathBuf;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn the_root_is_the_value_of_the_option() {
        assert_eq!(
            root_from_args(args(&["--root", "a b"])),
            Ok(PathBuf::from("a b"))
        );
    }

    #[test]
    fn without_the_option_the_root_is_the_current_directory() {
        assert_eq!(
            root_from_args(Vec::new()),
            Ok(std::env::current_dir().unwrap())
        );
    }

    #[test]
    fn a_bad_argument_is_an_error_that_does_not_name_it() {
        assert_eq!(
            root_from_args(args(&["--root"])),
            Err("--root needs a directory".to_owned())
        );
        assert_eq!(
            root_from_args(args(&["secret-value"])),
            Err("an argument is not the one option, which is --root <dir>".to_owned())
        );
    }
}
