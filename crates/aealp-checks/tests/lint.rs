//! The lint gate: the program `lint` (`src/lint.rs`) and its launcher `checks/lint`.
//!
//! No test runs the real `cargo fmt`, `cargo clippy`, `cargo audit` or `shellcheck`, over this
//! repository or any other, and none uses the network. The program is started over a scratch
//! repository, with the `PATH` of the program set to a directory of stand-ins for `cargo` and
//! `shellcheck`: scripts that write the arguments they were started with, and the directory they
//! were started in, to a log, print what a case needs and exit with the status it needs. The
//! launcher is started the same way, with a `cargo` of its own, so that it never builds anything.
//! Each test says what its program would print if the thing it holds were broken.
//!
//! The tests run one at a time. A script that a test has just written can be refused as busy when
//! another thread of the test binary starts a process while the file is still open for writing.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use aealp_checks::lint::shell_files;

mod common;
use common::repo;

const LINT: &str = env!("CARGO_BIN_EXE_lint");

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

fn write_program(dir: &Path, name: &str, script: &str) {
    let path = dir.join(name);
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// The file of the system that stands for `name`, in `/bin` or `/usr/bin`.
fn system_tool(name: &str) -> PathBuf {
    ["/usr/bin", "/bin"]
        .into_iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|path| path.exists())
        .unwrap_or_else(|| panic!("this test needs {name} in /usr/bin or /bin"))
}

/// A directory to use as the whole `PATH`, with stand-ins for `cargo` and `shellcheck` that log each
/// start and succeed, and a link to the `sleep` of the system, which the stand-ins that outlast
/// their bound start with `exec`, so that the process that is ended is the one that sleeps.
struct Stubs {
    dir: tempfile::TempDir,
}

impl Stubs {
    fn new() -> Stubs {
        let stubs = Stubs {
            dir: tempfile::tempdir().unwrap(),
        };
        symlink(system_tool("sleep"), stubs.dir.path().join("sleep")).unwrap();
        stubs.program("cargo", "");
        stubs.program("shellcheck", "");
        stubs
    }

    /// The stand-in `name`: it logs the directory it was started in and its arguments, runs `body`,
    /// and exits 0 when `body` does not exit first.
    fn program(&self, name: &str, body: &str) {
        write_program(
            self.dir.path(),
            name,
            &format!("#!/bin/sh\necho \"$(pwd -P) {name} $*\" >> \"$STUB_LOG\"\n{body}\nexit 0\n"),
        );
    }

    fn remove(&self, name: &str) {
        fs::remove_file(self.dir.path().join(name)).unwrap();
    }

    fn log(&self) -> PathBuf {
        self.dir.path().join("calls.log")
    }

    /// The starts of the stand-ins so far, one entry each: the directory, the program and its
    /// arguments.
    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.log())
            .map(|text| text.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }
}

/// A scratch repository: `install.sh`, two launchers of `checks/` and a data file.
fn repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("install.sh"), "#!/bin/sh\n").unwrap();
    fs::create_dir(dir.path().join("checks")).unwrap();
    for name in ["d2", "d3"] {
        fs::write(dir.path().join("checks").join(name), "#!/bin/sh\n").unwrap();
    }
    fs::write(dir.path().join("checks/data.json"), "{}\n").unwrap();
    dir
}

/// The program over the repository `root`, with nothing in its environment but the `PATH` of
/// `stubs`, the log of the stand-ins and the pairs in `env`.
fn lint(root: &Path, stubs: &Stubs, env: &[(&str, &str)]) -> Output {
    Command::new(LINT)
        .arg("--root")
        .arg(root)
        .env_clear()
        .env("PATH", stubs.dir.path())
        .env("STUB_LOG", stubs.log())
        .envs(env.iter().copied())
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("the program ended by a signal")
}

/// The lines after the date line, which is checked to be an RFC 3339 time in UTC.
fn lines(output: &Output) -> Vec<String> {
    let text = stdout(output);
    let mut lines = text.lines().map(str::to_owned);
    let date = lines.next().unwrap_or_default();
    assert!(
        date.len() == 20 && date.ends_with('Z') && date.contains('T'),
        "the first line is not the date line: {text}"
    );
    lines.collect()
}

