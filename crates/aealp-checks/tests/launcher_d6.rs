//! The launcher `checks/d6` and its exit codes: 0 holds, 1 does not hold, 2 cannot measure. This
//! is the test of the launcher of D5 (`launcher_d5.rs`) for the launcher of D6, with the lines of
//! D6 where the lines of D5 were, and the tests at the end that only D6 needs.
//!
//! The program that the launcher starts needs a `claude`, and these tests give it a stand-in with
//! `--claude`: a script that answers `auth status` and writes a task to the folder of a trial, as
//! the stand-in of `d6_trials.rs` does, with fewer faults. The program starts the real `install.sh`
//! and builds the checker, so the cases that start it run in a copy of the clone. The copies build
//! into the target directory of this workspace, so that the registry crates are not built again.
//! `cargo build` replaces the file of a program under `target/` each time it runs, and the file is
//! gone for a moment: the tests that start the launcher with the real `cargo` hold a lock
//! (`launcher_support`), so that no launcher of this file starts a program while another builds it,
//! and the tests that read the launcher and not the build give the program a copy of the checker
//! that no build replaces. The cases that need no build put a `cargo` of their own first in the
//! `PATH`: a script that prints what the case needs and exits with the status it needs.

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
use std::sync::OnceLock;

mod common;
mod launcher_support;
use common::{copy_tree, repo, toolchain};
use launcher_support::{first_program, run_building, target_dir};

/// Copies the clone, without `target/` and `.git/`, to `dir`: everything that the program needs to
/// install the skill, build the checker and read the prompts.
fn copy_clone(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    for file in ["Cargo.toml", "Cargo.lock", "install.sh"] {
        fs::copy(repo().join(file), dir.join(file)).unwrap();
    }
    for part in ["crates", "checks", "schemas", "examples", "skill", "trials"] {
        copy_tree(&repo().join(part), &dir.join(part));
    }
}

/// A scratch copy of the clone, for a test that changes it.
fn scratch_workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy_clone(dir.path());
    dir
}

/// A copy of the clone that the tests which change nothing share, and so build once. It stands in
/// the scratch area of the tests, and is made again by each run of the tests.
fn shared_clone() -> PathBuf {
    static CLONE: OnceLock<PathBuf> = OnceLock::new();
    CLONE
        .get_or_init(|| {
            let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("launcher-d6-clone");
            let _ = fs::remove_dir_all(&dir);
            copy_clone(&dir);
            dir
        })
        .clone()
}

/// A `claude` that a test starts the program with: it answers `auth status`, and writes the accepted
/// task of exchange A in a folder that holds the skill and a refused one in a folder that does not.
/// `LAUNCHER_LOGGED_OUT` makes it say that there is no login, `LAUNCHER_REFUSE` that the folder
/// with the skill gets the refused task, and `LAUNCHER_ACCEPT_ALL` that the folder without it gets
/// the accepted one.
const STAND_IN: &str = r#"#!/bin/sh
if [ "$1" = auth ]; then
    if [ -n "${LAUNCHER_LOGGED_OUT:-}" ]; then echo '{"loggedIn": false}'; else echo '{"loggedIn": true}'; fi
    exit 0
fi
if [ -f .claude/skills/aealp/SKILL.md ]; then
    if [ -n "${LAUNCHER_REFUSE:-}" ]; then src=@REFUSED@; else src=@ACCEPTED@; fi
else
    if [ -n "${LAUNCHER_ACCEPT_ALL:-}" ]; then src=@ACCEPTED@; else src=@REFUSED@; fi
fi
cp "$src" task.json
echo '{"is_error": false, "result": "done"}'
"#;

/// The stand-in in a directory of its own.
fn stand_in() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let script = STAND_IN
        .replace(
            "@ACCEPTED@",
            repo()
                .join("examples/exchange-a/accepted/task-original.json")
                .to_str()
                .unwrap(),
        )
        .replace(
            "@REFUSED@",
            repo()
                .join("examples/exchange-a/refused/missing-task-id.json")
                .to_str()
                .unwrap(),
        );
    let path = dir.path().join("claude");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    (dir, path)
}

