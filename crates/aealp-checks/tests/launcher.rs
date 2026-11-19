//! The launcher `checks/d2` and its exit codes: 0 holds, 1 does not hold, 2 cannot measure.
//!
//! Each failing mode runs in a scratch copy of the workspace, never in the repository itself.
//! The scratch copies build into the target directory of this workspace, so that the registry
//! crates are not built again. The cases that need no build put a `cargo` of their own first in
//! the `PATH`: a script that prints what the case needs and exits with the status it needs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("target"))
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            // fs::copy keeps the permission bits, so the launcher stays executable.
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A scratch copy of everything the launcher needs, without `target/` and `.git/`.
fn scratch_workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(repo().join(file), dir.path().join(file)).unwrap();
    }
    for part in ["crates", "checks", "schemas", "examples"] {
        copy_tree(&repo().join(part), &dir.path().join(part));
    }
    dir
}

fn run_launcher(root: &Path) -> Output {
    let mut command = Command::new(root.join("checks/d2"));
    command.env("CARGO_TARGET_DIR", target_dir());
    command.output().unwrap()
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
    let output = run_launcher(&repo());
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D2 passes: "),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_1() {
    let dir = scratch_workspace();
    let refused = dir.path().join("examples/exchange-a/refused");
    fs::remove_file(refused.join("missing-task-id.json")).unwrap();
    fs::remove_file(refused.join("missing-task-id.expect.json")).unwrap();
    let output = run_launcher(dir.path());
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D2 fails: no refused example for /task_id in exchange A"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_2() {
    let dir = scratch_workspace();
    fs::remove_file(dir.path().join("schemas/exchange-b-report.schema.json")).unwrap();
    let output = run_launcher(dir.path());
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cannot read "),
        "{}",
        stdout(&output)
    );
    assert!(
        !stdout(&output).contains("cargo exited"),
        "the program's own status of 2 is passed on as it is: {}",
        stdout(&output)
    );
}

/// The tools of the system that the launcher runs besides `cargo`.
const TOOLS: [&str; 5] = ["dirname", "mktemp", "cat", "rm", "grep"];

#[test]
fn without_cargo_the_launcher_exits_2() {
    // A PATH that holds the tools the launcher needs, and nothing else.
    let bin = tempfile::tempdir().unwrap();
    for tool in TOOLS {
        let found = ["/usr/bin", "/bin"]
            .into_iter()
            .map(|dir| Path::new(dir).join(tool))
            .find(|path| path.exists())
            .unwrap_or_else(|| panic!("this test needs {tool} in /usr/bin or /bin"));
        std::os::unix::fs::symlink(found, bin.path().join(tool)).unwrap();
    }
    let output = Command::new(repo().join("checks/d2"))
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

/// Gives the copy its own package version. Cargo names build artifacts of workspace crates by
/// their relative path and version, not by the place of the workspace, so a copy with the same
/// version could be taken as up to date because a build of another copy is newer than its sources.
/// A copy that must be compiled has to be compiled.
fn give_the_copy_its_own_version(dir: &Path) {
    const OWN: &str = "0.1.0-launcher-test";
    let manifest = dir.join("Cargo.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(text.contains("version = \"0.1.0\""));
    fs::write(
        &manifest,
        text.replace("version = \"0.1.0\"", &format!("version = \"{OWN}\"")),
    )
    .unwrap();
    let lock = dir.join("Cargo.lock");
    let mut text = fs::read_to_string(&lock).unwrap();
    for name in ["aealp-check", "aealp-checks"] {
        let old = format!("name = \"{name}\"\nversion = \"0.1.0\"");
        assert!(text.contains(&old), "Cargo.lock has no {name} 0.1.0");
        text = text.replace(&old, &format!("name = \"{name}\"\nversion = \"{OWN}\""));
    }
    fs::write(&lock, text).unwrap();
}

/// A scratch copy whose check does not compile.
fn scratch_with_a_check_that_does_not_compile() -> tempfile::TempDir {
    let dir = scratch_workspace();
    give_the_copy_its_own_version(dir.path());
    let source = dir.path().join("crates/aealp-checks/src/bin/d2.rs");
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
    let output = Command::new("sh")
        .arg("-e")
        .arg(dir.path().join("checks/d2"))
        .env("CARGO_TARGET_DIR", target_dir())
        .output()
        .unwrap();
    assert_a_compile_error_is_unmeasured(&output);
}

