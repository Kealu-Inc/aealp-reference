//! The launcher `checks/d5` and its exit codes: 0 holds, 1 does not hold, 2 cannot measure. This
//! is the test of the launcher of D4 (`launcher_d4.rs`) for the launcher of D5, with the lines of
//! D5 where the lines of D4 were, and the tests at the end that only D5 needs.
//!
//! The repository holds no second crate of its own for these tests to start: each test that needs
//! one runs in a scratch copy of the workspace that has a stand-in for it. The stand-in is a small
//! Rust package that starts the first program, the executable that the variable `AEALP_FIRST_BIN`
//! names, and passes its arguments, output and exit code through. The first program is a copy of the
//! checker that was built once and is not replaced afterwards.
//!
//! Each failing mode runs in a scratch copy of the workspace, never in the repository itself.
//! The scratch copies build into the target directory of this workspace, so that the registry
//! crates are not built again. `cargo build` replaces the file of a program under `target/` each time
//! it runs, and the file is gone for a moment: the tests that start the launcher with the real
//! `cargo` hold a lock (`launcher_support`), so that no launcher of this file starts a program
//! while another builds it. The cases that need no build put a `cargo` of their own first in the
//! `PATH`: a script that prints what the case needs and exits with the status it needs.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

mod common;
mod launcher_support;
mod second_stand_in;
use common::{copy_tree, repo};
use launcher_support::{first_program, run_building, target_dir};

const SECOND: &str = "crates/aealp-second-check";

/// A scratch copy of everything the launcher needs, without `target/` and `.git/`, and without a
/// second crate. The root manifest excludes the directory of the second crate, so cargo loads the
/// copy whether the directory is there or not, and the stand-in that a test puts there is a
/// workspace root of its own.
fn scratch_workspace() -> tempfile::TempDir {
    let dir = scratch_clone();
    // A second crate of the repository is not the stand-in, and a copy of it would be mixed with it.
    fs::remove_dir_all(dir.path().join(SECOND)).unwrap();
    dir
}

/// A scratch copy of the clone as it is, with its second crate.
fn scratch_clone() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(repo().join(file), dir.path().join(file)).unwrap();
    }
    for part in ["crates", "checks", "schemas", "examples"] {
        copy_tree(&repo().join(part), &dir.path().join(part));
    }
    let manifest = fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains(&format!("exclude = [\"{SECOND}\"]")),
        "the workspace does not exclude {SECOND}"
    );
    dir
}

/// A scratch copy that has the stand-in where the second crate of the repository stands.
fn scratch_with_second() -> tempfile::TempDir {
    let dir = scratch_workspace();
    second_stand_in::write(&dir.path().join(SECOND), "");
    dir
}

/// Starts the launcher of the copy `root` from the directory `cwd` with the real `cargo`, `args`
/// after it, and the first program for the stand-in.
fn run_launcher_with(root: &Path, cwd: &Path, args: &[&Path]) -> Output {
    let first = first_program("launcher-d5");
    run_building(
        Command::new(root.join("checks/d5"))
            .args(args)
            .current_dir(cwd)
            .env("CARGO_TARGET_DIR", target_dir())
            .env("AEALP_FIRST_BIN", first),
    )
}

fn run_launcher(root: &Path) -> Output {
    run_launcher_with(root, root, &[])
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output
        .status
        .code()
        .expect("the launcher ended by a signal")
}

#[test]
fn the_launcher_passes_on_a_status_of_0() {
    let dir = scratch_with_second();
    let output = run_launcher(dir.path());
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D5 passes: "),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_1() {
    let dir = scratch_with_second();
    let refused = dir.path().join("examples/exchange-b/refused");
    fs::remove_file(refused.join("missing-task-id.json")).unwrap();
    fs::remove_file(refused.join("missing-task-id.expect.json")).unwrap();
    let output = run_launcher(dir.path());
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output)
            .contains("D5 fails: no refusal case for /task_id (B1 task ID) in exchange B"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_2() {
    // The program reads the schemas when it runs, and `cargo` also builds them into it, from the
    // copy that holds the launcher. A launcher of a copy that lacks one of them stops at the
    // compile error with the status 101 of `cargo`, and not with the status of 2 of the program.
    // So the launcher is the one of a whole copy, and `--root` names the copy that lacks the schema.
    let built = scratch_with_second();
    let measured = scratch_with_second();
    fs::remove_file(
        measured
            .path()
            .join("schemas/exchange-b-report.schema.json"),
    )
    .unwrap();
    let output = run_launcher_with(
        built.path(),
        built.path(),
        &[Path::new("--root"), measured.path()],
    );
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cannot derive the required items of exchange B from its schema: cannot read "),
        "{}",
        stdout(&output)
    );
    assert!(
        !stdout(&output).contains("cargo exited"),
        "the program's own status of 2 is passed on as it is: {}",
        stdout(&output)
    );
}

#[test]
fn a_clone_that_has_lost_its_second_directory_fails_through_cargo() {
    // The second crate is outside the workspace, so cargo loads the clone without it and the
    // program d5 starts and says so.
    let dir = scratch_clone();
    fs::remove_dir_all(dir.path().join(SECOND)).unwrap();
    let output = run_launcher(dir.path());
    let out = stdout(&output);
    assert_eq!(code(&output), 1, "{out}{}", stderr(&output));
    assert_eq!(
        fails(&out),
        ["D5 fails: the second crate is missing: crates/aealp-second-check does not exist"],
        "{out}"
    );
    assert!(!out.contains("cargo exited"), "{out}");
}

