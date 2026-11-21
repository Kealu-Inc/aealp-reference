//! D7: the demonstration. One program runs the checks of D3 to D6, in that order, and passes only
//! when all four exit 0.
//!
//! D7 runs the launchers `checks/d3`, `checks/d4`, `checks/d5` and `checks/d6` of the repository
//! root as programs, each with the root as its current directory and its standard input closed,
//! and reads their exit codes and their output. It does not call the library of any of them, so
//! what it runs is what a person runs by hand.
//!
//! Before any check starts, each of the four launchers must be an executable file. A missing or
//! not executable launcher is `unmeasured:` and nothing is run, because the last check, D6, starts
//! six agent sessions on the login and no run of it is wanted for a demonstration that cannot end
//! in a pass.
//!
//! The checks run one after the other, and D7 stops at the first check that does not pass. The
//! verdict of a check is read as the launchers of D3 to D6 read the verdict of their own program:
//!
//! - Exit 0 passes when the output holds a line that starts `D<n> passes:` and no line that
//!   starts `D<n> fails:` or `unmeasured:`.
//! - Exit 1 fails when the output holds a line that starts `D<n> fails:`.
//! - Every other result is unmeasured: exit 2, an exit code that is not 0, 1 or 2, an end by a
//!   signal, a check that does not end within the time limit, a launcher that cannot be started,
//!   exit 0 without its line or with a line of a failure, and exit 1 without its line.
//!
//! Every line that a check printed is printed again with the name of the check in front of it
//! (`d3 | ` for its standard output, `d3 stderr | ` for its standard error) and with its control
//! characters escaped, so that nothing a check prints can start a line of its own, and none can
//! be read as the verdict of D7. After the lines of a check comes `d<n> <code>`, its exit code,
//! and a check that D7 did not reach is `d<n> not run`.
//!
//! The last line is `D7 passes: d3 0, d4 0, d5 0, d6 0` with exit 0, `D7 fails: checks/d<n>
//! exited 1` with exit 1, or `unmeasured: <reason>` with exit 2. D7 fixes no date: the program that
//! runs it prints the date line first, as every check does, and the date of the run is the one that
//! the output carries.

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub use crate::corpus::Report;
use crate::escape_controls;

/// The checks that D7 runs, in the order that it runs them. Each is the launcher `checks/<name>`.
pub const CHECKS: [&str; 4] = ["d3", "d4", "d5", "d6"];

/// The time that one check may take, in seconds, when no limit is given. D6 starts six agent
/// sessions of up to 300 seconds each, and D3 to D5 may build the workspace first.
pub const DEFAULT_TIME_LIMIT_SECONDS: u64 = 3600;

/// How long the output of a check is read after the check has ended, for both of its streams
/// together. A process that the launcher left behind can hold its pipes open, and the output is
/// read for this long and no longer.
const GRACE: Duration = Duration::from_secs(2);

/// How often a running check is looked at.
const POLL: Duration = Duration::from_millis(20);

/// What D7 reads besides the repository root.
pub struct Options {
    /// The time that one check may take. A check that has not ended by then is ended by D7.
    pub time_limit: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            time_limit: Duration::from_secs(DEFAULT_TIME_LIMIT_SECONDS),
        }
    }
}

/// What one launcher did.
struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

/// What D7 makes of the exit code and the output of one check.
enum Verdict {
    Passes,
    Fails,
    Unmeasured(String),
}

