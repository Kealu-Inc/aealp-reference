//! The lint gate. One program runs the formatting check, clippy and the dependency audit, and passes
//! only when every step passes.
//!
//! The steps run from the repository root, in this order, each with its standard output and its
//! standard error captured:
//!
//! 1. `cargo fmt --all --check`
//! 2. `cargo fmt --check --manifest-path crates/aealp-second-check/Cargo.toml`
//! 3. `cargo clippy --workspace --all-targets --locked -- -D warnings`
//! 4. `cargo clippy --all-targets --locked --manifest-path crates/aealp-second-check/Cargo.toml -- -D warnings`
//! 5. `cargo audit`
//! 6. `cargo audit --file crates/aealp-second-check/Cargo.lock`
//!
//! Step 4 keeps `--locked`. A `Cargo.lock` of the second crate that is out of date makes cargo
//! exit with a code that is not 0, and the step fails with the message of cargo.
//!
//! Each step prints `lint <n> <short name>: ok`, or `lint <n> <short name>: FAILED (rc <code>)`
//! followed by the output of the tool. Every line that a failed step printed is printed again with
//! `lint <n> | ` in front of it for its standard output and `lint <n> stderr | ` for its standard
//! error, the lines of the first stream before those of the second, and with its control
//! characters escaped, so that nothing a tool prints can start a line of its own, and none can be
//! read as the verdict.
//!
//! Every step runs, also after a step that failed, so that one run shows every finding. The last
//! line is `Lint passes: 6 steps, 0 findings` with exit 0, `Lint fails: <k> of 6 steps` with exit 1,
//! or `unmeasured: <reason>` with exit 2.
//!
//! A step that cannot be started, that a signal ends, that does not end within its bound, or whose
//! output cannot be read is unmeasured. It is not counted as a pass or as a failure, and it ends
//! the run at once, with the lines of the steps before it and what it printed until then. A bound
//! is 1200 seconds for a step, or the whole number of seconds in the variable
//! `AEALP_LINT_BOUND_SECONDS`, which is meant for the tests. A step that reaches its bound is ended
//! with the signal KILL, and the processes that it started are left to end on their own.
//!
//! A cargo subcommand that is not installed, such as `cargo audit` without `cargo-audit`, is a
//! failed step with the message of cargo and not an unmeasured run: cargo itself started.

use std::io::{ErrorKind, Read};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

pub use crate::corpus::Report;
use crate::{after, escape_controls};

/// The variable that sets the bound of every step, in whole seconds. It is read in one place,
/// [`options_from_environment`].
pub const BOUND_VARIABLE: &str = "AEALP_LINT_BOUND_SECONDS";

/// The time that a step may take, in seconds, when the variable is not set. The clippy steps may
/// build the dependencies first.
pub const CARGO_BOUND_SECONDS: u64 = 1200;

/// The manifest and the lock file of the second crate, which is outside the workspace.
const SECOND_MANIFEST: &str = "crates/aealp-second-check/Cargo.toml";
const SECOND_LOCK: &str = "crates/aealp-second-check/Cargo.lock";

/// The steps that run `cargo`, in order: the short name and the arguments.
const CARGO_STEPS: [(&str, &[&str]); 6] = [
    ("fmt", &["fmt", "--all", "--check"]),
    (
        "fmt second crate",
        &["fmt", "--check", "--manifest-path", SECOND_MANIFEST],
    ),
    (
        "clippy",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    ),
    (
        "clippy second crate",
        &[
            "clippy",
            "--all-targets",
            "--locked",
            "--manifest-path",
            SECOND_MANIFEST,
            "--",
            "-D",
            "warnings",
        ],
    ),
    ("audit", &["audit"]),
    ("audit second crate", &["audit", "--file", SECOND_LOCK]),
];

/// The wait for the output of a step after the step has ended, for both of its streams together,
/// because a process that the step left behind can hold its pipes open.
const GRACE: Duration = Duration::from_secs(2);

/// How often a running step is looked at.
const POLL: Duration = Duration::from_millis(20);

/// What the lint gate reads besides the repository root.
pub struct Options {
    /// The time that a step may take.
    pub cargo_bound: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            cargo_bound: Duration::from_secs(CARGO_BOUND_SECONDS),
        }
    }
}

