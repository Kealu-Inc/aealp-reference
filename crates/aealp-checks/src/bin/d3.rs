//! D3: runs the `aealp-check` binary over every case of exchange A and exchange C and compares what
//! it prints with what the case expects.
//!
//! Exit 0: passes. Exit 1: fails: a failure was observed, even if something else could not be
//! measured. Exit 2: unmeasured: no failure was observed and something could not be measured (the
//! binary cannot be built or started, or a case or a schema cannot be read).
//!
//! The repository root is the current directory, or the directory given with `--root`. The binary
//! is built from the `Cargo.toml` in the current directory with `cargo build`, or is the file given
//! with `--bin`. Start this program from the repository root with `cargo run -q -p aealp-checks
//! --bin d3`. It cannot report a failed build of itself: a run that exits with a code that is not 0
//! or 1 is read as exit 2.

use std::path::PathBuf;
use std::process::ExitCode;

use aealp_checks::d3::{self, Cli};
use aealp_checks::{arguments, utc_now_rfc3339};

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let (root, cli) = match arguments().and_then(from_args) {
        Ok(arguments) => arguments,
        Err(reason) => {
            println!("unmeasured: {reason}");
            return ExitCode::from(2);
        }
    };
    let report = d3::run(&root, &cli);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}

fn from_args(args: Vec<String>) -> Result<(PathBuf, Cli), String> {
    let mut root = None;
    let mut bin = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ));
            }
            "--bin" => bin = Some(PathBuf::from(args.next().ok_or("--bin needs a file")?)),
            other => {
                return Err(format!(
                    "unknown argument {other:?}; the options are --root <dir> and --bin <file>"
                ))
            }
        }
    }
    let here =
        || std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"));
    let cli = match bin {
        Some(path) => Cli::Path(path),
        None => Cli::Build(here()?),
    };
    let root = match root {
        Some(root) => root,
        None => here()?,
    };
    Ok((root, cli))
}