/// Runs `checks/d3` to `checks/d6` of the repository `root` and reports what each did.
pub fn run(root: &Path, options: &Options) -> Report {
    for name in CHECKS {
        if let Err(reason) = executable(root, name) {
            return unmeasured(lines_with_rest(Vec::new(), 0), reason);
        }
    }
    let mut lines = Vec::new();
    let mut codes = Vec::new();
    for (index, name) in CHECKS.into_iter().enumerate() {
        let ran = match start(root, name, options) {
            Ok(ran) => ran,
            Err(reason) => return unmeasured(lines_with_rest(lines, index + 1), reason),
        };
        for line in ran.stdout.lines() {
            lines.push(format!("{name} | {}", escape_controls(line)));
        }
        for line in ran.stderr.lines() {
            lines.push(format!("{name} stderr | {}", escape_controls(line)));
        }
        lines.push(format!("{name} {}", ran.code));
        match judge(name, &ran) {
            Verdict::Passes => codes.push(format!("{name} {}", ran.code)),
            Verdict::Fails => {
                lines = lines_with_rest(lines, index + 1);
                lines.push(format!("D7 fails: checks/{name} exited {}", ran.code));
                return Report {
                    lines,
                    exit_code: 1,
                };
            }
            Verdict::Unmeasured(reason) => {
                return unmeasured(lines_with_rest(lines, index + 1), reason)
            }
        }
    }
    lines.push(format!("D7 passes: {}", codes.join(", ")));
    Report {
        lines,
        exit_code: 0,
    }
}

/// `lines` with `d<n> not run` added for each check from position `from` on, so that the output
/// names every check, whether it ran or not.
fn lines_with_rest(mut lines: Vec<String>, from: usize) -> Vec<String> {
    for name in &CHECKS[from.min(CHECKS.len())..] {
        lines.push(format!("{name} not run"));
    }
    lines
}

fn unmeasured(mut lines: Vec<String>, reason: String) -> Report {
    lines.push(format!("unmeasured: {}", escape_controls(&reason)));
    Report {
        lines,
        exit_code: 2,
    }
}

/// Whether `checks/<name>` of `root` is a file that can be started: a regular file, or a link to
/// one, with an execute bit.
fn executable(root: &Path, name: &str) -> Result<(), String> {
    let path = root.join("checks").join(name);
    match fs::metadata(&path) {
        Err(e) => Err(format!("cannot read checks/{name}: {e}")),
        Ok(meta) if !meta.is_file() => Err(format!("checks/{name} is not a file")),
        Ok(meta) if meta.permissions().mode() & 0o111 == 0 => {
            Err(format!("checks/{name} is not executable"))
        }
        Ok(_) => Ok(()),
    }
}

/// The bytes that a thread has read from a pipe so far, and whether it has reached the end.
struct Reader {
    bytes: Arc<Mutex<Vec<u8>>>,
    thread: thread::JoinHandle<()>,
}

impl Reader {
    fn new(mut pipe: impl Read + Send + 'static) -> Reader {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&bytes);
        let thread = thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                sink.lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .extend_from_slice(&buffer[..n]);
            }
        });
        Reader { bytes, thread }
    }

    /// What was read, once the pipe has ended or, when a process that the launcher left behind
    /// holds it, at the `deadline`.
    fn finish(self, deadline: Instant) -> String {
        while !self.thread.is_finished() && Instant::now() < deadline {
            thread::sleep(POLL);
        }
        let bytes = self
            .bytes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// Starts `checks/<name>` in `root` and waits for it, for at most the time limit. The error is
/// the reason the check could not be measured.
fn start(root: &Path, name: &str, options: &Options) -> Result<Ran, String> {
    let mut child = Command::new(root.join("checks").join(name))
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start checks/{name}: {e}"))?;
    let stdout = Reader::new(child.stdout.take().ok_or("no standard output")?);
    let stderr = Reader::new(child.stderr.take().ok_or("no standard error")?);
    let deadline = Instant::now() + options.time_limit;
    let status = loop {
        match child.try_wait() {
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("cannot wait for checks/{name}: {e}"));
            }
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "checks/{name} did not end within {} seconds",
                    options.time_limit.as_secs()
                ));
            }
            Ok(None) => thread::sleep(POLL),
        }
    };
    let grace = Instant::now() + GRACE;
    let (stdout, stderr) = (stdout.finish(grace), stderr.finish(grace));
    match status.code() {
        Some(code) => Ok(Ran {
            code,
            stdout,
            stderr,
        }),
        None => Err(format!("checks/{name} was ended by a signal")),
    }
}