/// The lines of `out` that begin with `D5 fails: `.
fn fails(out: &str) -> Vec<&str> {
    out.lines()
        .filter(|line| line.starts_with("D5 fails: "))
        .collect()
}

/// Breaks the stand-in of a copy with `plant`, starts the launcher with the real `cargo` and expects
/// exit 1, the program d5 to have started (no `cargo exited` line, no pass) and `lines` to be the
/// lines that begin with `D5 fails: `, or to hold that line when `exact` is false. It returns what
/// the launcher printed.
fn assert_plant_fails_with(plant: impl FnOnce(&Path), lines: &[&str], exact: bool) -> String {
    let dir = scratch_with_second();
    plant(&dir.path().join(SECOND));
    let output = run_launcher(dir.path());
    let out = stdout(&output);
    assert_eq!(code(&output), 1, "{out}{}", stderr(&output));
    if exact {
        assert_eq!(fails(&out), lines, "{out}");
    } else {
        let found = fails(&out);
        assert!(lines.iter().all(|line| found.contains(line)), "{out}");
    }
    assert!(!out.contains("cargo exited"), "{out}");
    assert!(!out.contains("D5 passes: "), "{out}");
    out
}

#[test]
fn a_second_crate_without_a_manifest_exits_1_through_cargo() {
    assert_plant_fails_with(
        |second| fs::remove_file(second.join("Cargo.toml")).unwrap(),
        &["D5 fails: the second program is not Rust: crates/aealp-second-check has no Cargo.toml"],
        true,
    );
}

#[test]
fn a_second_manifest_that_is_a_python_line_exits_1_through_cargo() {
    assert_plant_fails_with(
        |second| fs::write(second.join("Cargo.toml"), "print(\"not a manifest\")\n").unwrap(),
        &["D5 fails: the second program is not Rust: crates/aealp-second-check/Cargo.toml is not valid TOML: key with no value, expected `=` (line 1)"],
        true,
    );
}

#[test]
fn a_second_manifest_that_is_invalid_toml_exits_1_through_cargo() {
    assert_plant_fails_with(
        |second| fs::write(second.join("Cargo.toml"), "[package\nname = \n").unwrap(),
        &["D5 fails: the second program is not Rust: crates/aealp-second-check/Cargo.toml is not valid TOML: unclosed table, expected `]` (line 1)"],
        true,
    );
}

#[test]
fn a_second_package_named_like_the_first_exits_1_through_cargo() {
    // The binary keeps its name, so the build of the second program names no executable for the
    // package, which is the unmeasured line that follows the failure.
    let out = assert_plant_fails_with(
        |second| {
            let manifest = second.join("Cargo.toml");
            let text = fs::read_to_string(&manifest).unwrap();
            let old = "[package]\nname = \"aealp-second-stand-in\"";
            assert!(text.contains(old));
            fs::write(
                &manifest,
                text.replace(old, "[package]\nname = \"aealp-check\""),
            )
            .unwrap();
        },
        &["D5 fails: the second program is not a separate crate: crates/aealp-second-check/Cargo.toml:2: the package name aealp-check is the name of the package aealp-check of this repository"],
        true,
    );
    assert!(
        out.contains("unmeasured: cannot build the second program: cargo build named no executable for aealp-check"),
        "{out}"
    );
}

#[test]
fn a_second_directory_that_is_a_link_to_the_first_crate_exits_1_through_cargo() {
    let out = assert_plant_fails_with(
        |second| {
            fs::remove_dir_all(second).unwrap();
            symlink("aealp-check", second).unwrap();
        },
        &["D5 fails: the second program is not a separate crate: crates/aealp-second-check/Cargo.toml is the manifest of the first crate"],
        false,
    );
    // The link makes the second directory the first crate, so its own source names the first crate.
    // The line number is the first crate's, and moves with it, so the line is read by its ends.
    let found = fails(&out);
    assert_eq!(found.len(), 2, "{out}");
    assert!(
        found[0].ends_with("is the manifest of the first crate"),
        "{out}"
    );
    assert!(
        found[1].starts_with("D5 fails: the second program refers to the source of the first crate: crates/aealp-second-check/src/lib.rs:")
            && found[1].ends_with(": names aealp-check"),
        "{out}"
    );
    assert!(
        // What follows `exited 101: ` is what cargo prints, and it depends on the directories above the
        // clone, so only the text of this program is read.
        out.contains("unmeasured: cannot build the second program: cargo build exited 101: "),
        "{out}"
    );
}

/// The tools of the system that the launcher runs besides `cargo`. `dirname` is not one: the
/// launcher takes its directory from `$0`.
const TOOLS: [&str; 4] = ["mktemp", "cat", "rm", "grep"];

/// A directory that holds the tools the launcher needs, and nothing else, for use as a `PATH`.
fn tools_dir() -> tempfile::TempDir {
    let bin = tempfile::tempdir().unwrap();
    for tool in TOOLS {
        let found = ["/usr/bin", "/bin"]
            .into_iter()
            .map(|dir| Path::new(dir).join(tool))
            .find(|path| path.exists())
            .unwrap_or_else(|| panic!("this test needs {tool} in /usr/bin or /bin"));
        std::os::unix::fs::symlink(found, bin.path().join(tool)).unwrap();
    }
    bin
}

#[test]
fn without_cargo_the_launcher_exits_2() {
    let bin = tools_dir();
    let output = Command::new(repo().join("checks/d5"))
        .env("PATH", bin.path())
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 127"),
        "{}{}",
        stdout(&output),
        stderr(&output)
    );
}