/// The options that the environment gives: the default, or the bound of [`BOUND_VARIABLE`] when it
/// is set. This is the one place that reads the variable.
///
/// # Errors
///
/// Returns the reason when the variable is set and is not a whole number of seconds, 1 or more, or
/// is not valid UTF-8. It is no reason to take the default: a bound that was meant and is wrong
/// would run a step with another bound than the one that was asked for.
pub fn options_from_environment() -> Result<Options, String> {
    match std::env::var(BOUND_VARIABLE) {
        Ok(text) => options_from(Some(&text)),
        Err(std::env::VarError::NotPresent) => options_from(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err(format!("{BOUND_VARIABLE} is not valid UTF-8"))
        }
    }
}

/// The options for the value of the variable, if it is set.
fn options_from(value: Option<&str>) -> Result<Options, String> {
    let Some(text) = value else {
        return Ok(Options::default());
    };
    match text.parse::<u64>() {
        Ok(seconds) if seconds >= 1 => Ok(Options {
            cargo_bound: Duration::from_secs(seconds),
        }),
        _ => Err(format!(
            "{BOUND_VARIABLE} needs a whole number of seconds, 1 or more"
        )),
    }
}

/// One step: the program with its arguments and the longest time it may take.
struct Step {
    number: usize,
    name: &'static str,
    program: &'static str,
    args: Vec<String>,
    bound: Duration,
}

/// The six steps in order.
fn steps(options: &Options) -> Vec<Step> {
    CARGO_STEPS
        .iter()
        .enumerate()
        .map(|(index, (name, args))| Step {
            number: index.saturating_add(1),
            name,
            program: "cargo",
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            bound: options.cargo_bound,
        })
        .collect()
}

/// What a step did, from its exit status.
#[derive(Debug, PartialEq, Eq)]
enum Class {
    Passed,
    Failed(i32),
    /// The step ended without an exit code, and why.
    Unmeasured(String),
}

/// The class of an exit status: 0 passes, any other code fails, and an end by a signal, which
/// leaves no code, is unmeasured.
fn classify(code: Option<i32>, signal: Option<i32>) -> Class {
    match (code, signal) {
        (Some(0), _) => Class::Passed,
        (Some(code), _) => Class::Failed(code),
        (None, Some(signal)) => Class::Unmeasured(format!("was ended by signal {signal}")),
        (None, None) => Class::Unmeasured("ended without an exit code".to_owned()),
    }
}

/// The line of a step that ended: `ok`, or `FAILED` with its exit code.
fn step_line(number: usize, name: &str, failure: Option<i32>) -> String {
    match failure {
        None => format!("lint {number} {name}: ok"),
        Some(code) => format!("lint {number} {name}: FAILED (rc {code})"),
    }
}

/// The last line and the exit code: `failed` of `total` steps failed.
fn verdict(failed: usize, total: usize) -> (String, u8) {
    if failed == 0 {
        (format!("Lint passes: {total} steps, 0 findings"), 0)
    } else {
        (format!("Lint fails: {failed} of {total} steps"), 1)
    }
}

/// Runs the six steps in the repository `root` and reports what each did.
#[must_use]
pub fn run(root: &Path, options: &Options) -> Report {
    let root = match std::path::absolute(root) {
        Ok(root) => root,
        Err(e) => {
            return unmeasured(
                Vec::new(),
                &format!("cannot make the repository root absolute: {e}"),
            )
        }
    };
    let steps = steps(options);
    let mut lines = Vec::new();
    let mut failed = 0_usize;
    for step in &steps {
        let ended = match start(&root, step) {
            Ok(ended) => ended,
            Err(unended) => {
                push_output(&mut lines, step.number, &unended.stdout, &unended.stderr);
                return unmeasured(lines, &unended.reason);
            }
        };
        match classify(ended.status.code(), ended.status.signal()) {
            Class::Passed => lines.push(step_line(step.number, step.name, None)),
            Class::Failed(code) => {
                failed = failed.saturating_add(1);
                lines.push(step_line(step.number, step.name, Some(code)));
                push_output(&mut lines, step.number, &ended.stdout, &ended.stderr);
            }
            Class::Unmeasured(what) => {
                push_output(&mut lines, step.number, &ended.stdout, &ended.stderr);
                return unmeasured(lines, &format!("lint {} {} {what}", step.number, step.name));
            }
        }
    }
    let (last, exit_code) = verdict(failed, steps.len());
    lines.push(last);
    Report { lines, exit_code }
}

fn unmeasured(mut lines: Vec<String>, reason: &str) -> Report {
    lines.push(format!("unmeasured: {}", escape_controls(reason)));
    Report {
        lines,
        exit_code: 2,
    }
}

