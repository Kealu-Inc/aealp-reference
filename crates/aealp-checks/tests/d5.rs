//! D5 on scratch copies of the corpus that hold a stand-in for the second program, and that are
//! broken in one way each. A stand-in is a small Rust package of its own: its binary starts the
//! executable that the variable `AEALP_FIRST_BIN` names with its own arguments and passes the output
//! and the exit code through, so it gives the verdicts of the first program, and it refers to no
//! source of the first crate. A test makes one edit of the passing copy and reads what D5 says.
//!
//! The tests start the program `d5` with arguments, as the launcher does, and read what it prints.
//! The readings of the second crate do not depend on the build, so the tests of the readings give the
//! program a stand-in that is built once (`--second-bin`); the tests that change what the second
//! program does let D5 build the copy, as it does in the repository.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use aealp_checks::d3::{self, build_cli, Cli};
use aealp_checks::d4;
use toml::de::DeTable;

mod common;
use common::{copy_tree, plant_strays, repo, STRAY_PLACES};

mod second_stand_in;

const SECOND: &str = "crates/aealp-second-check";

const STAND_IN: &str = "aealp-second-stand-in";

/// The binary of the checker, built once from this workspace.
fn real_cli() -> PathBuf {
    static CLI: OnceLock<PathBuf> = OnceLock::new();
    CLI.get_or_init(|| build_cli(&repo()).expect("the checker builds"))
        .clone()
}

/// `cargo build` replaces the file of the checker under `target/` each time it runs, even when
/// nothing is to be built, and the file is gone for a moment. The test that starts D5 without
/// `--bin`, so that D5 builds the checker, holds the write lock, and every test that starts the real
/// checker holds a read lock: none starts it while it is gone.
static CHECKER: RwLock<()> = RwLock::new(());

fn checker_in_use() -> RwLockReadGuard<'static, ()> {
    CHECKER
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn checker_being_built() -> RwLockWriteGuard<'static, ()> {
    CHECKER
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Writes the stand-in package into `dir`.
fn write_stand_in(dir: &Path) {
    second_stand_in::write(dir, "");
}

/// A scratch copy of what D5 reads of the repository but for the second crate: `schemas/`,
/// `examples/`, and the manifests of the first crate and of the crate of the checks.
fn scratch_without_second() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for part in ["schemas", "examples"] {
        copy_tree(&repo().join(part), &dir.path().join(part));
    }
    for krate in ["aealp-check", "aealp-checks"] {
        let to = dir.path().join("crates").join(krate);
        fs::create_dir_all(&to).unwrap();
        fs::copy(
            repo().join("crates").join(krate).join("Cargo.toml"),
            to.join("Cargo.toml"),
        )
        .unwrap();
    }
    dir
}

/// A scratch copy that passes: the corpus and the stand-in at the default place of the second crate.
fn scratch() -> tempfile::TempDir {
    let dir = scratch_without_second();
    write_stand_in(&dir.path().join(SECOND));
    dir
}

/// The stand-in, built once, in a directory of its own. The tests of the readings start it as the
/// second program with `--second-bin`.
fn stand_in_bin() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("d5-stand-in");
        write_stand_in(&dir);
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let status = Command::new(cargo)
            .args(["build", "-q", "--manifest-path"])
            .arg(dir.join("Cargo.toml"))
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .status()
            .unwrap();
        assert!(status.success(), "the stand-in builds");
        dir.join("target/debug").join(STAND_IN)
    })
    .clone()
}

fn second_file(root: &Path, name: &str) -> PathBuf {
    root.join(SECOND).join(name)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// Appends `text` to the file and returns the line that its first character is on.
fn append(path: &Path, text: &str) -> usize {
    let before = read(path);
    fs::write(path, format!("{before}{text}")).unwrap();
    before.matches('\n').count().saturating_add(1)
}

/// Replaces `from` with `to` in the file, which must hold `from` once.
fn replace(path: &Path, from: &str, to: &str) {
    let text = read(path);
    assert_eq!(
        text.matches(from).count(),
        1,
        "{from:?} in {}",
        path.display()
    );
    fs::write(path, text.replace(from, to)).unwrap();
}

/// Gives the package of the second crate another name. The binary keeps its own, so a copy that was
/// built before still starts.
fn rename_package(root: &Path, name: &str) {
    replace(
        &second_file(root, "Cargo.toml"),
        "[package]\nname = \"aealp-second-stand-in\"",
        &format!("[package]\nname = \"{name}\""),
    );
}

/// What the program printed after the date line, and how it ended.
struct Run {
    code: i32,
    lines: Vec<String>,
    stderr: String,
}

impl Run {
    fn text(&self) -> String {
        format!(
            "exit {}\n{}\n{}",
            self.code,
            self.lines.join("\n"),
            self.stderr
        )
    }

    fn fails(&self) -> Vec<&str> {
        self.lines
            .iter()
            .map(String::as_str)
            .filter(|line| line.starts_with("D5 fails: "))
            .collect()
    }

    fn unmeasured(&self) -> Vec<&str> {
        self.lines
            .iter()
            .map(String::as_str)
            .filter(|line| line.starts_with("unmeasured: "))
            .collect()
    }

    fn passed(&self) -> bool {
        self.lines
            .iter()
            .any(|line| line.starts_with("D5 passes: "))
    }
}

fn read_run(output: &Output) -> Run {
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    let mut lines: Vec<String> = out.lines().map(str::to_owned).collect();
    assert!(
        lines
            .first()
            .is_some_and(|date| date.ends_with('Z') && date.len() == 20),
        "no date line: {out}"
    );
    lines.remove(0);
    Run {
        code: output.status.code().expect("D5 ended by a signal"),
        lines,
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// The program `d5` on `root`, with the real checker as the first program and the environment
/// that the stand-in needs. `second` is the second program as an executable, or `None` for D5 to
/// build the crate of the root.
fn d5_command(root: &Path, second: Option<&Path>, more: &[&OsStr]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_d5"));
    command
        .arg("--root")
        .arg(root)
        .arg("--bin")
        .arg(real_cli())
        .args(more)
        .current_dir(root)
        .env("AEALP_FIRST_BIN", real_cli())
        .env_remove("CARGO_TARGET_DIR");
    if let Some(second) = second {
        command.arg("--second-bin").arg(second);
    }
    command
}

fn run_with(root: &Path, second: Option<&Path>, more: &[&OsStr]) -> Run {
    let _in_use = checker_in_use();
    read_run(&d5_command(root, second, more).output().unwrap())
}

/// D5 building the second crate of the root, with `cargo` as the program that D5 starts to build:
/// D5 takes it from the variable `CARGO`.
fn run_with_cargo(root: &Path, cargo: &Path) -> Run {
    let _in_use = checker_in_use();
    read_run(
        &d5_command(root, None, &[])
            .env("CARGO", cargo)
            .output()
            .unwrap(),
    )
}

/// D5 with the stand-in that is built once: for the readings.
fn run_prebuilt(root: &Path) -> Run {
    run_with(root, Some(&stand_in_bin()), &[])
}

/// D5 building the second crate of the root.
fn run_built(root: &Path) -> Run {
    run_with(root, None, &[])
}

/// The counts of the cases as D3 and D4 print them, for the same corpus.
fn pass_line() -> String {
    pass_line_without(0)
}

/// The pass line of D5 for the corpus with `less` report cases fewer than D4 counts.
fn pass_line_without(less: usize) -> String {
    let _in_use = checker_in_use();
    let first = Cli::Path(real_cli());
    let d3 = d3::run(&repo(), &first).lines.join("\n");
    let d4 = d4::run(&repo(), &first).lines.join("\n");
    let number = |text: &str, word: &str| -> usize {
        let from = text
            .find(word)
            .unwrap_or_else(|| panic!("{word} in {text}"))
            .saturating_add(word.len());
        let digits: String = text[from..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().unwrap()
    };
    let (tasks, handoffs) = (number(&d3, "tasks "), number(&d3, "handoffs "));
    let reports = number(&d4, "reports ").saturating_sub(less);
    // No launcher reads the acknowledgement but D5, so its cases are counted from the files: each
    // record of the three directories is a case, and an expect file is not.
    let acknowledgements: usize = ["accepted", "refused", "changed"]
        .iter()
        .map(|dir| {
            fs::read_dir(repo().join("examples/exchange-ack").join(dir))
                .unwrap()
                .filter(|entry| {
                    let name = entry.as_ref().unwrap().file_name();
                    let name = name.to_string_lossy();
                    Path::new(&*name)
                        .extension()
                        .is_some_and(|ext| ext == "json")
                        && !name.ends_with(".expect.json")
                })
                .count()
        })
        .sum();
    format!(
        "D5 passes: {} cases (tasks {tasks}, handoffs {handoffs}, reports {reports}, acknowledgements {acknowledgements}), 0 differences, Rust yes, separate crate yes, manifest independent yes, no source reference yes",
        [tasks, handoffs, reports, acknowledgements]
            .into_iter()
            .sum::<usize>()
    )
}

/// The run failed with exactly this line, and measured everything.
fn assert_fails_with(run: &Run, line: &str) {
    assert_eq!(run.code, 1, "{}", run.text());
    assert_eq!(run.fails(), [line], "{}", run.text());
    assert!(run.unmeasured().is_empty(), "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
}

/// A path whose mode is 000. The mode is given back when the guard is dropped, so that the scratch
/// directory can be removed whatever the test did.
struct Unreadable {
    path: PathBuf,
    mode: u32,
}

impl Drop for Unreadable {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(self.mode));
    }
}

/// Makes `path`, a file or a directory, unreadable by mode 000. A user for whom that does not deny
/// reading, root, cannot run the test, which fails and says so and is never skipped.
fn make_unreadable(path: &Path) -> Unreadable {
    let mode = fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    let guard = Unreadable {
        path: path.to_path_buf(),
        mode,
    };
    let readable = if path.is_dir() {
        fs::read_dir(path).is_ok()
    } else {
        fs::read(path).is_ok()
    };
    assert!(
        !readable,
        "this test needs a user for whom mode 000 denies reading; it cannot run as root"
    );
    guard
}

/// Makes the directory `path` listable and not searchable, mode 444: `read_dir` gives its entries and
/// `symlink_metadata` fails on each. A user for whom that does not deny searching, root, cannot run
/// the test, which fails and says so and is never skipped.
fn make_unsearchable(path: &Path) -> Unreadable {
    let mode = fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    fs::set_permissions(path, fs::Permissions::from_mode(0o444)).unwrap();
    let guard = Unreadable {
        path: path.to_path_buf(),
        mode,
    };
    let listed = fs::read_dir(path).map_or(0, Iterator::count);
    let searched = fs::read_dir(path)
        .ok()
        .and_then(|mut entries| entries.next())
        .and_then(Result::ok)
        .is_some_and(|entry| fs::symlink_metadata(entry.path()).is_ok());
    assert!(
        listed > 0 && !searched,
        "this test needs a user for whom mode 444 lists a directory and denies searching it; it cannot run as root"
    );
    guard
}

// The passing copy, and what D5 prints for it.

#[test]
fn a_copy_with_a_second_crate_that_gives_the_verdicts_of_the_first_passes() {
    let dir = scratch();
    let run = run_built(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
    assert_eq!(run.stderr, "");
}

/// D5 reads the corpus as D3 and D4 do, and the directory of the acknowledgement as well, which D3
/// and D4 do not read. So a stray entry of `examples/` or of an exchange directory is a failure of
/// D5, and one that D3 and D4 both find is printed once.
#[test]
fn a_stray_entry_of_examples_or_of_an_exchange_directory_is_an_unexpected_entry() {
    let dir = scratch();
    let mut planted = Vec::new();
    for place in STRAY_PLACES {
        planted.extend(plant_strays(dir.path(), place));
    }
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    let mut expected: Vec<String> = planted
        .iter()
        .map(|path| format!("D5 fails: unexpected entry {path}"))
        .collect();
    let mut fails: Vec<String> = run.fails().iter().map(|line| (*line).to_owned()).collect();
    expected.sort();
    fails.sort();
    assert_eq!(fails, expected, "{}", run.text());
    assert!(run.unmeasured().is_empty(), "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn d5_does_not_run_the_pair_of_d4_so_a_missing_bare_followed_case_is_one_case_less() {
    // The bare-followed report is a changed case, and its expect file says what the checker prints
    // for it. Without the case D4 fails, for the pair, and D5 reads one case less.
    let dir = scratch();
    for name in [
        "followed-instead-of-statuses.json",
        "followed-instead-of-statuses.expect.json",
    ] {
        fs::remove_file(dir.path().join("examples/exchange-b/changed").join(name)).unwrap();
    }
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line_without(1)], "{}", run.text());
}

#[test]
fn the_count_of_the_cases_is_that_of_d3_and_d4_and_the_cases_of_the_acknowledgement() {
    let line = pass_line();
    assert!(
        line.starts_with(
            "D5 passes: 298 cases (tasks 88, handoffs 67, reports 84, acknowledgements 59), 0 differences, "
        ),
        "{line}"
    );
}

#[test]
fn a_prebuilt_second_program_passes_with_the_readings_still_made() {
    let dir = scratch();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
    // The readings are made all the same: a path dependency planted in the manifest is found.
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[dependencies]\nx = { path = \"../aealp-check\" }\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    assert_eq!(run.fails().len(), 1, "{}", run.text());
}

#[test]
fn the_second_crate_can_be_in_another_directory() {
    let dir = scratch_without_second();
    write_stand_in(&dir.path().join("other/place"));
    let more: Vec<&OsStr> = vec![OsStr::new("--second"), OsStr::new("other/place")];
    let run = run_with(dir.path(), None, &more);
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn the_default_first_program_is_built_from_the_workspace_of_the_current_directory() {
    let dir = scratch();
    let expected = pass_line();
    let _building = checker_being_built();
    let output = Command::new(env!("CARGO_BIN_EXE_d5"))
        .arg("--root")
        .arg(dir.path())
        .arg("--second-bin")
        .arg(stand_in_bin())
        .current_dir(repo())
        .env("AEALP_FIRST_BIN", real_cli())
        .output()
        .unwrap();
    let run = read_run(&output);
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [expected], "{}", run.text());
}

// The second crate is missing, or is not Rust.

#[test]
fn a_repository_without_a_second_crate_fails_and_says_so() {
    let dir = scratch_without_second();
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second crate is missing: crates/aealp-second-check does not exist",
    );
    assert_eq!(run.lines.len(), 1, "{}", run.text());
}

#[test]
fn a_second_crate_that_is_a_file_is_missing_too() {
    let dir = scratch_without_second();
    fs::create_dir_all(dir.path().join("crates")).unwrap();
    fs::write(dir.path().join(SECOND), "x").unwrap();
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second crate is missing: crates/aealp-second-check is not a directory",
    );
}

#[test]
fn a_second_directory_without_a_manifest_is_not_rust() {
    let dir = scratch();
    fs::remove_file(second_file(dir.path(), "Cargo.toml")).unwrap();
    let run = run_prebuilt(dir.path());
    let fails = run.fails();
    assert_eq!(run.code, 1, "{}", run.text());
    assert!(
        fails.contains(
            &"D5 fails: the second program is not Rust: crates/aealp-second-check has no Cargo.toml"
        ),
        "{}",
        run.text()
    );
}

#[test]
fn a_manifest_without_a_package_is_not_rust() {
    let dir = scratch();
    fs::write(second_file(dir.path(), "Cargo.toml"), "[workspace]\n").unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program is not Rust: crates/aealp-second-check/Cargo.toml has no [package]",
    );
}

#[test]
fn a_package_without_a_name_is_not_rust() {
    let dir = scratch();
    replace(
        &second_file(dir.path(), "Cargo.toml"),
        "[package]\nname = \"aealp-second-stand-in\"\n",
        "[package]\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program is not Rust: crates/aealp-second-check/Cargo.toml has no [package] name",
    );
}

#[test]
fn a_manifest_that_is_not_toml_is_not_rust_and_names_its_line() {
    let dir = scratch();
    let manifest = second_file(dir.path(), "Cargo.toml");
    let line = append(&manifest, "[dependencies\n");
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    let fails = run.fails();
    assert_eq!(fails.len(), 1, "{}", run.text());
    assert!(
        fails[0].starts_with(
            "D5 fails: the second program is not Rust: crates/aealp-second-check/Cargo.toml is not valid TOML: "
        ) && fails[0].ends_with(&format!("(line {line})")),
        "{}",
        run.text()
    );
}

#[test]
fn a_second_crate_without_a_rust_file_is_not_rust() {
    let dir = scratch();
    fs::remove_file(second_file(dir.path(), "src/main.rs")).unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program is not Rust: no .rs file under crates/aealp-second-check",
    );
}