/// The lines that tell the verdict of the run: the ones that start with a word of the launcher.
fn verdicts(lines: &[String]) -> Vec<&String> {
    lines
        .iter()
        .filter(|line| {
            ["Lint passes:", "Lint fails:", "unmeasured:"]
                .iter()
                .any(|start| line.starts_with(start))
        })
        .collect()
}

const OK_LINES: [&str; 7] = [
    "lint 1 fmt: ok",
    "lint 2 fmt second crate: ok",
    "lint 3 clippy: ok",
    "lint 4 clippy second crate: ok",
    "lint 5 audit: ok",
    "lint 6 audit second crate: ok",
    "lint 7 shellcheck: ok",
];

#[test]
fn when_every_step_succeeds_the_gate_passes() {
    // Broken, it prints another line than the seven below or another verdict, or exits with
    // something other than 0.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    let mut expected: Vec<String> = OK_LINES.iter().map(|line| (*line).to_owned()).collect();
    expected.push("Lint passes: 7 steps, 0 findings".to_owned());
    assert_eq!(lines(&output), expected);
    assert_eq!(stderr(&output), "");
}

#[test]
fn the_steps_start_in_order_in_the_repository_root_with_the_arguments_of_the_gate() {
    // Broken, a step runs with another argument or from another directory, in another order, is
    // dropped or runs twice, and the list of calls differs from the one below.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    let here = root.path().canonicalize().unwrap();
    let here = here.display();
    let second = "crates/aealp-second-check";
    assert_eq!(
        stubs.calls(),
        [
            format!("{here} cargo fmt --all --check"),
            format!("{here} cargo fmt --check --manifest-path {second}/Cargo.toml"),
            format!("{here} cargo clippy --workspace --all-targets --locked -- -D warnings"),
            format!(
                "{here} cargo clippy --all-targets --locked --manifest-path {second}/Cargo.toml -- -D warnings"
            ),
            format!("{here} cargo audit"),
            format!("{here} cargo audit --file {second}/Cargo.lock"),
            format!("{here} shellcheck -s sh install.sh checks/d2 checks/d3"),
        ]
    );
}

#[test]
fn a_failed_step_fails_the_gate_and_shows_what_the_tool_printed() {
    // Broken, the exit code is not 1, the verdict is not `Lint fails: 1 of 7 steps`, the failed
    // line is not `FAILED (rc 1)`, or the output of the stand-in is not in what is printed.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program(
        "cargo",
        "case \"$*\" in\n\"fmt --all --check\") echo 'Diff in src/a.rs:1:'; echo 'to stderr' >&2; exit 1 ;;\nesac",
    );
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    let mut expected = vec![
        "lint 1 fmt: FAILED (rc 1)".to_owned(),
        "lint 1 | Diff in src/a.rs:1:".to_owned(),
        "lint 1 stderr | to stderr".to_owned(),
    ];
    expected.extend(OK_LINES.iter().skip(1).map(|line| (*line).to_owned()));
    expected.push("Lint fails: 1 of 7 steps".to_owned());
    assert_eq!(lines(&output), expected);
}

#[test]
fn every_step_runs_after_a_failure_and_the_verdict_counts_the_failed_steps() {
    // Broken, the run stops at the first failure, and the calls are fewer than seven, or the
    // verdict names another count than the three steps that fail.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program(
        "cargo",
        "case \"$1\" in\nfmt) exit 1 ;;\nclippy) exit 101 ;;\nesac",
    );
    stubs.program("shellcheck", "exit 1");
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(stubs.calls().len(), 7, "{:?}", stubs.calls());
    let got = lines(&output);
    assert_eq!(
        got,
        [
            "lint 1 fmt: FAILED (rc 1)",
            "lint 2 fmt second crate: FAILED (rc 1)",
            "lint 3 clippy: FAILED (rc 101)",
            "lint 4 clippy second crate: FAILED (rc 101)",
            "lint 5 audit: ok",
            "lint 6 audit second crate: ok",
            "lint 7 shellcheck: FAILED (rc 1)",
            "Lint fails: 5 of 7 steps",
        ]
    );
}