/// Adds the lines that a step printed, each with the number of the step in front of it and its
/// control characters escaped: the lines of standard output first, then those of standard error.
fn push_output(lines: &mut Vec<String>, number: usize, stdout: &str, stderr: &str) {
    for line in stdout.lines() {
        lines.push(format!("lint {number} | {}", escape_controls(line)));
    }
    for line in stderr.lines() {
        lines.push(format!("lint {number} stderr | {}", escape_controls(line)));
    }
}

/// What a step that ended did.
struct Ended {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

/// A step that did not end with a status that can be read: why it cannot be measured and what it
/// printed until then.
struct Unended {
    reason: String,
    stdout: String,
    stderr: String,
}

/// The bytes that a thread has read from a pipe so far, and the error that stopped it, if one did.
struct Reader {
    bytes: Arc<Mutex<Vec<u8>>>,
    failure: Arc<Mutex<Option<String>>>,
    thread: thread::JoinHandle<()>,
}

impl Reader {
    fn new(mut pipe: impl Read + Send + 'static) -> Reader {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let failure = Arc::new(Mutex::new(None));
        let (sink, failed) = (Arc::clone(&bytes), Arc::clone(&failure));
        let thread = thread::spawn(move || {
            let mut buffer = [0_u8; 8192];
            loop {
                match pipe.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => sink
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .extend_from_slice(buffer.get(..n).unwrap_or_default()),
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => {
                        *failed.lock().unwrap_or_else(PoisonError::into_inner) =
                            Some(e.to_string());
                        break;
                    }
                }
            }
        });
        Reader {
            bytes,
            failure,
            thread,
        }
    }

    /// What was read and the error that stopped the read, once the pipe has ended or, when a
    /// process that the step left behind holds it, at the `deadline`.
    fn finish(self, deadline: Instant) -> (String, Option<String>) {
        while !self.thread.is_finished() && Instant::now() < deadline {
            thread::sleep(POLL);
        }
        let bytes = self
            .bytes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let failure = self
            .failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        (String::from_utf8_lossy(&bytes).into_owned(), failure)
    }
}