/// Writes a file under the second crate, with the directories above it. The second crate is built
/// where it stands, so a build leaves its output in `target` directly under it, and a dependency's
/// build script writes `.rs` files there.
fn plant(root: &Path, file: &str, text: &str) {
    let path = second_file(root, file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn a_rust_file_in_the_target_directory_of_the_second_crate_is_not_read() {
    let dir = scratch();
    plant(
        dir.path(),
        "target/debug/build/gen-0/out/private.rs",
        "use aealp_check::check;\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn a_directory_named_target_that_is_not_directly_under_the_second_directory_is_read() {
    let dir = scratch();
    plant(
        dir.path(),
        "src/target/private.rs",
        "use aealp_check::check;\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/src/target/private.rs:1: names aealp_check",
    );
}

#[test]
fn a_second_crate_whose_only_rust_file_is_build_output_is_not_rust() {
    let dir = scratch();
    fs::remove_file(second_file(dir.path(), "src/main.rs")).unwrap();
    plant(
        dir.path(),
        "target/debug/build/gen-0/out/private.rs",
        "fn main() {}\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program is not Rust: no .rs file under crates/aealp-second-check",
    );
}

/// A `cargo` in a directory of its own that appends its arguments to the file `calls` and exits 1.
fn logging_cargo(tools: &Path) -> (PathBuf, PathBuf) {
    let calls = tools.join("calls");
    let cargo = tools.join("cargo");
    fs::write(
        &cargo,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\necho 'the logging cargo ran' >&2\nexit 1\n",
            calls.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    (cargo, calls)
}

#[test]
fn a_second_crate_that_is_not_rust_is_not_built() {
    let tools = tempfile::tempdir().unwrap();
    let (cargo, calls) = logging_cargo(tools.path());
    // A package with a name and no .rs file: the reading of Rust says no, and no build starts.
    let dir = scratch();
    fs::remove_file(second_file(dir.path(), "src/main.rs")).unwrap();
    let run = run_with_cargo(dir.path(), &cargo);
    let line =
        "D5 fails: the second program is not Rust: no .rs file under crates/aealp-second-check";
    assert_fails_with(&run, line);
    assert_eq!(run.lines[0], line, "{}", run.text());
    assert!(
        !calls.exists(),
        "D5 started a build of a second program that is not Rust: {}",
        fs::read_to_string(&calls).unwrap_or_default()
    );
    // The same cargo is started for a second crate that is Rust, so that the missing file of calls
    // above is not a fault of the logging.
    let dir = scratch();
    let run = run_with_cargo(dir.path(), &cargo);
    assert_eq!(run.code, 2, "{}", run.text());
    assert_eq!(
        run.unmeasured(),
        ["unmeasured: cannot build the second program: cargo build exited 1: the logging cargo ran"],
        "{}",
        run.text()
    );
    let logged = read(&calls);
    assert_eq!(logged.lines().count(), 1, "{logged}");
    assert!(
        logged.starts_with("build -q --message-format=json --manifest-path ")
            && logged
                .trim_end()
                .ends_with("crates/aealp-second-check/Cargo.toml"),
        "{logged}"
    );
}

#[test]
fn a_second_crate_whose_only_rust_file_is_one_that_a_target_names_outside_it_is_not_rust_and_is_not_built(
) {
    let tools = tempfile::tempdir().unwrap();
    let (cargo, calls) = logging_cargo(tools.path());
    // A manifest with a package name and no .rs file under the second directory, and a `[[bin]]`
    // that names an existing file elsewhere in the repository: the file is read with the tree, and
    // it is no Rust under the second directory, so the reading says no and no build starts.
    let dir = scratch();
    fs::remove_file(second_file(dir.path(), "src/main.rs")).unwrap();
    fs::create_dir_all(dir.path().join("tools")).unwrap();
    fs::write(dir.path().join("tools/x.rs"), "fn main() {}\n").unwrap();
    replace(
        &second_file(dir.path(), "Cargo.toml"),
        "path = \"src/main.rs\"",
        "path = \"../../tools/x.rs\"",
    );
    let run = run_with_cargo(dir.path(), &cargo);
    let line =
        "D5 fails: the second program is not Rust: no .rs file under crates/aealp-second-check";
    assert_fails_with(&run, line);
    assert_eq!(run.lines[0], line, "{}", run.text());
    assert!(
        !calls.exists(),
        "D5 started a build of a second program that holds no Rust: {}",
        fs::read_to_string(&calls).unwrap_or_default()
    );
}

#[test]
fn a_file_that_a_target_reaches_through_a_link_to_a_directory_outside_is_no_rust_under_the_second()
{
    // The file of the test above, spelled with `..` and spelled through a symbolic link to a
    // directory that leads out of the second directory: the walk does not follow the link, so neither
    // is a file under the second directory, and no build starts.
    for (how, path) in [
        ("with ..", "../../tools/x.rs"),
        ("through a link", "linked/x.rs"),
    ] {
        let tools = tempfile::tempdir().unwrap();
        let (cargo, calls) = logging_cargo(tools.path());
        let dir = scratch();
        fs::remove_file(second_file(dir.path(), "src/main.rs")).unwrap();
        fs::create_dir_all(dir.path().join("tools")).unwrap();
        fs::write(dir.path().join("tools/x.rs"), "fn main() {}\n").unwrap();
        symlink("../../tools", second_file(dir.path(), "linked")).unwrap();
        replace(
            &second_file(dir.path(), "Cargo.toml"),
            "path = \"src/main.rs\"",
            &format!("path = \"{path}\""),
        );
        let run = run_with_cargo(dir.path(), &cargo);
        let line =
            "D5 fails: the second program is not Rust: no .rs file under crates/aealp-second-check";
        assert_fails_with(&run, line);
        assert_eq!(run.lines[0], line, "{how}: {}", run.text());
        assert!(!calls.exists(), "{how}: D5 started a build");
    }
}

#[test]
fn a_file_that_a_target_reaches_through_a_link_to_a_directory_inside_is_rust_under_the_second() {
    // The needle of the test above: the same spelling, with the link leading to a directory below
    // the second directory. The walk finds the file there, and the reading passes.
    let dir = scratch();
    fs::remove_file(second_file(dir.path(), "src/main.rs")).unwrap();
    fs::create_dir_all(second_file(dir.path(), "inside")).unwrap();
    fs::write(second_file(dir.path(), "inside/x.rs"), "fn main() {}\n").unwrap();
    symlink("inside", second_file(dir.path(), "linked")).unwrap();
    replace(
        &second_file(dir.path(), "Cargo.toml"),
        "path = \"src/main.rs\"",
        "path = \"linked/x.rs\"",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

// The second crate is not separate from the first.

#[test]
fn a_second_package_with_the_name_of_the_first_is_not_separate() {
    let dir = scratch();
    rename_package(dir.path(), "aealp-check");
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program is not a separate crate: crates/aealp-second-check/Cargo.toml:2: the package name aealp-check is the name of the package aealp-check of this repository",
    );
}

#[test]
fn the_name_of_the_package_of_the_checks_and_a_spelling_of_it_are_the_same_name() {
    for (spelling, package) in [
        ("aealp-checks", "aealp-checks"),
        ("aealp_check", "aealp-check"),
        ("AEALP-CHECK", "aealp-check"),
    ] {
        let dir = scratch();
        rename_package(dir.path(), spelling);
        let run = run_prebuilt(dir.path());
        assert_fails_with(
            &run,
            &format!("D5 fails: the second program is not a separate crate: crates/aealp-second-check/Cargo.toml:2: the package name {spelling} is the name of the package {package} of this repository"),
        );
    }
}

#[test]
fn the_first_crate_as_the_second_directory_is_one_crate() {
    let dir = scratch();
    let more: Vec<&OsStr> = vec![OsStr::new("--second"), OsStr::new("crates/aealp-check")];
    let run = run_with(dir.path(), Some(&stand_in_bin()), &more);
    assert_eq!(run.code, 1, "{}", run.text());
    assert!(
        run.fails().contains(
            &"D5 fails: the second program is not a separate crate: crates/aealp-check/Cargo.toml is the manifest of the first crate"
        ),
        "{}",
        run.text()
    );
}

#[test]
fn the_same_manifest_by_another_path_is_one_crate() {
    // A symbolic link to the directory of the first crate, and a path with `..` segments.
    let dir = scratch();
    symlink("aealp-check", dir.path().join("crates/linked")).unwrap();
    for second in ["crates/linked", "crates/aealp-second-check/../aealp-check"] {
        let more: Vec<&OsStr> = vec![OsStr::new("--second"), OsStr::new(second)];
        let run = run_with(dir.path(), Some(&stand_in_bin()), &more);
        assert_eq!(run.code, 1, "{second}: {}", run.text());
        assert!(
            run.fails()
                .iter()
                .any(|line| line.contains("is the manifest of the first crate")),
            "{second}: {}",
            run.text()
        );
    }
}

#[test]
fn a_second_crate_inside_the_first_is_not_separate() {
    let dir = scratch();
    let inside = dir.path().join("crates/aealp-check/second");
    write_stand_in(&inside);
    let more: Vec<&OsStr> = vec![
        OsStr::new("--second"),
        OsStr::new("crates/aealp-check/second"),
    ];
    let run = run_with(dir.path(), Some(&stand_in_bin()), &more);
    assert_fails_with(
        &run,
        "D5 fails: the second program is not a separate crate: crates/aealp-check/second is inside the first crate crates/aealp-check",
    );
}

#[test]
fn a_first_crate_inside_the_second_directory_is_not_separate() {
    let dir = scratch();
    let more: Vec<&OsStr> = vec![OsStr::new("--second"), OsStr::new("crates")];
    let run = run_with(dir.path(), Some(&stand_in_bin()), &more);
    assert_eq!(run.code, 1, "{}", run.text());
    assert!(
        run.fails().contains(
            &"D5 fails: the second program is not a separate crate: the first crate crates/aealp-check is inside crates"
        ),
        "{}",
        run.text()
    );
}

// The manifest depends on the first crate.

/// Appends the tables of `snippet` to the second manifest, whose key stands `key_line` lines below
/// the first line of the snippet, and expects the failure that names the table, the key and the
/// package.
fn assert_dependency(snippet: &str, key_line: usize, tail: &str) {
    let dir = scratch();
    let start = append(
        &second_file(dir.path(), "Cargo.toml"),
        &format!("\n{snippet}"),
    )
    .saturating_add(1);
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!(
            "D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{}: {tail}",
            start.saturating_add(key_line)
        ),
    );
}

#[test]
fn a_path_dependency_on_the_first_crate_is_found() {
    assert_dependency(
        "[dependencies]\naealp-check = { path = \"../aealp-check\" }\n",
        1,
        "[dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_path_dependency_in_dev_dependencies_is_found() {
    assert_dependency(
        "[dev-dependencies]\naealp-check = { path = \"../aealp-check\" }\n",
        1,
        "[dev-dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_path_dependency_in_build_dependencies_is_found() {
    assert_dependency(
        "[build-dependencies]\naealp-check = { path = \"../aealp-check\" }\n",
        1,
        "[build-dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_path_dependency_under_a_target_is_found() {
    assert_dependency(
        "[target.'cfg(unix)'.dependencies]\naealp-check = { path = \"../aealp-check\" }\n",
        1,
        "[target.'cfg(unix)'.dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_path_dependency_in_the_workspace_dependencies_is_found() {
    assert_dependency(
        "[workspace.dependencies]\naealp-check = { path = \"../aealp-check\" }\n",
        1,
        "[workspace.dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_dependency_by_the_registry_name_is_found() {
    assert_dependency(
        "[dependencies]\naealp-check = \"0.1\"\n",
        1,
        "[dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_dependency_on_the_package_of_the_checks_is_found() {
    assert_dependency(
        "[dependencies]\naealp-checks = \"0.1\"\n",
        1,
        "[dependencies] key aealp-checks names the package aealp-checks",
    );
}

#[test]
fn a_renamed_dependency_is_found() {
    assert_dependency(
        "[dependencies]\nx = { package = \"aealp-check\", path = \"../aealp-check\" }\n",
        1,
        "[dependencies] key x renames the package aealp-check (package = \"aealp-check\")",
    );
}

#[test]
fn a_path_dependency_under_another_key_is_found_by_its_path() {
    assert_dependency(
        "[dependencies]\nx = { path = \"../aealp-check/\" }\n",
        1,
        "[dependencies] key x has the path \"../aealp-check/\", which is inside the package aealp-check",
    );
    assert_dependency(
        "[dependencies]\ny = { path = \"../../crates/aealp-checks\", version = \"0.1\" }\n",
        1,
        "[dependencies] key y has the path \"../../crates/aealp-checks\", which is inside the package aealp-checks",
    );
}

#[test]
fn a_patch_entry_is_found() {
    assert_dependency(
        "[patch.crates-io]\naealp-check = { path = \"../aealp-check\" }\n",
        1,
        "[patch.crates-io] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_replace_entry_is_found_by_its_package_specification() {
    assert_dependency(
        "[replace]\n\"aealp-check:0.1.0\" = { path = \"../aealp-check\" }\n",
        1,
        "[replace] key aealp-check:0.1.0 names the package aealp-check",
    );
}

// The forms of TOML that a reading by hand would miss.

#[test]
fn a_dotted_key_is_found() {
    assert_dependency(
        "[dependencies]\naealp-check.path = \"../aealp-check\"\n",
        1,
        "[dependencies] key aealp-check names the package aealp-check",
    );
    assert_dependency(
        "[dependencies]\nx.package = \"aealp-check\"\n",
        1,
        "[dependencies] key x renames the package aealp-check (package = \"aealp-check\")",
    );
    // A dotted key that reaches a table from the table above it.
    let dir = scratch();
    replace(
        &second_file(dir.path(), "Cargo.toml"),
        "[workspace]\n",
        "[workspace]\ndependencies.x.path = \"../aealp-check\"\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:8: [workspace.dependencies] key x has the path \"../aealp-check\", which is inside the package aealp-check",
    );
}

#[test]
fn a_dependency_with_its_own_header_is_found() {
    assert_dependency(
        "[dependencies.aealp-check]\npath = \"../aealp-check\"\n",
        0,
        "[dependencies] key aealp-check names the package aealp-check",
    );
    assert_dependency(
        "[dependencies.x]\nversion = \"1\"\npackage = \"aealp_check\"\n",
        2,
        "[dependencies] key x renames the package aealp-check (package = \"aealp_check\")",
    );
}

#[test]
fn a_quoted_key_is_found() {
    assert_dependency(
        "[dependencies]\n\"aealp-check\" = \"0.1\"\n",
        1,
        "[dependencies] key aealp-check names the package aealp-check",
    );
    assert_dependency(
        "[dependencies]\n'aealp-check' = \"0.1\"\n",
        1,
        "[dependencies] key aealp-check names the package aealp-check",
    );
    assert_dependency(
        "[\"dependencies\"]\n\"aealp-check\" = \"0.1\"\n",
        1,
        "[dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_dependency_after_an_inline_table_and_a_multi_line_array_is_found() {
    assert_dependency(
        "[dependencies]\nserde = { version = \"1\", features = [\n    \"derive\",\n    \"std\",\n] }\nx = { features = [\"a\"], package = \"aealp-checks\", default-features = false }\n",
        5,
        "[dependencies] key x renames the package aealp-checks (package = \"aealp-checks\")",
    );
}

#[test]
fn a_target_with_a_quoted_name_that_holds_dots_and_brackets_is_found() {
    assert_dependency(
        "[target.\"cfg(any(unix, windows))\".build-dependencies]\naealp-check = \"0.1\"\n",
        1,
        "[target.'cfg(any(unix, windows))'.build-dependencies] key aealp-check names the package aealp-check",
    );
    assert_dependency(
        "[target.x86_64-unknown-linux-gnu.dev-dependencies]\naealp-check = \"0.1\"\n",
        1,
        "[target.x86_64-unknown-linux-gnu.dev-dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn the_spellings_of_the_dependency_tables_with_underscores_are_read() {
    assert_dependency(
        "[dev_dependencies]\naealp-check = \"0.1\"\n",
        1,
        "[dev_dependencies] key aealp-check names the package aealp-check",
    );
    assert_dependency(
        "[build_dependencies]\naealp-check = \"0.1\"\n",
        1,
        "[build_dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_spelling_of_the_name_with_an_underscore_is_the_same_dependency() {
    assert_dependency(
        "[dependencies]\naealp_check = \"0.1\"\n",
        1,
        "[dependencies] key aealp_check names the package aealp-check",
    );
}

#[test]
fn a_dependency_of_another_name_is_no_dependency_on_the_first() {
    let dir = scratch();
    let manifest = second_file(dir.path(), "Cargo.toml");
    append(
        &manifest,
        "\n[dependencies]\nserde_json = \"1\"\naealp-check-like = \"0.1\"\nthe-aealp-check = \"0.1\"\naealp-second = { path = \"data/aealp-check-data\" }\n\n[dev-dependencies]\n",
    );
    // The manifest does not have to build: the programs are not built here.
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn the_first_dependency_in_the_file_is_the_one_that_is_named() {
    let dir = scratch();
    let manifest = second_file(dir.path(), "Cargo.toml");
    let start = append(
        &manifest,
        "\n[workspace.dependencies]\nb = { path = \"../aealp-checks\" }\n\n[dependencies]\na = { package = \"aealp-check\" }\n",
    ) + 2;
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{start}: [workspace.dependencies] key b has the path \"../aealp-checks\", which is inside the package aealp-checks"),
    );
}

// A dependency that the second manifest takes over from the workspace.

/// The second manifest of a copy whose root has the workspace `workspace`, with `inheriting`
/// appended to it. The stand-in manifest is a workspace root of its own, so the line is removed.
fn scratch_in_workspace(workspace: &str, inheriting: &str) -> (tempfile::TempDir, usize) {
    let dir = scratch();
    fs::write(dir.path().join("Cargo.toml"), workspace).unwrap();
    let manifest = second_file(dir.path(), "Cargo.toml");
    replace(&manifest, "[workspace]\n", "");
    let start = append(&manifest, &format!("\n{inheriting}")).saturating_add(1);
    (dir, start)
}

#[test]
fn a_dependency_taken_over_from_a_workspace_entry_that_renames_the_first_package_is_found() {
    let (dir, start) = scratch_in_workspace(
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nfirst = { package = \"aealp-check\", path = \"crates/aealp-check\" }\n",
        "[dependencies]\nfirst.workspace = true\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{}: [dependencies] key first takes the entry of the workspace: Cargo.toml:5: [workspace.dependencies] key first renames the package aealp-check (package = \"aealp-check\")", start + 1),
    );
}

#[test]
fn a_dependency_taken_over_from_a_workspace_entry_with_a_path_into_the_first_crate_is_found() {
    let (dir, start) = scratch_in_workspace(
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nfirst = { path = \"crates/aealp-check\" }\n",
        "[dev-dependencies]\nfirst = { workspace = true }\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{}: [dev-dependencies] key first takes the entry of the workspace: Cargo.toml:5: [workspace.dependencies] key first has the path \"crates/aealp-check\", which is inside the package aealp-check", start + 1),
    );
}

#[test]
fn a_dependency_taken_over_from_the_workspace_that_the_package_names_is_found() {
    let (dir, start) = scratch_in_workspace(
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nfirst = { package = \"aealp-checks\", path = \"crates/aealp-checks\" }\n",
        "[target.'cfg(unix)'.dependencies]\nfirst.workspace = true\n",
    );
    let manifest = second_file(dir.path(), "Cargo.toml");
    replace(
        &manifest,
        "[package]\nname = \"aealp-second-stand-in\"",
        "[package]\nname = \"aealp-second-stand-in\"\nworkspace = \"../..\"",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{}: [target.'cfg(unix)'.dependencies] key first takes the entry of the workspace: Cargo.toml:5: [workspace.dependencies] key first renames the package aealp-checks (package = \"aealp-checks\")", start + 2),
    );
}

#[test]
fn a_manifest_without_a_workspace_between_the_second_crate_and_the_root_is_passed_over() {
    // `crates/Cargo.toml` is a package and holds no `[workspace]`: the workspace is the manifest of
    // the root, and the dependency is the entry that it holds.
    let (dir, start) = scratch_in_workspace(
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nfirst = { package = \"aealp-check\", path = \"crates/aealp-check\" }\n",
        "[dependencies]\nfirst.workspace = true\n",
    );
    fs::write(
        dir.path().join("crates/Cargo.toml"),
        "[package]\nname = \"between\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{}: [dependencies] key first takes the entry of the workspace: Cargo.toml:5: [workspace.dependencies] key first renames the package aealp-check (package = \"aealp-check\")", start + 1),
    );
}

#[test]
fn a_dependency_taken_over_from_a_workspace_entry_on_another_package_is_no_finding() {
    let (dir, _) = scratch_in_workspace(
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nserde_json = \"1\"\nfirst = { path = \"crates/aealp-check\" }\n",
        "[dependencies]\nserde_json.workspace = true\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn a_workspace_manifest_that_is_not_toml_is_unmeasured_when_the_second_manifest_takes_over_from_it()
{
    let (dir, _) = scratch_in_workspace(
        "[workspace\nmembers = \n",
        "[dependencies]\nfirst.workspace = true\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    assert_eq!(run.unmeasured().len(), 1, "{}", run.text());
    assert!(
        run.unmeasured()[0].starts_with("unmeasured: Cargo.toml is not valid TOML: "),
        "{}",
        run.text()
    );
}

#[test]
fn a_workspace_manifest_that_is_not_toml_is_not_read_when_nothing_is_taken_over() {
    let dir = scratch();
    fs::write(dir.path().join("Cargo.toml"), "[workspace\nmembers = \n").unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn a_workspace_manifest_that_cannot_be_read_is_unmeasured_when_the_second_manifest_takes_over_from_it(
) {
    // Mode 000, and bytes that are not UTF-8: the manifest of the root exists, and the dependency
    // that the second manifest takes over from it cannot be judged without its text.
    for how in ["mode 000", "not UTF-8"] {
        let (dir, _) = scratch_in_workspace(
            "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nfirst = { package = \"aealp-check\", path = \"crates/aealp-check\" }\n",
            "[dependencies]\nfirst.workspace = true\n",
        );
        let workspace = dir.path().join("Cargo.toml");
        if how == "not UTF-8" {
            fs::write(&workspace, [0xff]).unwrap();
        }
        let _restore = (how == "mode 000").then(|| make_unreadable(&workspace));
        let error = fs::read_to_string(&workspace).unwrap_err();
        let run = run_prebuilt(dir.path());
        assert_eq!(run.code, 2, "{how}: {}", run.text());
        assert!(run.fails().is_empty(), "{how}: {}", run.text());
        let said = format!("unmeasured: cannot read Cargo.toml: {error}");
        assert_eq!(run.unmeasured(), [said.as_str()], "{how}: {}", run.text());
        assert!(!run.passed(), "{how}: {}", run.text());
    }
}

// The second manifest depends on a crate outside its own directory, and the other manifests under
// the second directory are read as its own is.

/// A helper crate beside the second crate that depends on the first by path and re-exports it, as
/// the plant of a verifier had it.
fn write_helper_outside(root: &Path) {
    let helper = root.join("crates/aealp-helper");
    fs::create_dir_all(helper.join("src")).unwrap();
    fs::write(
        helper.join("Cargo.toml"),
        "[package]\nname = \"aealp-helper\"\nversion = \"0.1.0\"\nedition = \"2021\"\npublish = false\n\n[dependencies]\naealp-check = { path = \"../aealp-check\" }\n",
    )
    .unwrap();
    fs::write(helper.join("src/lib.rs"), "pub use aealp_check::*;\n").unwrap();
}

/// Appends `snippet` to the second manifest and expects the failure that names the key that stands
/// `key_line` lines below the first line of the snippet, and `tail`.
fn assert_outside(snippet: &str, key_line: usize, tail: &str) {
    let dir = scratch();
    write_helper_outside(dir.path());
    let start = append(
        &second_file(dir.path(), "Cargo.toml"),
        &format!("\n{snippet}"),
    )
    .saturating_add(1);
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!(
            "D5 fails: the second manifest depends on a crate outside its own directory: crates/aealp-second-check/Cargo.toml:{}: {tail}",
            start.saturating_add(key_line)
        ),
    );
}

#[test]
fn a_helper_crate_outside_the_second_directory_that_depends_on_the_first_is_found() {
    assert_outside(
        "[dependencies]\naealp-helper = { path = \"../aealp-helper\" }\n",
        1,
        "[dependencies] key aealp-helper has the path \"../aealp-helper\", which is outside crates/aealp-second-check",
    );
}

#[test]
fn a_path_dependency_outside_the_second_directory_is_found_in_every_table() {
    for (table, label) in [
        ("dependencies", "dependencies"),
        ("dev-dependencies", "dev-dependencies"),
        ("dev_dependencies", "dev_dependencies"),
        ("build-dependencies", "build-dependencies"),
        ("build_dependencies", "build_dependencies"),
        (
            "target.'cfg(unix)'.dependencies",
            "target.'cfg(unix)'.dependencies",
        ),
        ("workspace.dependencies", "workspace.dependencies"),
        ("patch.crates-io", "patch.crates-io"),
    ] {
        assert_outside(
            &format!("[{table}]\naealp-helper = {{ path = \"../aealp-helper\" }}\n"),
            1,
            &format!(
                "[{label}] key aealp-helper has the path \"../aealp-helper\", which is outside crates/aealp-second-check"
            ),
        );
    }
    assert_outside(
        "[replace]\n\"aealp-helper:0.1.0\" = { path = \"../aealp-helper\" }\n",
        1,
        "[replace] key aealp-helper:0.1.0 has the path \"../aealp-helper\", which is outside crates/aealp-second-check",
    );
}

#[test]
fn a_path_dependency_is_outside_by_where_it_ends() {
    // A path that leaves the directory and comes back is inside, and a link inside the directory
    // that leads out is outside.
    let dir = scratch();
    write_helper_outside(dir.path());
    fs::create_dir_all(second_file(dir.path(), "inner/src")).unwrap();
    fs::write(
        second_file(dir.path(), "inner/Cargo.toml"),
        "[package]\nname = \"inner\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(second_file(dir.path(), "inner/src/lib.rs"), "// inner\n").unwrap();
    let manifest = second_file(dir.path(), "Cargo.toml");
    append(
        &manifest,
        "\n[dependencies]\na = { path = \"inner\" }\nb = { path = \"../aealp-second-check/inner\" }\nc = { path = \"src/../inner\" }\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
    symlink("../aealp-helper", second_file(dir.path(), "link")).unwrap();
    let start = append(&manifest, "d = { path = \"link\" }\n");
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on a crate outside its own directory: crates/aealp-second-check/Cargo.toml:{start}: [dependencies] key d has the path \"link\", which is outside crates/aealp-second-check"),
    );
}

#[test]
fn a_dependency_on_the_first_crate_is_named_as_such_and_not_as_outside() {
    // The path is outside the second directory too, and the first crate is the finding.
    assert_dependency(
        "[dependencies]\nfirst = { package = \"aealp-check\", path = \"../aealp-check\" }\n",
        1,
        "[dependencies] key first renames the package aealp-check (package = \"aealp-check\")",
    );
}

#[test]
fn a_path_dependency_outside_the_second_directory_is_found_through_the_workspace() {
    let (dir, start) = scratch_in_workspace(
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nhelper = { path = \"crates/aealp-helper\" }\n",
        "[dependencies]\nhelper.workspace = true\n",
    );
    write_helper_outside(dir.path());
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on a crate outside its own directory: crates/aealp-second-check/Cargo.toml:{}: [dependencies] key helper takes the entry of the workspace: Cargo.toml:5: [workspace.dependencies] key helper has the path \"crates/aealp-helper\", which is outside crates/aealp-second-check", start + 1),
    );
}

/// A package of its own in `helper/` under the second directory, whose manifest is `manifest`, and
/// a second manifest that depends on it by path. The files of the helper name nothing of the first
/// crate.
fn scratch_with_helper_inside(manifest: &str) -> tempfile::TempDir {
    let dir = scratch();
    fs::create_dir_all(second_file(dir.path(), "helper/src")).unwrap();
    fs::write(second_file(dir.path(), "helper/Cargo.toml"), manifest).unwrap();
    fs::write(second_file(dir.path(), "helper/src/lib.rs"), "// helper\n").unwrap();
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[dependencies]\nhelper = { path = \"helper\" }\n",
    );
    dir
}

const HELPER_PACKAGE: &str = "[package]\nname = \"helper\"\nversion = \"0.1.0\"\n\n";

#[test]
fn a_helper_inside_the_second_directory_that_renames_the_first_crate_is_found() {
    let dir = scratch_with_helper_inside(&format!(
        "{HELPER_PACKAGE}[dependencies]\nx = {{ package = \"aealp-check\", path = \"../../aealp-check\" }}\n"
    ));
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/helper/Cargo.toml:6: [dependencies] key x renames the package aealp-check (package = \"aealp-check\")",
    );
}

#[test]
fn a_helper_inside_the_second_directory_with_a_path_outside_it_is_found() {
    let dir = scratch_with_helper_inside(&format!(
        "{HELPER_PACKAGE}[dev-dependencies]\nother = {{ path = \"../../other\" }}\n"
    ));
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second manifest depends on a crate outside its own directory: crates/aealp-second-check/helper/Cargo.toml:6: [dev-dependencies] key other has the path \"../../other\", which is outside crates/aealp-second-check",
    );
}

#[test]
fn a_helper_inside_the_second_directory_with_a_target_in_the_first_crate_is_found() {
    let dir = scratch_with_helper_inside(&format!(
        "{HELPER_PACKAGE}[lib]\npath = \"../../aealp-check/src/lib.rs\"\n"
    ));
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/helper/Cargo.toml:6: [lib] path \"../../aealp-check/src/lib.rs\" is inside the package aealp-check",
    );
}

#[test]
fn a_helper_inside_the_second_directory_that_is_clean_passes() {
    let dir = scratch_with_helper_inside(&format!(
        "{HELPER_PACKAGE}[dependencies]\nserde_json = \"1\"\n\n[lib]\npath = \"src/lib.rs\"\n"
    ));
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

/// A package `name` below the second directory, whose manifest holds `tables` after its `[package]`.
/// Returns the manifest.
fn package_below_the_second(root: &Path, name: &str, tables: &str) -> PathBuf {
    fs::create_dir_all(second_file(root, &format!("{name}/src"))).unwrap();
    fs::write(second_file(root, &format!("{name}/src/lib.rs")), "// x\n").unwrap();
    let manifest = second_file(root, &format!("{name}/Cargo.toml"));
    fs::write(
        &manifest,
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n{tables}"),
    )
    .unwrap();
    manifest
}

/// The packages `a` and `b` below the second directory, with the tables given for each. `b` is made
/// first, so that the order in which the files are made is not the order of their paths. Returns the
/// scratch copy and the manifests of `a` and `b`.
fn first_of_two_below(tables_a: &str, tables_b: &str) -> (tempfile::TempDir, Vec<PathBuf>) {
    let dir = scratch();
    let b = package_below_the_second(dir.path(), "b", tables_b);
    let a = package_below_the_second(dir.path(), "a", tables_a);
    (dir, vec![a, b])
}

const DEPENDS_ON_FIRST: &str = "[dependencies]\nfirst = { path = \"../../aealp-check\" }\n";
const TARGET_IN_FIRST: &str = "[lib]\npath = \"../../aealp-check/src/lib.rs\"\n";

#[test]
fn a_dependency_in_the_second_manifest_is_named_before_one_in_a_manifest_below_it() {
    let dir = scratch();
    let own = second_file(dir.path(), "Cargo.toml");
    append(
        &own,
        "\n[dependencies]\nfirst = { path = \"../aealp-check\" }\n",
    );
    package_below_the_second(dir.path(), "helper", DEPENDS_ON_FIRST);
    let line = line_of_text(&own, "first = { path = \"../aealp-check\" }");
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{line}: [dependencies] key first has the path \"../aealp-check\", which is inside the package aealp-check"),
    );
}

#[test]
fn a_dependency_in_a_manifest_below_the_second_is_named_in_the_order_of_the_paths() {
    let (dir, manifests) = first_of_two_below(DEPENDS_ON_FIRST, DEPENDS_ON_FIRST);
    let line = line_of_text(&manifests[0], "first = { path = \"../../aealp-check\" }");
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/a/Cargo.toml:{line}: [dependencies] key first has the path \"../../aealp-check\", which is inside the package aealp-check"),
    );
}

#[test]
fn a_target_in_the_second_manifest_is_named_before_one_in_a_manifest_below_it() {
    let dir = scratch();
    let own = second_file(dir.path(), "Cargo.toml");
    append(&own, "\n[lib]\npath = \"../aealp-check/src/lib.rs\"\n");
    package_below_the_second(dir.path(), "helper", TARGET_IN_FIRST);
    let line = line_of_text(&own, "path = \"../aealp-check/src/lib.rs\"");
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/Cargo.toml:{line}: [lib] path \"../aealp-check/src/lib.rs\" is inside the package aealp-check"),
    );
}

#[test]
fn a_target_in_a_manifest_below_the_second_is_named_in_the_order_of_the_paths() {
    let (dir, manifests) = first_of_two_below(TARGET_IN_FIRST, TARGET_IN_FIRST);
    let line = line_of_text(&manifests[0], "path = \"../../aealp-check/src/lib.rs\"");
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/a/Cargo.toml:{line}: [lib] path \"../../aealp-check/src/lib.rs\" is inside the package aealp-check"),
    );
}

#[test]
fn a_source_file_that_a_manifest_below_the_second_directory_names_is_read() {
    // The library of the package inside the second directory is a file outside it that names the
    // first crate: the file is read as the files that the second manifest names are.
    let dir = scratch();
    fs::create_dir_all(dir.path().join("crates/helper")).unwrap();
    fs::write(
        dir.path().join("crates/helper/lib.rs"),
        "// helper\nuse aealp_check::validate;\n",
    )
    .unwrap();
    fs::create_dir_all(second_file(dir.path(), "inner")).unwrap();
    fs::write(
        second_file(dir.path(), "inner/Cargo.toml"),
        "[package]\nname = \"inner\"\nversion = \"0.1.0\"\n\n[lib]\npath = \"../../helper/lib.rs\"\n",
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/inner/../../helper/lib.rs:2: names aealp_check",
    );
}

#[test]
fn a_manifest_below_the_second_directory_that_is_a_link_to_a_manifest_outside_is_read() {
    // The helper beside the second crate depends on the first; the manifest of the helper inside
    // the second directory is a link to it, and the link is read as the manifest it stands for.
    let dir = scratch();
    write_helper_outside(dir.path());
    fs::create_dir_all(second_file(dir.path(), "helper")).unwrap();
    symlink(
        "../../aealp-helper/Cargo.toml",
        second_file(dir.path(), "helper/Cargo.toml"),
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/helper/Cargo.toml:8: [dependencies] key aealp-check names the package aealp-check",
    );
}

#[test]
fn a_manifest_below_the_second_directory_that_is_not_toml_is_unmeasured() {
    let dir = scratch();
    fs::create_dir_all(second_file(dir.path(), "helper")).unwrap();
    fs::write(
        second_file(dir.path(), "helper/Cargo.toml"),
        "[package\nname = \n",
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    assert_eq!(run.unmeasured().len(), 1, "{}", run.text());
    assert!(
        run.unmeasured()[0].starts_with(
            "unmeasured: crates/aealp-second-check/helper/Cargo.toml is not valid TOML: "
        ) && run.unmeasured()[0].ends_with("(line 1)"),
        "{}",
        run.text()
    );
}

#[test]
fn a_second_crate_whose_only_sources_are_in_a_directory_that_cannot_be_read_is_unmeasured_and_no_failure(
) {
    // The stand-in has its only `.rs` file under `src`. The walk cannot list `src`, so it finds no
    // `.rs` file because it could not look; the run says that, and does not say that none is there.
    let dir = scratch();
    let src = second_file(dir.path(), "src");
    let restore = make_unreadable(&src);
    let error = fs::read_dir(&src).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let said = format!("unmeasured: cannot read crates/aealp-second-check/src: {error}");
    assert_eq!(run.unmeasured(), [said.as_str()], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
    // The control: the same copy with the mode given back passes, so the two runs differ by that
    // mode and nothing else.
    drop(restore);
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert!(run.passed(), "{}", run.text());
}

#[test]
fn a_second_crate_whose_only_source_is_a_link_that_cannot_be_followed_is_unmeasured_and_no_failure()
{
    // `src/main.rs` is a link to a file in a directory that cannot be entered: following it fails with
    // an error that is not "not found", so the walk does not know whether it names a `.rs` file.
    let dir = scratch();
    let main = second_file(dir.path(), "src/main.rs");
    let locked = dir.path().join("locked");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("main.rs"), "fn main() {}\n").unwrap();
    fs::remove_file(&main).unwrap();
    symlink("../../../locked/main.rs", &main).unwrap();
    let restore = make_unreadable(&locked);
    let error = fs::metadata(&main).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let said = format!("unmeasured: cannot read crates/aealp-second-check/src/main.rs: {error}");
    assert_eq!(run.unmeasured(), [said.as_str()], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
    // The control: a link to a file that is not there is a link to nothing, and the same run says
    // that the second program is not Rust and that nothing could not be read.
    drop(restore);
    fs::remove_file(locked.join("main.rs")).unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    assert_eq!(
        run.fails(),
        ["D5 fails: the second program is not Rust: no .rs file under crates/aealp-second-check"],
        "{}",
        run.text()
    );
    assert!(run.unmeasured().is_empty(), "{}", run.text());
}

#[test]
fn a_link_through_a_file_and_a_link_to_itself_are_unmeasured_and_a_link_to_a_missing_file_is_not() {
    // `docs/checks.md` says which links the walk cannot follow: those whose error is not "not found". A
    // link through a file that is not a directory and a link to itself are cannot-read lines, and a
    // link to a file that is not there is a link to nothing. The crate has `src/main.rs`, so none of
    // them empties the tree: the exit code is 2 for the first two and 0 for the third.
    for (name, target, unmeasured) in [
        ("zz_not_a_directory.rs", "../Cargo.toml/nothing.rs", true),
        ("zz_itself.rs", "zz_itself.rs", true),
        ("zz_missing.rs", "nothing.rs", false),
    ] {
        let dir = scratch();
        let link = second_file(dir.path(), &format!("src/{name}"));
        symlink(target, &link).unwrap();
        let error = fs::metadata(&link).unwrap_err();
        let run = run_prebuilt(dir.path());
        assert!(run.fails().is_empty(), "{name}: {}", run.text());
        if unmeasured {
            let said =
                format!("unmeasured: cannot read crates/aealp-second-check/src/{name}: {error}");
            assert_eq!(run.code, 2, "{name}: {}", run.text());
            assert_eq!(run.unmeasured(), [said.as_str()], "{name}: {}", run.text());
            assert!(!run.passed(), "{name}: {}", run.text());
        } else {
            assert_eq!(run.code, 0, "{name}: {}", run.text());
            assert!(run.unmeasured().is_empty(), "{name}: {}", run.text());
            assert!(run.passed(), "{name}: {}", run.text());
        }
    }
}

#[test]
fn a_second_crate_whose_src_can_be_listed_and_not_searched_is_unmeasured_and_no_failure() {
    // Mode 444: `read_dir` gives the entries of `src` and `symlink_metadata` fails on each of them, so
    // the walk finds no `.rs` file because it could not look at any.
    let dir = scratch();
    let src = second_file(dir.path(), "src");
    let restore = make_unsearchable(&src);
    let error = fs::symlink_metadata(src.join("main.rs")).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let said = format!("unmeasured: cannot read crates/aealp-second-check/src/main.rs: {error}");
    assert_eq!(run.unmeasured(), [said.as_str()], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
    // The control: the same copy with the mode given back passes.
    drop(restore);
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert!(run.passed(), "{}", run.text());
}

#[test]
fn a_directory_below_the_second_directory_that_cannot_be_read_is_unmeasured_and_never_a_pass() {
    let dir = scratch();
    let locked = second_file(dir.path(), "src/locked");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("x.rs"), "// x\n").unwrap();
    let _restore = make_unreadable(&locked);
    let error = fs::read_dir(&locked).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let said = format!("unmeasured: cannot read crates/aealp-second-check/src/locked: {error}");
    assert_eq!(run.unmeasured(), [said.as_str()], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn a_manifest_below_the_second_directory_that_cannot_be_read_is_unmeasured_and_never_a_pass() {
    // Mode 000, and bytes that are not UTF-8: the walk lists the manifest, and reading its text
    // fails.
    for how in ["mode 000", "not UTF-8"] {
        let dir = scratch();
        let helper = second_file(dir.path(), "helper/Cargo.toml");
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        let bytes: &[u8] = if how == "mode 000" {
            b"[package]\n"
        } else {
            &[0xff]
        };
        fs::write(&helper, bytes).unwrap();
        let _restore = (how == "mode 000").then(|| make_unreadable(&helper));
        let error = fs::read_to_string(&helper).unwrap_err();
        let run = run_prebuilt(dir.path());
        assert_eq!(run.code, 2, "{how}: {}", run.text());
        assert!(run.fails().is_empty(), "{how}: {}", run.text());
        let said =
            format!("unmeasured: cannot read crates/aealp-second-check/helper/Cargo.toml: {error}");
        assert_eq!(run.unmeasured(), [said.as_str()], "{how}: {}", run.text());
        assert!(!run.passed(), "{how}: {}", run.text());
    }
}

#[test]
fn the_manifest_of_the_second_crate_that_cannot_be_read_is_unmeasured_and_never_a_pass() {
    // The manifest exists and its text cannot be read, which is not the same as a second crate
    // without a manifest. With no manifest read, no reading finds a reference, so the line is all
    // that keeps the run from passing.
    for how in ["mode 000", "not UTF-8"] {
        let dir = scratch();
        let manifest = second_file(dir.path(), "Cargo.toml");
        if how == "not UTF-8" {
            fs::write(&manifest, [0xff]).unwrap();
        }
        let _restore = (how == "mode 000").then(|| make_unreadable(&manifest));
        let error = fs::read_to_string(&manifest).unwrap_err();
        let run = run_prebuilt(dir.path());
        assert_eq!(run.code, 2, "{how}: {}", run.text());
        assert!(run.fails().is_empty(), "{how}: {}", run.text());
        let said = format!("unmeasured: cannot read crates/aealp-second-check/Cargo.toml: {error}");
        assert_eq!(run.unmeasured(), [said.as_str()], "{how}: {}", run.text());
        assert!(!run.passed(), "{how}: {}", run.text());
    }
}

#[test]
fn a_manifest_of_the_repository_without_a_package_name_is_unmeasured_and_never_a_pass() {
    // The manifest of either protected package, read as TOML, has no name to protect, and the
    // readings cannot be made without one.
    for manifest in [
        "crates/aealp-check/Cargo.toml",
        "crates/aealp-checks/Cargo.toml",
    ] {
        let dir = scratch();
        fs::write(dir.path().join(manifest), "[dependencies]\n").unwrap();
        let run = run_prebuilt(dir.path());
        assert_eq!(run.code, 2, "{manifest}: {}", run.text());
        assert!(run.fails().is_empty(), "{manifest}: {}", run.text());
        let said = format!("unmeasured: {manifest} has no [package] name");
        assert_eq!(
            run.unmeasured(),
            [said.as_str()],
            "{manifest}: {}",
            run.text()
        );
        assert!(!run.passed(), "{manifest}: {}", run.text());
    }
}

#[test]
fn a_manifest_of_the_repository_that_is_not_toml_is_unmeasured_and_never_a_pass() {
    for manifest in [
        "crates/aealp-check/Cargo.toml",
        "crates/aealp-checks/Cargo.toml",
    ] {
        let dir = scratch();
        fs::write(dir.path().join(manifest), "[dependencies\n").unwrap();
        let run = run_prebuilt(dir.path());
        assert_eq!(run.code, 2, "{manifest}: {}", run.text());
        assert!(run.fails().is_empty(), "{manifest}: {}", run.text());
        let unmeasured = run.unmeasured();
        assert_eq!(unmeasured.len(), 1, "{manifest}: {}", run.text());
        assert!(
            unmeasured[0].starts_with(&format!("unmeasured: {manifest} is not valid TOML: "))
                && unmeasured[0].ends_with("(line 1)"),
            "{manifest}: {}",
            run.text()
        );
        assert!(!run.passed(), "{manifest}: {}", run.text());
    }
}

#[test]
fn a_file_of_the_first_crate_that_cannot_be_read_is_unmeasured_and_never_a_pass() {
    // D5 reads every `.rs` file of the first crate toward the second, and a file that it cannot
    // read is not a file that names nothing.
    let dir = scratch();
    let file = dir.path().join("crates/aealp-check/src/lib.rs");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "// first\n").unwrap();
    let _restore = make_unreadable(&file);
    let error = fs::read(&file).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let said = format!("unmeasured: cannot read crates/aealp-check/src/lib.rs: {error}");
    assert_eq!(run.unmeasured(), [said.as_str()], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn a_directory_of_the_first_crate_that_cannot_be_read_is_unmeasured_and_never_a_pass() {
    let dir = scratch();
    let locked = dir.path().join("crates/aealp-check/src/locked");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("x.rs"), "// x\n").unwrap();
    let _restore = make_unreadable(&locked);
    let error = fs::read_dir(&locked).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let said = format!("unmeasured: cannot read crates/aealp-check/src/locked: {error}");
    assert_eq!(run.unmeasured(), [said.as_str()], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn a_file_of_the_second_crate_that_cannot_be_read_is_unmeasured_and_never_a_pass() {
    // The walk lists the file, and the reading of the sources cannot read its text.
    let dir = scratch();
    let file = second_file(dir.path(), "src/main.rs");
    let _restore = make_unreadable(&file);
    let error = fs::read(&file).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let said = format!("unmeasured: cannot read crates/aealp-second-check/src/main.rs: {error}");
    assert_eq!(run.unmeasured(), [said.as_str()], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
}

// The source files refer to the first crate.

/// Appends `text` to a file of the second crate and expects the failure that names the file, the
/// line that `text` begins on, and `tail`.
fn assert_reference(file: &str, text: &str, tail: &str) {
    let dir = scratch();
    let path = second_file(dir.path(), file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    if !path.exists() {
        fs::write(&path, "").unwrap();
    }
    let line = append(&path, text);
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/{file}:{line}: {tail}"),
    );
}

#[test]
fn a_use_of_the_first_crate_in_src_is_found() {
    assert_reference(
        "src/main.rs",
        "use aealp_check::validate;\n",
        "names aealp_check",
    );
}

#[test]
fn an_extern_crate_of_the_first_crate_is_found() {
    assert_reference(
        "src/main.rs",
        "extern crate aealp_check;\n",
        "names aealp_check",
    );
}

#[test]
fn the_crate_of_the_checks_is_found_too() {
    assert_reference(
        "src/main.rs",
        "use aealp_checks::d3;\n",
        "names aealp_checks",
    );
}

#[test]
fn a_mention_in_a_test_is_found() {
    assert_reference(
        "tests/it.rs",
        "fn t() { let _ = aealp_check::validate; }\n",
        "names aealp_check",
    );
}

#[test]
fn a_mention_in_a_build_script_is_found() {
    assert_reference(
        "build.rs",
        "fn main() { println!(\"cargo:rerun-if-changed=../aealp-check/src\"); }\n",
        "names aealp-check",
    );
}

#[test]
fn a_mention_in_a_comment_is_found() {
    assert_reference(
        "src/main.rs",
        "// the checker of the aealp-check crate does this too\n",
        "names aealp-check",
    );
}

#[test]
fn a_mention_in_a_string_is_found() {
    assert_reference(
        "src/main.rs",
        "const NAME: &str = \"aealp-checks\";\n",
        "names aealp-checks",
    );
}

#[test]
fn a_mention_in_a_doc_comment_of_a_benchmark_or_an_example_is_found() {
    assert_reference(
        "examples/e.rs",
        "//! like aealp_check\n",
        "names aealp_check",
    );
    assert_reference("benches/b.rs", "/// aealp-check\n", "names aealp-check");
}

#[test]
fn a_mention_is_found_whatever_the_case_of_its_letters() {
    // The package name is compared without regard to case (`AEALP-Check` is the name of the
    // package), so the word is too.
    assert_reference("src/main.rs", "// AEALP-CHECK\n", "names aealp-check");
    assert_reference(
        "src/main.rs",
        "use Aealp_Checks::d3;\n",
        "names aealp_checks",
    );
}

#[test]
fn a_name_that_only_contains_the_name_is_no_reference() {
    let dir = scratch();
    append(
        &second_file(dir.path(), "src/main.rs"),
        "// aealp_checker aealp_check_two aealp-second-check my_aealp_check xaealp-checkx\nconst S: &str = \"aealp_check2\";\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
}

#[test]
fn an_include_str_into_the_first_crate_is_found() {
    assert_reference(
        "src/main.rs",
        "const X: &str = include_str!(\"../../aealp-check/src/lib.rs\");\n",
        "include_str! of \"../../aealp-check/src/lib.rs\" reaches the package aealp-check",
    );
}

#[test]
fn an_include_and_an_include_bytes_into_the_checks_crate_are_found() {
    assert_reference(
        "src/main.rs",
        "include!(\"../../aealp-checks/src/d2.rs\");\n",
        "include! of \"../../aealp-checks/src/d2.rs\" reaches the package aealp-checks",
    );
    assert_reference(
        "src/main.rs",
        "const B: &[u8] = include_bytes!(r#\"../../aealp-checks/Cargo.toml\"#);\n",
        "include_bytes! of \"../../aealp-checks/Cargo.toml\" reaches the package aealp-checks",
    );
}

#[test]
fn a_path_attribute_into_the_first_crate_is_found() {
    assert_reference(
        "src/main.rs",
        "#[path = \"../../aealp-check/src/lib.rs\"]\nmod first;\n",
        "#[path] of \"../../aealp-check/src/lib.rs\" reaches the package aealp-check",
    );
    assert_reference(
        "src/main.rs",
        "#[cfg_attr(unix, path = \"../../aealp-check/src/lib.rs\")]\nmod first;\n",
        "#[path] of \"../../aealp-check/src/lib.rs\" reaches the package aealp-check",
    );
}

#[test]
fn an_include_that_goes_up_to_the_manifest_directory_first_is_found() {
    assert_reference(
        "src/main.rs",
        "const X: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../aealp-check/Cargo.toml\"));\n",
        "include_str! of \"/../aealp-check/Cargo.toml\" reaches the package aealp-check",
    );
}

#[test]
fn a_path_that_goes_in_and_out_of_the_first_crate_is_found_by_where_it_ends() {
    // The name of the directory is not in the string: the path ends in the first crate through a link.
    let dir = scratch();
    symlink("aealp-check", dir.path().join("crates/other-name")).unwrap();
    let path = second_file(dir.path(), "src/main.rs");
    let line = append(
        &path,
        "const X: &str = include_str!(\"../../other-name/src/lib.rs\");\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/src/main.rs:{line}: include_str! of \"../../other-name/src/lib.rs\" reaches the package aealp-check"),
    );
}

#[test]
fn an_include_of_the_schemas_the_examples_or_the_data_files_is_allowed() {
    let dir = scratch();
    append(
        &second_file(dir.path(), "src/main.rs"),
        "const A: &str = include_str!(\"../../../schemas/exchange-a-task.schema.json\");\nconst B: &str = include_str!(\"../../../checks/site-items.json\");\nconst C: &str = include_str!(\"../../../examples/exchange-a/accepted/task-original.json\");\n#[path = \"sibling.rs\"]\nmod sibling;\nconst D: &str = include_str!(\"data.json\");\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
}

#[test]
fn an_include_whose_path_concat_puts_together_is_found() {
    // The plant: the path is in pieces, none of which names the first crate or reaches it alone.
    assert_reference(
        "src/main.rs",
        "const FIRST: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../aealp-\", \"check/src/lib.rs\"));\n",
        "include_str! of \"/../aealp-check/src/lib.rs\" reaches the package aealp-check",
    );
}

#[test]
fn an_include_whose_path_is_put_together_of_three_pieces_is_found() {
    assert_reference(
        "src/main.rs",
        "const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../aea\", \"lp-ch\", \"eck/src/lib.rs\"));\n",
        "include_str! of \"/../aealp-check/src/lib.rs\" reaches the package aealp-check",
    );
    // Without the manifest directory the pieces start at the directory of the file.
    assert_reference(
        "src/main.rs",
        "const B: &[u8] = include_bytes!(concat!(\"../../aealp-\", \"check/src/\", \"lib.rs\"));\n",
        "include_bytes! of \"../../aealp-check/src/lib.rs\" reaches the package aealp-check",
    );
    assert_reference(
        "src/main.rs",
        "include!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../aealp-\", \"checks\", \"/src/d2.rs\"));\n",
        "include! of \"/../aealp-checks/src/d2.rs\" reaches the package aealp-checks",
    );
}

#[test]
fn an_include_whose_path_concat_puts_together_inside_the_schemas_is_allowed() {
    let dir = scratch();
    append(
        &second_file(dir.path(), "src/main.rs"),
        "const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../schemas/\", \"exchange-a-\", \"task.schema.json\"));\nconst B: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../checks/\", \"site-items.json\"));\nconst C: &str = include_str!(concat!(\"../../../examples/\", \"exchange-a/accepted/\", \"task-original.json\"));\nconst D: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/data/\", \"x.json\"));\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn a_symbolic_link_into_the_first_crate_is_found() {
    let dir = scratch();
    symlink(
        "../../aealp-check/Cargo.toml",
        second_file(dir.path(), "src/shared.rs"),
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/src/shared.rs is a symbolic link into the package aealp-check",
    );
}

/// Appends `snippet` to the second manifest and expects the failure that names the line that
/// `key_line` lines below the first line of the snippet, and `tail`.
fn assert_target(snippet: &str, key_line: usize, tail: &str) {
    let dir = scratch();
    let start = append(
        &second_file(dir.path(), "Cargo.toml"),
        &format!("\n{snippet}"),
    )
    .saturating_add(1);
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!(
            "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/Cargo.toml:{}: {tail}",
            start.saturating_add(key_line)
        ),
    );
}

#[test]
fn a_library_whose_path_is_the_source_of_the_first_crate_is_found() {
    assert_target(
        "[lib]\nname = \"second\"\npath = \"../aealp-check/src/lib.rs\"\n",
        2,
        "[lib] path \"../aealp-check/src/lib.rs\" is inside the package aealp-check",
    );
}

#[test]
fn a_binary_a_test_a_benchmark_and_an_example_with_a_path_into_the_checks_crate_are_found() {
    for kind in ["bin", "test", "bench", "example"] {
        assert_target(
            &format!("[[{kind}]]\nname = \"x\"\npath = \"../aealp-checks/src/lib.rs\"\n"),
            2,
            &format!(
                "[[{kind}]] path \"../aealp-checks/src/lib.rs\" is inside the package aealp-checks"
            ),
        );
    }
}

#[test]
fn a_target_path_that_goes_into_the_second_crate_and_out_to_the_first_is_found() {
    assert_target(
        "[lib]\npath = \"src/../../aealp-check/src/lib.rs\"\n",
        1,
        "[lib] path \"src/../../aealp-check/src/lib.rs\" is inside the package aealp-check",
    );
}

#[test]
fn a_target_path_through_a_link_to_the_first_crate_is_found_as_the_link() {
    let dir = scratch();
    symlink("../aealp-check", second_file(dir.path(), "first")).unwrap();
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[lib]\npath = \"first/src/lib.rs\"\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/first is a symbolic link into the package aealp-check",
    );
}

#[test]
fn a_target_path_through_a_link_to_a_directory_above_both_crates_is_found_by_where_it_ends() {
    let dir = scratch();
    symlink("../..", second_file(dir.path(), "up")).unwrap();
    let start = append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[lib]\npath = \"up/crates/aealp-check/src/lib.rs\"\n",
    ) + 2;
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/Cargo.toml:{start}: [lib] path \"up/crates/aealp-check/src/lib.rs\" is inside the package aealp-check"),
    );
}

#[test]
fn a_source_file_that_a_target_names_outside_the_second_directory_is_read() {
    let dir = scratch();
    fs::create_dir_all(dir.path().join("crates/helper")).unwrap();
    let helper = dir.path().join("crates/helper/lib.rs");
    fs::write(&helper, "// helper\nuse aealp_check::validate;\n").unwrap();
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[lib]\npath = \"../helper/lib.rs\"\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/../helper/lib.rs:2: names aealp_check",
    );
    fs::write(
        &helper,
        "// helper\ninclude!(\"../aealp-check/src/lib.rs\");\n",
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/../helper/lib.rs:2: include! of \"../aealp-check/src/lib.rs\" reaches the package aealp-check",
    );
    fs::write(&helper, "// helper\n").unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
}

#[test]
fn a_file_inside_a_package_of_the_repository_that_a_target_names_is_not_read_and_its_key_is() {
    // The binary of the second manifest is the main file of the first crate or of the crate of the
    // checks, which exists here and names its own crate. The file is not read as the files that a
    // manifest names are: the failure is the key of the manifest, and the file is not named.
    for krate in ["aealp-check", "aealp-checks"] {
        let dir = scratch();
        let main = dir.path().join("crates").join(krate).join("src/main.rs");
        fs::create_dir_all(main.parent().unwrap()).unwrap();
        fs::write(&main, "// the crate itself\nuse aealp_check::validate;\n").unwrap();
        let start = append(
            &second_file(dir.path(), "Cargo.toml"),
            &format!("\n[[bin]]\nname = \"x\"\npath = \"../{krate}/src/main.rs\"\n"),
        );
        let run = run_prebuilt(dir.path());
        assert_fails_with(
            &run,
            &format!(
                "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/Cargo.toml:{}: [[bin]] path \"../{krate}/src/main.rs\" is inside the package {krate}",
                start + 3
            ),
        );
    }
}

#[test]
fn a_file_inside_the_second_directory_that_a_target_names_by_another_path_is_read_once() {
    // The walk of the second directory has read the file, so it is not added again under the path
    // that the manifest spells: a file that cannot be read is said once.
    let dir = scratch();
    let file = second_file(dir.path(), "src/extra.rs");
    fs::write(&file, "// extra\n").unwrap();
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[[bin]]\nname = \"x\"\npath = \"../aealp-second-check/src/extra.rs\"\n",
    );
    let _restore = make_unreadable(&file);
    let error = fs::read(&file).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let said = format!("unmeasured: cannot read crates/aealp-second-check/src/extra.rs: {error}");
    assert_eq!(run.unmeasured(), [said.as_str()], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
}

/// A file `crates/helper/lib.rs` that cannot be read, and what D5 says of it when the manifest of
/// the second crate names it as `../helper/lib.rs`.
fn unreadable_helper(root: &Path) -> (Unreadable, String) {
    fs::create_dir_all(root.join("crates/helper")).unwrap();
    let file = root.join("crates/helper/lib.rs");
    fs::write(&file, "// helper\n").unwrap();
    let restore = make_unreadable(&file);
    let error = fs::read(&file).unwrap_err();
    let said =
        format!("unmeasured: cannot read crates/aealp-second-check/../helper/lib.rs: {error}");
    (restore, said)
}

/// Expects that D5 says only `said`, once, and that nothing fails.
fn assert_unmeasured_once(run: &Run, said: &str) {
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    assert_eq!(run.unmeasured(), [said], "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
}

/// A file `locked/x.rs` that names the first crate, a `[[bin]]` of the second crate that names it,
/// and the directory `locked` that holds it.
fn locked_source(root: &Path) -> PathBuf {
    let locked = root.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::write(locked.join("x.rs"), "use aealp_check::validate;\n").unwrap();
    append(
        &second_file(root, "Cargo.toml"),
        "\n[[bin]]\nname = \"x\"\npath = \"../../locked/x.rs\"\n",
    );
    locked
}

#[test]
fn a_file_that_a_target_names_in_a_directory_that_cannot_be_searched_is_unmeasured_and_not_a_pass()
{
    // The control: the directory can be searched, the file is read, and it names the first crate.
    let dir = scratch();
    let locked = locked_source(dir.path());
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    assert!(
        run.fails().iter().any(|line| line
            .contains("crates/aealp-second-check/../../locked/x.rs:1: names aealp_check")),
        "{}",
        run.text()
    );
    // The directory above the file cannot be searched: the file cannot be looked at, which is not a
    // file that is not there, and the run is not a pass.
    let _restore = make_unreadable(&locked);
    let error = fs::metadata(locked.join("x.rs")).unwrap_err();
    let said =
        format!("unmeasured: cannot read crates/aealp-second-check/../../locked/x.rs: {error}");
    assert_unmeasured_once(&run_prebuilt(dir.path()), &said);
}

#[test]
fn a_file_that_a_target_names_through_a_file_is_not_there_and_is_not_unmeasured() {
    // `flat` is a file, so a path below it is not a path that cannot be looked at: nothing is
    // there, as for a path to a file that does not exist, and the copy passes.
    let dir = scratch();
    fs::write(dir.path().join("flat"), "").unwrap();
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[[bin]]\nname = \"x\"\npath = \"../../flat/x.rs\"\n",
    );
    let error = fs::metadata(dir.path().join("flat/x.rs")).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotADirectory, "{error}");
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert!(run.passed(), "{}", run.text());
    assert!(run.unmeasured().is_empty(), "{}", run.text());
}

#[test]
fn a_file_that_a_target_names_and_is_a_directory_is_not_a_source_and_is_not_unmeasured() {
    // `dir.rs` is a directory, which is no file to read: as before, a path that is not a regular
    // file is absent, and the copy passes.
    let dir = scratch();
    fs::create_dir(dir.path().join("dir.rs")).unwrap();
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[[bin]]\nname = \"x\"\npath = \"../../dir.rs\"\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert!(run.passed(), "{}", run.text());
    assert!(run.unmeasured().is_empty(), "{}", run.text());
}

#[test]
fn a_file_that_two_targets_name_and_cannot_be_looked_at_is_said_once() {
    // Two targets of the second crate and one of a manifest below it name `locked/x.rs`, whose
    // directory cannot be searched: three readings of one file, said once.
    let dir = scratch();
    let locked = locked_source(dir.path());
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[[bin]]\nname = \"y\"\npath = \"../../locked/x.rs\"\n",
    );
    package_below_the_second(
        dir.path(),
        "inner",
        "[lib]\npath = \"../../../locked/x.rs\"\n",
    );
    let _restore = make_unreadable(&locked);
    let error = fs::metadata(locked.join("x.rs")).unwrap_err();
    let said =
        format!("unmeasured: cannot read crates/aealp-second-check/../../locked/x.rs: {error}");
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    let own: Vec<&str> = run
        .unmeasured()
        .into_iter()
        .filter(|line| line.contains("locked/x.rs"))
        .collect();
    assert_eq!(own.len(), 1, "{}", run.text());
    assert_eq!(own[0], said, "{}", run.text());
}

#[test]
fn a_file_that_a_target_names_and_cannot_be_looked_at_does_not_hide_a_failure_that_was_observed() {
    // The second crate holds no .rs file of its own: its only target is the file in `locked/`. The
    // failure that no Rust is under the second directory is still printed, and the file is said as
    // unmeasured too. A flag of the walk would have held the failure back.
    let dir = scratch();
    fs::remove_file(second_file(dir.path(), "src/main.rs")).unwrap();
    fs::create_dir(dir.path().join("locked")).unwrap();
    fs::write(dir.path().join("locked/x.rs"), "fn main() {}\n").unwrap();
    replace(
        &second_file(dir.path(), "Cargo.toml"),
        "path = \"src/main.rs\"",
        "path = \"../../locked/x.rs\"",
    );
    let _restore = make_unreadable(&dir.path().join("locked"));
    let error = fs::metadata(dir.path().join("locked/x.rs")).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    assert_eq!(
        run.fails(),
        ["D5 fails: the second program is not Rust: no .rs file under crates/aealp-second-check"],
        "{}",
        run.text()
    );
    assert_eq!(
        run.unmeasured(),
        [format!(
            "unmeasured: cannot read crates/aealp-second-check/../../locked/x.rs: {error}"
        )],
        "{}",
        run.text()
    );
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn a_file_that_a_target_names_and_cannot_be_looked_at_is_said_beside_a_reference_found_in_an_earlier_source(
) {
    // `src/main.rs` names the first crate, and the reading of the sources stops at it, before the
    // file in `locked/` would be read. The file is unmeasured all the same, and is said beside the
    // failure: that a later read would have said it is not what says it.
    let dir = scratch();
    let locked = locked_source(dir.path());
    append(
        &second_file(dir.path(), "src/main.rs"),
        "\nuse aealp_check::validate;\n",
    );
    let _restore = make_unreadable(&locked);
    let error = fs::metadata(locked.join("x.rs")).unwrap_err();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    let fails = run.fails();
    assert_eq!(fails.len(), 1, "{}", run.text());
    assert!(
        fails[0].starts_with(
            "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/src/main.rs:"
        ) && fails[0].ends_with(": names aealp_check"),
        "{}",
        run.text()
    );
    assert_eq!(
        run.unmeasured(),
        [format!(
            "unmeasured: cannot read crates/aealp-second-check/../../locked/x.rs: {error}"
        )],
        "{}",
        run.text()
    );
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn a_second_directory_below_a_directory_that_cannot_be_searched_is_unmeasured_and_not_missing() {
    let dir = scratch();
    let locked = dir.path().join("locked");
    fs::create_dir(&locked).unwrap();
    let second = [OsStr::new("--second"), OsStr::new("locked/second")];
    // The controls: a directory that is not there and a file are the failures of the reading.
    let run = run_with(dir.path(), Some(&stand_in_bin()), &second);
    assert_fails_with(
        &run,
        "D5 fails: the second crate is missing: locked/second does not exist",
    );
    fs::write(locked.join("second"), "").unwrap();
    let run = run_with(dir.path(), Some(&stand_in_bin()), &second);
    assert_fails_with(
        &run,
        "D5 fails: the second crate is missing: locked/second is not a directory",
    );
    // A path below a file is not there either: nothing can be below a file, and the file can be
    // looked at.
    fs::write(dir.path().join("flat"), "").unwrap();
    let below = [OsStr::new("--second"), OsStr::new("flat/second")];
    let run = run_with(dir.path(), Some(&stand_in_bin()), &below);
    assert_fails_with(
        &run,
        "D5 fails: the second crate is missing: flat/second does not exist",
    );
    // The directory above it cannot be searched: it cannot be looked at, which is not that it is
    // not there.
    let _restore = make_unreadable(&locked);
    let error = fs::metadata(locked.join("second")).unwrap_err();
    let run = run_with(dir.path(), Some(&stand_in_bin()), &second);
    assert_unmeasured_once(
        &run,
        &format!("unmeasured: cannot read locked/second: {error}"),
    );
}

#[test]
fn a_file_that_two_manifests_name_by_different_paths_is_read_once() {
    // The second manifest says `../helper/lib.rs` and the one below it `../../helper/lib.rs`: two
    // spellings of one file, which the first of them is said under. Two keys with one spelling
    // would give one message whether the file is read once or twice, because equal messages are
    // collapsed, so only another spelling tells.
    let dir = scratch();
    let (_restore, said) = unreadable_helper(dir.path());
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[lib]\npath = \"../helper/lib.rs\"\n",
    );
    package_below_the_second(
        dir.path(),
        "inner",
        "[lib]\npath = \"../../helper/lib.rs\"\n",
    );
    assert_unmeasured_once(&run_prebuilt(dir.path()), &said);
}

#[test]
fn a_file_that_the_walk_found_through_a_link_and_a_manifest_names_is_read_once() {
    // The link `src/ext.rs` is a source of the second crate, and the manifest names the file that it
    // leads to: the walk has found it, so it is said under the name of the link and once.
    let dir = scratch();
    let (_restore, said) = unreadable_helper(dir.path());
    symlink("../../helper/lib.rs", second_file(dir.path(), "src/ext.rs")).unwrap();
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[lib]\npath = \"../helper/lib.rs\"\n",
    );
    let said = said.replace("../helper/lib.rs", "src/ext.rs");
    assert_unmeasured_once(&run_prebuilt(dir.path()), &said);
}

#[test]
fn the_files_of_the_tree_are_read_before_the_files_a_manifest_names_and_those_before_its_keys() {
    // The library is a file outside the second directory that names the first crate, and a binary
    // has the main file of the first crate as its path: both are references, and the file is named.
    let dir = scratch();
    fs::create_dir_all(dir.path().join("crates/helper")).unwrap();
    let helper = dir.path().join("crates/helper/lib.rs");
    fs::write(&helper, "use aealp_check::validate;\n").unwrap();
    let manifest = second_file(dir.path(), "Cargo.toml");
    let start = append(
        &manifest,
        "\n[lib]\npath = \"../helper/lib.rs\"\n\n[[bin]]\nname = \"x\"\npath = \"../aealp-check/src/main.rs\"\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/../helper/lib.rs:1: names aealp_check",
    );
    // With the file clean, the key of the manifest is named.
    fs::write(&helper, "// helper\n").unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!(
            "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/Cargo.toml:{}: [[bin]] path \"../aealp-check/src/main.rs\" is inside the package aealp-check",
            start + 6
        ),
    );
}

#[test]
fn a_build_script_in_the_first_crate_is_found() {
    let dir = scratch();
    let manifest = second_file(dir.path(), "Cargo.toml");
    replace(
        &manifest,
        "[package]\nname = \"aealp-second-stand-in\"",
        "[package]\nname = \"aealp-second-stand-in\"\nbuild = \"../aealp-check/build.rs\"",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/Cargo.toml:3: [package] build \"../aealp-check/build.rs\" is inside the package aealp-check",
    );
}

#[test]
fn a_target_with_a_path_inside_the_second_crate_or_in_the_schemas_is_no_reference() {
    let dir = scratch();
    append(
        &second_file(dir.path(), "Cargo.toml"),
        "\n[lib]\npath = \"src/lib.rs\"\n\n[[test]]\nname = \"t\"\npath = \"../../schemas/t.rs\"\n\n[[bin]]\nname = false\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn the_first_reference_of_the_first_file_in_the_tree_is_the_one_that_is_named() {
    let dir = scratch();
    let first = second_file(dir.path(), "src/a.rs");
    fs::write(&first, "\n\nuse aealp_check::x;\nuse aealp_checks::y;\n").unwrap();
    append(
        &second_file(dir.path(), "src/main.rs"),
        "use aealp_check::z;\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/src/a.rs:3: names aealp_check",
    );
}

#[test]
fn a_path_with_a_newline_in_its_name_is_written_on_one_line() {
    let dir = scratch();
    let name = "src/a\nD5 passes: forged.rs";
    fs::write(second_file(dir.path(), name), "use aealp_check::x;\n").unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/src/a\\nD5 passes: forged.rs:1: names aealp_check",
    );
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn a_dependency_key_with_a_newline_is_written_on_one_line() {
    let dir = scratch();
    let manifest = second_file(dir.path(), "Cargo.toml");
    append(
        &manifest,
        "\n[dependencies]\n\"x\\ny\" = { path = \"../aealp-check\" }\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    let fails = run.fails();
    assert_eq!(fails.len(), 1, "{}", run.text());
    assert!(
        fails[0].contains("key x\\ny has the path \"../aealp-check\""),
        "{}",
        run.text()
    );
}

// The first crate is read toward the second.

fn first_file(root: &Path, name: &str) -> PathBuf {
    root.join("crates/aealp-check").join(name)
}

/// Where the line `text` stands in the file, counted from 1.
fn line_of_text(path: &Path, text: &str) -> usize {
    read(path)
        .lines()
        .position(|line| line == text)
        .unwrap_or_else(|| panic!("{text:?} is not a line of {}", path.display()))
        .saturating_add(1)
}

const NOT_SEPARATE: &str = "D5 fails: the second program is not a separate crate: ";

#[test]
fn a_binary_of_the_first_crate_whose_path_is_the_main_file_of_the_second_is_found() {
    // The plant: the two programs are the source of one crate, and D5 compares the second with itself.
    let dir = scratch();
    let manifest = first_file(dir.path(), "Cargo.toml");
    let before = "path = \"src/main.rs\"";
    let line = line_of_text(&manifest, before);
    replace(
        &manifest,
        before,
        "path = \"../aealp-second-check/src/main.rs\"",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("{NOT_SEPARATE}crates/aealp-check/Cargo.toml:{line}: [[bin]] path \"../aealp-second-check/src/main.rs\" is inside the second crate crates/aealp-second-check"),
    );
}

/// Appends `snippet` to the manifest of the first crate and expects the failure that names the key
/// that stands `key_line` lines below the first line of the snippet, and `tail`.
fn assert_first_manifest(snippet: &str, key_line: usize, tail: &str) {
    let dir = scratch();
    let start = append(
        &first_file(dir.path(), "Cargo.toml"),
        &format!("\n{snippet}"),
    )
    .saturating_add(1);
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!(
            "{NOT_SEPARATE}crates/aealp-check/Cargo.toml:{}: {tail}",
            start.saturating_add(key_line)
        ),
    );
}

#[test]
fn a_target_of_the_first_crate_with_a_path_into_the_second_is_found() {
    assert_first_manifest(
        "[lib]\nname = \"x\"\npath = \"../aealp-second-check/src/lib.rs\"\n",
        2,
        "[lib] path \"../aealp-second-check/src/lib.rs\" is inside the second crate crates/aealp-second-check",
    );
    for kind in ["test", "bench", "example"] {
        assert_first_manifest(
            &format!("[[{kind}]]\nname = \"x\"\npath = \"../aealp-second-check/tests/x.rs\"\n"),
            2,
            &format!(
                "[[{kind}]] path \"../aealp-second-check/tests/x.rs\" is inside the second crate crates/aealp-second-check"
            ),
        );
    }
}

#[test]
fn a_build_script_of_the_first_crate_in_the_second_is_found() {
    let dir = scratch();
    let manifest = first_file(dir.path(), "Cargo.toml");
    replace(
        &manifest,
        "[package]\nname = \"aealp-check\"\n",
        "[package]\nname = \"aealp-check\"\nbuild = \"../aealp-second-check/build.rs\"\n",
    );
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("{NOT_SEPARATE}crates/aealp-check/Cargo.toml:3: [package] build \"../aealp-second-check/build.rs\" is inside the second crate crates/aealp-second-check"),
    );
}

#[test]
fn a_path_dependency_of_the_first_crate_on_the_second_is_found_in_every_table() {
    for table in [
        "dependencies",
        "dev-dependencies",
        "dev_dependencies",
        "build-dependencies",
        "build_dependencies",
        "target.'cfg(unix)'.dependencies",
        "workspace.dependencies",
        "patch.crates-io",
    ] {
        // The manifest of the first crate has the tables `dependencies` and `dev-dependencies`
        // already, so the entry has a header of its own.
        assert_first_manifest(
            &format!("[{table}.second]\npath = \"../aealp-second-check\"\n"),
            1,
            &format!(
                "[{table}] key second path \"../aealp-second-check\" is inside the second crate crates/aealp-second-check"
            ),
        );
    }
    assert_first_manifest(
        "[replace.\"second:0.1.0\"]\npath = \"../aealp-second-check/\"\n",
        1,
        "[replace] key second:0.1.0 path \"../aealp-second-check/\" is inside the second crate crates/aealp-second-check",
    );
}

#[test]
fn a_path_dependency_of_the_first_crate_on_the_second_is_found_through_the_workspace() {
    let dir = scratch();
    fs::write(
        dir.path().join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nsecond = { path = \"crates/aealp-second-check\" }\n",
    )
    .unwrap();
    let start = append(
        &first_file(dir.path(), "Cargo.toml"),
        "\n[dependencies.second]\nworkspace = true\n",
    ) + 1;
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("{NOT_SEPARATE}crates/aealp-check/Cargo.toml:{start}: [dependencies] key second takes the entry of the workspace: Cargo.toml:5: [workspace.dependencies] key second path \"crates/aealp-second-check\" is inside the second crate crates/aealp-second-check"),
    );
}

#[test]
fn paths_of_the_first_crate_that_stay_in_it_or_go_to_the_data_are_no_failure() {
    let dir = scratch();
    append(
        &first_file(dir.path(), "Cargo.toml"),
        "\n[[test]]\nname = \"t\"\npath = \"../../schemas/t.rs\"\n\n[lib]\npath = \"src/lib.rs\"\n\n[target.'cfg(unix)'.dependencies]\nchecks = { path = \"../aealp-checks\" }\nother = \"1\"\n",
    );
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn a_symbolic_link_under_the_first_crate_into_the_second_is_found() {
    for (name, to) in [
        ("linked", "../aealp-second-check"),
        ("src/shared.rs", "../../aealp-second-check/src/main.rs"),
        ("src/also", "../../aealp-second-check/src"),
    ] {
        let dir = scratch();
        fs::create_dir_all(first_file(dir.path(), "src")).unwrap();
        symlink(to, first_file(dir.path(), name)).unwrap();
        let run = run_prebuilt(dir.path());
        assert_fails_with(
            &run,
            &format!("{NOT_SEPARATE}crates/aealp-check/{name} is a symbolic link into the second crate crates/aealp-second-check"),
        );
    }
}

#[test]
fn a_symbolic_link_under_the_first_crate_to_another_place_is_no_failure() {
    let dir = scratch();
    fs::create_dir_all(first_file(dir.path(), "src")).unwrap();
    symlink("../../schemas", first_file(dir.path(), "schemas")).unwrap();
    symlink("lib.rs", first_file(dir.path(), "src/same.rs")).unwrap();
    fs::write(first_file(dir.path(), "src/lib.rs"), "// first\n").unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

/// Writes `text` as `src/lib.rs` of the first crate, which the copy does not hold, and expects the
/// failure that names the file and the line `line`, and `tail`.
fn assert_first_source(text: &str, line: usize, tail: &str) {
    let dir = scratch();
    fs::create_dir_all(first_file(dir.path(), "src")).unwrap();
    fs::write(first_file(dir.path(), "src/lib.rs"), text).unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("{NOT_SEPARATE}crates/aealp-check/src/lib.rs:{line}: {tail}"),
    );
}

#[test]
fn an_include_of_the_first_crate_into_the_second_is_found() {
    assert_first_source(
        "// first\nconst X: &str = include_str!(\"../../aealp-second-check/src/main.rs\");\n",
        2,
        "include_str! of \"../../aealp-second-check/src/main.rs\" reaches the second crate crates/aealp-second-check",
    );
    assert_first_source(
        "include!(\"../../aealp-second-check/src/lib.rs\");\n",
        1,
        "include! of \"../../aealp-second-check/src/lib.rs\" reaches the second crate crates/aealp-second-check",
    );
    assert_first_source(
        "const B: &[u8] = include_bytes!(r#\"../../aealp-second-check/Cargo.toml\"#);\n",
        1,
        "include_bytes! of \"../../aealp-second-check/Cargo.toml\" reaches the second crate crates/aealp-second-check",
    );
    assert_first_source(
        "#[path = \"../../aealp-second-check/src/cli.rs\"]\nmod cli;\n",
        1,
        "#[path] of \"../../aealp-second-check/src/cli.rs\" reaches the second crate crates/aealp-second-check",
    );
}

#[test]
fn an_include_of_the_first_crate_whose_path_concat_puts_together_is_found() {
    assert_first_source(
        "const X: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../aealp-second-\", \"check/src/main.rs\"));\n",
        1,
        "include_str! of \"/../aealp-second-check/src/main.rs\" reaches the second crate crates/aealp-second-check",
    );
}

#[test]
fn an_include_of_the_first_crate_of_its_own_files_or_of_the_data_is_no_failure() {
    let dir = scratch();
    fs::create_dir_all(first_file(dir.path(), "src")).unwrap();
    // The word is not looked for in the first crate: its text may mention the second.
    fs::write(
        first_file(dir.path(), "src/lib.rs"),
        "// The second crate is aealp-second-check, and aealp_second_check is its library name.\nconst A: &str = include_str!(\"../../../schemas/exchange-a-task.schema.json\");\nconst B: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../checks/\", \"site-items.json\"));\n#[path = \"sibling.rs\"]\nmod sibling;\n",
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
}

#[test]
fn the_first_path_of_the_manifest_of_the_first_crate_is_the_one_that_is_named() {
    // A target and a dependency both lead into the second crate: the key that stands first in the
    // file is named, whichever of the two it is.
    let target = "[lib]\nname = \"x\"\npath = \"../aealp-second-check/src/lib.rs\"\n";
    let dependency = "[build-dependencies.second]\npath = \"../aealp-second-check\"\n";
    let target_tail = "[lib] path \"../aealp-second-check/src/lib.rs\" is inside the second crate crates/aealp-second-check";
    let dependency_tail = "[build-dependencies] key second path \"../aealp-second-check\" is inside the second crate crates/aealp-second-check";
    assert_first_manifest(&format!("{target}\n{dependency}"), 2, target_tail);
    assert_first_manifest(&format!("{dependency}\n{target}"), 1, dependency_tail);
}

#[test]
fn the_manifest_of_the_first_crate_is_read_before_its_links_and_those_before_its_sources() {
    // Each stage leads into the second crate. The manifest is named while it does, then the link
    // when the manifest is clean, then the include.
    let dir = scratch();
    let manifest = first_file(dir.path(), "Cargo.toml");
    let clean = read(&manifest);
    fs::create_dir_all(first_file(dir.path(), "src")).unwrap();
    fs::write(
        first_file(dir.path(), "src/lib.rs"),
        "const X: &str = include_str!(\"../../aealp-second-check/src/main.rs\");\n",
    )
    .unwrap();
    symlink("../aealp-second-check", first_file(dir.path(), "linked")).unwrap();
    let start = append(
        &manifest,
        "\n[build-dependencies.second]\npath = \"../aealp-second-check\"\n",
    ) + 1;
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("{NOT_SEPARATE}crates/aealp-check/Cargo.toml:{}: [build-dependencies] key second path \"../aealp-second-check\" is inside the second crate crates/aealp-second-check", start + 1),
    );
    fs::write(&manifest, clean).unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("{NOT_SEPARATE}crates/aealp-check/linked is a symbolic link into the second crate crates/aealp-second-check"),
    );
    fs::remove_file(first_file(dir.path(), "linked")).unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("{NOT_SEPARATE}crates/aealp-check/src/lib.rs:1: include_str! of \"../../aealp-second-check/src/main.rs\" reaches the second crate crates/aealp-second-check"),
    );
}

#[test]
fn the_first_include_of_the_first_file_of_the_first_crate_is_the_one_that_is_named() {
    // `b.rs` is written first and has an include on its first line; `a.rs` stands first in the
    // order of the paths, and its first include is on its third line.
    let dir = scratch();
    fs::create_dir_all(first_file(dir.path(), "src")).unwrap();
    fs::write(
        first_file(dir.path(), "src/b.rs"),
        "include!(\"../../aealp-second-check/src/lib.rs\");\n",
    )
    .unwrap();
    fs::write(
        first_file(dir.path(), "src/a.rs"),
        "// a\n\ninclude!(\"../../aealp-second-check/src/cli.rs\");\ninclude!(\"../../aealp-second-check/src/lib.rs\");\n",
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!("{NOT_SEPARATE}crates/aealp-check/src/a.rs:3: include! of \"../../aealp-second-check/src/cli.rs\" reaches the second crate crates/aealp-second-check"),
    );
}

// The two programs must do the same on every case.

/// Puts `snippet` in the second program before it starts the first, so that it does something else
/// for one case.
fn with_fault(snippet: &str) -> tempfile::TempDir {
    let dir = scratch();
    second_stand_in::write(&dir.path().join(SECOND), snippet);
    dir
}

fn on_file(file: &str, then: &str) -> String {
    format!("if args.last().is_some_and(|f| f.ends_with(\"/{file}\")) {{ {then} }}")
}

const WRONG_LINE: &str = "println!(\"refused: missing X1 something\"); return ExitCode::from(1);";

#[test]
fn a_second_program_that_prints_a_wrong_line_on_a_case_of_a_fails_and_names_the_case() {
    let file = "examples/exchange-a/accepted/task-original.json";
    let dir = with_fault(&on_file(file, WRONG_LINE));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-a/accepted/task-original.json: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 1 and output "refused: missing X1 something\n""#,
    );
}

#[test]
fn a_second_program_that_prints_a_wrong_line_on_a_case_of_c_fails_and_names_the_case() {
    let file = "examples/exchange-c/refused/missing-task-id.json";
    let dir = with_fault(&on_file(
        file,
        "println!(\"accepted\"); return ExitCode::from(0);",
    ));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-c/refused/missing-task-id.json: expected exit 1 and output "refused: missing A2 task ID\n", the first program got exit 1 and output "refused: missing A2 task ID\n", the second program got exit 0 and output "accepted\n""#,
    );
}

#[test]
fn a_second_program_that_is_wrong_on_a_report_fails_and_names_the_case() {
    let file = "examples/exchange-b/accepted/report-detailed.json";
    let dir = with_fault(&on_file(file, WRONG_LINE));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-b/accepted/report-detailed.json: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 1 and output "refused: missing X1 something\n""#,
    );
}

#[test]
fn a_second_program_that_is_wrong_on_a_case_of_the_acknowledgement_fails_and_names_the_case() {
    // The status of a report is refused by the checker; the second program that accepts it is found
    // by the changed case that holds it, which only D5 reads.
    let file = "examples/exchange-ack/changed/requirement-acknowledgements-status-met.json";
    let dir = with_fault(&on_file(
        file,
        "println!(\"accepted\"); return ExitCode::from(0);",
    ));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-ack/changed/requirement-acknowledgements-status-met.json: expected exit 1 and output "refused: invalid ACK5 requirement acknowledgements: status: expected one of "supported", "unsupported", "conflicting"\n", the first program got exit 1 and output "refused: invalid ACK5 requirement acknowledgements: status: expected one of "supported", "unsupported", "conflicting"\n", the second program got exit 0 and output "accepted\n""#,
    );
    // The same for a member that reports execution, and for an accepted acknowledgement.
    let file = "examples/exchange-ack/changed/run-id-present.json";
    let dir = with_fault(&on_file(
        file,
        "println!(\"accepted\"); return ExitCode::from(0);",
    ));
    let run = run_built(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    assert_eq!(run.fails().len(), 1, "{}", run.text());
    assert!(run.fails()[0]
        .starts_with("D5 fails: case examples/exchange-ack/changed/run-id-present.json:"));
    let file = "examples/exchange-ack/accepted/acknowledgement-all-statuses.json";
    let dir = with_fault(&on_file(file, WRONG_LINE));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-ack/accepted/acknowledgement-all-statuses.json: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 1 and output "refused: missing X1 something\n""#,
    );
}

#[test]
fn a_member_that_the_schema_of_the_acknowledgement_requires_and_no_case_leaves_out_fails() {
    // D5 reads the cases of the acknowledgement as D3 and D4 read theirs, so a required item of its
    // schema that has no refused case is a failure of D5.
    let dir = scratch();
    let path = dir
        .path()
        .join("schemas/exchange-ack-acknowledgement.schema.json");
    let mut schema: serde_json::Value = serde_json::from_str(&read(&path)).unwrap();
    schema["required"]
        .as_array_mut()
        .unwrap()
        .push("note".into());
    schema["properties"]["note"] = serde_json::json!({"type": "string"});
    fs::write(&path, serde_json::to_string_pretty(&schema).unwrap()).unwrap();
    let run = run_prebuilt(dir.path());
    assert_fails_with(&run, "D5 fails: no refusal case for /note in exchange ACK");
}

#[test]
fn an_acknowledgement_that_has_no_refused_case_fails_in_d5() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-ack/refused")).unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    assert!(
        run.fails().contains(
            &"D5 fails: exchange ACK has no refused cases (examples/exchange-ack/refused)"
        ),
        "{}",
        run.text()
    );
}

