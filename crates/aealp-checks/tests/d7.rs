//! D7: the program that runs the checks D3 to D6, each as `cargo run -q -p aealp-checks --bin d<n>`,
//! and passes only when all four exit 0.
//!
//! Every test runs in a scratch repository whose `cargo` is a stand-in, `bin/cargo`, that answers
//! `run -q -p aealp-checks --bin <check>` by starting the stand-in of that check, `stand-in/<check>`.
//! The stand-ins of the checks are small shell scripts that write their name to `ran.log` in the
//! current directory and print and exit as the case needs, so no test starts the real `cargo` or a
//! real check, and none starts the agent sessions of D6. The tests of the library call `d7::run`
//! with the stand-in as `Options::cargo`, and the tests at the end start the program `d7` as a file
//! of its own, with a `PATH` that finds the stand-in first, so that no `cargo build` replaces it
//! while a test runs.

#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use aealp_checks::d7::{self, Options, CHECKS, DEFAULT_TIME_LIMIT_SECONDS};

mod common;
use common::is_control_or_separator;

/// The stand-in for `cargo`: it answers `run -q -p aealp-checks --bin <check>` by starting the
/// stand-in of the check in the directory it is started in, and nothing else. `exec` keeps the
/// process, so what D7 ends is the stand-in of the check.
const CARGO: &str = r#"#!/bin/sh
if [ "$1 $2 $3 $4 $5" != "run -q -p aealp-checks --bin" ]; then
    echo "stand-in cargo: unexpected arguments: $*" >&2
    exit 64
fi
exec "./stand-in/$6"
"#;

/// A stand-in that passes: it records that it ran and prints its own line of a pass.
fn passing(name: &str) -> String {
    format!(
        "#!/bin/sh\necho {name} >> ran.log\necho \"{} passes: stand-in\"\n",
        name.to_uppercase()
    )
}

/// A scratch repository whose `cargo` is the stand-in and whose four checks are the passing
/// stand-ins.
fn scratch() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fill(dir.path());
    dir
}

/// Puts the stand-in for `cargo` and the four passing stand-ins of the checks into `root`.
fn fill(root: &Path) {
    write_script(&root.join("bin/cargo"), CARGO);
    for name in CHECKS {
        write_check(root, name, &passing(name));
    }
}

fn write_check(root: &Path, name: &str, script: &str) {
    write_script(&root.join("stand-in").join(name), script);
}

fn write_script(path: &Path, script: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let _ = fs::remove_file(path);
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// The names that the stand-ins wrote to `ran.log`, in order.
fn ran(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join("ran.log"))
        .map(|log| log.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The options of a run in the scratch repository `root`: the default time limit and the stand-in
/// for `cargo` of `root`.
fn options(root: &Path) -> Options {
    Options {
        cargo: root.join("bin/cargo").into_os_string(),
        ..Options::default()
    }
}

fn run(root: &Path) -> d7::Report {
    d7::run(root, &options(root))
}

/// The options of a run in `root` with a time limit of `seconds`.
fn limit(root: &Path, seconds: u64) -> Options {
    Options {
        time_limit: Duration::from_secs(seconds),
        ..options(root)
    }
}

#[test]
fn the_checks_are_run_in_the_order_of_d3_to_d6_and_all_four_passing_is_a_pass() {
    let dir = scratch();
    let report = run(dir.path());
    assert_eq!(
        report.lines,
        [
            "d3 | D3 passes: stand-in",
            "d3 0",
            "d4 | D4 passes: stand-in",
            "d4 0",
            "d5 | D5 passes: stand-in",
            "d5 0",
            "d6 | D6 passes: stand-in",
            "d6 0",
            "D7 passes: d3 0, d4 0, d5 0, d6 0",
        ]
    );
    assert_eq!(report.exit_code, 0);
    assert_eq!(ran(dir.path()), ["d3", "d4", "d5", "d6"]);
}

#[test]
fn a_check_that_fails_stops_the_run_and_the_rest_are_not_run() {
    for (index, name) in CHECKS.into_iter().enumerate() {
        let dir = scratch();
        let number = name.to_uppercase();
        write_check(
            dir.path(),
            name,
            &format!(
                "#!/bin/sh\necho {name} >> ran.log\necho \"{number} fails: planted\"\nexit 1\n"
            ),
        );
        let report = run(dir.path());
        assert_eq!(report.exit_code, 1, "{name}: {:?}", report.lines);
        let mut want = Vec::new();
        for earlier in &CHECKS[..index] {
            want.push(format!(
                "{earlier} | {} passes: stand-in",
                earlier.to_uppercase()
            ));
            want.push(format!("{earlier} 0"));
        }
        want.push(format!("{name} | {number} fails: planted"));
        want.push(format!("{name} 1"));
        for later in &CHECKS[index + 1..] {
            want.push(format!("{later} not run"));
        }
        want.push(format!("D7 fails: check {name} exited 1"));
        assert_eq!(report.lines, want, "{name}");
        assert_eq!(ran(dir.path()), CHECKS[..=index], "{name}");
    }
}

#[test]
fn a_check_that_cannot_measure_is_unmeasured_and_stops_the_run() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d4",
        "#!/bin/sh\necho d4 >> ran.log\necho \"unmeasured: planted\"\nexit 2\n",
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines[report.lines.len() - 4..],
        [
            "d4 2",
            "d5 not run",
            "d6 not run",
            "unmeasured: check d4 exited 2, which could not measure"
        ]
    );
    assert_eq!(ran(dir.path()), ["d3", "d4"]);
}