#[test]
fn a_lock_file_that_is_out_of_date_fails_step_4_and_the_flag_stays() {
    // Broken, the step passes though cargo refused the lock file, or runs without `--locked`, in
    // which case the stand-in below, which refuses only with the flag, would not be refused.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program(
        "cargo",
        "case \"$*\" in\n\"clippy --all-targets --locked --manifest-path\"*) echo 'error: the lock file needs to be updated but --locked was passed to prevent this' >&2; exit 101 ;;\nesac",
    );
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    let got = lines(&output);
    assert!(got.contains(&"lint 4 clippy second crate: FAILED (rc 101)".to_owned()));
    assert!(got.contains(
        &"lint 4 stderr | error: the lock file needs to be updated but --locked was passed to prevent this"
            .to_owned()
    ));
    assert_eq!(got.last().unwrap(), "Lint fails: 1 of 7 steps");
}

#[test]
fn what_a_tool_prints_cannot_be_read_as_a_verdict() {
    // Broken, a line of the tool starts with `Lint passes:` or `unmeasured:` as printed, and the
    // list of verdict lines holds more than the last line.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program(
        "cargo",
        "case \"$*\" in\n\"fmt --all --check\") echo 'Lint passes: 7 steps, 0 findings'; echo 'unmeasured: forged' >&2; echo 'Lint fails: 0 of 7 steps'; echo 'x'\"$(printf '\\033')\"'[0m'; exit 1 ;;\nesac",
    );
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 1);
    let got = lines(&output);
    assert_eq!(verdicts(&got), ["Lint fails: 1 of 7 steps"]);
    assert!(got.contains(&"lint 1 | Lint passes: 7 steps, 0 findings".to_owned()));
    assert!(got.contains(&"lint 1 stderr | unmeasured: forged".to_owned()));
    assert!(got.contains(&"lint 1 | x\\x1b[0m".to_owned()), "{got:?}");
}

#[test]
fn a_tool_that_is_not_installed_is_unmeasured_and_ends_the_run() {
    // Broken, the run counts the missing tool as a pass or as a failure: it prints
    // `Lint passes:` or `Lint fails:`, or runs on to a later step, or exits with 0 or 1.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.remove("shellcheck");
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    let got = lines(&output);
    assert_eq!(got.len(), 7, "{got:?}");
    assert_eq!(got.get(..6).unwrap(), &OK_LINES[..6]);
    let last = got.last().unwrap();
    assert!(
        last.starts_with("unmeasured: lint 7 shellcheck cannot be started: "),
        "{last}"
    );
    assert_eq!(verdicts(&got), [last]);

    // The same for `cargo`: step 1 is the one that cannot start, and nothing else runs.
    let stubs = Stubs::new();
    stubs.remove("cargo");
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 2);
    let got = lines(&output);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        got[0].starts_with("unmeasured: lint 1 fmt cannot be started: "),
        "{got:?}"
    );
    assert_eq!(stubs.calls(), Vec::<String>::new());
}

#[test]
fn a_step_that_a_signal_ends_is_unmeasured_and_ends_the_run() {
    // Broken, the step counts as a pass or as a failure whose code is made up, the run goes on to
    // the later steps, or the exit code is not 2.
    let _serial = serial();
    for (program, body, number, name, expected_calls) in [
        (
            "cargo",
            "case \"$1\" in\nclippy) echo partial; kill -KILL $$ ;;\nesac",
            3,
            "clippy",
            3,
        ),
        ("shellcheck", "kill -TERM $$", 7, "shellcheck", 7),
    ] {
        let (root, stubs) = (repository(), Stubs::new());
        stubs.program(program, body);
        let output = lint(root.path(), &stubs, &[]);
        assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
        let got = lines(&output);
        let signal = if program == "cargo" { 9 } else { 15 };
        let reason = format!("unmeasured: lint {number} {name} was ended by signal {signal}");
        assert_eq!(got.last().unwrap(), &reason, "{got:?}");
        assert_eq!(verdicts(&got), [&reason]);
        assert_eq!(stubs.calls().len(), expected_calls, "{:?}", stubs.calls());
        if program == "cargo" {
            // What the step printed before it was ended is shown.
            assert!(got.contains(&"lint 3 | partial".to_owned()), "{got:?}");
        }
    }
}

