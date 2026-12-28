//! D5: starts a second program, written apart from the first, and the `aealp-check` binary on every
//! case of the corpus, and compares what they print with what the case expects and with each other.
//!
//! Exit 0: passes. Exit 1: fails: a failure was observed, even if something else could not be
//! measured. Exit 2: unmeasured: no failure was observed and something could not be measured (a
//! program cannot be built or started, or a case, a schema or a manifest cannot be read).
//!
//! The repository root is the current directory, or the directory given with `--root`. The first
//! program is built from the `Cargo.toml` in the current directory with `cargo build`, or is the
//! file given with `--bin`. The second is the crate in the directory given with `--second`
//! (`crates/aealp-second-check` below the root by default), built with `cargo build`, or the file
//! given with `--second-bin`, which is started as it is and not built. Start this program from the
//! repository root with `cargo run -q -p aealp-checks --bin d5`. It cannot report a failed build of
//! itself: a run that exits with a code that is not 0 or 1 is read as exit 2.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use aealp_checks::d5::{self, Cli, Options, SECOND_DIR};
use aealp_checks::utc_now_rfc3339;

fn main() -> ExitCode {
    println!("{}", utc_now_rfc3339());
    let (root, options) = match from_args(std::env::args_os().skip(1).collect()) {
        Ok(arguments) => arguments,
        Err(reason) => {
            println!("unmeasured: {reason}");
            return ExitCode::from(2);
        }
    };
    let report = d5::run(&root, &options);
    for line in &report.lines {
        println!("{line}");
    }
    ExitCode::from(report.exit_code)
}

fn from_args(args: Vec<OsString>) -> Result<(PathBuf, Options), String> {
    let mut root = None;
    let mut bin = None;
    let mut second = None;
    let mut second_bin = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |what: &str| {
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{} needs {what}", arg.to_string_lossy()))
        };
        match arg.to_str() {
            Some("--root") => root = Some(value("a directory")?),
            Some("--bin") => bin = Some(value("a file")?),
            Some("--second") => second = Some(value("a directory")?),
            Some("--second-bin") => second_bin = Some(value("a file")?),
            Some(other) => {
                return Err(format!(
                    "unknown argument {other:?}; the options are --root <dir>, --bin <file>, --second <dir> and --second-bin <file>"
                ))
            }
            None => return Err("an argument is not valid UTF-8".to_owned()),
        }
    }
    let here =
        || std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"));
    let first = match bin {
        Some(path) => Cli::Path(path),
        None => Cli::Build(here()?),
    };
    let root = match root {
        Some(root) => root,
        None => here()?,
    };
    let options = Options {
        first,
        second: second.unwrap_or_else(|| PathBuf::from(SECOND_DIR)),
        second_bin,
    };
    Ok((root, options))
}