#[test]
fn a_status_that_is_no_verdict_is_unmeasured() {
    // (script, what the last line says)
    let cases = [
        (
            "echo d3 >> ran.log\nexit 0\n",
            "unmeasured: check d3 exited 0 without a line that starts D3 passes:",
        ),
        (
            "echo d3 >> ran.log\necho \"D4 passes: another check's line\"\nexit 0\n",
            "unmeasured: check d3 exited 0 without a line that starts D3 passes:",
        ),
        (
            "echo d3 >> ran.log\necho \"see D3 passes: here\"\nexit 0\n",
            "unmeasured: check d3 exited 0 without a line that starts D3 passes:",
        ),
        (
            "echo d3 >> ran.log\necho \"D3 passes: x\"\necho \"D3 fails: y\"\nexit 0\n",
            "unmeasured: check d3 exited 0 and printed a line of a failure as well",
        ),
        (
            "echo d3 >> ran.log\necho \"D3 passes: x\"\necho \"unmeasured: y\"\nexit 0\n",
            "unmeasured: check d3 exited 0 and printed a line of something it could not measure as well",
        ),
        (
            "echo d3 >> ran.log\necho \"D3 passes: x\"\nexit 1\n",
            "unmeasured: check d3 exited 1 without a line that starts D3 fails:",
        ),
        (
            "echo d3 >> ran.log\necho \"D3 fails: x\"\nexit 3\n",
            "unmeasured: check d3 exited 3, which is no verdict",
        ),
        (
            "echo d3 >> ran.log\necho \"D3 passes: x\"\nexit 127\n",
            "unmeasured: check d3 exited 127, which is no verdict",
        ),
    ];
    for (body, last) in cases {
        let dir = scratch();
        write_check(dir.path(), "d3", &format!("#!/bin/sh\n{body}"));
        let report = run(dir.path());
        assert_eq!(report.exit_code, 2, "{body}: {:?}", report.lines);
        assert_eq!(report.lines.last().unwrap(), last, "{body}");
        assert!(report.lines.contains(&"d4 not run".to_owned()), "{body}");
        assert_eq!(ran(dir.path()), ["d3"], "{body}");
    }
}

#[test]
fn a_check_that_a_signal_ends_is_unmeasured() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d5",
        "#!/bin/sh\necho d5 >> ran.log\necho first line of d5\nkill -KILL $$\n",
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines[report.lines.len() - 4..],
        [
            "d5 | first line of d5",
            "d5 no status",
            "d6 not run",
            "unmeasured: check d5 was ended by a signal"
        ]
    );
    assert_eq!(ran(dir.path()), ["d3", "d4", "d5"]);
}

#[test]
fn a_cargo_that_cannot_be_started_is_unmeasured_and_names_the_check() {
    // The first check is the one that cannot be started, and nothing runs.
    let dir = scratch();
    let report = d7::run(
        dir.path(),
        &Options {
            cargo: dir.path().join("bin/no-such-cargo").into_os_string(),
            ..Options::default()
        },
    );
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines[..4],
        ["d3 no status", "d4 not run", "d5 not run", "d6 not run"]
    );
    assert!(
        report.lines[4].starts_with("unmeasured: cannot start cargo for d3: "),
        "{:?}",
        report.lines
    );
    assert_eq!(report.lines.len(), 5, "{:?}", report.lines);
    assert_eq!(ran(dir.path()), Vec::<String>::new());
}

#[test]
fn nothing_a_check_prints_can_be_read_as_a_line_of_d7() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho d3 >> ran.log\necho \"D7 passes: forged\"\necho \"unmeasured: forged\" >&2\necho \"D3 passes: x\"\n",
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{:?}", report.lines);
    for (position, line) in report.lines.iter().enumerate() {
        let own = position == report.lines.len() - 1;
        assert_eq!(
            line.starts_with("D7 passes:") || line.starts_with("unmeasured:"),
            own,
            "{line}"
        );
    }
    assert!(report.lines.contains(&"d3 | D7 passes: forged".to_owned()));
    assert!(report
        .lines
        .contains(&"d3 stderr | unmeasured: forged".to_owned()));
}