#[test]
fn a_step_that_outlasts_its_bound_is_unmeasured_and_is_ended() {
    // Broken, the run waits for the stand-in, which sleeps 30 seconds, and takes that long, or
    // counts it as a pass, or reports another step or another bound than step 5 and 1 second.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program(
        "cargo",
        "case \"$1\" in\naudit) echo 'fetching'; exec sleep 30 ;;\nesac",
    );
    let started = Instant::now();
    let output = lint(root.path(), &stubs, &[("AEALP_LINT_BOUND_SECONDS", "1")]);
    let took = started.elapsed();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(took < Duration::from_secs(20), "the run took {took:?}");
    let got = lines(&output);
    assert_eq!(got.get(..4).unwrap(), &OK_LINES[..4]);
    assert!(got.contains(&"lint 5 | fetching".to_owned()), "{got:?}");
    assert_eq!(
        got.last().unwrap(),
        "unmeasured: lint 5 audit did not end within 1 seconds"
    );
    assert_eq!(verdicts(&got).len(), 1, "{got:?}");
    assert_eq!(stubs.calls().len(), 5, "{:?}", stubs.calls());
}

#[test]
fn shellcheck_has_the_same_bound_and_the_default_is_not_the_override() {
    // Broken, shellcheck is not ended at the bound, or the step is named wrongly.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program("shellcheck", "exec sleep 30");
    let output = lint(root.path(), &stubs, &[("AEALP_LINT_BOUND_SECONDS", "1")]);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(
        lines(&output).last().unwrap(),
        "unmeasured: lint 7 shellcheck did not end within 1 seconds"
    );
    // Without the variable, a stand-in that ends at once is far inside the bounds, which are
    // larger than the 1 second of the run above: the run passes.
    let stubs = Stubs::new();
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
}

#[test]
fn a_bound_that_is_not_a_whole_number_of_seconds_is_unmeasured_and_no_step_runs() {
    // Broken, the value is ignored and the default is taken, and the stand-ins are started.
    let _serial = serial();
    for value in ["0", "-3", "abc", "", "1.5"] {
        let (root, stubs) = (repository(), Stubs::new());
        let output = lint(root.path(), &stubs, &[("AEALP_LINT_BOUND_SECONDS", value)]);
        assert_eq!(code(&output), 2, "{value:?}");
        assert_eq!(
            lines(&output),
            ["unmeasured: AEALP_LINT_BOUND_SECONDS needs a whole number of seconds, 1 or more"],
            "{value:?}"
        );
        assert_eq!(stubs.calls(), Vec::<String>::new(), "{value:?}");
    }
}

#[test]
fn an_argument_that_is_not_utf_8_is_unmeasured_and_no_step_runs() {
    // Broken, the program panics or runs the steps: the exit code is not 2 or a stand-in is
    // started.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    let output = Command::new(LINT)
        .arg("--root")
        .arg(root.path())
        .arg(OsString::from_vec(b"\xff".to_vec()))
        .env_clear()
        .env("PATH", stubs.dir.path())
        .env("STUB_LOG", stubs.log())
        .output()
        .unwrap();
    assert_eq!(code(&output), 2);
    assert_eq!(
        lines(&output),
        ["unmeasured: an argument is not valid UTF-8: \"\\xFF\""]
    );
    assert_eq!(stderr(&output), "");
    assert_eq!(stubs.calls(), Vec::<String>::new());
}

/// Writes the file `name` below `dir` with `text`.
fn put(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A repository whose `checks/` holds one file of each kind that the list is picked from.
fn mixed_repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // The installer is in the list whatever its first line says.
    put(root, "install.sh", "echo no shebang\n");
    put(root, "checks/zeta", "#!/bin/sh\necho z\n");
    put(root, "checks/alpha", "#!/bin/sh\n");
    put(root, "checks/no-newline", "#!/bin/sh");
    put(root, "checks/beta", "#!/bin/bash\n");
    put(root, "checks/flag", "#!/bin/sh -e\n");
    put(root, "checks/plain", "echo hi\n#!/bin/sh\n");
    put(root, "checks/empty", "");
    put(root, "checks/items.json", "{\n\"#!/bin/sh\": 1}\n");
    put(root, "checks/nested/inner", "#!/bin/sh\n");
    symlink("alpha", root.join("checks/link")).unwrap();
    dir
}