#[test]
fn the_launcher_runs_from_any_current_directory() {
    let output = Command::new(repo().join("checks/d2"))
        .current_dir(std::env::temp_dir())
        .env("CARGO_TARGET_DIR", target_dir())
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D2 passes: "),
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
    let output = Command::new(repo().join("checks/d2"))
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
    let output = Command::new(repo().join("checks/d2"))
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
        out.contains("unmeasured: cargo exited 1 without a D2 verdict line"),
        "{out}"
    );
    assert!(
        !out.contains("D2 passes:") && !out.contains("D2 fails:"),
        "{out}"
    );
}

#[test]
fn a_cargo_that_prints_nothing_and_exits_1_makes_the_launcher_exit_2() {
    let output = run_shim("exit 1");
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 1 without a D2 verdict line"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_cargo_that_prints_nothing_and_exits_0_makes_the_launcher_exit_2() {
    let output = run_shim("exit 0");
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 0 without a D2 verdict line"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_d2_passes_line_with_the_status_0_makes_the_launcher_exit_0() {
    let output = run_shim("echo 2026-01-01T00:00:00Z\necho 'D2 passes: shim'\nexit 0");
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D2 passes: shim"),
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
fn a_d2_fails_line_with_the_status_1_makes_the_launcher_exit_1() {
    let output = run_shim("echo 'D2 fails: shim'\nexit 1");
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D2 fails: shim"),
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
        ("echo 'D2 passes: shim'\nexit 1", 1),
        ("echo 'D2 fails: shim'\nexit 0", 0),
        ("echo 'about D2 passes: shim'\nexit 0", 0),
        ("echo ' D2 fails: shim'\nexit 1", 1),
        ("echo 'D2 passes: shim' >&2\nexit 0", 0),
        ("echo 'D2 fails: shim' >&2\nexit 1", 1),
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
                "unmeasured: cargo exited {status} without a D2 verdict line"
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
            "echo 'D2 passes: shim'\necho 'D2 fails: shim'\nexit {status}"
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
    let output = run_shim("echo 'to stdout'\necho 'to stderr' >&2\necho 'D2 fails: shim'\nexit 1");
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(stdout(&output), "to stdout\nD2 fails: shim\n");
    assert_eq!(stderr(&output), "to stderr\n");
}

#[test]
fn the_launcher_passes_its_arguments_to_the_program() {
    let shim = shim_cargo("for arg in \"$@\"; do echo \"arg: $arg\"; done\necho 'D2 passes: shim'");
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
    let shim = shim_cargo("echo 'D2 passes: shim'");
    let path = format!(
        "{}:{}",
        shim.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let missing = shim.path().join("no-such-directory");
    let output = Command::new(repo().join("checks/d2"))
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
        .arg(repo().join("checks/d2"))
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
        cases.len() * ran.len(),
        wrong.join("\n")
    );
}

/// What a shim body prints on standard output: its `echo 'text'` lines, in order.
fn shim_body_stdout(body: &str) -> String {
    body.lines()
        .filter_map(|line| line.strip_prefix("echo '")?.strip_suffix('\''))
        .map(|text| format!("{text}\n"))
        .collect()
}

#[test]
fn the_exit_code_follows_the_status_and_the_verdict_line_in_every_shell_and_under_errexit() {
    check_in_every_shell(&[
        ("echo 'D2 passes: shim'\nexit 0", 0, None),
        (
            "exit 0",
            2,
            Some("unmeasured: cargo exited 0 without a D2 verdict line"),
        ),
        ("echo 'D2 fails: shim'\nexit 1", 1, None),
        (
            "exit 1",
            2,
            Some("unmeasured: cargo exited 1 without a D2 verdict line"),
        ),
        ("echo 'unmeasured: shim'\nexit 2", 2, None),
        ("exit 2", 2, None),
        (
            "echo 'D2 passes: shim'\nexit 101",
            2,
            Some("unmeasured: cargo exited 101"),
        ),
        (
            "echo 'D2 fails: shim'\nexit 101",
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
            "echo 'D2 passes: shim'\necho 'D2 fails: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'D2 passes: shim'\necho 'unmeasured: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'unmeasured: shim'\necho 'D2 passes: shim'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'D2 fails: shim'\necho 'D2 passes: shim'\nexit 0",
            2,
            contradiction,
        ),
        // Only a line that begins with the words is a verdict line.
        (
            "echo 'D2 passes: shim'\necho 'about D2 fails: shim'\necho ' unmeasured: shim'\nexit 0",
            0,
            None,
        ),
        // The status 1 is as it was: a `D2 fails:` line decides, and a `D2 passes:` line beside it
        // is not looked at.
        (
            "echo 'D2 fails: shim'\necho 'D2 passes: shim'\nexit 1",
            1,
            None,
        ),
        (
            "echo 'D2 fails: shim'\necho 'unmeasured: shim'\nexit 1",
            1,
            None,
        ),
    ]);
}