#[test]
fn control_characters_that_a_check_prints_are_written_out() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\nprintf 'D3 passes: \\033[31mred\\tx\\ry\\342\\200\\250\\342\\200\\251\\n'\nprintf 'D7 passes: forged\\rd3 0\\n' >&2\n",
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{:?}", report.lines);
    assert_eq!(
        report.lines[0],
        "d3 | D3 passes: \\x1b[31mred\\x09x\\ry\\u{2028}\\u{2029}"
    );
    assert_eq!(report.lines[1], "d3 stderr | D7 passes: forged\\rd3 0");
    for line in &report.lines {
        assert!(!line.chars().any(is_control_or_separator), "{line:?}");
    }
}

#[test]
fn what_a_check_prints_that_is_not_utf_8_does_not_stop_the_run() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\nprintf 'D3 passes: \\377\\n'\n",
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{:?}", report.lines);
    assert_eq!(report.lines[0], "d3 | D3 passes: \u{fffd}");
}

#[test]
fn the_standard_error_of_a_check_is_printed_after_its_standard_output() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho warning >&2\necho \"D3 passes: x\"\n",
    );
    let report = run(dir.path());
    assert_eq!(
        report.lines[..3],
        ["d3 | D3 passes: x", "d3 stderr | warning", "d3 0"]
    );
}

#[test]
fn a_check_runs_in_the_root_with_its_standard_input_closed() {
    let dir = scratch();
    // `cat` returns at once only when the standard input is closed.
    write_check(
        dir.path(),
        "d4",
        "#!/bin/sh\npwd -P > cwd.txt\ncat\necho \"D4 passes: x\"\n",
    );
    // With the input open, `cat` would wait for the limit and the check would be unmeasured, which
    // is exit 2, so the limit is ten seconds and not the hour of the default. The test does not
    // bound the time of the whole run: after each check the program reads the pipes for the grace
    // of 2 seconds when a process that another test started holds them, and four checks then take
    // more than ten seconds.
    let report = d7::run(dir.path(), &limit(dir.path(), 10));
    assert_eq!(report.exit_code, 0, "{:?}", report.lines);
    let cwd = fs::read_to_string(dir.path().join("cwd.txt")).unwrap();
    assert_eq!(
        Path::new(cwd.trim_end()),
        fs::canonicalize(dir.path()).unwrap()
    );
}

#[test]
fn the_output_of_a_check_is_read_while_it_runs() {
    // Two hundred thousand bytes on each stream fill a pipe many times over; a program that read
    // the streams after the end of the check would wait for ever.
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\nyes x | head -c 200000\necho\nyes y | head -c 200000 >&2\necho \"D3 passes: x\"\n",
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", report.lines.len());
    assert_eq!(
        report.lines.last().unwrap(),
        "D7 passes: d3 0, d4 0, d5 0, d6 0"
    );
    // 100000 lines of `x`, an empty line and the line of the pass on standard output, 100000
    // lines of `y` on standard error, `d3 0`, six lines for d4 to d6 and the last line.
    assert_eq!(report.lines.len(), 100_002 + 100_000 + 1 + 6 + 1);
}

