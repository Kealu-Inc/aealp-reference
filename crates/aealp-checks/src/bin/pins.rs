//! The value-level constraints of the schemas that the cases of the corpus pin.
//!
//! Prints, for each case, the classes that it pins, and the classes that no case pins with the
//! reason that `checks/constraint-pins.json` gives; with `--classes`, each class first. The cases
//! are those of D3 (exchanges A and C) and of D4 (exchange B, at both levels). Exit 0: the list is
//! true. Exit 1: the list differs from what was measured. Exit 2: unmeasured.
//!
//! The repository root is the current directory, or the directory given with `--root`.

use std::path::PathBuf;
use std::process::ExitCode;

use aealp_checks::{arguments, escape_controls, pins, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let (root, classes) = match arguments().and_then(from_args) {
        Ok(arguments) => arguments,
        Err(reason) => {
            // Every line of this program is escaped, this one too.
            println!("{}", escape_controls(&format!("unmeasured: {reason}")));
            return ExitCode::from(2);
        }
    };
    let (rows, declared) = match pins::sweep(&root).and_then(|rows| {
        let declared = pins::read_declared(&root)?;
        Ok((rows, declared))
    }) {
        Ok(measured) => measured,
        Err(reason) => {
            // The reason names a directory or a file, and its name can hold a control character.
            println!("{}", escape_controls(&format!("unmeasured: {reason}")));
            return ExitCode::from(2);
        }
    };
    let (lines, agrees) = pins::report(&rows, &declared, classes);
    for line in lines {
        println!("{line}");
    }
    ExitCode::from(if agrees { 0 } else { 1 })
}

fn from_args(args: Vec<String>) -> Result<(PathBuf, bool), String> {
    let mut root = None;
    let mut classes = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ))
            }
            "--classes" => classes = true,
            other => {
                return Err(format!(
                    "unknown argument {other:?}; the options are --root <dir> and --classes"
                ))
            }
        }
    }
    let root = match root {
        Some(root) => root,
        None => std::env::current_dir()
            .map_err(|e| format!("cannot read the current directory: {e}"))?,
    };
    Ok((root, classes))
}
