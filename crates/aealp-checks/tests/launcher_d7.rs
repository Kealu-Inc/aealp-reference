//! The launcher `checks/d7` and its exit codes: 0 holds, 1 does not hold, 2 cannot measure. It is
//! the launcher of D4 (`launcher_d4.rs`) with the lines of D7 where the lines of D4 were.
//!
//! Every run gives the launcher `--root` of a scratch repository whose `checks/d3` to `checks/d6`
//! are stand-ins, so that no test starts a real check, and none starts the agent sessions of D6.
//! The launcher itself and its program are the ones of this repository. The tests that start the
//! launcher with the real `cargo` hold the lock of `launcher_support`, so that no launcher starts
//! a program while another builds it. The cases that need no build put a `cargo` of their own
//! first in the `PATH`: a script that prints what the case needs and exits with the status it
//! needs.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::process::{Command, Output};

mod common;
#[allow(dead_code)]
mod launcher_support;
use common::repo;
use launcher_support::run_building;

/// A scratch repository: `checks/d3` to `checks/d6` that pass, each with its own line.
fn scratch_checks() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("checks")).unwrap();
    for name in ["d3", "d4", "d5", "d6"] {
        write_check(
            dir.path(),
            name,
            &format!(
                "#!/bin/sh\necho \"{} passes: stand-in\"\n",
                name.to_uppercase()
            ),
        );
    }
    dir
}

fn write_check(root: &Path, name: &str, script: &str) {
    let path = root.join("checks").join(name);
    let _ = fs::remove_file(&path);
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// The launcher of this repository, run with the real `cargo` over the scratch repository `root`.
fn run_launcher(root: &Path, extra: &[&str]) -> Output {
    let mut command = Command::new(repo().join("checks/d7"));
    command.arg("--root").arg(root).args(extra);
    run_building(&mut command)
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
    let dir = scratch_checks();
    let output = run_launcher(dir.path(), &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D7 passes: d3 0, d4 0, d5 0, d6 0"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_1() {
    let dir = scratch_checks();
    write_check(
        dir.path(),
        "d5",
        "#!/bin/sh\necho \"D5 fails: planted\"\nexit 1\n",
    );
    let output = run_launcher(dir.path(), &[]);
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D7 fails: checks/d5 exited 1"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_2() {
    let dir = scratch_checks();
    write_check(dir.path(), "d3", "#!/bin/sh\nexit 2\n");
    let output = run_launcher(dir.path(), &[]);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: checks/d3 exited 2, which could not measure"),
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
fn the_launcher_passes_its_arguments_to_the_program() {
    let dir = scratch_checks();
    let output = run_launcher(dir.path(), &["--time-limit", "0"]);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output)
            .contains("unmeasured: --time-limit needs a whole number of seconds, 1 or more"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_finds_the_repository_from_the_path_that_started_it() {
    let dir = scratch_checks();
    let elsewhere = tempfile::tempdir().unwrap();
    let mut command = Command::new(repo().join("checks/d7"));
    command
        .current_dir(elsewhere.path())
        .arg("--root")
        .arg(dir.path());
    let output = run_building(&mut command);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D7 passes: "),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_refuses_a_symbolic_link_to_itself() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("d7");
    symlink(repo().join("checks/d7"), &link).unwrap();
    let output = Command::new(&link).output().unwrap();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(
        stdout(&output).trim_end(),
        "unmeasured: cannot find the directory of the launcher"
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
        symlink(found, bin.path().join(tool)).unwrap();
    }
    bin
}

/// The launcher run with the `PATH` of `bin` only.
fn with_path(bin: &Path) -> Output {
    Command::new(repo().join("checks/d7"))
        .env("PATH", bin)
        .output()
        .unwrap()
}

/// A `cargo` that runs the shell script `body`, in a directory of its own with the tools.
fn with_cargo(body: &str) -> Output {
    let bin = tools_dir();
    let cargo = bin.path().join("cargo");
    fs::write(&cargo, format!("#!/bin/sh\n{body}")).unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    with_path(bin.path())
}

#[test]
fn without_cargo_the_launcher_exits_2() {
    let bin = tools_dir();
    let output = with_path(bin.path());
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 127"),
        "{}{}",
        stdout(&output),
        stderr(&output)
    );
}

#[test]
fn a_status_and_a_verdict_line_that_agree_are_passed_on() {
    let output = with_cargo("echo \"D7 passes: stand-in\"\nexit 0\n");
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    let output = with_cargo("echo \"D7 fails: stand-in\"\nexit 1\n");
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    let output = with_cargo("echo \"unmeasured: stand-in\"\nexit 2\n");
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
}

#[test]
fn a_status_that_the_verdict_line_does_not_back_is_unmeasured() {
    let cases = [
        (
            "exit 0\n",
            "unmeasured: cargo exited 0 without a D7 verdict line",
        ),
        (
            "echo \"D6 passes: another check\"\nexit 0\n",
            "unmeasured: cargo exited 0 without a D7 verdict line",
        ),
        (
            "echo \"D7 passes: x\"\necho \"D7 fails: y\"\nexit 0\n",
            "unmeasured: cargo exited 0 with a verdict line that contradicts it",
        ),
        (
            "echo \"D7 passes: x\"\necho \"unmeasured: y\"\nexit 0\n",
            "unmeasured: cargo exited 0 with a verdict line that contradicts it",
        ),
        (
            "echo \"D7 passes: x\"\nexit 1\n",
            "unmeasured: cargo exited 1 without a D7 verdict line",
        ),
        ("exit 3\n", "unmeasured: cargo exited 3"),
        ("exit 101\n", "unmeasured: cargo exited 101"),
    ];
    for (body, last) in cases {
        let output = with_cargo(body);
        assert_eq!(
            code(&output),
            2,
            "{body}: {}{}",
            stdout(&output),
            stderr(&output)
        );
        assert_eq!(stdout(&output).lines().last().unwrap(), last, "{body}");
    }
}

#[test]
fn the_launcher_leaves_no_temporary_file_behind() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = scratch_checks();
    let mut command = Command::new(repo().join("checks/d7"));
    command
        .env("TMPDIR", tmp.path())
        .arg("--root")
        .arg(dir.path());
    let output = run_building(&mut command);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    let left: Vec<_> = fs::read_dir(tmp.path()).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
}