/// Whether the process with this number has ended within `seconds`. It looks every 50
/// milliseconds until then, and once when `seconds` is 0. A process that is ended and not yet
/// collected by its parent counts as running, which is why more than one look is made.
fn ended_within(seconds: u64, pid: &str) -> bool {
    let until = Instant::now()
        .checked_add(Duration::from_secs(seconds))
        .unwrap();
    loop {
        let running = Command::new("sh")
            .args(["-c", r#"kill -0 "$1" 2>/dev/null"#, "sh", pid])
            .status()
            .unwrap()
            .success();
        if !running {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Sends KILL to the process with this number without looking at it first. Its one caller is
/// `gone_or_ended`, which looks first, because the number of a process that is gone may belong to
/// another process by now.
fn end_for_the_test(pid: &str) {
    let _ = Command::new("kill").args(["-9", pid]).status();
}

/// Waits for up to `seconds` for the process to end by itself, ends it for the test when it has
/// not, and says whether it had ended.
fn gone_or_ended(seconds: u64, pid: &str) -> bool {
    let gone = ended_within(seconds, pid);
    if !gone {
        end_for_the_test(pid);
    }
    gone
}

#[test]
fn a_check_that_does_not_end_within_the_limit_is_ended_with_what_it_started_and_is_unmeasured() {
    // The first check is the one that does not end. The stand-in starts a process of its own and
    // writes its number first. The limit of 10 seconds is long enough for a stand-in to start on
    // a busy machine, so that what the test reads does not depend on the start.
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho d3 >> ran.log\nsleep 4321 &\necho $! > sleep.pid\necho first line of d3\necho second line of d3\nwait\n",
    );
    let started = Instant::now();
    let report = d7::run(dir.path(), &limit(dir.path(), 10));
    let took = started.elapsed();
    // The process that the stand-in started is gone when D7 returns. The test ends it when it is
    // not, before it asserts anything.
    let pid = fs::read_to_string(dir.path().join("sleep.pid")).unwrap();
    let gone = gone_or_ended(5, pid.trim());
    assert!(took < Duration::from_secs(100), "{took:?}");
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines,
        [
            "d3 | first line of d3",
            "d3 | second line of d3",
            "d3 no status",
            "d4 not run",
            "d5 not run",
            "d6 not run",
            "unmeasured: check d3 did not end within 10 seconds"
        ]
    );
    assert_eq!(ran(dir.path()), ["d3"]);
    assert!(
        gone,
        "the process {} that the check started is still running",
        pid.trim()
    );
}

#[test]
fn a_check_that_is_ended_at_the_limit_runs_the_trap_that_removes_its_temporary_file() {
    // A check that holds a temporary file, a trap that removes it, and a program that the shell
    // waits for. A shell that is killed runs no trap, so the file is left unless the shell is
    // asked to end first.
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\nf=\"$PWD/leftover.tmp\"\n: > \"$f\"\ntrap 'rm -f \"$f\"' EXIT\ntrap 'exit 2' HUP INT TERM\necho d3 >> ran.log\nsh -c 'echo $$ > sleep.pid; exec sleep 4321'\n",
    );
    let report = d7::run(dir.path(), &limit(dir.path(), 10));
    let pid = fs::read_to_string(dir.path().join("sleep.pid")).unwrap();
    let gone = gone_or_ended(5, pid.trim());
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines.last().unwrap(),
        "unmeasured: check d3 did not end within 10 seconds"
    );
    // The shell started, so its temporary file was made, and it is removed.
    assert_eq!(ran(dir.path()), ["d3"]);
    assert!(!dir.path().join("leftover.tmp").exists());
    assert!(gone, "the process {pid} is running");
}

#[test]
fn a_process_below_a_check_that_ignores_term_is_killed_when_the_grace_has_passed() {
    // The process below the check ignores TERM, and `exec` keeps that, so only KILL ends it.
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho d3 >> ran.log\nsh -c 'trap \"\" TERM; echo $$ > ignores.pid; exec sleep 4322' &\nwait\n",
    );
    let report = d7::run(dir.path(), &limit(dir.path(), 10));
    let pid = fs::read_to_string(dir.path().join("ignores.pid")).unwrap();
    let gone = gone_or_ended(5, pid.trim());
    assert!(gone, "the process {pid} ignored TERM and is still running");
    // Nothing is left, so the line has no note.
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines.last().unwrap(),
        "unmeasured: check d3 did not end within 10 seconds"
    );
}

#[test]
fn a_process_below_a_check_that_needs_time_after_term_gets_it_before_the_kill() {
    // The check ends at once on TERM. The process below it needs half a second after TERM to write
    // its file, and the KILL must not come before that.
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho d3 >> ran.log\nsh -c 'echo $$ > slow.pid; trap \"sleep 0.5; echo done > slow.done; exit 0\" TERM; echo ready > slow.ready; while :; do sleep 0.1; done' &\nwait\n",
    );
    let report = d7::run(dir.path(), &limit(dir.path(), 10));
    // The shell below the check ends by its own trap; a test that fails leaves it, so it is ended.
    let pid = fs::read_to_string(dir.path().join("slow.pid")).unwrap();
    let _ = gone_or_ended(5, pid.trim());
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert!(dir.path().join("slow.ready").exists());
    assert!(
        dir.path().join("slow.done").exists(),
        "the process below the check was killed before it had written its file"
    );
    assert_eq!(
        report.lines.last().unwrap(),
        "unmeasured: check d3 did not end within 10 seconds"
    );
}

#[test]
fn a_time_limit_that_the_clock_cannot_count_is_no_limit() {
    let dir = scratch();
    let report = d7::run(
        dir.path(),
        &Options {
            time_limit: Duration::from_secs(u64::MAX),
            ..options(dir.path())
        },
    );
    assert_eq!(report.exit_code, 0, "{:?}", report.lines);
}

