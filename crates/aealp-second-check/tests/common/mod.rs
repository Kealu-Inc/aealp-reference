//! Helpers that the integration tests share: running the built program and writing small files for it to read.

#![allow(
    dead_code,
    reason = "each integration test file takes this module and uses some of its helpers, so the rest read as unused in that file"
)]

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The program under test, which Cargo builds before it runs the integration tests.
pub const BINARY: &str = env!("CARGO_BIN_EXE_aealp-second-check");

/// The directory of the repository that holds the corpus, the schemas and the specification.
pub fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn run<S: AsRef<OsStr>>(arguments: &[S]) -> Output {
    Command::new(BINARY)
        .args(arguments)
        .output()
        .expect("the program under test starts")
}

/// Writes a file under the temporary directory that Cargo gives to the integration tests and returns its path.
/// Each test uses a name of its own, so that tests running side by side do not touch one another's files.
pub fn scratch_file(name: &str, contents: &[u8]) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"));
    fs::create_dir_all(directory).expect("the temporary directory can be made");
    let path = directory.join(name);
    fs::write(&path, contents).expect("the scratch file can be written");
    path
}

pub fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
