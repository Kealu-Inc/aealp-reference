//! The launcher `checks/d7` and its exit codes: 0 holds, 1 does not hold, 2 cannot measure. It is
//! the launcher of D4 (`launcher_d4.rs`) with the lines of D7 where the lines of D4 were.
//!
//! Every run gives the launcher `--root` of a scratch repository whose `checks/d3` to `checks/d6`
//! are stand-ins, so that no test starts a real check, and none starts the agent sessions of D6.
//! The launcher itself and its program are the ones of this repository. The tests that start the
//! launcher with the real `cargo` hold a lock (`launcher_support`), so that no launcher of this
//! file starts a program while another builds it. The cases that need no build put a `cargo` of
//! their own first in the `PATH`: a script that prints what the case needs and exits with the
//! status it needs. Those cases run in every shell of the system that the other launcher tests use,
//! and the launcher is started in each way that finds the repository from the path that started it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use aealp_checks::d7::CHECKS;

mod common;
// The module is shared by eight test files, and each file uses part of it.
#[allow(dead_code)]
mod launcher_support;
use common::repo;
use launcher_support::run_building;

/// A scratch repository: `checks/d3` to `checks/d6` that pass, each with its own line.
fn scratch_checks() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("checks")).unwrap();
    for name in CHECKS {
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
fn a_relative_root_is_read_from_the_repository_that_holds_the_launcher() {
    // The launcher starts the program in the repository that holds it, so a relative `--root` is
    // read from there and not from the directory that the launcher was started in. The run starts
    // in the directory above the scratch repository, so the root is the name of a directory that
    // is in the working directory of the run, and the same root as an absolute path passes.
    let dir = scratch_checks();
    let parent = dir.path().parent().unwrap();
    let name = dir.path().file_name().unwrap();
    let mut relative = Command::new(repo().join("checks/d7"));
    relative.current_dir(parent).arg("--root").arg(name);
    let output = run_building(&mut relative);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cannot read checks/d3: "),
        "{}",
        stdout(&output)
    );
    let absolute = run_launcher(dir.path(), &[]);
    assert_eq!(
        code(&absolute),
        0,
        "{}{}",
        stdout(&absolute),
        stderr(&absolute)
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

/// The launcher run with the `PATH` of `bin` only and a `TMPDIR` of its own, which must be empty
/// when the launcher has ended.
fn with_path(bin: &Path) -> Output {
    let tmp = tempfile::tempdir().unwrap();
    let output = Command::new(repo().join("checks/d7"))
        .env("PATH", bin)
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    let left: Vec<_> = fs::read_dir(tmp.path()).unwrap().collect();
    assert!(left.is_empty(), "the launcher left {left:?} in TMPDIR");
    output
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
fn a_launcher_that_cannot_create_its_first_temporary_file_exits_2() {
    let bin = tools_dir();
    let cargo = bin.path().join("cargo");
    fs::write(&cargo, "#!/bin/sh\necho 'D7 passes: shim'\n").unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let missing = bin.path().join("no-such-directory");
    let output = Command::new(repo().join("checks/d7"))
        .env("PATH", bin.path())
        .env("TMPDIR", missing)
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(
        stdout(&output).trim_end(),
        "unmeasured: cannot create a temporary file"
    );
}

#[test]
fn a_launcher_that_cannot_create_its_second_temporary_file_exits_2_and_removes_the_first() {
    // The `mktemp` of this test makes the first file and fails at the second, which is the branch
    // that the first test cannot reach.
    let bin = tools_dir();
    let real = fs::read_link(bin.path().join("mktemp")).unwrap();
    fs::remove_file(bin.path().join("mktemp")).unwrap();
    let mktemp = bin.path().join("mktemp");
    fs::write(
        &mktemp,
        format!(
            "#!/bin/sh\nmark=\"$TMPDIR/mktemp-called\"\nif [ -e \"$mark\" ]; then exit 1; fi\n: > \"$mark\"\nexec {} \"$@\"\n",
            real.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&mktemp, fs::Permissions::from_mode(0o755)).unwrap();
    let cargo = bin.path().join("cargo");
    fs::write(&cargo, "#!/bin/sh\necho 'D7 passes: shim'\n").unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let output = Command::new(repo().join("checks/d7"))
        .env("PATH", bin.path())
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(
        stdout(&output).trim_end(),
        "unmeasured: cannot create a temporary file"
    );
    // Only the mark of this test is left: the first temporary file of the launcher is removed.
    let left: Vec<_> = fs::read_dir(tmp.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["mktemp-called"], "{left:?}");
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

// The launcher in every shell of the system, and the ways of finding the repository from the path
// that started it. Each case puts a `cargo` of its own first in the `PATH`, so no check is run.

/// A `cargo` that runs `body` as a shell script, in a directory of its own.
fn shim_cargo(body: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cargo");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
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
        .arg(repo().join("checks/d7"))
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
    use std::fmt::Write as _;

    body.lines()
        .filter_map(|line| line.strip_prefix("echo '")?.strip_suffix('\''))
        .fold(String::new(), |mut out, text| {
            writeln!(out, "{text}").unwrap();
            out
        })
}

#[test]
fn the_exit_code_follows_the_status_and_the_verdict_line_in_every_shell_and_under_errexit() {
    check_in_every_shell(&[
        ("echo 'D7 passes: shim'\nexit 0", 0, None),
        (
            "exit 0",
            2,
            Some("unmeasured: cargo exited 0 without a D7 verdict line"),
        ),
        ("echo 'D7 fails: shim'\nexit 1", 1, None),
        (
            "exit 1",
            2,
            Some("unmeasured: cargo exited 1 without a D7 verdict line"),
        ),
        ("echo 'unmeasured: shim'\nexit 2", 2, None),
        ("exit 2", 2, None),
        (
            "echo 'D7 passes: shim'\nexit 101",
            2,
            Some("unmeasured: cargo exited 101"),
        ),
        (
            "echo 'D7 fails: shim'\nexit 101",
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
            "echo 'D7 passes: shim'\necho 'D7 fails: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'D7 passes: shim'\necho 'unmeasured: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'unmeasured: shim'\necho 'D7 passes: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'D7 fails: shim'\necho 'D7 passes: shim'\nexit 0",
            2,
            contradiction,
        ),
        // Only a line that begins with the words is a verdict line.
        (
            "echo 'D7 passes: shim'\necho 'about D7 fails: shim'\necho ' unmeasured: shim'\nexit 0",
            0,
            None,
        ),
        // The status 1 is as it was: a `D7 fails:` line decides, and a `D7 passes:` line beside it
        // is not looked at.
        (
            "echo 'D7 fails: shim'\necho 'D7 passes: shim'\nexit 1",
            1,
            None,
        ),
        (
            "echo 'D7 fails: shim'\necho 'unmeasured: shim'\nexit 1",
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
        "#!/bin/sh\necho \"root: $(pwd -P)\"\necho 'D7 passes: shim'\n",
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
    /// As a program, by the path given: `./checks/d7`. The system runs the `#!` line.
    Program(&'a str),
    /// As the script of a shell of the system, in every mode whose shell the system has:
    /// `sh checks/d7`.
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
    let launcher = repo().join("checks/d7");
    let launcher = launcher.to_str().unwrap();
    assert_measures_the_repository(start(elsewhere.path(), How::Program(launcher), bin.path()));
    assert_measures_the_repository(start(elsewhere.path(), How::Script(launcher), bin.path()));
}

#[test]
fn the_launcher_measures_the_repository_whichever_way_it_is_started() {
    let bin = path_that_prints_the_root();
    let root = repo();
    for (cwd, how) in [
        (root.clone(), How::Program("./checks/d7")),
        (root.clone(), How::Script("checks/d7")),
        (root.clone(), How::Script("./checks/d7")),
        (root.join("checks"), How::Script("d7")),
        (root.join("checks"), How::Script("./d7")),
        (root.join("checks"), How::Program("./d7")),
        (root.join("crates"), How::Script("../checks/d7")),
        (root.join("crates"), How::Program("../checks/d7")),
        (
            root.join("crates/aealp-checks"),
            How::Script("../../checks/d7"),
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
    fs::copy(repo().join("checks/d7"), launcher_dir.join("d7")).unwrap();
    for (how, cwd) in [
        (How::Script("./d7"), launcher_dir.clone()),
        (How::Script("d7"), launcher_dir.clone()),
        (How::Script("./-a b/checks/d7"), tmp.path().to_owned()),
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
    let real = repo().join("checks/d7");
    let elsewhere = tmp.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    // A link named d7 in another directory, and one with another name.
    symlink(&real, elsewhere.join("d7")).unwrap();
    symlink(&real, elsewhere.join("link")).unwrap();
    // A link beside a launcher of its own, in the same directory, and one that goes to it.
    let own = tmp.path().join("own/checks");
    fs::create_dir_all(&own).unwrap();
    fs::copy(&real, own.join("d7")).unwrap();
    symlink("d7", own.join("link")).unwrap();
    symlink(&real, own.join("other")).unwrap();
    for (cwd, program, script) in [
        (tmp.path().to_owned(), "./elsewhere/d7", "elsewhere/d7"),
        (tmp.path().to_owned(), "./elsewhere/link", "elsewhere/link"),
        (elsewhere.clone(), "./d7", "d7"),
        (elsewhere.clone(), "./link", "link"),
        (own.clone(), "./link", "link"),
        (own.clone(), "./other", "other"),
    ] {
        assert_cannot_find_its_directory(start(&cwd, How::Program(program), bin.path()));
        assert_cannot_find_its_directory(start(&cwd, How::Script(script), bin.path()));
    }
    // The launcher is started by its absolute path, through a link.
    let link = elsewhere.join("d7");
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
        (How::Program("./linked/d7"), tmp.path().to_owned()),
        (How::Script("linked/d7"), tmp.path().to_owned()),
        (How::Script("d7"), tmp.path().join("linked")),
    ] {
        assert_measures_the_repository(start(&cwd, how, bin.path()));
    }
}

#[test]
fn a_launcher_in_a_directory_that_holds_no_d7_exits_2() {
    // A copy of the launcher under another name, in a directory without a file `d7`.
    let bin = path_that_prints_the_root();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("checks");
    fs::create_dir(&dir).unwrap();
    fs::copy(repo().join("checks/d7"), dir.join("launcher")).unwrap();
    assert_cannot_find_its_directory(start(&dir, How::Script("launcher"), bin.path()));
    assert_cannot_find_its_directory(start(&dir, How::Program("./launcher"), bin.path()));
    assert_cannot_find_its_directory(start(
        tmp.path(),
        How::Script("checks/launcher"),
        bin.path(),
    ));
    // A directory named d7 is not the launcher.
    fs::create_dir(dir.join("d7")).unwrap();
    assert_cannot_find_its_directory(start(&dir, How::Script("launcher"), bin.path()));
}