#[test]
fn a_second_program_that_exits_1_where_the_case_expects_0_fails() {
    let file = "examples/exchange-a/accepted/task-derived.json";
    let dir = with_fault(&on_file(
        file,
        "println!(\"accepted\"); return ExitCode::from(1);",
    ));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-a/accepted/task-derived.json: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 1 and output "accepted\n""#,
    );
}

#[test]
fn a_second_program_that_writes_to_standard_error_fails() {
    let file = "examples/exchange-a/accepted/task-derived.json";
    let dir = with_fault(&on_file(file, "eprintln!(\"noise\");"));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-a/accepted/task-derived.json: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 0 and output "accepted\n" and error output "noise\n""#,
    );
}

#[test]
fn a_second_program_that_is_killed_by_a_signal_fails_and_says_it_has_no_exit_code() {
    let file = "examples/exchange-a/accepted/task-derived.json";
    let dir = with_fault(&on_file(file, "std::process::abort();"));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-a/accepted/task-derived.json: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got no exit code and output """#,
    );
}

#[test]
fn a_second_program_that_is_wrong_on_two_cases_fails_once_for_each() {
    let a = on_file(
        "examples/exchange-a/accepted/task-original.json",
        WRONG_LINE,
    );
    let c = on_file(
        "examples/exchange-c/accepted/handoff-derived.json",
        WRONG_LINE,
    );
    let dir = with_fault(&format!("{a}\n    {c}"));
    let run = run_built(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    let fails = run.fails();
    assert_eq!(fails.len(), 2, "{}", run.text());
    assert!(fails[0].starts_with("D5 fails: case examples/exchange-a/accepted/task-original.json:"));
    assert!(
        fails[1].starts_with("D5 fails: case examples/exchange-c/accepted/handoff-derived.json:")
    );
}

#[test]
fn a_first_program_that_differs_from_a_second_that_is_right_fails_for_the_difference() {
    // The first program accepts everything, the second gives the verdicts of the real checker: the
    // expectation of the case is the oracle, and the programs differ on every refused case.
    let dir = scratch();
    let stub = tempfile::tempdir().unwrap();
    let path = stub.path().join("aealp-check");
    fs::write(&path, "#!/bin/sh\necho accepted\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let _in_use = checker_in_use();
    let output = Command::new(env!("CARGO_BIN_EXE_d5"))
        .arg("--root")
        .arg(dir.path())
        .arg("--bin")
        .arg(&path)
        .arg("--second-bin")
        .arg(stand_in_bin())
        .env("AEALP_FIRST_BIN", real_cli())
        .output()
        .unwrap();
    let run = read_run(&output);
    assert_eq!(run.code, 1, "{}", run.text());
    assert!(
        run.fails().contains(
            &r#"D5 fails: case examples/exchange-a/refused/missing-task-id.json: expected exit 1 and output "refused: missing A2 task ID\n", the first program got exit 0 and output "accepted\n", the second program got exit 1 and output "refused: missing A2 task ID\n""#
        ),
        "{}",
        run.text()
    );
    assert!(
        !run.fails()
            .iter()
            .any(|line| line.contains("task-original.json")),
        "the programs agree on an accepted case: {}",
        run.text()
    );
}

#[test]
fn what_a_program_prints_cannot_forge_a_line_of_d5() {
    // The second program prints a verdict line of D5 after its own line on one case. The line of the
    // case holds it as text, with the line break escaped, and no line of the output opens with it.
    let dir = scratch();
    let stub = tempfile::tempdir().unwrap();
    let path = stub.path().join("second");
    let real = real_cli();
    fs::write(
        &path,
        format!(
            "#!/bin/sh\nfor file; do :; done\ncase \"$file\" in\n*/exchange-a/accepted/task-original.json) printf 'accepted\\nD5 passes: forged\\n'; exit 0;; esac\nexec '{}' \"$@\"\n",
            real.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let run = run_with(dir.path(), Some(&path), &[]);
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-a/accepted/task-original.json: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 0 and output "accepted\nD5 passes: forged\n""#,
    );
    assert!(
        run.lines.iter().all(|line| !line.starts_with("D5 passes:")),
        "{}",
        run.text()
    );
    assert_eq!(run.lines.len(), 1, "{}", run.text());
}

/// The number of refused cases of the corpus: the number that D3 and D4 print before `refused)` in
/// their pass lines, added up, and the refused cases of the acknowledgement, which no other launcher
/// reads. Those are the records of `refused/`, and the records of `changed/` whose expect file does
/// not say `accepted`.
fn refused_cases() -> usize {
    refused_cases_of_d3_and_d4().saturating_add(refused_cases_of_the_acknowledgement())
}

fn refused_cases_of_the_acknowledgement() -> usize {
    let dir = repo().join("examples/exchange-ack");
    let records = |kind: &str| -> Vec<PathBuf> {
        fs::read_dir(dir.join(kind))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                let name = path.to_string_lossy();
                Path::new(&*name)
                    .extension()
                    .is_some_and(|ext| ext == "json")
                    && !name.ends_with(".expect.json")
            })
            .collect()
    };
    let refusing_changes = records("changed")
        .iter()
        .filter(|path| {
            let expect = path.with_extension("expect.json");
            let expect: serde_json::Value = serde_json::from_str(&read(&expect)).unwrap();
            expect["verdict"] != "accepted"
        })
        .count();
    records("refused").len().saturating_add(refusing_changes)
}

fn refused_cases_of_d3_and_d4() -> usize {
    let _in_use = checker_in_use();
    let first = Cli::Path(real_cli());
    let lines = [d3::run(&repo(), &first), d4::run(&repo(), &first)]
        .map(|report| report.lines.join("\n"))
        .join("\n");
    let mut parts = lines.split(" refused)").collect::<Vec<_>>();
    parts.pop();
    parts
        .iter()
        .map(|part| {
            let digits: String = part
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            digits.parse::<usize>().unwrap()
        })
        .sum()
}

#[test]
fn two_programs_that_accept_everything_agree_and_still_fail_every_refused_case() {
    // The comparison of the two programs finds no difference between a first and a second that
    // print the same line for every case. What fails them is the expectation of the case: it is the
    // oracle, and the first program is not.
    let dir = scratch();
    let stub = tempfile::tempdir().unwrap();
    let path = stub.path().join("aealp-check");
    fs::write(&path, "#!/bin/sh\necho accepted\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let expected = refused_cases();
    let _in_use = checker_in_use();
    let output = Command::new(env!("CARGO_BIN_EXE_d5"))
        .arg("--root")
        .arg(dir.path())
        .arg("--bin")
        .arg(&path)
        .arg("--second-bin")
        .arg(&path)
        .env("AEALP_FIRST_BIN", real_cli())
        .output()
        .unwrap();
    let run = read_run(&output);
    assert_eq!(run.code, 1, "{}", run.text());
    assert!(run.unmeasured().is_empty(), "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
    let fails = run.fails();
    assert_eq!(fails.len(), expected, "{}", run.text());
    assert!(
        fails.contains(
            &r#"D5 fails: case examples/exchange-a/refused/missing-task-id.json: expected exit 1 and output "refused: missing A2 task ID\n", the first program got exit 0 and output "accepted\n", the second program got exit 0 and output "accepted\n""#
        ),
        "{}",
        run.text()
    );
    // The accepted cases are not among the failures: the programs do what they expect there.
    assert!(
        fails.iter().all(|line| line.contains("expected exit 1")),
        "{}",
        run.text()
    );
}

// A program that cannot be measured.

#[test]
fn a_second_program_that_does_not_build_is_unmeasured() {
    let dir = scratch();
    append(
        &second_file(dir.path(), "src/main.rs"),
        "fn broken() { let _x: u32 = \"text\"; }\n",
    );
    let run = run_built(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    assert_eq!(run.unmeasured().len(), 1, "{}", run.text());
    assert!(
        run.unmeasured()[0]
            .starts_with("unmeasured: cannot build the second program: cargo build exited 101: "),
        "{}",
        run.text()
    );
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn a_second_crate_that_builds_no_binary_named_like_the_package_is_unmeasured() {
    let dir = scratch();
    replace(
        &second_file(dir.path(), "Cargo.toml"),
        "name = \"aealp-second-stand-in\"\npath",
        "name = \"other-name\"\npath",
    );
    let run = run_built(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert_eq!(
        run.unmeasured(),
        ["unmeasured: cannot build the second program: cargo build named no executable for aealp-second-stand-in"],
        "{}",
        run.text()
    );
}

#[test]
fn a_second_program_that_cannot_be_started_is_unmeasured_once() {
    let dir = scratch();
    let missing = dir.path().join("no-such-program");
    let run = run_with(dir.path(), Some(&missing), &[]);
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    assert_eq!(run.unmeasured().len(), 1, "{}", run.text());
    assert!(
        run.unmeasured()[0].starts_with(&format!(
            "unmeasured: cannot run the second program {}: ",
            missing.display()
        )),
        "{}",
        run.text()
    );
}

#[test]
fn a_first_program_that_cannot_be_started_is_unmeasured_once() {
    let dir = scratch();
    let missing = dir.path().join("no-such-checker");
    let output = Command::new(env!("CARGO_BIN_EXE_d5"))
        .arg("--root")
        .arg(dir.path())
        .arg("--bin")
        .arg(&missing)
        .arg("--second-bin")
        .arg(stand_in_bin())
        .output()
        .unwrap();
    let run = read_run(&output);
    assert_eq!(run.code, 2, "{}", run.text());
    assert_eq!(run.unmeasured().len(), 1, "{}", run.text());
    assert!(
        run.unmeasured()[0].starts_with(&format!(
            "unmeasured: cannot run the checker {}: ",
            missing.display()
        )),
        "{}",
        run.text()
    );
}

#[test]
fn a_manifest_of_the_repository_that_cannot_be_read_is_unmeasured() {
    let dir = scratch();
    fs::remove_file(dir.path().join("crates/aealp-check/Cargo.toml")).unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert!(run.fails().is_empty(), "{}", run.text());
    assert!(
        run.unmeasured()
            .iter()
            .any(|line| line.starts_with("unmeasured: cannot read crates/aealp-check/Cargo.toml: ")),
        "{}",
        run.text()
    );
    assert!(!run.passed(), "{}", run.text());
}

#[test]
fn a_failure_and_an_unmeasured_reason_together_exit_1_and_print_both() {
    let dir = scratch();
    append(
        &second_file(dir.path(), "src/main.rs"),
        "use aealp_check::validate;\n",
    );
    let missing = dir.path().join("no-such-program");
    let run = run_with(dir.path(), Some(&missing), &[]);
    assert_eq!(run.code, 1, "{}", run.text());
    assert_eq!(run.fails().len(), 1, "{}", run.text());
    assert_eq!(run.unmeasured().len(), 1, "{}", run.text());
}

// The corpus is read as D3 and D4 read it.

#[test]
fn a_required_item_without_a_refusal_case_fails_in_each_exchange() {
    let dir = scratch();
    for file in [
        "examples/exchange-a/refused/missing-task-id",
        "examples/exchange-b/refused/missing-method",
    ] {
        for suffix in [".json", ".expect.json"] {
            fs::remove_file(dir.path().join(format!("{file}{suffix}"))).unwrap();
        }
    }
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    assert_eq!(
        run.fails(),
        [
            "D5 fails: no refusal case for /task_id (A2 task ID) in exchange A",
            "D5 fails: no refusal case for /method (B6 method) in exchange B",
        ],
        "{}",
        run.text()
    );
}

#[test]
fn an_accepted_report_that_is_not_json_fails_once() {
    let dir = scratch();
    fs::write(
        dir.path()
            .join("examples/exchange-b/accepted/report-minimal.json"),
        "{",
    )
    .unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 1, "{}", run.text());
    let fails: Vec<&str> = run
        .fails()
        .into_iter()
        .filter(|line| line.contains("report-minimal.json is not valid JSON"))
        .collect();
    assert_eq!(fails.len(), 1, "{}", run.text());
}

#[test]
fn a_repository_without_schemas_is_unmeasured_for_the_corpus() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("schemas")).unwrap();
    let run = run_prebuilt(dir.path());
    assert_eq!(run.code, 2, "{}", run.text());
    assert_eq!(
        run.unmeasured(),
        [format!(
            "unmeasured: cannot read {}: no such directory",
            dir.path().join("schemas").display()
        )],
        "{}",
        run.text()
    );
}

// The arguments.

#[test]
fn a_bad_argument_to_the_program_is_unmeasured() {
    for args in [
        vec!["--nope"],
        vec!["--root"],
        vec!["--bin"],
        vec!["--second"],
        vec!["--second-bin"],
        vec!["somewhere"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_d5"))
            .args(&args)
            .current_dir(repo())
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {out}");
        assert!(
            out.lines()
                .nth(1)
                .is_some_and(|line| line.starts_with("unmeasured: ")),
            "{args:?}: {out}"
        );
        assert!(
            !out.contains("D5 passes:") && !out.contains("D5 fails:"),
            "{out}"
        );
    }
}

#[test]
fn an_option_without_its_value_says_which() {
    let output = Command::new(env!("CARGO_BIN_EXE_d5"))
        .arg("--second-bin")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(
        out.contains("unmeasured: --second-bin needs a file"),
        "{out}"
    );
}

#[test]
fn an_argument_that_is_not_utf8_is_unmeasured() {
    let output = Command::new(env!("CARGO_BIN_EXE_d5"))
        .arg(OsString::from_vec(vec![b'-', b'-', 0xff]))
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{out}");
    assert!(
        out.contains("unmeasured: an argument is not valid UTF-8"),
        "{out}"
    );
}

// The repository itself, with the second crate that it holds.

#[test]
fn the_repository_passes_with_its_own_second_crate() {
    // The build of the second crate does not pass `--locked`, so a lock that is out of date is
    // written by it. The tests of the lock files read that file, and read what the commit holds
    // only while the build leaves it as it was.
    let lock = repo().join("crates/aealp-second-check/Cargo.lock");
    let before = fs::read(&lock).unwrap();
    let run = run_with(&repo(), None, &[]);
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
    assert_eq!(run.stderr, "");
    assert!(
        fs::read(&lock).unwrap() == before,
        "the build of the second crate changed {}",
        lock.display()
    );
}

/// The table `key` of `table`, if it is one.
fn sub<'a>(table: &DeTable<'a>, key: &str) -> Option<DeTable<'a>> {
    table.get(key)?.get_ref().as_table().cloned()
}

/// The keys of every table of a manifest that can hold a dependency, by the name of the table as a
/// header writes it: the three dependency tables with both spellings, the same under
/// `target.<cfg>`, `workspace.dependencies`, every `patch.<source>` and `replace`.
fn dependency_keys(manifest: &str) -> BTreeMap<String, BTreeSet<String>> {
    let doc = DeTable::parse(manifest)
        .expect("the manifest is TOML")
        .into_inner();
    let mut found = BTreeMap::new();
    let mut add = |label: String, table: Option<DeTable<'_>>| {
        if let Some(table) = table {
            let keys = table.keys().map(|key| key.get_ref().to_string());
            found.insert(label, keys.collect::<BTreeSet<_>>());
        }
    };
    let kinds = [
        "dependencies",
        "dev-dependencies",
        "dev_dependencies",
        "build-dependencies",
        "build_dependencies",
    ];
    for kind in kinds {
        add(kind.to_owned(), sub(&doc, kind));
    }
    if let Some(targets) = sub(&doc, "target") {
        for (cfg, value) in &targets {
            let target = value.get_ref().as_table().cloned().unwrap();
            for kind in kinds {
                add(
                    format!("target.{}.{kind}", cfg.get_ref()),
                    sub(&target, kind),
                );
            }
        }
    }
    let workspace = sub(&doc, "workspace");
    add(
        "workspace.dependencies".to_owned(),
        workspace.and_then(|workspace| sub(&workspace, "dependencies")),
    );
    if let Some(patches) = sub(&doc, "patch") {
        for (source, value) in &patches {
            add(
                format!("patch.{}", source.get_ref()),
                value.get_ref().as_table().cloned(),
            );
        }
    }
    add("replace".to_owned(), sub(&doc, "replace"));
    found
}

#[test]
fn every_table_that_can_hold_a_dependency_is_read_by_the_pin() {
    let manifest = r#"
[package]
name = "x"

[dependencies]
a = "1"

[dependencies.b]
version = "1"

[dev_dependencies]
c = "1"

[build-dependencies]
d = "1"

[target.'cfg(unix)'.dependencies]
e = "1"

[workspace.dependencies]
f = "1"

[patch.crates-io]
g = { path = "g" }

[replace]
"h:1.0.0" = { path = "h" }
"#;
    let keys = dependency_keys(manifest);
    let set = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(
        keys,
        BTreeMap::from([
            ("dependencies".to_owned(), set(&["a", "b"])),
            ("dev_dependencies".to_owned(), set(&["c"])),
            ("build-dependencies".to_owned(), set(&["d"])),
            ("target.cfg(unix).dependencies".to_owned(), set(&["e"])),
            ("workspace.dependencies".to_owned(), set(&["f"])),
            ("patch.crates-io".to_owned(), set(&["g"])),
            ("replace".to_owned(), set(&["h:1.0.0"])),
        ])
    );
}

#[test]
fn the_second_crate_of_the_repository_depends_on_serde_json_and_regex_only() {
    // D5 reads the manifest for the first crate and the checks crate. This pin is the stricter
    // rule that the second crate holds no validator library, so that its reading of the schemas
    // is its own. A change to the list needs review.
    let manifest = read(&repo().join(SECOND).join("Cargo.toml"));
    let keys = dependency_keys(&manifest);
    let names: BTreeSet<String> = ["serde_json", "regex"].map(str::to_owned).into();
    assert_eq!(
        keys,
        BTreeMap::from([("dependencies".to_owned(), names)]),
        "{manifest}"
    );
}