/// What the exit code and the standard output of the check `name` say.
fn judge(name: &str, ran: &Ran) -> Verdict {
    let number = &name[1..];
    let passes = format!("D{number} passes:");
    let fails = format!("D{number} fails:");
    let has = |prefix: &str| ran.stdout.lines().any(|line| line.starts_with(prefix));
    match ran.code {
        0 if has(&fails) || has("unmeasured:") => Verdict::Unmeasured(format!(
            "checks/{name} exited 0 and printed a line of {} as well",
            if has(&fails) {
                "a failure"
            } else {
                "something it could not measure"
            }
        )),
        0 if has(&passes) => Verdict::Passes,
        0 => Verdict::Unmeasured(format!(
            "checks/{name} exited 0 without a line that starts {passes}"
        )),
        1 if has(&fails) => Verdict::Fails,
        1 => Verdict::Unmeasured(format!(
            "checks/{name} exited 1 without a line that starts {fails}"
        )),
        2 => Verdict::Unmeasured(format!("checks/{name} exited 2, which could not measure")),
        code => Verdict::Unmeasured(format!("checks/{name} exited {code}, which is no verdict")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran(code: i32, stdout: &str) -> Ran {
        Ran {
            code,
            stdout: stdout.to_owned(),
            stderr: String::new(),
        }
    }

    fn reason(verdict: Verdict) -> String {
        match verdict {
            Verdict::Unmeasured(reason) => reason,
            Verdict::Passes => "passes".to_owned(),
            Verdict::Fails => "fails".to_owned(),
        }
    }

    #[test]
    fn the_checks_are_d3_to_d6_in_order() {
        assert_eq!(CHECKS, ["d3", "d4", "d5", "d6"]);
    }

    #[test]
    fn exit_0_with_its_line_passes() {
        assert_eq!(
            reason(judge("d4", &ran(0, "date\nD4 passes: 80 cases\n"))),
            "passes"
        );
    }

    #[test]
    fn the_line_is_the_one_of_the_check_that_ran() {
        assert_eq!(
            reason(judge("d4", &ran(0, "D3 passes: 76 cases\n"))),
            "checks/d4 exited 0 without a line that starts D4 passes:"
        );
    }

    #[test]
    fn a_line_that_holds_the_text_but_does_not_start_with_it_is_no_verdict() {
        assert_eq!(
            reason(judge("d3", &ran(0, "see D3 passes: here\n"))),
            "checks/d3 exited 0 without a line that starts D3 passes:"
        );
    }

    #[test]
    fn exit_0_with_a_line_of_a_failure_or_of_unmeasured_is_unmeasured() {
        assert_eq!(
            reason(judge("d5", &ran(0, "D5 passes: x\nD5 fails: y\n"))),
            "checks/d5 exited 0 and printed a line of a failure as well"
        );
        assert_eq!(
            reason(judge("d5", &ran(0, "D5 passes: x\nunmeasured: y\n"))),
            "checks/d5 exited 0 and printed a line of something it could not measure as well"
        );
    }

    #[test]
    fn exit_1_with_its_line_fails_and_without_it_is_unmeasured() {
        assert_eq!(reason(judge("d6", &ran(1, "D6 fails: x\n"))), "fails");
        assert_eq!(
            reason(judge("d6", &ran(1, "D6 passes: x\n"))),
            "checks/d6 exited 1 without a line that starts D6 fails:"
        );
    }

    #[test]
    fn exit_2_and_every_other_code_is_unmeasured() {
        assert_eq!(
            reason(judge("d3", &ran(2, "unmeasured: x\n"))),
            "checks/d3 exited 2, which could not measure"
        );
        for code in [3, 126, 127, 255, -1] {
            assert_eq!(
                reason(judge("d3", &ran(code, "D3 passes: x\n"))),
                format!("checks/d3 exited {code}, which is no verdict")
            );
        }
    }

    #[test]
    fn the_rest_of_the_checks_are_named_from_a_position() {
        assert_eq!(
            lines_with_rest(vec!["x".into()], 2),
            ["x", "d5 not run", "d6 not run"]
        );
        assert_eq!(lines_with_rest(Vec::new(), 4), Vec::<String>::new());
        assert_eq!(lines_with_rest(Vec::new(), 9), Vec::<String>::new());
    }
}
