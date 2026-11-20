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

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use aealp_checks::d3::{self, build_cli, Cli};
use aealp_checks::d4;

const SECOND: &str = "crates/aealp-second-check";

const STAND_IN: &str = "aealp-second-stand-in";

const STAND_IN_MANIFEST: &str = r#"[package]
name = "aealp-second-stand-in"
version = "0.1.0"
edition = "2021"
publish = false

[workspace]

[[bin]]
name = "aealp-second-stand-in"
path = "src/main.rs"
"#;

/// The marker of the one place where a test puts a fault.
const FAULT: &str = "    // FAULT\n";

const STAND_IN_MAIN: &str = r#"//! A second program for the tests of D5. It starts the executable that the variable AEALP_FIRST_BIN
//! names with its own arguments, and passes the output and the exit code through.

use std::io::Write;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // FAULT
    let Some(first) = std::env::var_os("AEALP_FIRST_BIN") else {
        eprintln!("AEALP_FIRST_BIN is not set");
        return ExitCode::from(2);
    };
    let output = match Command::new(first).args(&args).output() {
        Ok(output) => output,
        Err(e) => {
            eprintln!("cannot start the first program: {e}");
            return ExitCode::from(2);
        }
    };
    let _ = std::io::stdout().write_all(&output.stdout);
    let _ = std::io::stderr().write_all(&output.stderr);
    ExitCode::from(output.status.code().map_or(2, |code| code as u8))
}
"#;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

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
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn checker_being_built() -> RwLockWriteGuard<'static, ()> {
    CHECKER
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn copy_tree(from: &Path, to: &Path) {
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

/// Writes the stand-in package into `dir`.
fn write_stand_in(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), STAND_IN_MANIFEST).unwrap();
    fs::write(dir.join("src/main.rs"), STAND_IN_MAIN).unwrap();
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
    before.matches('\n').count() + 1
}

