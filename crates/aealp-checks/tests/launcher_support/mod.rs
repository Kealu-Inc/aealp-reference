//! What the launcher tests of D3, D4 and D5 share: the repository, a copy of a directory tree, the
//! lock that serialises the launchers, and a copy of the checker that no build replaces. A test file
//! takes them with `mod launcher_support;`, and uses all of them.
//!
//! The tests of a file run at the same time over one `target/`. `cargo build` replaces the file of a
//! program under `target/` each time it runs, even when nothing is to be built, and the file is gone
//! for a moment: a launcher that starts `target/debug/aealp-check` or the program of its own check
//! while another launcher builds it prints `unmeasured: cannot run the checker`. The lock is held
//! while a launcher runs with the real `cargo`, so that no launcher starts a program while another
//! builds it. A test that needs a checker as the file that a program is given takes the copy, which
//! is made once and is not replaced afterwards.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, OnceLock};

use aealp_checks::d3::build_cli;

/// The root of the repository.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The target directory that the scratch copies build into: the one of this workspace, so that the
/// registry crates are not built again.
pub fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("target"))
}

/// Copies the directory `from` and everything below it to `to`, which is created. `fs::copy` keeps
/// the permission bits, so the launcher stays executable.
pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Held while a launcher runs with the real `cargo`, which builds programs under `target/`.
static BUILDING: Mutex<()> = Mutex::new(());

pub fn building() -> MutexGuard<'static, ()> {
    BUILDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Runs `command` to its end while holding the lock, and returns what it did.
pub fn run_building(command: &mut Command) -> Output {
    let _building = building();
    command.output().unwrap()
}

/// The checker, built once from this workspace and copied to a file of its own in the directory
/// `name` of the scratch area of the tests. No `cargo build` replaces the copy.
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
