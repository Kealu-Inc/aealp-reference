//! The launcher `install.sh`: it holds only the resolution of its own directory and the exec of
//! `cargo run -q -p aealp-install`, so that these tests only show that it finds the repository from
//! wherever it is started, refuses a symbolic link to itself, and passes arguments and the exit
//! status through. The installer itself is tested in `crates/aealp-install/tests`.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;

/// Each run of the launcher starts `cargo run`, and two of them at once can end one another: cargo
/// links the binary again at the start of a run, and a system that checks the signature of a binary
/// as it is started (macOS) kills one that stands in the way with SIGKILL. The tests therefore run the
/// launcher one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

trait OneAtATime {
    fn serial_output(&mut self) -> std::io::Result<Output>;
}

impl OneAtATime for Command {
    fn serial_output(&mut self) -> std::io::Result<Output> {
        let _guard = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.output()
    }
}

fn repo() -> PathBuf {
    fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| repo().join("target"), PathBuf::from)
}

fn launcher() -> PathBuf {
    repo().join("install.sh")
}

/// A command that runs `program` with the target directory of this workspace, so that nothing is
/// built again.
fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env("CARGO_TARGET_DIR", target_dir());
    command
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn report(output: &Output) -> String {
    format!(
        "{} ({:?})\nstdout:\n{}stderr:\n{}",
        output.status,
        output.status.code(),
        stdout(output),
        stderr(output)
    )
}

#[test]
fn the_launcher_is_an_executable_posix_sh_file() {
    let mode = fs::metadata(launcher()).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o755);
    let text = fs::read_to_string(launcher()).unwrap();
    assert_eq!(text.lines().next(), Some("#!/bin/sh"));
}

/// The commands of the launcher, comments and blank lines left out and each line trimmed. A change
/// to what the launcher does is a change to this list, and needs review.
const LAUNCHER_CODE: [&str; 24] = [
    "case $0 in",
    "*/*) dir=${0%/*} ;;",
    "*) dir=. ;;",
    "esac",
    "case $dir in",
    "'') dir=/ ;;",
    "esac",
    "here=",
    r#"if [ -f "$dir/install.sh" ] && [ ! -L "$0" ]; then"#,
    r#"here=$(CDPATH='' cd -- "$dir" && pwd -P) || here="#,
    "fi",
    r#"if [ -z "$here" ]; then"#,
    r#"echo "install.sh: cannot find the directory of the launcher" >&2"#,
    "exit 1",
    "fi",
    r#"cd "$here" || {"#,
    r#"echo "install.sh: cannot enter the directory of the launcher" >&2"#,
    "exit 1",
    "}",
    "command -v cargo >/dev/null 2>&1 || {",
    r#"echo "install.sh: cannot find cargo, which builds and runs the installer" >&2"#,
    "exit 1",
    "}",
    r#"exec cargo run -q -p aealp-install -- "$@""#,
];

#[test]
fn the_launcher_holds_the_directory_resolution_and_the_exec_of_cargo_and_nothing_else() {
    let text = fs::read_to_string(launcher()).unwrap();
    let code: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    assert_eq!(code, LAUNCHER_CODE);
    // It names nothing of what the installer does or where it writes.
    for word in [
        "HOME", "CLAUDE", "XDG", "skills", "skill/", "cursor", "cp ", "rm ", "mkdir", "curl",
        "wget", "git ", "sudo", "while ", "for ",
    ] {
        assert!(!text.contains(word), "the launcher names {word:?}");
    }
}

#[test]
fn it_prints_the_usage_from_any_current_directory() {
    let from = tempfile::tempdir().unwrap();
    for current in [repo(), from.path().to_path_buf(), PathBuf::from("/")] {
        let output = command(launcher())
            .arg("--help")
            .current_dir(&current)
            .serial_output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{}", report(&output));
        assert!(
            stdout(&output).contains("install.sh [--uninstall] [-h | --help]"),
            "{}",
            report(&output)
        );
        assert_eq!(stderr(&output), "");
    }
}

#[test]
fn it_runs_under_each_shell_that_the_system_has() {
    let mut ran = Vec::new();
    for shell in ["sh", "dash", "bash", "zsh"] {
        for flags in [&[][..], &["-e"][..]] {
            let output = match command(shell)
                .args(flags)
                .arg(launcher())
                .arg("--help")
                .current_dir("/")
                .serial_output()
            {
                Ok(output) => output,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    println!("{shell} is not on this system, so it is skipped");
                    continue;
                }
                Err(e) => panic!("{shell} cannot be started: {e}"),
            };
            assert_eq!(
                output.status.code(),
                Some(0),
                "{shell} {flags:?}: {}",
                report(&output)
            );
            assert!(stdout(&output).contains("--uninstall"), "{shell} {flags:?}");
            ran.push(shell);
        }
    }
    assert!(ran.contains(&"sh"), "the system has no sh: {ran:?}");
    // The bare file name, from the directory that holds it.
    let output = command("sh")
        .args(["install.sh", "--help"])
        .current_dir(repo())
        .serial_output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
}

