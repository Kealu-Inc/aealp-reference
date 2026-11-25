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
//!   a pipe of its output that cannot be read, exit 0 without its line or with a line of a
//!   failure, and exit 1 without its line.
//!
//! Every line that a check printed is printed again with the name of the check in front of it
//! (`d3 | ` for its standard output, `d3 stderr | ` for its standard error, the lines of the
//! first stream before those of the second) and with its control characters escaped, so that
//! nothing a check prints can start a line of its own, and none can be read as the verdict of D7.
//! After the lines of a check comes `d<n> <code>`, its exit code, or `d<n> no status` when the
//! check ended without an exit code that D7 could read (it did not end within the time limit, a
//! signal ended it, it could not be started, or its output could not be read); the lines that it
//! printed before are printed as well. A check that D7 did not reach is `d<n> not run`.
//!
//! A check that has not ended within the time limit is ended with the processes that `ps` shows
//! below it at that moment, its children, their children and so on: D7 sends the signal TERM to
//! the check and to them, waits for the grace until the check and they have ended, and then sends
//! KILL to those that are still running. A launcher removes its temporary files when it gets TERM,
//! as it does when a person ends it. A process whose parent has ended before the listing, and a
//! process that starts after it, is not one of them: it is not ended and not counted, and the
//! line of the reason says nothing of it. A process that a check leaves behind after it has ended
//! on its own is not ended either; its output is read for the grace and no longer.
//!
//! The last line is `D7 passes: d3 0, d4 0, d5 0, d6 0` with exit 0, `D7 fails: checks/d<n>
//! exited 1` with exit 1, or `unmeasured: <reason>` with exit 2. D7 fixes no date: the program that
//! runs it prints the date line first, as every check does, and the date of the run is the one that
//! the output carries.

use std::fs;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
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

/// Two waits of the same length. The output of a check is read for this long after the check has
/// ended, for both of its streams together, because a process that the launcher left behind can
/// hold its pipes open. A check that has reached the time limit, and the processes below it, get
/// this long after TERM to end before the KILL.
const GRACE: Duration = Duration::from_secs(2);

/// How often a running check is looked at.
const POLL: Duration = Duration::from_millis(20);

/// How often the processes below a check that is being ended are looked at: one shell is started
/// for each look.
const LOOK: Duration = Duration::from_millis(50);