const MIXED_LIST: [&str; 4] = [
    "install.sh",
    "checks/alpha",
    "checks/no-newline",
    "checks/zeta",
];

#[test]
fn the_files_are_install_sh_and_the_sh_launchers_of_checks_by_name() {
    // Broken, the list holds a data file, a script of another shell, a file of a folder below
    // `checks/`, a link, or lacks the installer, a launcher, or the order by name.
    let _serial = serial();
    let dir = mixed_repository();
    assert_eq!(shell_files(dir.path()).unwrap(), MIXED_LIST);

    // And the program gives exactly that list to shellcheck, after `-s sh`.
    let stubs = Stubs::new();
    let output = lint(dir.path(), &stubs, &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    let here = dir.path().canonicalize().unwrap();
    assert_eq!(
        stubs.calls().last().unwrap(),
        &format!(
            "{} shellcheck -s sh {}",
            here.display(),
            MIXED_LIST.join(" ")
        )
    );
}

#[test]
fn the_list_of_a_repository_without_launchers_is_the_installer() {
    // Broken, the list is empty and shellcheck is not given the installer.
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "install.sh", "#!/bin/sh\n");
    put(dir.path(), "checks/data.json", "{}\n");
    assert_eq!(shell_files(dir.path()).unwrap(), ["install.sh"]);
}

#[test]
fn a_file_that_cannot_be_read_is_unmeasured_before_any_step_runs() {
    // Broken, the file is left out of the list, or the run starts the steps first: the list is
    // given to shellcheck without it, or a stand-in is started.
    let _serial = serial();
    let dir = repository();
    let secret = dir.path().join("checks/secret");
    fs::write(&secret, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&secret, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&secret).is_ok() {
        println!("skipped: this user can read a file with no permissions, as root can");
        return;
    }
    let error = shell_files(dir.path()).unwrap_err();
    assert!(error.starts_with("cannot read checks/secret: "), "{error}");
    let stubs = Stubs::new();
    let output = lint(dir.path(), &stubs, &[]);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    let got = lines(&output);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        got[0].starts_with("unmeasured: cannot read checks/secret: "),
        "{got:?}"
    );
    assert_eq!(stubs.calls(), Vec::<String>::new());
}

#[test]
fn a_missing_installer_or_checks_folder_is_unmeasured() {
    // Broken, the list is made without the installer or without the folder, and shellcheck reads
    // less than the gate means it to.
    let _serial = serial();
    let dir = repository();
    fs::remove_file(dir.path().join("install.sh")).unwrap();
    let error = shell_files(dir.path()).unwrap_err();
    assert!(error.starts_with("cannot read install.sh: "), "{error}");
    let stubs = Stubs::new();
    let output = lint(dir.path(), &stubs, &[]);
    assert_eq!(code(&output), 2);
    assert!(
        lines(&output)[0].starts_with("unmeasured: cannot read install.sh: "),
        "{}",
        stdout(&output)
    );
    assert_eq!(stubs.calls(), Vec::<String>::new());

    let dir = repository();
    fs::remove_dir_all(dir.path().join("checks")).unwrap();
    let error = shell_files(dir.path()).unwrap_err();
    assert!(error.starts_with("cannot read checks: "), "{error}");
}

#[test]
fn a_name_under_checks_that_is_not_utf_8_is_unmeasured() {
    // Broken, the name is dropped or turned into text that names another file.
    let _serial = serial();
    let dir = repository();
    let name = OsString::from_vec(b"b\xffd".to_vec());
    if fs::write(dir.path().join("checks").join(name), "#!/bin/sh\n").is_err() {
        println!("skipped: this file system takes no name that is not UTF-8");
        return;
    }
    let error = shell_files(dir.path()).unwrap_err();
    assert_eq!(error, "a name under checks is not valid UTF-8: b\u{fffd}d");
}

