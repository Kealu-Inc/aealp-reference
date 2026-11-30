//! What the tests of the launchers of D2 to D7, of the second crate and of the skill take from this
//! module: a lock that serialises the tests of a file that run `cargo`, the target directory and a
//! copy of the checker that no build replaces. A test file takes the module with
//! `mod launcher_support;` beside `mod common;`, whose `repo` this module reads, and uses a part of
//! it: `launcher_d3` to `launcher_d6` use the lock, the target directory and the copy;
//! `launcher_d7` uses the lock; `launcher` and `second_crate` use the lock and the target
//! directory; `skill` uses the lock and the copy. The test of this module,
//! `the_copy_of_the_checker_starts_while_the_built_file_is_gone`, runs in each of the eight
//! binaries and calls `first_program` and `building`, so each of them makes the copy and builds the
//! checker, whatever part its own tests use.
//!
//! The tests of a file run at the same time over one `target/`. `cargo build` replaces the file of a
//! program under `target/` each time it runs, even when nothing is to be built, and the file is gone
//! for a moment: a launcher that starts `target/debug/aealp-check` or the program of its own check
//! while a test builds it prints `unmeasured: cannot run the checker`. The lock is held while a
//! test runs the real `cargo`, itself or through a launcher, so that no test of the file starts a
//! program while another test of the file builds it. The test of this module holds it longer, past
//! its build, while it moves the built file aside, starts the copy and moves the file back, so that
//! no build of the checker runs in that time. Each test file is a binary of its own and has a lock
//! of its own, so the lock orders the tests of one file and not those of two files. A test that
//! needs a checker as the file that a program is given takes the copy, which is made once and is
//! not replaced afterwards.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a helper shared by the test files reports a failure by panicking"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, OnceLock};

use aealp_checks::d3::build_cli;

use crate::common::repo;

/// The target directory that the scratch copies build into: the one of this workspace, so that the
/// registry crates are not built again.
pub fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| repo().join("target"), PathBuf::from)
}

/// Held while a test runs the real `cargo`, which builds programs under `target/`.
static BUILDING: Mutex<()> = Mutex::new(());

pub fn building() -> MutexGuard<'static, ()> {
    BUILDING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs `command` to its end while holding the lock, and returns what it did.
pub fn run_building(command: &mut Command) -> Output {
    let _building = building();
    command.output().unwrap()
}

/// The checker, built once from this workspace and copied to a file of its own in the directory
/// `name` of the scratch area of the tests. No `cargo build` replaces the copy. A test binary
/// makes the copy once, in the directory that its first call names, and each later call gets that
/// copy whatever `name` it passes.
pub fn first_program(name: &str) -> PathBuf {
    static COPY: OnceLock<PathBuf> = OnceLock::new();
    COPY.get_or_init(|| {
        let _building = building();
        let built = build_cli(&repo()).expect("the checker builds");
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("aealp-check");
        fs::copy(built, &copy).unwrap();
        copy
    })
    .clone()
}

/// The file `cargo build` writes is gone for a moment each time it runs. The copy stays where it
/// is: with the built file moved aside, the copy still starts and prints its usage. A run of this
/// test that is killed between the two renames leaves the built file as `aealp-check.aside` beside
/// the place of the built file; the next `cargo build` writes the built file again, and the
/// `.aside` file is then to be removed.
#[test]
fn the_copy_of_the_checker_starts_while_the_built_file_is_gone() {
    let copy = first_program("launcher-support");
    let _building = building();
    let built = build_cli(&repo()).expect("the checker builds");
    assert_ne!(copy, built, "the copy is the built file itself");
    let aside = built.with_extension("aside");
    fs::rename(&built, &aside).unwrap();
    let output = Command::new(&copy).arg("--help").output();
    fs::rename(&aside, &built).unwrap();
    let output = output.unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("usage: aealp-check"));
}