/// Replaces `from` with `to` in the file, which must hold `from` once.
fn replace(path: &Path, from: &str, to: &str) {
    let text = read(path);
    assert_eq!(text.matches(from).count(), 1, "{from:?} in {path:?}");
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
fn run_with(root: &Path, second: Option<&Path>, more: &[&OsStr]) -> Run {
    let _in_use = checker_in_use();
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
    read_run(&command.output().unwrap())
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
    let _in_use = checker_in_use();
    let first = Cli::Path(real_cli());
    let d3 = d3::run(&repo(), &first).lines.join("\n");
    let d4 = d4::run(&repo(), &first).lines.join("\n");
    let number = |text: &str, word: &str| -> usize {
        let from = text
            .find(word)
            .unwrap_or_else(|| panic!("{word} in {text}"))
            + word.len();
        let digits: String = text[from..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().unwrap()
    };
    let (tasks, handoffs) = (number(&d3, "tasks "), number(&d3, "handoffs "));
    let (light, detailed) = (number(&d4, "light "), number(&d4, "detailed "));
    format!(
        "D5 passes: {} cases (tasks {tasks}, handoffs {handoffs}, reports at the lighter level {light}, reports at the detailed level {detailed}), 0 differences, Rust yes, separate crate yes, manifest independent yes, no source reference yes",
        tasks + handoffs + light + detailed
    )
}

/// The run failed with exactly this line, and measured everything.
fn assert_fails_with(run: &Run, line: &str) {
    assert_eq!(run.code, 1, "{}", run.text());
    assert_eq!(run.fails(), [line], "{}", run.text());
    assert!(run.unmeasured().is_empty(), "{}", run.text());
    assert!(!run.passed(), "{}", run.text());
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

#[test]
fn the_count_of_the_cases_is_that_of_d3_and_d4() {
    let line = pass_line();
    assert!(
        line.starts_with("D5 passes: 281 cases (tasks 76, handoffs 52, reports at the lighter level 80, reports at the detailed level 73), 0 differences, "),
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
    ) + 1;
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!(
            "D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{}: {tail}",
            start + key_line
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
        "\n[dependencies]\nserde_json = \"1\"\naealp-check-like = \"0.1\"\nthe-aealp-check = \"0.1\"\naealp-second = { path = \"../aealp-check-data\" }\n\n[dev-dependencies]\n",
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
    let start = append(&manifest, &format!("\n{inheriting}")) + 1;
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
    ) + 1;
    let run = run_prebuilt(dir.path());
    assert_fails_with(
        &run,
        &format!(
            "D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/Cargo.toml:{}: {tail}",
            start + key_line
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

// The two programs must do the same on every case.

/// Puts `snippet` in the second program at the marker, so that it does something else for one case.
fn with_fault(snippet: &str) -> tempfile::TempDir {
    let dir = scratch();
    replace(
        &second_file(dir.path(), "src/main.rs"),
        FAULT,
        &format!("    {snippet}\n"),
    );
    dir
}

fn on_file(file: &str, level: Option<&str>, then: &str) -> String {
    let level = level.map_or(String::new(), |level| {
        format!("args.iter().any(|a| a == \"{level}\") && ")
    });
    format!("if {level}args.last().is_some_and(|f| f.ends_with(\"/{file}\")) {{ {then} }}")
}

const WRONG_LINE: &str = "println!(\"refused: missing X1 something\"); return ExitCode::from(1);";

#[test]
fn a_second_program_that_prints_a_wrong_line_on_a_case_of_a_fails_and_names_the_case() {
    let file = "examples/exchange-a/accepted/task-original.json";
    let dir = with_fault(&on_file(file, None, WRONG_LINE));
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
        None,
        "println!(\"accepted\"); return ExitCode::from(0);",
    ));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-c/refused/missing-task-id.json: expected exit 1 and output "refused: missing A2 task ID\n", the first program got exit 1 and output "refused: missing A2 task ID\n", the second program got exit 0 and output "accepted\n""#,
    );
}

#[test]
fn a_second_program_that_is_wrong_at_the_lighter_level_only_fails_and_names_the_level() {
    let file = "examples/exchange-b/accepted/report-detailed.json";
    let dir = with_fault(&on_file(file, Some("light"), WRONG_LINE));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-b/accepted/report-detailed.json at the light level: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 1 and output "refused: missing X1 something\n""#,
    );
}

#[test]
fn a_second_program_that_is_wrong_at_the_detailed_level_only_fails_and_names_the_level() {
    let file = "examples/exchange-b/accepted/report-detailed.json";
    let dir = with_fault(&on_file(file, Some("detailed"), WRONG_LINE));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-b/accepted/report-detailed.json at the detailed level: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 1 and output "refused: missing X1 something\n""#,
    );
}

#[test]
fn a_second_program_that_exits_1_where_the_case_expects_0_fails() {
    let file = "examples/exchange-a/accepted/task-derived.json";
    let dir = with_fault(&on_file(
        file,
        None,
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
    let dir = with_fault(&on_file(file, None, "eprintln!(\"noise\");"));
    let run = run_built(dir.path());
    assert_fails_with(
        &run,
        r#"D5 fails: case examples/exchange-a/accepted/task-derived.json: expected exit 0 and output "accepted\n", the first program got exit 0 and output "accepted\n", the second program got exit 0 and output "accepted\n" and error output "noise\n""#,
    );
}

#[test]
fn a_second_program_that_is_killed_by_a_signal_fails_and_says_it_has_no_exit_code() {
    let file = "examples/exchange-a/accepted/task-derived.json";
    let dir = with_fault(&on_file(file, None, "std::process::abort();"));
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
        None,
        WRONG_LINE,
    );
    let c = on_file(
        "examples/exchange-c/accepted/handoff-derived.json",
        None,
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
        "examples/exchange-b/light/refused/missing-method",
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
            "D5 fails: no refusal case for /method (B6 method) in exchange B at the light level",
        ],
        "{}",
        run.text()
    );
}

#[test]
fn an_accepted_report_that_is_not_json_fails_once_for_both_levels() {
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
        vec!["--level", "light"],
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
    let run = run_with(&repo(), None, &[]);
    assert_eq!(run.code, 0, "{}", run.text());
    assert_eq!(run.lines, [pass_line()], "{}", run.text());
    assert_eq!(run.stderr, "");
}

#[test]
fn the_second_crate_of_the_repository_depends_on_serde_json_and_regex_only() {
    // D5 reads the manifest for the first crate and the checks crate. This pin is the stricter
    // rule that the second crate holds no validator library, so that its reading of the schemas
    // is its own. A change to the list needs review.
    let manifest = read(&repo().join(SECOND).join("Cargo.toml"));
    let table = manifest
        .split("[dependencies]")
        .nth(1)
        .and_then(|rest| rest.split("\n[").next())
        .expect("the manifest has a [dependencies] table");
    let names: Vec<&str> = table
        .lines()
        .filter_map(|line| line.split('=').next())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    assert_eq!(names, ["serde_json", "regex"], "{manifest}");
    assert!(!manifest.contains("dev-dependencies"), "{manifest}");
    assert!(!manifest.contains("build-dependencies"), "{manifest}");
}