/// Starts the launcher of the copy `root` from the directory `cwd` with the real `cargo`, and `args`
/// after it, with the environment variables `env`. The program runs under a `HOME` of its own, which
/// is empty: the `HOME` of the machine can hold a copy of the skill that `install.sh` wrote, and the
/// program stops on it. The toolchain stays where the machine has it.
fn run_launcher_in(root: &Path, cwd: &Path, args: &[&Path], env: &[(&str, &str)]) -> Output {
    let home = tempfile::tempdir().unwrap();
    let mut command = Command::new(root.join("checks/d6"));
    command
        .args(args)
        .current_dir(cwd)
        .env("HOME", home.path())
        .env("CARGO_HOME", toolchain("CARGO_HOME", ".cargo"))
        .env("RUSTUP_HOME", toolchain("RUSTUP_HOME", ".rustup"))
        .env("CARGO_TARGET_DIR", target_dir());
    for (name, value) in env {
        command.env(name, value);
    }
    run_building(&mut command)
}

/// The arguments that name a `claude` that does not exist. A test that starts the real program, and
/// relies on the build to fail, gives them, so that a build that goes through cannot start the real
/// `claude`.
fn without_claude() -> [&'static Path; 2] {
    [Path::new("--claude"), Path::new("/nonexistent")]
}