/// Gives the copy its own package version, which is the `tag` of the test that makes the copy.
/// Cargo names build artifacts of workspace crates by their relative path and version, not by the
/// place of the workspace, so a copy with the same version could be taken as up to date because a
/// build of another copy is newer than its sources. A copy that must be compiled has to be
/// compiled, and two copies that differ in their sources need two versions, as the tests run at
/// the same time.
fn give_the_copy_its_own_version(dir: &Path, tag: &str) {
    let own = format!("0.1.0-launcher-test-{tag}");
    let own = own.as_str();
    let manifest = dir.join("Cargo.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(text.contains("version = \"0.1.0\""));
    fs::write(
        &manifest,
        text.replace("version = \"0.1.0\"", &format!("version = \"{own}\"")),
    )
    .unwrap();
    let lock = dir.join("Cargo.lock");
    let mut text = fs::read_to_string(&lock).unwrap();
    for name in ["aealp-check", "aealp-checks"] {
        let old = format!("name = \"{name}\"\nversion = \"0.1.0\"");
        assert!(text.contains(&old), "Cargo.lock has no {name} 0.1.0");
        text = text.replace(&old, &format!("name = \"{name}\"\nversion = \"{own}\""));
    }
    fs::write(&lock, text).unwrap();
}

/// A scratch copy whose check does not compile.
fn scratch_with_a_check_that_does_not_compile() -> tempfile::TempDir {
    let dir = scratch_workspace();
    give_the_copy_its_own_version(dir.path(), "compile-error");
    let source = dir.path().join("crates/aealp-checks/src/bin/d5.rs");
    let mut text = fs::read_to_string(&source).unwrap();
    text.push_str("\nfn broken() {\n    let _x: u32 = \"text\";\n}\n");
    fs::write(&source, text).unwrap();
    dir
}

fn assert_a_compile_error_is_unmeasured(output: &Output) {
    assert_eq!(code(output), 2, "{}{}", stdout(output), stderr(output));
    assert!(
        stderr(output).contains("E0308"),
        "the build failed for another reason: {}",
        stderr(output)
    );
    assert!(
        stdout(output).contains("unmeasured: cargo exited 101"),
        "{}",
        stdout(output)
    );
}

#[test]
fn a_compile_error_in_the_check_makes_the_launcher_exit_2() {
    let dir = scratch_with_a_check_that_does_not_compile();
    assert_a_compile_error_is_unmeasured(&run_launcher(dir.path()));
}

#[test]
fn a_compile_error_in_the_check_makes_the_launcher_exit_2_under_sh_e() {
    // With -e, a cargo that exits 101 must not end the launcher before it prints its line.
    let dir = scratch_with_a_check_that_does_not_compile();
    let output = run_building(
        Command::new("sh")
            .arg("-e")
            .arg(dir.path().join("checks/d5"))
            .env("CARGO_TARGET_DIR", target_dir()),
    );
    assert_a_compile_error_is_unmeasured(&output);
}

#[test]
fn the_launcher_runs_from_any_current_directory() {
    let dir = scratch_with_second();
    let output = run_launcher_with(dir.path(), &std::env::temp_dir(), &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D5 passes: "),
        "{}",
        stdout(&output)
    );
}