#[test]
fn without_cargo_on_the_path_the_launcher_says_so_and_exits_1() {
    // The launcher runs no program of the system before it starts cargo, so an empty directory is a
    // path that holds no cargo and nothing else.
    let empty = tempfile::tempdir().unwrap();
    let output = Command::new("/bin/sh")
        .arg(launcher())
        .arg("--help")
        .env_clear()
        .env("PATH", empty.path())
        .current_dir("/")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", report(&output));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        "install.sh: cannot find cargo, which builds and runs the installer\n"
    );
}

#[test]
fn a_path_through_a_symbolic_link_to_the_directory_finds_the_repository() {
    let dir = tempfile::tempdir().unwrap();
    symlink(repo(), dir.path().join("linked-repo")).unwrap();
    let output = command(dir.path().join("linked-repo/install.sh"))
        .arg("--help")
        .current_dir(dir.path())
        .serial_output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
}

#[test]
fn a_symbolic_link_to_the_launcher_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    symlink(launcher(), dir.path().join("install.sh")).unwrap();
    symlink(launcher(), dir.path().join("other-name")).unwrap();
    for name in ["install.sh", "other-name"] {
        let output = command(dir.path().join(name))
            .arg("--help")
            .serial_output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{name}: {}", report(&output));
        assert_eq!(stdout(&output), "", "{name}");
        assert_eq!(
            stderr(&output),
            "install.sh: cannot find the directory of the launcher\n",
            "{name}"
        );
    }
}

#[test]
fn a_directory_without_the_launcher_is_not_taken_for_the_repository() {
    // `sh` reads the script from standard input: $0 is then `sh`, and the directory it names holds
    // no install.sh.
    let dir = tempfile::tempdir().unwrap();
    let output = command("sh")
        .stdin(std::fs::File::open(launcher()).unwrap())
        .args(["-s", "--", "--help"])
        .current_dir(dir.path())
        .serial_output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", report(&output));
    assert!(
        stderr(&output).contains("cannot find the directory of the launcher"),
        "{}",
        report(&output)
    );
}

#[test]
fn arguments_and_the_exit_status_of_the_installer_pass_through() {
    let output = command(launcher())
        .arg("--frobnicate")
        .current_dir("/")
        .serial_output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", report(&output));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        "aealp-install: unknown option: --frobnicate; --help lists the options\n"
    );
}

/// The variable that names the toolchain, as the environment of this test has it.
fn toolchain(variable: &str, default: &str) -> PathBuf {
    match std::env::var_os(variable).filter(|v| !v.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => PathBuf::from(std::env::var_os("HOME").expect("HOME is not set")).join(default),
    }
}

#[test]
fn it_installs_the_skill_of_its_own_repository_from_any_current_directory() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let config = dir.path().join("config");
    let data = dir.path().join("data");
    let elsewhere = dir.path().join("elsewhere");
    for d in [&home, &config, &data, &elsewhere] {
        fs::create_dir(d).unwrap();
    }
    let run = |args: &[&str]| {
        command(launcher())
            .args(args)
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", &config)
            .env("XDG_DATA_HOME", &data)
            .env("CARGO_HOME", toolchain("CARGO_HOME", ".cargo"))
            .env("RUSTUP_HOME", toolchain("RUSTUP_HOME", ".rustup"))
            .current_dir(&elsewhere)
            .serial_output()
            .unwrap()
    };
    let claude = config.join("skills/aealp");
    let cursor = home.join(".cursor/skills/aealp");
    let output = run(&[]);
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "installed {}\ninstalled {}\n",
            claude.display(),
            cursor.display()
        )
    );
    let source = fs::read(repo().join("skill/aealp/SKILL.md")).unwrap();
    assert_eq!(fs::read(claude.join("SKILL.md")).unwrap(), source);
    assert_eq!(fs::read(cursor.join("SKILL.md")).unwrap(), source);
    let output = run(&["--uninstall"]);
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "removed   {}\nremoved   {}\n",
            claude.display(),
            cursor.display()
        )
    );
    assert!(!claude.exists() && !cursor.exists());
    // Nothing was written in the directory the launcher was started from.
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}