/// Ends a step that has not ended on its own, with the signal KILL, and reaps it. The processes
/// that it started are left alone.
fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Starts the step in `root`, which is an absolute path, and waits for it, for at most its bound.
/// The error is the reason the step cannot be measured, with what it printed.
fn start(root: &Path, step: &Step) -> Result<Ended, Unended> {
    let label = format!("lint {} {}", step.number, step.name);
    let nothing = |reason: String| Unended {
        reason,
        stdout: String::new(),
        stderr: String::new(),
    };
    let mut child = Command::new(step.program)
        .args(&step.args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| nothing(format!("{label} cannot be started: {e}")))?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        end(&mut child);
        return Err(nothing(format!("{label} has no pipe for its output")));
    };
    let (stdout, stderr) = (Reader::new(out), Reader::new(err));
    // A bound that the clock cannot add to the time now is no bound.
    let deadline = Instant::now().checked_add(step.bound);
    let mut unended = None;
    let status = loop {
        match child.try_wait() {
            Err(e) => {
                end(&mut child);
                unended = Some(format!("{label} cannot be waited for: {e}"));
                break None;
            }
            Ok(Some(status)) => break Some(status),
            Ok(None) if deadline.is_some_and(|deadline| Instant::now() >= deadline) => {
                end(&mut child);
                unended = Some(format!(
                    "{label} did not end within {} seconds",
                    step.bound.as_secs()
                ));
                break None;
            }
            Ok(None) => thread::sleep(POLL),
        }
    };
    let grace = after(GRACE);
    let ((stdout, out_failure), (stderr, err_failure)) =
        (stdout.finish(grace), stderr.finish(grace));
    let with_output = |reason: String| Unended {
        reason,
        stdout: stdout.clone(),
        stderr: stderr.clone(),
    };
    if let Some(reason) = unended {
        return Err(with_output(reason));
    }
    if let Some(e) = out_failure.or(err_failure) {
        return Err(with_output(format!("{label} output cannot be read: {e}")));
    }
    match status {
        Some(status) => Ok(Ended {
            status,
            stdout,
            stderr,
        }),
        None => Err(with_output(format!("{label} has no status"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exit_code_of_0_passes_and_any_other_code_fails() {
        assert_eq!(classify(Some(0), None), Class::Passed);
        for code in [1, 2, 101, 126, 127, 255, -1] {
            assert_eq!(classify(Some(code), None), Class::Failed(code));
        }
    }

    #[test]
    fn an_end_by_a_signal_is_unmeasured_and_never_a_pass() {
        assert_eq!(
            classify(None, Some(9)),
            Class::Unmeasured("was ended by signal 9".to_owned())
        );
        assert_eq!(
            classify(None, Some(15)),
            Class::Unmeasured("was ended by signal 15".to_owned())
        );
        assert_eq!(
            classify(None, None),
            Class::Unmeasured("ended without an exit code".to_owned())
        );
    }

    #[test]
    fn a_status_made_by_the_system_is_classified_by_its_code_and_its_signal() {
        let exited = |code: i32| ExitStatus::from_raw(code.checked_shl(8).unwrap());
        let signalled = ExitStatus::from_raw(9);
        let (code, signal) = (exited(1).code(), exited(1).signal());
        assert_eq!(classify(code, signal), Class::Failed(1));
        assert_eq!(
            classify(exited(0).code(), exited(0).signal()),
            Class::Passed
        );
        assert_eq!(
            classify(signalled.code(), signalled.signal()),
            Class::Unmeasured("was ended by signal 9".to_owned())
        );
    }

    #[test]
    fn the_verdict_line_says_how_many_steps_failed() {
        assert_eq!(
            verdict(0, 6),
            ("Lint passes: 6 steps, 0 findings".to_owned(), 0)
        );
        assert_eq!(verdict(1, 6), ("Lint fails: 1 of 6 steps".to_owned(), 1));
        assert_eq!(verdict(6, 6), ("Lint fails: 6 of 6 steps".to_owned(), 1));
    }

    #[test]
    fn the_line_of_a_step_is_ok_or_failed_with_its_code() {
        assert_eq!(step_line(1, "fmt", None), "lint 1 fmt: ok");
        assert_eq!(
            step_line(4, "clippy second crate", Some(101)),
            "lint 4 clippy second crate: FAILED (rc 101)"
        );
    }

    #[test]
    fn the_output_of_a_step_is_prefixed_and_escaped_so_that_it_forges_no_verdict() {
        let mut lines = Vec::new();
        push_output(
            &mut lines,
            3,
            "Lint passes: 6 steps, 0 findings\nunmeasured: x\n",
            "red \u{1b}[31mtext\n",
        );
        assert_eq!(
            lines,
            [
                "lint 3 | Lint passes: 6 steps, 0 findings",
                "lint 3 | unmeasured: x",
                "lint 3 stderr | red \\x1b[31mtext",
            ]
        );
    }

    #[test]
    fn the_six_steps_run_in_order_with_the_arguments_of_the_gate() {
        let steps = steps(&Options::default());
        let table: Vec<(usize, &str, &str, String, u64)> = steps
            .iter()
            .map(|s| {
                (
                    s.number,
                    s.name,
                    s.program,
                    s.args.join(" "),
                    s.bound.as_secs(),
                )
            })
            .collect();
        let cargo = |number, name, args: &str| (number, name, "cargo", args.to_owned(), 1200);
        assert_eq!(
            table,
            [
                cargo(1, "fmt", "fmt --all --check"),
                cargo(
                    2,
                    "fmt second crate",
                    "fmt --check --manifest-path crates/aealp-second-check/Cargo.toml"
                ),
                cargo(
                    3,
                    "clippy",
                    "clippy --workspace --all-targets --locked -- -D warnings"
                ),
                cargo(
                    4,
                    "clippy second crate",
                    "clippy --all-targets --locked --manifest-path crates/aealp-second-check/Cargo.toml -- -D warnings"
                ),
                cargo(5, "audit", "audit"),
                cargo(
                    6,
                    "audit second crate",
                    "audit --file crates/aealp-second-check/Cargo.lock"
                ),
            ]
        );
    }

    #[test]
    fn without_the_variable_the_bound_is_20_minutes() {
        let options = options_from(None).unwrap();
        assert_eq!(options.cargo_bound, Duration::from_secs(1200));
    }

    #[test]
    fn the_variable_sets_the_bound() {
        let options = options_from(Some("3")).unwrap();
        assert_eq!(options.cargo_bound, Duration::from_secs(3));
    }

    #[test]
    fn a_value_that_is_not_a_whole_number_of_seconds_is_an_error_and_not_the_default() {
        for text in ["", "0", "-1", "1.5", "ten", "1 ", "99999999999999999999999"] {
            assert_eq!(
                options_from(Some(text)).err().as_deref(),
                Some("AEALP_LINT_BOUND_SECONDS needs a whole number of seconds, 1 or more"),
                "{text:?}"
            );
        }
    }
}