// The launcher.

fn launcher() -> PathBuf {
    repo().join("checks/lint")
}

#[test]
fn the_launcher_is_an_executable_shell_script_of_under_70_lines() {
    // Broken, the launcher is not executable, starts with another interpreter or has grown into
    // a program of its own.
    let _serial = serial();
    let text = fs::read_to_string(launcher()).unwrap();
    assert_eq!(text.lines().next(), Some("#!/bin/sh"));
    assert_ne!(
        fs::metadata(launcher()).unwrap().permissions().mode() & 0o111,
        0
    );
    assert!(text.lines().count() < 70, "{} lines", text.lines().count());
}

#[test]
fn the_launcher_refuses_a_symbolic_link_to_itself() {
    // Broken, the launcher follows the link and starts cargo, or prints another line, or exits
    // with another code than 2.
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("lint");
    symlink(launcher(), &link).unwrap();
    let output = Command::new(&link).output().unwrap();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(
        stdout(&output).trim_end(),
        "unmeasured: cannot find the directory of the launcher"
    );
}

#[test]
fn a_launcher_in_a_directory_that_holds_no_lint_exits_2() {
    // Broken, the launcher takes a directory that does not hold it for the repository, or prints
    // another line.
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    fs::copy(launcher(), dir.path().join("renamed")).unwrap();
    let output = Command::new(dir.path().join("renamed")).output().unwrap();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(
        stdout(&output).trim_end(),
        "unmeasured: cannot find the directory of the launcher"
    );
}

/// The tools of the system that the launcher runs besides `cargo`, and no `dirname`.
const TOOLS: [&str; 4] = ["mktemp", "cat", "rm", "grep"];

/// A directory with the tools of the launcher and a `cargo` that runs the shell script `body`.
fn launcher_path(body: &str) -> tempfile::TempDir {
    let bin = tempfile::tempdir().unwrap();
    for tool in TOOLS {
        symlink(system_tool(tool), bin.path().join(tool)).unwrap();
    }
    write_program(bin.path(), "cargo", &format!("#!/bin/sh\n{body}\n"));
    bin
}

/// A shell of the system, and the options it is started with.
const MODES: [(&str, &[&str]); 6] = [
    ("sh", &[]),
    ("sh", &["-e"]),
    ("dash", &[]),
    ("bash", &[]),
    ("zsh", &[]),
    ("zsh", &["-e"]),
];

fn find_shell(name: &str) -> Option<PathBuf> {
    ["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"]
        .into_iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|path| path.is_file())
}

/// The launcher run by each shell of the system that `MODES` names, with the `PATH` of `bin` only,
/// a `TMPDIR` that must be empty afterwards, and the arguments `args`. A shell that the system
/// does not have is skipped, and the run says so. `sh` must be there.
fn run_launcher_in_every_shell(bin: &Path, cwd: &Path, args: &[&str]) -> Vec<(String, Output)> {
    let mut runs = Vec::new();
    for (shell, options) in MODES {
        let name = format!("{shell} {}", options.join(" "))
            .trim_end()
            .to_owned();
        let Some(found) = find_shell(shell) else {
            println!("skipped {name}: the system has no {shell}");
            continue;
        };
        let tmp = tempfile::tempdir().unwrap();
        // zsh reads the `.zshenv` of the user, and one that puts the real `cargo` first in the
        // `PATH` would hide the stand-in.
        let no_dotfiles = tempfile::tempdir().unwrap();
        let output = Command::new(found)
            .args(options)
            .arg(launcher())
            .args(args)
            .current_dir(cwd)
            .env("PATH", bin)
            .env("TMPDIR", tmp.path())
            .env("ZDOTDIR", no_dotfiles.path())
            .output()
            .unwrap();
        let left: Vec<_> = fs::read_dir(tmp.path()).unwrap().collect();
        assert!(left.is_empty(), "{name}: the launcher left {left:?}");
        runs.push((name, output));
    }
    assert!(runs.iter().any(|(name, _)| name == "sh"), "sh did not run");
    runs
}