#[test]
fn the_program_takes_the_largest_whole_numbers_as_a_time_limit() {
    let dir = scratch();
    for seconds in ["9223372036854775807", "18446744073709551615"] {
        let output = start(dir.path(), &["--time-limit", seconds]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{seconds}: {:?}",
            lines(&output)
        );
        assert_eq!(
            lines(&output).last().unwrap(),
            "D7 passes: d3 0, d4 0, d5 0, d6 0"
        );
    }
}

/// The program started with the `PATH` that is given, which is where it finds `cargo`, `ps` and
/// `sh`.
fn start_with_path(root: &Path, args: &[&str], path: &str) -> Output {
    output_when_not_busy(
        Command::new(program())
            .current_dir(root)
            .args(args)
            .env("PATH", path),
    )
    .unwrap()
}

#[test]
fn when_ps_cannot_list_the_processes_the_line_says_that_only_the_check_was_ended() {
    let dir = scratch();
    let tools = dir.path().join("tools");
    fs::create_dir(&tools).unwrap();
    fs::write(tools.join("ps"), "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(tools.join("ps"), fs::Permissions::from_mode(0o755)).unwrap();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho d3 >> ran.log\nsleep 4323 &\necho $! > sleep.pid\nwait\n",
    );
    let bin = dir.path().join("bin");
    let path = format!("{}:{}:/usr/bin:/bin", tools.display(), bin.display());
    let output = start_with_path(dir.path(), &["--time-limit", "10"], &path);
    let pid = fs::read_to_string(dir.path().join("sleep.pid")).unwrap();
    // The process below the check was not listed, so it was not ended, and the test ends it.
    let running = !gone_or_ended(0, pid.trim());
    assert_eq!(output.status.code(), Some(2), "{:?}", lines(&output));
    let last = lines(&output).pop().unwrap();
    assert!(
        last.starts_with(
            "unmeasured: check d3 did not end within 10 seconds; the processes below the check could not be listed, so only the check itself was ended (ps exited "
        ),
        "{last}"
    );
    assert!(running, "the line says that the process was not ended");
}

#[test]
fn when_no_shell_can_be_started_the_line_says_that_a_signal_could_not_be_sent() {
    let dir = scratch();
    // A `PATH` that holds the stand-in for `cargo` and `ps`, and no `sh`.
    let tools = dir.path().join("tools");
    fs::create_dir(&tools).unwrap();
    let ps = ["/bin/ps", "/usr/bin/ps"]
        .into_iter()
        .find(|path| Path::new(path).exists())
        .expect("a ps");
    std::os::unix::fs::symlink(ps, tools.join("ps")).unwrap();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho $$ > check.pid\ntrap 'echo trapped > trap.ran; exit 0' TERM\necho d3 >> ran.log\n/bin/sleep 4324 &\necho $! > sleep.pid\nwait\n",
    );
    let bin = dir.path().join("bin");
    let path = format!("{}:{}", tools.display(), bin.display());
    let output = start_with_path(dir.path(), &["--time-limit", "10"], &path);
    let below = fs::read_to_string(dir.path().join("sleep.pid")).unwrap();
    let check = fs::read_to_string(dir.path().join("check.pid")).unwrap();
    // The check itself is ended by the KILL after the 2 seconds. It is looked at first, because it
    // ends by itself when the process that it waits for is ended. No TERM was sent, so the process
    // below the check is still running, and the test ends it.
    let check_gone = gone_or_ended(5, check.trim());
    let below_running = !gone_or_ended(0, below.trim());
    assert_eq!(output.status.code(), Some(2), "{:?}", lines(&output));
    let last = lines(&output).pop().unwrap();
    assert!(
        last.starts_with("unmeasured: check d3 did not end within 10 seconds; a signal could not be sent (cannot run sh: "),
        "{last}"
    );
    assert!(
        !last.contains("still running"),
        "the line gives no number for the processes that run on: {last}"
    );
    assert!(
        below_running,
        "the process below the check was ended, which the line says it was not"
    );
    assert!(
        check_gone,
        "the check was not ended by the KILL after the grace"
    );
    assert!(
        !dir.path().join("trap.ran").exists(),
        "the trap of TERM ran, so a TERM reached the check, which the line says was not sent"
    );
}

#[test]
fn a_check_that_ignores_term_is_killed_when_the_grace_has_passed() {
    // The check ignores TERM, so only the KILL after the 2 seconds ends it.
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho $$ > check.pid\ntrap '' TERM\necho d3 >> ran.log\nwhile :; do sleep 1; done\n",
    );
    let report = d7::run(dir.path(), &limit(dir.path(), 10));
    let pid = fs::read_to_string(dir.path().join("check.pid")).unwrap();
    let gone = gone_or_ended(5, pid.trim());
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines.last().unwrap(),
        "unmeasured: check d3 did not end within 10 seconds"
    );
    assert!(gone, "the check {pid} ignored TERM and is still running");
}