/// What D7 reads besides the repository root.
pub struct Options {
    /// The time that one check may take. A check that has not ended by then is ended by D7, with
    /// the processes that `ps` shows below it at that moment.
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

/// A check that ended without an exit code that D7 can read: why it cannot be measured and what it
/// printed until then.
struct Unended {
    reason: String,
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
    let root = match std::path::absolute(root) {
        Ok(root) => root,
        Err(e) => {
            return unmeasured(
                lines_with_rest(Vec::new(), 0),
                format!("cannot make the repository root absolute: {e}"),
            )
        }
    };
    let root = root.as_path();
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
            Err(unended) => {
                push_output(&mut lines, name, &unended.stdout, &unended.stderr);
                lines.push(format!("{name} no status"));
                return unmeasured(lines_with_rest(lines, index + 1), unended.reason);
            }
        };
        push_output(&mut lines, name, &ran.stdout, &ran.stderr);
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

/// Adds the lines of a check, each with the name of the check in front of it and its control
/// characters escaped: the lines of standard output first, then those of standard error.
fn push_output(lines: &mut Vec<String>, name: &str, stdout: &str, stderr: &str) {
    for line in stdout.lines() {
        lines.push(format!("{name} | {}", escape_controls(line)));
    }
    for line in stderr.lines() {
        lines.push(format!("{name} stderr | {}", escape_controls(line)));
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
            let mut buffer = [0u8; 8192];
            loop {
                match pipe.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => sink
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .extend_from_slice(&buffer[..n]),
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => {
                        *failed
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(e.to_string());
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
    /// process that the launcher left behind holds it, at the `deadline`.
    fn finish(self, deadline: Instant) -> (String, Option<String>) {
        while !self.thread.is_finished() && Instant::now() < deadline {
            thread::sleep(POLL);
        }
        let bytes = self
            .bytes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let failure = self
            .failure
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        (String::from_utf8_lossy(&bytes).into_owned(), failure)
    }
}

/// Starts `checks/<name>` in `root`, which is an absolute path, and waits for it, for at most the
/// time limit. The error is the reason the check could not be measured, with what it printed.
fn start(root: &Path, name: &str, options: &Options) -> Result<Ran, Unended> {
    let nothing = |reason: String| Unended {
        reason,
        stdout: String::new(),
        stderr: String::new(),
    };
    let mut child = Command::new(root.join("checks").join(name))
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| nothing(format!("cannot start checks/{name}: {e}")))?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        let notes = end(&mut child);
        return Err(nothing(format!(
            "checks/{name} has no pipe for its output{notes}"
        )));
    };
    let (stdout, stderr) = (Reader::new(out), Reader::new(err));
    // A limit that the clock cannot add to the time now is no limit.
    let deadline = Instant::now().checked_add(options.time_limit);
    let mut unended = None;
    let status = loop {
        match child.try_wait() {
            Err(e) => {
                let notes = end(&mut child);
                unended = Some(format!("cannot wait for checks/{name}: {e}{notes}"));
                break None;
            }
            Ok(Some(status)) => break Some(status),
            Ok(None) if deadline.is_some_and(|deadline| Instant::now() >= deadline) => {
                let notes = end(&mut child);
                unended = Some(format!(
                    "checks/{name} did not end within {} seconds{notes}",
                    options.time_limit.as_secs()
                ));
                break None;
            }
            Ok(None) => thread::sleep(POLL),
        }
    };
    let grace = Instant::now() + GRACE;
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
        return Err(with_output(format!(
            "cannot read the output of checks/{name}: {e}"
        )));
    }
    match status.and_then(|status| status.code()) {
        Some(code) => Ok(Ran {
            code,
            stdout,
            stderr,
        }),
        None => Err(with_output(format!("checks/{name} was ended by a signal"))),
    }
}

/// Ends a check that has not ended within the time limit, with the processes that `ps` shows below
/// it at that moment. The check and they get TERM, and D7 waits for the grace until the check and
/// they have ended; those that are still running then get KILL. A process whose parent has ended
/// before the listing, and one that starts after it, is not one of them. The result is what the
/// reason of the check says about the end, empty when all went well.
fn end(child: &mut Child) -> String {
    let root = child.id();
    let (below, listing) = match descendants(root) {
        Ok(below) => (below, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let mut all = vec![root];
    all.extend(&below);
    let mut signals = signal("TERM", &all).err();
    let grace = Instant::now() + GRACE;
    let mut ended = false;
    while Instant::now() < grace {
        ended = ended || matches!(child.try_wait(), Ok(Some(_)));
        if !ended {
            thread::sleep(POLL);
            continue;
        }
        // The check has ended and is reaped, so the processes below it are looked at by number.
        match alive(&below) {
            Ok(running) if !running.is_empty() => thread::sleep(LOOK),
            _ => break,
        }
    }
    if !ended {
        let _ = child.kill();
        let _ = child.wait();
    }
    let running = alive(&below).unwrap_or_else(|_| below.clone());
    signals = signals.or(signal("KILL", &running).err());
    thread::sleep(POLL);
    // The look before the KILL that cannot be made reads all of them as still running, and the
    // KILL goes to all of them. The look after it that cannot be made gives no number; the notes
    // already say that no shell could be started when that is the cause.
    let left = alive(&running).map_or(0, |left| left.len());
    notes(listing.as_deref(), signals.as_deref(), left)
}

/// What the reason of a check that was ended says about the end: that the processes below it
/// could not be listed, that a signal could not be sent, and how many are still running.
fn notes(listing: Option<&str>, signals: Option<&str>, left: usize) -> String {
    let mut text = String::new();
    if let Some(e) = listing {
        text.push_str(&format!(
            "; the processes below the check could not be listed, so only the check itself was ended ({e})"
        ));
    }
    if let Some(e) = signals {
        text.push_str(&format!("; a signal could not be sent ({e})"));
    }
    if left > 0 {
        text.push_str(&format!(
            "; {left} of the processes below the check are still running"
        ));
    }
    text
}

/// The numbers of the processes that `root` started and that are still running: its children,
/// their children and so on, as `ps` lists them.
fn descendants(root: u32) -> Result<Vec<u32>, String> {
    let output = Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run ps: {e}"))?;
    if !output.status.success() {
        return Err(format!("ps exited {}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let pairs: Vec<(u32, u32)> = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
        })
        .collect();
    let mut found: Vec<u32> = Vec::new();
    let mut frontier = vec![root];
    while let Some(parent) = frontier.pop() {
        for &(pid, ppid) in &pairs {
            if ppid == parent && pid != root && !found.contains(&pid) {
                found.push(pid);
                frontier.push(pid);
            }
        }
    }
    Ok(found)
}

/// Sends `signal`, a name such as `TERM`, to each of the processes. A process that is gone is not
/// an error. The shell of the system sends it, so that no library of signals is needed; the error
/// is that this shell could not be started.
fn signal(signal: &str, pids: &[u32]) -> Result<(), String> {
    if pids.is_empty() {
        return Ok(());
    }
    Command::new("sh")
        .args([
            "-c",
            r#"signal=$1; shift; kill -s "$signal" -- "$@" 2>/dev/null"#,
            "sh",
            signal,
        ])
        .args(pids.iter().map(u32::to_string))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|_| ())
        .map_err(|e| format!("cannot run sh: {e}"))
}

/// Those of the processes that are still running, or why that cannot be read. One shell looks at
/// all of them.
fn alive(pids: &[u32]) -> Result<Vec<u32>, String> {
    if pids.is_empty() {
        return Ok(Vec::new());
    }
    let output = Command::new("sh")
        .args([
            "-c",
            r#"for pid; do kill -0 "$pid" 2>/dev/null && echo "$pid"; done; exit 0"#,
            "sh",
        ])
        .args(pids.iter().map(u32::to_string))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run sh: {e}"))?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect())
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

    /// A pipe that gives what the script says: bytes, an interrupted read, or an error.
    struct Scripted(Vec<std::io::Result<Vec<u8>>>);

    impl Read for Scripted {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                return Ok(0);
            }
            match self.0.remove(0) {
                Ok(bytes) => {
                    buffer[..bytes.len()].copy_from_slice(&bytes);
                    Ok(bytes.len())
                }
                Err(e) => Err(e),
            }
        }
    }

    fn read_all(script: Vec<std::io::Result<Vec<u8>>>) -> (String, Option<String>) {
        Reader::new(Scripted(script)).finish(Instant::now() + Duration::from_secs(30))
    }

    #[test]
    fn an_interrupted_read_is_tried_again() {
        let (text, failure) = read_all(vec![
            Ok(b"one\n".to_vec()),
            Err(std::io::Error::from(ErrorKind::Interrupted)),
            Ok(b"two\n".to_vec()),
        ]);
        assert_eq!(text, "one\ntwo\n");
        assert_eq!(failure, None);
    }

    #[test]
    fn a_read_that_fails_is_reported_with_what_was_read_before_it() {
        let (text, failure) = read_all(vec![
            Ok(b"one\n".to_vec()),
            Err(std::io::Error::other("planted")),
            Ok(b"never read\n".to_vec()),
        ]);
        assert_eq!(text, "one\n");
        assert_eq!(failure.as_deref(), Some("planted"));
    }

    #[test]
    fn the_notes_of_an_end_say_what_could_not_be_listed_or_sent_and_what_is_still_running() {
        assert_eq!(notes(None, None, 0), "");
        assert_eq!(
            notes(Some("ps exited 1"), None, 0),
            "; the processes below the check could not be listed, so only the check itself was ended (ps exited 1)"
        );
        assert_eq!(
            notes(None, Some("cannot run sh: gone"), 0),
            "; a signal could not be sent (cannot run sh: gone)"
        );
        assert_eq!(
            notes(None, None, 2),
            "; 2 of the processes below the check are still running"
        );
        assert_eq!(
            notes(None, Some("x"), 1),
            "; a signal could not be sent (x); 1 of the processes below the check are still running"
        );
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