#[test]
fn the_launcher_maps_the_status_and_the_verdict_line_in_every_shell() {
    // Broken, the exit code or the last line differs from the one in the table for a stand-in
    // that prints that and exits with that status. The stand-in prints `to stderr` on standard
    // error first, which must come out on standard error.
    let _serial = serial();
    let contradiction = "unmeasured: cargo exited 0 with a verdict line that contradicts it";
    let cases = [
        ("echo 'Lint passes: stub'\nexit 0", 0, "Lint passes: stub"),
        (
            "exit 0",
            2,
            "unmeasured: cargo exited 0 without a Lint verdict line",
        ),
        (
            "echo 'D7 passes: another check'\nexit 0",
            2,
            "unmeasured: cargo exited 0 without a Lint verdict line",
        ),
        ("echo 'Lint fails: stub'\nexit 1", 1, "Lint fails: stub"),
        (
            "echo 'Lint passes: stub'\nexit 1",
            2,
            "unmeasured: cargo exited 1 without a Lint verdict line",
        ),
        (
            "echo 'Lint passes: stub'\necho 'Lint fails: stub'\nexit 0",
            2,
            contradiction,
        ),
        (
            "echo 'unmeasured: stub'\necho 'Lint passes: stub'\nexit 0",
            2,
            contradiction,
        ),
        // A line counts only when it begins with the words.
        (
            "echo 'Lint passes: stub'\necho 'about Lint fails: stub'\necho ' unmeasured: stub'\nexit 0",
            0,
            " unmeasured: stub",
        ),
        ("echo 'unmeasured: stub'\nexit 2", 2, "unmeasured: stub"),
        ("exit 101", 2, "unmeasured: cargo exited 101"),
        ("exit 127", 2, "unmeasured: cargo exited 127"),
    ];
    let mut wrong = Vec::new();
    for (body, expected, last) in cases {
        let bin = launcher_path(&format!("echo 'to stderr' >&2\n{body}"));
        for (name, output) in run_launcher_in_every_shell(bin.path(), &repo(), &[]) {
            let out = stdout(&output);
            if code(&output) != expected
                || out.lines().last() != Some(last)
                || stderr(&output) != "to stderr\n"
            {
                wrong.push(format!(
                    "{name} with {body:?}: exit {}, stdout {out:?}, stderr {:?}",
                    code(&output),
                    stderr(&output)
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_launcher_starts_the_program_in_the_repository_root_with_its_arguments() {
    // Broken, the launcher runs another command, drops the arguments, or runs it from the
    // directory it was started in, and the lines the stand-in printed differ.
    let _serial = serial();
    let bin =
        launcher_path("echo \"root: $(pwd -P)\"\necho \"args: $*\"\necho 'Lint passes: stub'");
    let elsewhere = tempfile::tempdir().unwrap();
    let root = repo().canonicalize().unwrap();
    for (name, output) in
        run_launcher_in_every_shell(bin.path(), elsewhere.path(), &["--root", "a b"])
    {
        assert_eq!(code(&output), 0, "{name}: {}", stdout(&output));
        assert_eq!(
            stdout(&output).lines().collect::<Vec<_>>(),
            [
                format!("root: {}", root.display()).as_str(),
                "args: run -q -p aealp-checks --bin lint -- --root a b",
                "Lint passes: stub",
            ],
            "{name}"
        );
    }
}

#[test]
fn without_cargo_the_launcher_exits_2() {
    // Broken, the launcher passes or fails when it could not start cargo.
    let _serial = serial();
    let bin = tempfile::tempdir().unwrap();
    for tool in TOOLS {
        symlink(system_tool(tool), bin.path().join(tool)).unwrap();
    }
    for (name, output) in run_launcher_in_every_shell(bin.path(), &repo(), &[]) {
        assert_eq!(
            code(&output),
            2,
            "{name}: {}{}",
            stdout(&output),
            stderr(&output)
        );
        assert!(
            stdout(&output).contains("unmeasured: cargo exited 127"),
            "{name}: {}{}",
            stdout(&output),
            stderr(&output)
        );
    }
}