#[test]
fn a_process_two_levels_below_a_check_is_found_and_ended() {
    // The check starts a shell, which starts a process that ignores TERM, so that only a KILL
    // that reaches the grandchild ends it. The walk below the check must go past the children.
    let dir = scratch();
    fs::write(
        dir.path().join("mid.sh"),
        "#!/bin/sh\nsh -c 'trap \"\" TERM; echo $$ > deep.pid; exec sleep 4325' &\nwait\n",
    )
    .unwrap();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho d3 >> ran.log\nsh ./mid.sh &\nwait\n",
    );
    let report = d7::run(dir.path(), &limit(dir.path(), 10));
    let pid = fs::read_to_string(dir.path().join("deep.pid")).unwrap();
    let gone = gone_or_ended(5, pid.trim());
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines.last().unwrap(),
        "unmeasured: check d3 did not end within 10 seconds"
    );
    assert!(
        gone,
        "the process {pid} two levels below the check is still running"
    );
}

#[test]
fn a_check_that_prints_its_line_of_a_pass_on_standard_error_alone_is_unmeasured() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\necho d3 >> ran.log\necho \"D3 passes: x\" >&2\n",
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{:?}", report.lines);
    assert_eq!(
        report.lines.last().unwrap(),
        "unmeasured: check d3 exited 0 without a line that starts D3 passes:"
    );
    assert_eq!(ran(dir.path()), ["d3"]);
}

#[test]
fn a_process_that_a_check_leaves_holding_its_pipes_is_read_for_the_grace_and_no_longer() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d3",
        "#!/bin/sh\nsleep 120 &\necho $! > sleep.pid\necho \"D3 passes: x\"\n",
    );
    let started = Instant::now();
    let report = run(dir.path());
    let took = started.elapsed();
    // The process that the check left is not D7's to end, as `docs/checks.md` says, so it is
    // still running when D7 returns, and the test ends it.
    let pid = fs::read_to_string(dir.path().join("sleep.pid")).expect("the check writes its pid");
    let ended_by_itself = gone_or_ended(0, pid.trim());
    assert!(
        !ended_by_itself,
        "the process that the check left was gone when D7 returned, which the documents say D7 does not cause"
    );
    assert_eq!(report.exit_code, 0, "{:?}", report.lines);
    // Without the grace the run would wait for the 120 seconds of the process that was left. The
    // bound is far above the grace, because a busy machine can stop a test for tens of seconds.
    assert!(took < Duration::from_secs(100), "{took:?}");
    assert_eq!(report.lines[0], "d3 | D3 passes: x");
}

#[test]
fn the_time_limit_is_an_hour_by_default_and_the_cargo_is_the_one_on_the_path() {
    assert_eq!(DEFAULT_TIME_LIMIT_SECONDS, 3600);
    assert_eq!(Options::default().time_limit, Duration::from_secs(3600));
    assert_eq!(Options::default().cargo, "cargo");
}

// The program `d7`, started as a file of its own.

fn program() -> &'static Path {
    static COPY: OnceLock<PathBuf> = OnceLock::new();
    COPY.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("d7-program");
        fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("d7");
        // A file that is written over in place keeps the signature that the system read when it
        // last started it, and the system ends the next start of it. A new file has none.
        let _ = fs::remove_file(&copy);
        fs::copy(env!("CARGO_BIN_EXE_d7"), &copy).unwrap();
        copy
    })
}

fn start(root: &Path, args: &[&str]) -> Output {
    start_in(root, root, args)
}

/// The `PATH` of the test with `dir` in front of it.
fn path_with(dir: &Path) -> OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = vec![dir.to_path_buf()];
    dirs.extend(std::env::split_paths(&path));
    std::env::join_paths(dirs).unwrap()
}

/// The program started in `cwd` with `args`, with a `PATH` that finds the stand-in for `cargo` of
/// the scratch repository `stand_ins` first, and then the tools of the system.
fn start_in(cwd: &Path, stand_ins: &Path, args: &[&str]) -> Output {
    output_when_not_busy(
        Command::new(program())
            .current_dir(cwd)
            .args(args)
            .env("PATH", path_with(&stand_ins.join("bin"))),
    )
    .unwrap()
}

/// How often `output_when_not_busy` tries again, and how long it waits between two tries.
const BUSY_TRIES: usize = 50;
const BUSY_WAIT: Duration = Duration::from_millis(100);