/// A `cargo` that runs `body` as a shell script, in a directory of its own.
fn shim_cargo(body: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cargo");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// Runs the launcher with `shim` first in the `PATH` and a `TMPDIR` of its own, and checks that
/// the launcher left nothing in that directory.
fn run_with_shim(shim: &tempfile::TempDir, args: &[&str]) -> Output {
    let tmp = tempfile::tempdir().unwrap();
    let path = format!(
        "{}:{}",
        shim.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let output = Command::new(repo().join("checks/d5"))
        .args(args)
        .env("PATH", path)
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    let left: Vec<_> = fs::read_dir(tmp.path()).unwrap().collect();
    assert!(left.is_empty(), "the launcher left {left:?} in TMPDIR");
    output
}

fn run_shim(body: &str) -> Output {
    run_with_shim(&shim_cargo(body), &[])
}

#[test]
fn a_toolchain_that_is_not_installed_makes_the_launcher_exit_2() {
    // rustup answers `cargo` with an error and the status 1, and the program never runs.
    let rustup = Command::new("rustup").arg("--version").output();
    assert!(
        rustup.is_ok_and(|output| output.status.success()),
        "this test needs cargo to be started through rustup, which reads RUSTUP_TOOLCHAIN"
    );
    let output = Command::new(repo().join("checks/d5"))
        .env("RUSTUP_TOOLCHAIN", "nonexistent-toolchain")
        .output()
        .unwrap();
    let (out, err) = (stdout(&output), stderr(&output));
    assert_eq!(code(&output), 2, "{out}{err}");
    assert!(
        err.contains("nonexistent-toolchain"),
        "the error of rustup is passed on: {err}"
    );
    assert!(
        out.contains("unmeasured: cargo exited 1 without a D5 verdict line"),
        "{out}"
    );
    assert!(
        !out.contains("D5 passes:") && !out.contains("D5 fails:"),
        "{out}"
    );
}

#[test]
fn a_cargo_that_prints_nothing_and_exits_1_makes_the_launcher_exit_2() {
    let output = run_shim("exit 1");
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 1 without a D5 verdict line"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_cargo_that_prints_nothing_and_exits_0_makes_the_launcher_exit_2() {
    let output = run_shim("exit 0");
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 0 without a D5 verdict line"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_d5_passes_line_with_the_status_0_makes_the_launcher_exit_0() {
    let output = run_shim("echo 2026-01-01T00:00:00Z\necho 'D5 passes: shim'\nexit 0");
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D5 passes: shim"),
        "{}",
        stdout(&output)
    );
    assert!(
        !stdout(&output).contains("unmeasured"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_d5_fails_line_with_the_status_1_makes_the_launcher_exit_1() {
    let output = run_shim("echo 'D5 fails: shim'\nexit 1");
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D5 fails: shim"),
        "{}",
        stdout(&output)
    );
    assert!(
        !stdout(&output).contains("unmeasured"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_verdict_line_that_does_not_match_the_status_is_not_a_verdict() {
    for (body, status) in [
        ("echo 'D5 passes: shim'\nexit 1", 1),
        ("echo 'D5 fails: shim'\nexit 0", 0),
        ("echo 'about D5 passes: shim'\nexit 0", 0),
        ("echo ' D5 fails: shim'\nexit 1", 1),
        ("echo 'D5 passes: shim' >&2\nexit 0", 0),
        ("echo 'D5 fails: shim' >&2\nexit 1", 1),
    ] {
        let output = run_shim(body);
        assert_eq!(
            code(&output),
            2,
            "{body}: {}{}",
            stdout(&output),
            stderr(&output)
        );
        assert!(
            stdout(&output).contains(&format!(
                "unmeasured: cargo exited {status} without a D5 verdict line"
            )),
            "{body}: {}",
            stdout(&output)
        );
    }
}

#[test]
fn the_status_2_is_passed_on_without_a_line_of_the_launcher() {
    let output = run_shim("echo 'unmeasured: shim'\nexit 2");
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(stdout(&output), "unmeasured: shim\n");
}

#[test]
fn any_other_status_is_unmeasured_whatever_cargo_printed() {
    for status in [3, 101, 127] {
        let output = run_shim(&format!(
            "echo 'D5 passes: shim'\necho 'D5 fails: shim'\nexit {status}"
        ));
        assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
        let out = stdout(&output);
        assert!(
            out.lines()
                .any(|line| line == format!("unmeasured: cargo exited {status}")),
            "{out}"
        );
    }
}

#[test]
fn the_launcher_prints_what_cargo_printed_to_the_streams_it_came_on() {
    let output = run_shim("echo 'to stdout'\necho 'to stderr' >&2\necho 'D5 fails: shim'\nexit 1");
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(stdout(&output), "to stdout\nD5 fails: shim\n");
    assert_eq!(stderr(&output), "to stderr\n");
}

#[test]
fn the_launcher_passes_its_arguments_to_the_program() {
    let shim = shim_cargo("for arg in \"$@\"; do echo \"arg: $arg\"; done\necho 'D5 passes: shim'");
    let output = run_with_shim(&shim, &["--root", "a b"]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("arg: --\narg: --root\narg: a b\n"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_launcher_that_cannot_create_a_temporary_file_exits_2() {
    let shim = shim_cargo("echo 'D5 passes: shim'");
    let path = format!(
        "{}:{}",
        shim.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let missing = shim.path().join("no-such-directory");
    let output = Command::new(repo().join("checks/d5"))
        .env("PATH", path)
        .env("TMPDIR", missing)
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cannot create a temporary file"),
        "{}",
        stdout(&output)
    );
}

/// A way to start the launcher: a shell of the system, the options it gets, and the environment
/// variables that make it stop at a command that fails.
struct Mode {
    shell: &'static str,
    options: &'static [&'static str],
    env: &'static [(&'static str, &'static str)],
}

const MODES: [Mode; 9] = [
    Mode {
        shell: "sh",
        options: &[],
        env: &[],
    },
    Mode {
        shell: "sh",
        options: &["-e"],
        env: &[],
    },
    Mode {
        shell: "dash",
        options: &[],
        env: &[],
    },
    Mode {
        shell: "dash",
        options: &["-e"],
        env: &[],
    },
    Mode {
        shell: "bash",
        options: &[],
        env: &[],
    },
    Mode {
        shell: "bash",
        options: &["-e"],
        env: &[],
    },
    Mode {
        shell: "bash",
        options: &[],
        env: &[("SHELLOPTS", "errexit")],
    },
    // zsh does not let a script set `status`.
    Mode {
        shell: "zsh",
        options: &[],
        env: &[],
    },
    Mode {
        shell: "zsh",
        options: &["-e"],
        env: &[],
    },
];

impl Mode {
    fn name(&self) -> String {
        let env: Vec<String> = self.env.iter().map(|(k, v)| format!("{k}={v} ")).collect();
        format!("{}{} {}", env.concat(), self.shell, self.options.join(" "))
            .trim_end()
            .to_owned()
    }
}

/// The path of the shell `name`, or `None` where the system has none.
fn find_shell(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let fixed = ["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from);
    std::env::split_paths(&path)
        .chain(fixed)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Runs the launcher as `mode` says, with `shim` first in the `PATH` and a `TMPDIR` of its own. It
/// returns what the launcher did and the names that it left in that directory.
fn run_in_mode(mode: &Mode, shell: &Path, shim: &tempfile::TempDir) -> (Output, Vec<String>) {
    let tmp = tempfile::tempdir().unwrap();
    let path = format!(
        "{}:{}",
        shim.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut command = Command::new(shell);
    command
        .args(mode.options)
        .arg(repo().join("checks/d5"))
        .env("PATH", path)
        .env("TMPDIR", tmp.path());
    for (key, value) in mode.env {
        command.env(key, value);
    }
    let output = command.output().unwrap();
    let left = fs::read_dir(tmp.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    (output, left)
}

/// What the launcher does with a `cargo` that runs `body`: the exit code, and the line it prints
/// after what cargo printed, if any. Cargo prints `to stderr` on standard error first.
type Mapping = (&'static str, i32, Option<&'static str>);

/// Runs every case in every mode whose shell the system has, and says which it skipped.
fn check_in_every_shell(cases: &[Mapping]) {
    let shells: Vec<(&Mode, Option<PathBuf>)> = MODES
        .iter()
        .map(|mode| (mode, find_shell(mode.shell)))
        .collect();
    for (mode, shell) in &shells {
        if shell.is_none() {
            println!("skipped {}: the system has no {}", mode.name(), mode.shell);
        }
    }
    let ran: Vec<String> = shells
        .iter()
        .filter(|(_, shell)| shell.is_some())
        .map(|(mode, _)| mode.name())
        .collect();
    assert!(
        ran.iter().any(|name| name == "sh"),
        "the system has no sh: {ran:?}"
    );
    println!("ran in: {ran:?}");
    let mut wrong = Vec::new();
    for (body, expected_code, line) in cases {
        // One `cargo` per case, used by every shell.
        let shim = shim_cargo(&format!("echo 'to stderr' >&2\n{body}"));
        let printed = shim_body_stdout(body);
        let expected = match line {
            Some(line) => format!("{printed}{line}\n"),
            None => printed,
        };
        for (mode, shell) in &shells {
            let Some(shell) = shell else {
                continue;
            };
            let (output, left) = run_in_mode(mode, shell, &shim);
            let (out, err) = (stdout(&output), stderr(&output));
            if code(&output) != *expected_code
                || err != "to stderr\n"
                || out != expected
                || !left.is_empty()
            {
                wrong.push(format!(
                    "{} with {body:?}: exit {} (expected {expected_code}), stdout {out:?} (expected {expected:?}), stderr {err:?}, left in TMPDIR {left:?}",
                    mode.name(),
                    code(&output)
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} runs went wrong:\n{}",
        wrong.len(),
        cases.len().saturating_mul(ran.len()),
        wrong.join("\n")
    );
}

/// What a shim body prints on standard output: its `echo 'text'` lines, in order.
fn shim_body_stdout(body: &str) -> String {
    body.lines()
        .filter_map(|line| line.strip_prefix("echo '")?.strip_suffix('\''))
        .flat_map(|text| [text, "\n"])
        .collect()
}

#[test]
fn the_exit_code_follows_the_status_and_the_verdict_line_in_every_shell_and_under_errexit() {
    check_in_every_shell(&[
        ("echo 'D5 passes: shim'\nexit 0", 0, None),
        (
            "exit 0",
            2,
            Some("unmeasured: cargo exited 0 without a D5 verdict line"),
        ),
        ("echo 'D5 fails: shim'\nexit 1", 1, None),
        (
            "exit 1",
            2,
            Some("unmeasured: cargo exited 1 without a D5 verdict line"),
        ),
        ("echo 'unmeasured: shim'\nexit 2", 2, None),
        ("exit 2", 2, None),
        (
            "echo 'D5 passes: shim'\nexit 101",
            2,
            Some("unmeasured: cargo exited 101"),
        ),
        (
            "echo 'D5 fails: shim'\nexit 101",
            2,
            Some("unmeasured: cargo exited 101"),
        ),
        ("exit 101", 2, Some("unmeasured: cargo exited 101")),
    ]);
}

#[test]
fn a_verdict_line_that_contradicts_the_status_0_is_unmeasured() {
    let contradiction = Some("unmeasured: cargo exited 0 with a verdict line that contradicts it");
    check_in_every_shell(&[
        (
            "echo 'D5 passes: shim'\necho 'D5 fails: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'D5 passes: shim'\necho 'unmeasured: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'unmeasured: shim'\necho 'D5 passes: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'D5 fails: shim'\necho 'D5 passes: shim'\nexit 0",
            2,
            contradiction,
        ),
        // Only a line that begins with the words is a verdict line.
        (
            "echo 'D5 passes: shim'\necho 'about D5 fails: shim'\necho ' unmeasured: shim'\nexit 0",
            0,
            None,
        ),
        // The status 1 is as it was: a `D5 fails:` line decides, and a `D5 passes:` line beside it
        // is not looked at.
        (
            "echo 'D5 fails: shim'\necho 'D5 passes: shim'\nexit 1",
            1,
            None,
        ),
        (
            "echo 'D5 fails: shim'\necho 'unmeasured: shim'\nexit 1",
            1,
            None,
        ),
    ]);
}

// Where the launcher finds the repository: in the path that started it, with no `dirname`.

/// A `PATH` directory with the tools of the launcher, no `dirname`, and a `cargo` that prints the
/// directory it was started in, with symbolic links resolved, and a pass line.
fn path_that_prints_the_root() -> tempfile::TempDir {
    let bin = tools_dir();
    let path = bin.path().join("cargo");
    fs::write(
        &path,
        "#!/bin/sh\necho \"root: $(pwd -P)\"\necho 'D5 passes: shim'\n",
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// The directory that `cargo` printed, if the launcher got as far as running it.
fn root_printed(output: &Output) -> Option<String> {
    stdout(output)
        .lines()
        .find_map(|line| line.strip_prefix("root: ").map(str::to_owned))
}

fn real_repo() -> String {
    repo().canonicalize().unwrap().to_str().unwrap().to_owned()
}

/// How a test starts the launcher.
#[derive(Clone, Copy)]
enum How<'a> {
    /// As a program, by the path given: `./checks/d5`. The system runs the `#!` line.
    Program(&'a str),
    /// As the script of a shell of the system, in every mode whose shell the system has:
    /// `sh checks/d5`.
    Script(&'a str),
}

/// Starts the launcher in `cwd` as `how` says, with `bin` as the whole of the `PATH`. It returns
/// the name of each start and what the launcher did, and checks that it left nothing in `TMPDIR`.
fn start(cwd: &Path, how: How, bin: &Path) -> Vec<(String, Output)> {
    let mut commands: Vec<(String, Command)> = Vec::new();
    match how {
        How::Program(program) => {
            let mut command = Command::new("/bin/sh");
            command.arg("-c").arg(format!("exec {program}"));
            commands.push((format!("{program} (as a program)"), command));
        }
        How::Script(script) => {
            for mode in &MODES {
                let Some(shell) = find_shell(mode.shell) else {
                    println!("skipped {}: the system has no {}", mode.name(), mode.shell);
                    continue;
                };
                let mut command = Command::new(shell);
                command.args(mode.options).arg(script);
                for (key, value) in mode.env {
                    command.env(key, value);
                }
                commands.push((format!("{} {script}", mode.name()), command));
            }
        }
    }
    commands
        .into_iter()
        .map(|(name, mut command)| {
            let tmp = tempfile::tempdir().unwrap();
            // zsh reads the `.zshenv` of the user, and one that puts the directory of the real
            // `cargo` in front of the `PATH` would hide the `cargo` of the test.
            let no_dotfiles = tempfile::tempdir().unwrap();
            let output = command
                .current_dir(cwd)
                .env("PATH", bin)
                .env("TMPDIR", tmp.path())
                .env("ZDOTDIR", no_dotfiles.path())
                .output()
                .unwrap();
            let left: Vec<_> = fs::read_dir(tmp.path()).unwrap().collect();
            assert!(
                left.is_empty(),
                "{name}: the launcher left {left:?} in TMPDIR"
            );
            (name, output)
        })
        .collect()
}

fn assert_measures_the_repository(starts: Vec<(String, Output)>) {
    assert!(!starts.is_empty());
    for (name, output) in starts {
        assert_eq!(
            code(&output),
            0,
            "{name}: {}{}",
            stdout(&output),
            stderr(&output)
        );
        assert_eq!(root_printed(&output), Some(real_repo()), "{name}");
    }
}

fn assert_cannot_find_its_directory(starts: Vec<(String, Output)>) {
    assert!(!starts.is_empty());
    for (name, output) in starts {
        assert_eq!(
            code(&output),
            2,
            "{name}: {}{}",
            stdout(&output),
            stderr(&output)
        );
        assert_eq!(
            stdout(&output),
            "unmeasured: cannot find the directory of the launcher\n",
            "{name}"
        );
    }
}

#[test]
fn without_dirname_the_launcher_measures_the_repository_it_is_in() {
    let bin = path_that_prints_the_root();
    // From a directory that is not in the repository, where a launcher that lost its own directory
    // would take the parent of the current directory for the repository.
    let elsewhere = tempfile::tempdir().unwrap();
    let launcher = repo().join("checks/d5");
    let launcher = launcher.to_str().unwrap();
    assert_measures_the_repository(start(elsewhere.path(), How::Program(launcher), bin.path()));
    assert_measures_the_repository(start(elsewhere.path(), How::Script(launcher), bin.path()));
}

#[test]
fn the_launcher_measures_the_repository_whichever_way_it_is_started() {
    let bin = path_that_prints_the_root();
    let root = repo();
    for (cwd, how) in [
        (root.clone(), How::Program("./checks/d5")),
        (root.clone(), How::Script("checks/d5")),
        (root.clone(), How::Script("./checks/d5")),
        (root.join("checks"), How::Script("d5")),
        (root.join("checks"), How::Script("./d5")),
        (root.join("checks"), How::Program("./d5")),
        (root.join("crates"), How::Script("../checks/d5")),
        (root.join("crates"), How::Program("../checks/d5")),
        (
            root.join("crates/aealp-checks"),
            How::Script("../../checks/d5"),
        ),
    ] {
        assert_measures_the_repository(start(&cwd, how, bin.path()));
    }
}

#[test]
fn a_launcher_in_a_directory_with_a_space_or_a_dash_is_found() {
    let bin = path_that_prints_the_root();
    let tmp = tempfile::tempdir().unwrap();
    let launcher_dir = tmp.path().join("-a b").join("checks");
    fs::create_dir_all(&launcher_dir).unwrap();
    fs::copy(repo().join("checks/d5"), launcher_dir.join("d5")).unwrap();
    for (how, cwd) in [
        (How::Script("./d5"), launcher_dir.clone()),
        (How::Script("d5"), launcher_dir.clone()),
        (How::Script("./-a b/checks/d5"), tmp.path().to_owned()),
    ] {
        for (name, output) in start(&cwd, how, bin.path()) {
            assert_eq!(
                code(&output),
                0,
                "{name}: {}{}",
                stdout(&output),
                stderr(&output)
            );
            let expected = tmp.path().join("-a b").canonicalize().unwrap();
            assert_eq!(
                root_printed(&output),
                Some(expected.to_str().unwrap().to_owned()),
                "{name}"
            );
        }
    }
}

#[test]
fn a_launcher_through_a_symbolic_link_to_it_exits_2_and_measures_nothing() {
    let bin = path_that_prints_the_root();
    let tmp = tempfile::tempdir().unwrap();
    let real = repo().join("checks/d5");
    let elsewhere = tmp.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    // A link named d5 in another directory, and one with another name.
    symlink(&real, elsewhere.join("d5")).unwrap();
    symlink(&real, elsewhere.join("link")).unwrap();
    // A link beside a launcher of its own, in the same directory, and one that goes to it.
    let own = tmp.path().join("own/checks");
    fs::create_dir_all(&own).unwrap();
    fs::copy(&real, own.join("d5")).unwrap();
    symlink("d5", own.join("link")).unwrap();
    symlink(&real, own.join("other")).unwrap();
    for (cwd, program, script) in [
        (tmp.path().to_owned(), "./elsewhere/d5", "elsewhere/d5"),
        (tmp.path().to_owned(), "./elsewhere/link", "elsewhere/link"),
        (elsewhere.clone(), "./d5", "d5"),
        (elsewhere.clone(), "./link", "link"),
        (own.clone(), "./link", "link"),
        (own.clone(), "./other", "other"),
    ] {
        assert_cannot_find_its_directory(start(&cwd, How::Program(program), bin.path()));
        assert_cannot_find_its_directory(start(&cwd, How::Script(script), bin.path()));
    }
    // The launcher is started by its absolute path, through a link.
    let link = elsewhere.join("d5");
    assert_cannot_find_its_directory(start(
        tmp.path(),
        How::Script(link.to_str().unwrap()),
        bin.path(),
    ));
}

#[test]
fn a_launcher_through_a_symbolic_link_to_its_directory_measures_the_real_repository() {
    let bin = path_that_prints_the_root();
    let tmp = tempfile::tempdir().unwrap();
    symlink(repo().join("checks"), tmp.path().join("linked")).unwrap();
    // The repository is the one that holds the real directory, and not the directory that holds
    // the link.
    for (how, cwd) in [
        (How::Program("./linked/d5"), tmp.path().to_owned()),
        (How::Script("linked/d5"), tmp.path().to_owned()),
        (How::Script("d5"), tmp.path().join("linked")),
    ] {
        assert_measures_the_repository(start(&cwd, how, bin.path()));
    }
}

#[test]
fn a_launcher_in_a_directory_that_holds_no_d5_exits_2() {
    // A copy of the launcher under another name, in a directory without a file `d5`.
    let bin = path_that_prints_the_root();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("checks");
    fs::create_dir(&dir).unwrap();
    fs::copy(repo().join("checks/d5"), dir.join("launcher")).unwrap();
    assert_cannot_find_its_directory(start(&dir, How::Script("launcher"), bin.path()));
    assert_cannot_find_its_directory(start(&dir, How::Program("./launcher"), bin.path()));
    assert_cannot_find_its_directory(start(
        tmp.path(),
        How::Script("checks/launcher"),
        bin.path(),
    ));
    // A directory named d5 is not the launcher.
    fs::create_dir(dir.join("d5")).unwrap();
    assert_cannot_find_its_directory(start(&dir, How::Script("launcher"), bin.path()));
}

// What only D5 needs: the launcher starts a second program that it builds in the clone that holds
// it, and a checker that it builds there too.

#[test]
fn a_clone_without_a_second_crate_exits_1_and_says_that_it_is_missing() {
    let dir = scratch_workspace();
    let output = run_launcher(dir.path());
    let out = stdout(&output);
    assert_eq!(code(&output), 1, "{out}{}", stderr(&output));
    assert!(
        out.lines().any(|line| line
            == "D5 fails: the second crate is missing: crates/aealp-second-check does not exist"),
        "{out}"
    );
    assert!(!out.contains("D5 passes:"), "{out}");
}

#[test]
fn a_path_dependency_on_the_first_crate_planted_in_the_second_manifest_exits_1_and_names_it() {
    let dir = scratch_with_second();
    let manifest = dir.path().join(SECOND).join("Cargo.toml");
    let before = fs::read_to_string(&manifest).unwrap();
    let planted =
        format!("{before}\n[dependencies]\naealp-check = {{ path = \"../aealp-check\" }}\n");
    fs::write(&manifest, planted).unwrap();
    let line = before.matches('\n').count() + 3;
    let output = run_launcher(dir.path());
    let out = stdout(&output);
    assert_eq!(code(&output), 1, "{out}{}", stderr(&output));
    assert!(
        out.lines().any(|found| found
            == format!("D5 fails: the second manifest depends on the first crate: crates/aealp-second-check/Cargo.toml:{line}: [dependencies] key aealp-check names the package aealp-check")),
        "{out}"
    );
    assert!(!out.contains("D5 passes:"), "{out}");
}

/// A scratch copy whose command line checker does not compile. The library that D5 and the checker
/// share compiles, so the program of D5 runs, builds the second program and has to build the checker
/// itself.
fn scratch_with_a_checker_that_does_not_compile() -> tempfile::TempDir {
    let dir = scratch_with_second();
    give_the_copy_its_own_version(dir.path(), "checker-compile-error");
    let source = dir.path().join("crates/aealp-check/src/main.rs");
    let mut text = fs::read_to_string(&source).unwrap();
    text.push_str("\nfn broken() {\n    let _x: u32 = \"text\";\n}\n");
    fs::write(&source, text).unwrap();
    dir
}

#[test]
fn a_clone_whose_checker_does_not_compile_is_unmeasured_through_its_own_launcher() {
    // The checker that D5 starts is the one of the clone that holds the launcher.
    let dir = scratch_with_a_checker_that_does_not_compile();
    let output = run_launcher(dir.path());
    let out = stdout(&output);
    assert_eq!(code(&output), 2, "{out}{}", stderr(&output));
    assert!(
        out.contains("unmeasured: cannot build the checker: cargo build exited 101"),
        "{out}"
    );
    assert!(
        !out.contains("D5 passes:") && !out.contains("D5 fails:"),
        "{out}"
    );
    assert!(
        !out.contains("cargo exited"),
        "the status of the program of D5 is its own, 2: {out}"
    );
}

/// A scratch copy whose second program does not compile. The copy has a version of its own, as
/// `give_the_copy_its_own_version` says of the copies of the workspace: cargo names the artifacts of
/// the stand-in of every copy alike, and would take this copy as built because the build of another
/// copy is newer than its sources.
fn scratch_with_a_second_program_that_does_not_compile() -> tempfile::TempDir {
    let dir = scratch_with_second();
    let manifest = dir.path().join(SECOND).join("Cargo.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(text.contains("version = \"0.1.0\""));
    fs::write(
        &manifest,
        text.replace(
            "version = \"0.1.0\"",
            "version = \"0.1.0-launcher-test-second-compile-error\"",
        ),
    )
    .unwrap();
    let source = dir.path().join(SECOND).join("src/main.rs");
    let mut text = fs::read_to_string(&source).unwrap();
    text.push_str("\nfn broken() {\n    let _x: u32 = \"text\";\n}\n");
    fs::write(&source, text).unwrap();
    dir
}

#[test]
fn a_clone_whose_second_program_does_not_compile_is_unmeasured() {
    let dir = scratch_with_a_second_program_that_does_not_compile();
    let output = run_launcher(dir.path());
    let out = stdout(&output);
    assert_eq!(code(&output), 2, "{out}{}", stderr(&output));
    assert!(
        out.contains("unmeasured: cannot build the second program: cargo build exited 101"),
        "{out}"
    );
    assert!(
        !out.contains("D5 passes:") && !out.contains("D5 fails:"),
        "{out}"
    );
}

/// A program in a directory of its own that prints `accepted` and exits 0 whatever it is given.
fn accepting_stub() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let stub = dir.path().join("stub");
    fs::write(&stub, "#!/bin/sh\necho accepted\n").unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    (dir, stub)
}

#[test]
fn a_launcher_given_a_checker_that_prints_accepted_for_everything_exits_1() {
    let dir = scratch_with_second();
    let (_stub_dir, stub) = accepting_stub();
    let output = run_launcher_with(dir.path(), dir.path(), &[Path::new("--bin"), &stub]);
    let out = stdout(&output);
    assert_eq!(code(&output), 1, "{out}{}", stderr(&output));
    assert!(
        out.contains(
            "D5 fails: case examples/exchange-b/refused/missing-task-id.json: expected exit 1"
        ),
        "{out}"
    );
    assert!(!out.contains("D5 passes:"), "{out}");
}

#[test]
fn a_launcher_given_a_second_program_that_prints_accepted_for_everything_exits_1() {
    let dir = scratch_with_second();
    let (_stub_dir, stub) = accepting_stub();
    let output = run_launcher_with(dir.path(), dir.path(), &[Path::new("--second-bin"), &stub]);
    let out = stdout(&output);
    assert_eq!(code(&output), 1, "{out}{}", stderr(&output));
    assert!(
        out.contains(
            "D5 fails: case examples/exchange-b/refused/missing-task-id.json: expected exit 1"
        ),
        "{out}"
    );
    assert!(!out.contains("D5 passes:"), "{out}");
}

#[test]
fn a_launcher_of_another_clone_measures_that_clone_and_not_the_one_that_starts_it() {
    // The launcher of the copy is started from the repository that holds this test, as a program.
    let dir = scratch_with_second();
    let refused = dir.path().join("examples/exchange-b/refused");
    fs::remove_file(refused.join("missing-record-id.json")).unwrap();
    fs::remove_file(refused.join("missing-record-id.expect.json")).unwrap();
    let output = run_launcher_with(dir.path(), &repo(), &[]);
    let out = stdout(&output);
    assert_eq!(code(&output), 1, "{out}{}", stderr(&output));
    assert!(
        out.contains("D5 fails: no refusal case for /record_id (B1 record ID) in exchange B"),
        "{out}"
    );
    // The launcher of this repository, started from inside the copy, measures this repository.
    let output = run_launcher_with(&repo(), dir.path(), &[]);
    let out = stdout(&output);
    assert!(
        !out.contains("/record_id"),
        "the launcher measured the copy that it was started in: {out}"
    );
}

#[test]
fn the_launcher_prints_the_pass_line_with_the_four_readings_and_exits_0() {
    let dir = scratch_with_second();
    let output = run_launcher(dir.path());
    let out = stdout(&output);
    assert_eq!(code(&output), 0, "{out}{}", stderr(&output));
    let line = out
        .lines()
        .find(|line| line.starts_with("D5 passes: "))
        .expect("a pass line");
    assert!(
        line.starts_with(
            "D5 passes: 298 cases (tasks 88, handoffs 67, reports 84, acknowledgements 59), 0 differences, "
        ),
        "{line}"
    );
    assert!(
        line.ends_with(
            ", Rust yes, separate crate yes, manifest independent yes, no source reference yes"
        ),
        "{line}"
    );
    assert_eq!(out.lines().count(), 2, "{out}");
}

#[test]
fn the_launcher_passes_the_options_of_the_second_program_to_the_program() {
    let shim = shim_cargo("for arg in \"$@\"; do echo \"arg: $arg\"; done\necho 'D5 passes: shim'");
    let output = run_with_shim(
        &shim,
        &["--second", "a b", "--second-bin", "c", "--bin", "d"],
    );
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains(
            "arg: --\narg: --second\narg: a b\narg: --second-bin\narg: c\narg: --bin\narg: d\n"
        ),
        "{}",
        stdout(&output)
    );
}