/// Starts the launcher of `root` with the stand-in `claude` and the copy of the checker that no build
/// replaces, so that the program does not build the checker.
fn run_launcher_with_claude(
    root: &Path,
    cwd: &Path,
    claude: &Path,
    env: &[(&str, &str)],
) -> Output {
    let checker = first_program("launcher-d6");
    run_launcher_in(
        root,
        cwd,
        &[
            Path::new("--claude"),
            claude,
            Path::new("--checker"),
            &checker,
        ],
        env,
    )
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
    let (_dir, claude) = stand_in();
    let clone = shared_clone();
    let output = run_launcher_with_claude(&clone, &clone, &claude, &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D6 passes: "),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_1() {
    let (_dir, claude) = stand_in();
    let clone = shared_clone();
    let output = run_launcher_with_claude(&clone, &clone, &claude, &[("LAUNCHER_REFUSE", "1")]);
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D6 fails: with the skill 0 of 3 accepted"),
        "{}",
        stdout(&output)
    );
    assert!(
        !stdout(&output).contains("D6 passes: "),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_2() {
    let (_dir, claude) = stand_in();
    let clone = shared_clone();
    let output = run_launcher_with_claude(&clone, &clone, &claude, &[("LAUNCHER_LOGGED_OUT", "1")]);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: not logged in"),
        "{}",
        stdout(&output)
    );
    assert!(
        !stdout(&output).contains("cargo exited"),
        "the program's own status of 2 is passed on as it is: {}",
        stdout(&output)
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
    let output = Command::new(repo().join("checks/d6"))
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
    let source = dir.path().join("crates/aealp-checks/src/bin/d6.rs");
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
    assert_a_compile_error_is_unmeasured(&run_launcher_in(
        dir.path(),
        dir.path(),
        &without_claude(),
        &[],
    ));
}

#[test]
fn a_compile_error_in_the_check_makes_the_launcher_exit_2_under_sh_e() {
    // With -e, a cargo that exits 101 must not end the launcher before it prints its line.
    let dir = scratch_with_a_check_that_does_not_compile();
    let output = run_building(
        Command::new("sh")
            .arg("-e")
            .arg(dir.path().join("checks/d6"))
            .args(without_claude())
            .env("CARGO_TARGET_DIR", target_dir()),
    );
    assert_a_compile_error_is_unmeasured(&output);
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
    let output = Command::new(repo().join("checks/d6"))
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
    let output = Command::new(repo().join("checks/d6"))
        .args(without_claude())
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
        out.contains("unmeasured: cargo exited 1 without a D6 verdict line"),
        "{out}"
    );
    assert!(
        !out.contains("D6 passes:") && !out.contains("D6 fails:"),
        "{out}"
    );
}

#[test]
fn a_cargo_that_prints_nothing_and_exits_1_makes_the_launcher_exit_2() {
    let output = run_shim("exit 1");
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 1 without a D6 verdict line"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_cargo_that_prints_nothing_and_exits_0_makes_the_launcher_exit_2() {
    let output = run_shim("exit 0");
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 0 without a D6 verdict line"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_d6_passes_line_with_the_status_0_makes_the_launcher_exit_0() {
    let output = run_shim("echo 2026-01-01T00:00:00Z\necho 'D6 passes: shim'\nexit 0");
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D6 passes: shim"),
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
fn a_d6_fails_line_with_the_status_1_makes_the_launcher_exit_1() {
    let output = run_shim("echo 'D6 fails: shim'\nexit 1");
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D6 fails: shim"),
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
        ("echo 'D6 passes: shim'\nexit 1", 1),
        ("echo 'D6 fails: shim'\nexit 0", 0),
        ("echo 'about D6 passes: shim'\nexit 0", 0),
        ("echo ' D6 fails: shim'\nexit 1", 1),
        ("echo 'D6 passes: shim' >&2\nexit 0", 0),
        ("echo 'D6 fails: shim' >&2\nexit 1", 1),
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
                "unmeasured: cargo exited {status} without a D6 verdict line"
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
            "echo 'D6 passes: shim'\necho 'D6 fails: shim'\nexit {status}"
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
    let output = run_shim("echo 'to stdout'\necho 'to stderr' >&2\necho 'D6 fails: shim'\nexit 1");
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(stdout(&output), "to stdout\nD6 fails: shim\n");
    assert_eq!(stderr(&output), "to stderr\n");
}

#[test]
fn the_launcher_passes_its_arguments_to_the_program() {
    let shim = shim_cargo("for arg in \"$@\"; do echo \"arg: $arg\"; done\necho 'D6 passes: shim'");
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
    let shim = shim_cargo("echo 'D6 passes: shim'");
    let path = format!(
        "{}:{}",
        shim.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let missing = shim.path().join("no-such-directory");
    let output = Command::new(repo().join("checks/d6"))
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
        .arg(repo().join("checks/d6"))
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
        ("echo 'D6 passes: shim'\nexit 0", 0, None),
        (
            "exit 0",
            2,
            Some("unmeasured: cargo exited 0 without a D6 verdict line"),
        ),
        ("echo 'D6 fails: shim'\nexit 1", 1, None),
        (
            "exit 1",
            2,
            Some("unmeasured: cargo exited 1 without a D6 verdict line"),
        ),
        ("echo 'unmeasured: shim'\nexit 2", 2, None),
        ("exit 2", 2, None),
        (
            "echo 'D6 passes: shim'\nexit 101",
            2,
            Some("unmeasured: cargo exited 101"),
        ),
        (
            "echo 'D6 fails: shim'\nexit 101",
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
            "echo 'D6 passes: shim'\necho 'D6 fails: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'D6 passes: shim'\necho 'unmeasured: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'unmeasured: shim'\necho 'D6 passes: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'D6 fails: shim'\necho 'D6 passes: shim'\nexit 0",
            2,
            contradiction,
        ),
        // Only a line that begins with the words is a verdict line.
        (
            "echo 'D6 passes: shim'\necho 'about D6 fails: shim'\necho ' unmeasured: shim'\nexit 0",
            0,
            None,
        ),
        // The status 1 is as it was: a `D6 fails:` line decides, and a `D6 passes:` line beside it
        // is not looked at.
        (
            "echo 'D6 fails: shim'\necho 'D6 passes: shim'\nexit 1",
            1,
            None,
        ),
        (
            "echo 'D6 fails: shim'\necho 'unmeasured: shim'\nexit 1",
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
        "#!/bin/sh\necho \"root: $(pwd -P)\"\necho 'D6 passes: shim'\n",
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
    /// As a program, by the path given: `./checks/d6`. The system runs the `#!` line.
    Program(&'a str),
    /// As the script of a shell of the system, in every mode whose shell the system has:
    /// `sh checks/d6`.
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
    let launcher = repo().join("checks/d6");
    let launcher = launcher.to_str().unwrap();
    assert_measures_the_repository(start(elsewhere.path(), How::Program(launcher), bin.path()));
    assert_measures_the_repository(start(elsewhere.path(), How::Script(launcher), bin.path()));
}

#[test]
fn the_launcher_measures_the_repository_whichever_way_it_is_started() {
    let bin = path_that_prints_the_root();
    let root = repo();
    for (cwd, how) in [
        (root.clone(), How::Program("./checks/d6")),
        (root.clone(), How::Script("checks/d6")),
        (root.clone(), How::Script("./checks/d6")),
        (root.join("checks"), How::Script("d6")),
        (root.join("checks"), How::Script("./d6")),
        (root.join("checks"), How::Program("./d6")),
        (root.join("crates"), How::Script("../checks/d6")),
        (root.join("crates"), How::Program("../checks/d6")),
        (
            root.join("crates/aealp-checks"),
            How::Script("../../checks/d6"),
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
    fs::copy(repo().join("checks/d6"), launcher_dir.join("d6")).unwrap();
    for (how, cwd) in [
        (How::Script("./d6"), launcher_dir.clone()),
        (How::Script("d6"), launcher_dir.clone()),
        (How::Script("./-a b/checks/d6"), tmp.path().to_owned()),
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
    let real = repo().join("checks/d6");
    let elsewhere = tmp.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    // A link named d6 in another directory, and one with another name.
    symlink(&real, elsewhere.join("d6")).unwrap();
    symlink(&real, elsewhere.join("link")).unwrap();
    // A link beside a launcher of its own, in the same directory, and one that goes to it.
    let own = tmp.path().join("own/checks");
    fs::create_dir_all(&own).unwrap();
    fs::copy(&real, own.join("d6")).unwrap();
    symlink("d6", own.join("link")).unwrap();
    symlink(&real, own.join("other")).unwrap();
    for (cwd, program, script) in [
        (tmp.path().to_owned(), "./elsewhere/d6", "elsewhere/d6"),
        (tmp.path().to_owned(), "./elsewhere/link", "elsewhere/link"),
        (elsewhere.clone(), "./d6", "d6"),
        (elsewhere.clone(), "./link", "link"),
        (own.clone(), "./link", "link"),
        (own.clone(), "./other", "other"),
    ] {
        assert_cannot_find_its_directory(start(&cwd, How::Program(program), bin.path()));
        assert_cannot_find_its_directory(start(&cwd, How::Script(script), bin.path()));
    }
    // The launcher is started by its absolute path, through a link.
    let link = elsewhere.join("d6");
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
        (How::Program("./linked/d6"), tmp.path().to_owned()),
        (How::Script("linked/d6"), tmp.path().to_owned()),
        (How::Script("d6"), tmp.path().join("linked")),
    ] {
        assert_measures_the_repository(start(&cwd, how, bin.path()));
    }
}

#[test]
fn a_launcher_in_a_directory_that_holds_no_d6_exits_2() {
    // A copy of the launcher under another name, in a directory without a file `d6`.
    let bin = path_that_prints_the_root();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("checks");
    fs::create_dir(&dir).unwrap();
    fs::copy(repo().join("checks/d6"), dir.join("launcher")).unwrap();
    assert_cannot_find_its_directory(start(&dir, How::Script("launcher"), bin.path()));
    assert_cannot_find_its_directory(start(&dir, How::Program("./launcher"), bin.path()));
    assert_cannot_find_its_directory(start(
        tmp.path(),
        How::Script("checks/launcher"),
        bin.path(),
    ));
    // A directory named d6 is not the launcher.
    fs::create_dir(dir.join("d6")).unwrap();
    assert_cannot_find_its_directory(start(&dir, How::Script("launcher"), bin.path()));
}

// What only D6 needs: the launcher starts a program that installs the skill, builds a checker and
// starts a `claude`, in the clone that holds it.

#[test]
fn the_launcher_runs_from_any_current_directory() {
    let (_dir, claude) = stand_in();
    let clone = shared_clone();
    let output = run_launcher_with_claude(&clone, &std::env::temp_dir(), &claude, &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D6 passes: "),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_prints_the_pass_line_and_exits_0() {
    let (_dir, claude) = stand_in();
    let clone = shared_clone();
    let output = run_launcher_with_claude(&clone, &clone, &claude, &[]);
    let out = stdout(&output);
    assert_eq!(code(&output), 0, "{out}{}", stderr(&output));
    let line = out
        .lines()
        .find(|line| line.starts_with("D6 passes: "))
        .expect("a pass line");
    assert_eq!(
        line,
        "D6 passes: installer steps 4 of 4, skill file sha256 equal in 3 of 3 folders, with the skill 3 of 3 accepted, without the skill 0 of 3 accepted, token prefix count 0"
    );
    // The date, the four steps, the folders, six trials with their two counts, the tokens and the
    // verdict.
    assert_eq!(out.lines().count(), 16, "{out}");
}

#[test]
fn a_run_without_the_skill_that_is_accepted_3_of_3_is_unmeasured_through_the_launcher() {
    let (_dir, claude) = stand_in();
    let clone = shared_clone();
    let output = run_launcher_with_claude(&clone, &clone, &claude, &[("LAUNCHER_ACCEPT_ALL", "1")]);
    let out = stdout(&output);
    assert_eq!(code(&output), 2, "{out}{}", stderr(&output));
    assert!(
        out.contains("unmeasured: the run without the skill was accepted 3 of 3, so it does not measure the skill"),
        "{out}"
    );
    assert!(
        !out.contains("D6 passes:") && !out.contains("D6 fails:"),
        "{out}"
    );
}

#[test]
fn a_launcher_given_a_claude_that_does_not_exist_exits_2() {
    let clone = shared_clone();
    let missing = clone.join("no-such-claude");
    let output = run_launcher_in(&clone, &clone, &[Path::new("--claude"), &missing], &[]);
    let out = stdout(&output);
    assert_eq!(code(&output), 2, "{out}{}", stderr(&output));
    assert!(out.contains("unmeasured: cannot run claude: "), "{out}");
}

/// A scratch copy whose checker does not compile. The program of D6 compiles, installs the skill
/// and starts the stand-in, and has to build the checker itself.
fn scratch_with_a_checker_that_does_not_compile() -> tempfile::TempDir {
    let dir = scratch_workspace();
    give_the_copy_its_own_version(dir.path(), "checker-compile-error");
    let source = dir.path().join("crates/aealp-check/src/main.rs");
    let mut text = fs::read_to_string(&source).unwrap();
    text.push_str("\nfn broken() {\n    let _x: u32 = \"text\";\n}\n");
    fs::write(&source, text).unwrap();
    dir
}

#[test]
fn a_clone_whose_checker_does_not_compile_is_unmeasured_through_its_own_launcher() {
    // The checker that D6 starts is the one of the clone that holds the launcher.
    let (_stand_in_dir, claude) = stand_in();
    let dir = scratch_with_a_checker_that_does_not_compile();
    // No `--checker`: the program builds the checker of the clone.
    let output = run_launcher_in(
        dir.path(),
        dir.path(),
        &[Path::new("--claude"), &claude],
        &[],
    );
    let out = stdout(&output);
    assert_eq!(code(&output), 2, "{out}{}", stderr(&output));
    assert!(
        out.contains("unmeasured: cannot build the checker: cargo build exited 101"),
        "{out}"
    );
    assert!(
        !out.contains("D6 passes:") && !out.contains("D6 fails:"),
        "{out}"
    );
    assert!(
        !out.contains("cargo exited"),
        "the status of the program of D6 is its own, 2: {out}"
    );
}

#[test]
fn a_launcher_of_another_clone_measures_that_clone_and_not_the_one_that_starts_it() {
    // The launcher of the copy is started from the repository that holds this test, as a program.
    let (_stand_in_dir, claude) = stand_in();
    let dir = scratch_workspace();
    fs::remove_file(
        dir.path()
            .join("trials/prompts/03-pallet-label-template.txt"),
    )
    .unwrap();
    let output = run_launcher_with_claude(dir.path(), &repo(), &claude, &[]);
    let out = stdout(&output);
    assert_eq!(code(&output), 2, "{out}{}", stderr(&output));
    assert!(
        out.contains("unmeasured: trials/prompts holds 2 files, not 3"),
        "{out}"
    );
    // The launcher of this repository, started from inside the copy, measures this repository.
    let output = run_launcher_with_claude(&repo(), dir.path(), &claude, &[]);
    let out = stdout(&output);
    assert!(
        !out.contains("holds 2 files"),
        "the launcher measured the copy that it was started in: {out}"
    );
    assert_eq!(code(&output), 0, "{out}{}", stderr(&output));
}

#[test]
fn the_launcher_starts_the_program_d6_with_cargo_run() {
    let shim = shim_cargo("for arg in \"$@\"; do echo \"arg: $arg\"; done\necho 'D6 passes: shim'");
    let output = run_with_shim(&shim, &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains(
            "arg: run\narg: -q\narg: -p\narg: aealp-checks\narg: --bin\narg: d6\narg: --\n"
        ),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_the_options_of_the_program_to_the_program() {
    let shim = shim_cargo("for arg in \"$@\"; do echo \"arg: $arg\"; done\necho 'D6 passes: shim'");
    let output = run_with_shim(
        &shim,
        &[
            "--claude",
            "a b",
            "--checker",
            "c",
            "--time-limit",
            "d",
            "--root",
            "e",
        ],
    );
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains(
            "arg: --\narg: --claude\narg: a b\narg: --checker\narg: c\narg: --time-limit\narg: d\narg: --root\narg: e\n"
        ),
        "{}",
        stdout(&output)
    );
}