/// The output of the command, which is started again while Linux refuses the start with
/// `ExecutableFileBusy` ("Text file busy"). The system refuses a start of a file while any process
/// holds the file open for writing. The tests run in threads of one process: when one thread
/// writes the file and another forks a child at that moment, the child holds the open file until
/// it has started its own program, so the start of the file that follows fails, although the file
/// is complete. Any other error, and the last try, are returned as they are.
fn output_when_not_busy(command: &mut Command) -> io::Result<Output> {
    for _ in 0..BUSY_TRIES {
        match command.output() {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                thread::sleep(BUSY_WAIT);
            }
            other => return other,
        }
    }
    command.output()
}

fn lines(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

fn is_date_line(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.len() == 20
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'Z'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19) || b.is_ascii_digit())
}

#[test]
fn the_program_prints_the_date_first_and_exits_0_on_a_pass() {
    let dir = scratch();
    let output = start(dir.path(), &[]);
    let lines = lines(&output);
    assert_eq!(output.status.code(), Some(0), "{lines:?}");
    assert!(is_date_line(&lines[0]), "{lines:?}");
    assert_eq!(lines[1], "d3 | D3 passes: stand-in");
    assert_eq!(lines.last().unwrap(), "D7 passes: d3 0, d4 0, d5 0, d6 0");
    assert_eq!(ran(dir.path()), ["d3", "d4", "d5", "d6"]);
}

#[test]
fn the_program_reads_the_root_of_the_option_and_not_the_current_directory() {
    let dir = scratch();
    let elsewhere = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap();
    let output = start_in(elsewhere.path(), dir.path(), &["--root", root]);
    assert_eq!(output.status.code(), Some(0), "{:?}", lines(&output));
    assert_eq!(ran(dir.path()), ["d3", "d4", "d5", "d6"]);
    assert_eq!(ran(elsewhere.path()), Vec::<String>::new());
}

#[test]
fn a_root_that_cannot_be_made_absolute_is_unmeasured_and_nothing_is_run() {
    let dir = scratch();
    // An empty path cannot be made absolute.
    let output = start(dir.path(), &["--root", ""]);
    assert_eq!(output.status.code(), Some(2), "{:?}", lines(&output));
    let printed = lines(&output);
    assert!(is_date_line(&printed[0]), "{printed:?}");
    assert_eq!(
        printed[1..5],
        ["d3 not run", "d4 not run", "d5 not run", "d6 not run"]
    );
    assert!(
        printed[5].starts_with("unmeasured: cannot make the repository root absolute: "),
        "{printed:?}"
    );
    assert_eq!(printed.len(), 6, "{printed:?}");
}

#[test]
fn a_relative_root_is_read_from_the_current_directory() {
    let parent = tempfile::tempdir().unwrap();
    let repository = parent.path().join("repository");
    fs::create_dir_all(&repository).unwrap();
    fill(&repository);
    for root in ["repository", "./repository", "repository/../repository"] {
        let _ = fs::remove_file(repository.join("ran.log"));
        let output = start_in(parent.path(), &repository, &["--root", root]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{root}: {:?}",
            lines(&output)
        );
        assert_eq!(ran(&repository), ["d3", "d4", "d5", "d6"], "{root}");
    }
}

#[test]
fn the_program_exits_1_when_a_check_fails_and_2_when_one_cannot_measure() {
    let dir = scratch();
    write_check(
        dir.path(),
        "d6",
        "#!/bin/sh\necho \"D6 fails: planted\"\nexit 1\n",
    );
    let output = start(dir.path(), &[]);
    assert_eq!(output.status.code(), Some(1), "{:?}", lines(&output));
    assert_eq!(
        lines(&output).last().unwrap(),
        "D7 fails: check d6 exited 1"
    );
    write_check(dir.path(), "d6", "#!/bin/sh\nexit 2\n");
    let output = start(dir.path(), &[]);
    assert_eq!(output.status.code(), Some(2), "{:?}", lines(&output));
    assert_eq!(
        lines(&output).last().unwrap(),
        "unmeasured: check d6 exited 2, which could not measure"
    );
}

#[test]
fn the_program_with_no_cargo_on_the_path_is_unmeasured_and_nothing_is_run() {
    let dir = scratch();
    let empty = tempfile::tempdir().unwrap();
    let output = start_with_path(dir.path(), &[], empty.path().to_str().unwrap());
    let printed = lines(&output);
    assert_eq!(output.status.code(), Some(2), "{printed:?}");
    assert!(is_date_line(&printed[0]), "{printed:?}");
    assert_eq!(
        printed[1..5],
        ["d3 no status", "d4 not run", "d5 not run", "d6 not run"]
    );
    assert!(
        printed[5].starts_with("unmeasured: cannot start cargo for d3: "),
        "{printed:?}"
    );
    assert_eq!(printed.len(), 6, "{printed:?}");
    assert_eq!(ran(dir.path()), Vec::<String>::new());
}

