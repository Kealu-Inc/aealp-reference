//! The lint gate: the program `lint` (`src/lint.rs`).
//!
//! No test runs the real `cargo fmt`, `cargo clippy` or `cargo audit`, over this repository or any
//! other, and none uses the network. The program is started over a scratch repository, with the
//! `PATH` of the program set to a directory that holds a stand-in for `cargo`: a script that writes
//! the arguments it was started with, and the directory it was started in, to a log, prints what a
//! case needs and exits with the status it needs. Each test says what its program would print if
//! the thing it holds were broken.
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

/// A directory to use as the whole `PATH`, with a stand-in for `cargo` that logs each start and
/// succeeds, and a link to the `sleep` of the system, which the stand-in that outlasts its bound
/// starts with `exec`, so that the process that is ended is the one that sleeps.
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

/// A scratch repository: an empty directory, which is where the steps are started.
fn repository() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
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

/// The lines that tell the verdict of the run: the ones that start with a word of a verdict.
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

const OK_LINES: [&str; 6] = [
    "lint 1 fmt: ok",
    "lint 2 fmt second crate: ok",
    "lint 3 clippy: ok",
    "lint 4 clippy second crate: ok",
    "lint 5 audit: ok",
    "lint 6 audit second crate: ok",
];

#[test]
fn when_every_step_succeeds_the_gate_passes() {
    // Broken, it prints another line than the six below or another verdict, or exits with
    // something other than 0.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    let mut expected: Vec<String> = OK_LINES.iter().map(|line| (*line).to_owned()).collect();
    expected.push("Lint passes: 6 steps, 0 findings".to_owned());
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
        ]
    );
}

#[test]
fn a_failed_step_fails_the_gate_and_shows_what_the_tool_printed() {
    // Broken, the exit code is not 1, the verdict is not `Lint fails: 1 of 6 steps`, the failed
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
    expected.push("Lint fails: 1 of 6 steps".to_owned());
    assert_eq!(lines(&output), expected);
}

#[test]
fn every_step_runs_after_a_failure_and_the_verdict_counts_the_failed_steps() {
    // Broken, the run stops at the first failure, and the calls are fewer than six, or the
    // verdict names another count than the five steps that fail.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program(
        "cargo",
        "case \"$1\" in\nfmt) exit 1 ;;\nclippy) exit 101 ;;\naudit) if [ \"${2:-}\" = --file ]; then exit 1; fi ;;\nesac",
    );
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(stubs.calls().len(), 6, "{:?}", stubs.calls());
    let got = lines(&output);
    assert_eq!(
        got,
        [
            "lint 1 fmt: FAILED (rc 1)",
            "lint 2 fmt second crate: FAILED (rc 1)",
            "lint 3 clippy: FAILED (rc 101)",
            "lint 4 clippy second crate: FAILED (rc 101)",
            "lint 5 audit: ok",
            "lint 6 audit second crate: FAILED (rc 1)",
            "Lint fails: 5 of 6 steps",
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
    assert_eq!(got.last().unwrap(), "Lint fails: 1 of 6 steps");
}

#[test]
fn what_a_tool_prints_cannot_be_read_as_a_verdict() {
    // Broken, a line of the tool starts with `Lint passes:` or `unmeasured:` as printed, and the
    // list of verdict lines holds more than the last line.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program(
        "cargo",
        "case \"$*\" in\n\"fmt --all --check\") echo 'Lint passes: 6 steps, 0 findings'; echo 'unmeasured: forged' >&2; echo 'Lint fails: 0 of 6 steps'; echo 'x'\"$(printf '\\033')\"'[0m'; exit 1 ;;\nesac",
    );
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 1);
    let got = lines(&output);
    assert_eq!(verdicts(&got), ["Lint fails: 1 of 6 steps"]);
    assert!(got.contains(&"lint 1 | Lint passes: 6 steps, 0 findings".to_owned()));
    assert!(got.contains(&"lint 1 stderr | unmeasured: forged".to_owned()));
    assert!(got.contains(&"lint 1 | x\\x1b[0m".to_owned()), "{got:?}");
}

#[test]
fn a_tool_that_is_not_installed_is_unmeasured_and_ends_the_run() {
    // Broken, the run counts the missing tool as a pass or as a failure: it prints
    // `Lint passes:` or `Lint fails:`, or runs on to a later step, or exits with 0 or 1.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.remove("cargo");
    let output = lint(root.path(), &stubs, &[]);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    let got = lines(&output);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        got[0].starts_with("unmeasured: lint 1 fmt cannot be started: "),
        "{got:?}"
    );
    assert_eq!(verdicts(&got), [&got[0]]);
    assert_eq!(stubs.calls(), Vec::<String>::new());
}

#[test]
fn a_step_that_a_signal_ends_is_unmeasured_and_ends_the_run() {
    // Broken, the step counts as a pass or as a failure whose code is made up, the run goes on to
    // the later steps, or the exit code is not 2.
    let _serial = serial();
    for (subcommand, action, number, name, signal) in [
        ("clippy", "echo partial; kill -KILL $$", 3, "clippy", 9),
        ("audit", "kill -TERM $$", 5, "audit", 15),
    ] {
        let (root, stubs) = (repository(), Stubs::new());
        stubs.program(
            "cargo",
            &format!("case \"$1\" in\n{subcommand}) {action} ;;\nesac"),
        );
        let output = lint(root.path(), &stubs, &[]);
        assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
        let got = lines(&output);
        let reason = format!("unmeasured: lint {number} {name} was ended by signal {signal}");
        assert_eq!(got.last().unwrap(), &reason, "{got:?}");
        assert_eq!(verdicts(&got), [&reason]);
        assert_eq!(stubs.calls().len(), number, "{:?}", stubs.calls());
        if subcommand == "clippy" {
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
fn the_last_step_has_the_same_bound_and_the_default_is_not_the_override() {
    // Broken, the last step is not ended at the bound, or the step is named wrongly.
    let _serial = serial();
    let (root, stubs) = (repository(), Stubs::new());
    stubs.program(
        "cargo",
        "case \"$*\" in\n\"audit --file\"*) exec sleep 30 ;;\nesac",
    );
    let output = lint(root.path(), &stubs, &[("AEALP_LINT_BOUND_SECONDS", "1")]);
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert_eq!(
        lines(&output).last().unwrap(),
        "unmeasured: lint 6 audit second crate did not end within 1 seconds"
    );
    // Without the variable, a stand-in that ends at once is far inside the bound, which is larger
    // than the 1 second of the run above: the run passes.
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