#[test]
fn the_program_takes_the_time_limit_in_whole_seconds() {
    let dir = scratch();
    write_check(dir.path(), "d3", "#!/bin/sh\nsleep 120\n");
    let started = Instant::now();
    let output = start(dir.path(), &["--time-limit", "1"]);
    assert!(started.elapsed() < Duration::from_secs(100));
    assert_eq!(output.status.code(), Some(2), "{:?}", lines(&output));
    assert_eq!(
        lines(&output).last().unwrap(),
        "unmeasured: check d3 did not end within 1 seconds"
    );
}

#[test]
fn a_bad_argument_is_unmeasured_exit_2_with_the_date_line_first_and_nothing_run() {
    let dir = scratch();
    let cases: [(&[&str], &str); 9] = [
        (&["--root"], "unmeasured: --root needs a directory"),
        (
            &["--time-limit"],
            "unmeasured: --time-limit needs a number of seconds",
        ),
        (
            &["--time-limit", "0"],
            "unmeasured: --time-limit needs a whole number of seconds, 1 or more",
        ),
        (
            &["--time-limit", "abc"],
            "unmeasured: --time-limit needs a whole number of seconds, 1 or more",
        ),
        (
            &["--time-limit", "-5"],
            "unmeasured: --time-limit needs a whole number of seconds, 1 or more",
        ),
        (
            &["--time-limit", "1.5"],
            "unmeasured: --time-limit needs a whole number of seconds, 1 or more",
        ),
        (
            &["--time-limit", "18446744073709551616"],
            "unmeasured: --time-limit needs a whole number of seconds, 1 or more",
        ),
        (
            &["--time-limit", "123456789012345678901234"],
            "unmeasured: --time-limit needs a whole number of seconds, 1 or more",
        ),
        (
            &["--other"],
            "unmeasured: an argument is not one of the options, which are --root <dir> and --time-limit <seconds>",
        ),
    ];
    for (args, last) in cases {
        let output = start(dir.path(), args);
        let lines = lines(&output);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {lines:?}");
        assert_eq!(lines.len(), 2, "{args:?}: {lines:?}");
        assert!(is_date_line(&lines[0]), "{args:?}: {lines:?}");
        assert_eq!(lines[1], last, "{args:?}");
    }
    assert_eq!(ran(dir.path()), Vec::<String>::new());
}

#[test]
fn an_argument_that_holds_a_token_prefix_is_not_printed() {
    let dir = scratch();
    let output = start(dir.path(), &["--sk-ant-planted-on-the-command-line"]);
    assert_eq!(output.status.code(), Some(2));
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!text.contains("sk-ant-"), "{text}");
    assert!(
        text.contains("an argument is not one of the options"),
        "{text}"
    );
}

#[test]
fn an_argument_that_is_not_utf_8_is_unmeasured() {
    let dir = scratch();
    let output = output_when_not_busy(
        Command::new(program())
            .current_dir(dir.path())
            .arg(std::ffi::OsStr::from_bytes(b"--root\xff")),
    )
    .unwrap();
    let lines = lines(&output);
    assert_eq!(output.status.code(), Some(2), "{lines:?}");
    assert!(
        lines[1].starts_with("unmeasured: an argument is not valid UTF-8: "),
        "{lines:?}"
    );
    assert_eq!(ran(dir.path()), Vec::<String>::new());
}

#[test]
fn a_start_that_the_system_refuses_while_the_file_is_open_for_writing_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("program");
    fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let writer = fs::OpenOptions::new().write(true).open(&path).unwrap();
    // The control, on Linux alone, because macOS starts a file that is open for writing: while the
    // file is open for writing, a start of it is refused, so the test below can fail.
    if cfg!(target_os = "linux") {
        let refused = Command::new(&path).output().unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::ExecutableFileBusy);
    }
    // On macOS this test passes without the retry, because macOS starts a file that is open for
    // writing; only a run on Linux can fail it.
    let closer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        drop(writer);
    });
    let output = output_when_not_busy(&mut Command::new(&path)).unwrap();
    closer.join().unwrap();
    assert!(output.status.success(), "{:?}", output.status);
}

#[test]
fn an_error_that_is_not_a_busy_file_is_returned_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let error = output_when_not_busy(&mut Command::new(dir.path().join("missing"))).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    // A helper that tried again on every error would wait 50 times 100 ms, which is 5.0 s; the bound
    // is half of that, so that a slow runner does not fail the test. A helper that tried again once
    // is not caught by it.
    let bound = BUSY_WAIT * u32::try_from(BUSY_TRIES / 2).unwrap();
    assert!(started.elapsed() < bound, "{:?}", started.elapsed());
}
