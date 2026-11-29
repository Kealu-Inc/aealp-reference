//! The program `d2` as a command: the date line that each check prints first, and the arguments
//! that `crates/aealp-checks/src/bin/d2.rs` reads (`--root <dir>`), with what it prints when it
//! cannot start a measurement. The launcher `checks/d2` passes its arguments on, so what it takes
//! is what this program takes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

use aealp_checks::utc_now_rfc3339;

mod common;
use common::{fill_scratch, repo};

const D2: &str = env!("CARGO_BIN_EXE_d2");

/// The seconds since 1970-01-01T00:00:00Z of a date and time in UTC.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "a test computes the seconds of a date from a year of at most four digits and parts of at most two, so no product comes near the limit of `i64`, and a wrong result fails an assertion"
)]
fn epoch_seconds(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> i64 {
    // Days from the civil date, in the proleptic Gregorian calendar.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    days * 86_400 + hour * 3_600 + minute * 60 + second
}

/// The seconds of a date line `YYYY-MM-DDTHH:MM:SSZ`, or `None` when the line is not one.
fn parse_date_line(line: &str) -> Option<i64> {
    let bytes = line.as_bytes();
    let shape = b"dddd-dd-ddTdd:dd:ddZ";
    if bytes.len() != shape.len() {
        return None;
    }
    for (byte, want) in bytes.iter().zip(shape) {
        let fits = match want {
            b'd' => byte.is_ascii_digit(),
            other => byte == other,
        };
        if !fits {
            return None;
        }
    }
    let number = |from: usize, to: usize| line[from..to].parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(epoch_seconds(year, month, day, hour, minute, second))
}

fn now_seconds() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}

#[test]
fn the_date_line_parser_reads_known_dates() {
    assert_eq!(parse_date_line("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_date_line("2000-03-01T00:00:00Z"), Some(951_868_800));
    assert_eq!(parse_date_line("2026-11-20T08:53:56Z"), Some(1_795_164_836));
    for bad in [
        "",
        "2026-11-20T08:53:56",
        "2026-11-20 08:53:56Z",
        "2026-11-20T08:53:56.5Z",
        "2026-11-20T08:53:56+00:00",
        "2026-13-20T08:53:56Z",
        "2026-11-20T24:53:56Z",
        "unknown-time (x)",
        // Each range check of the parser: month, day, hour, minute and second.
        "2026-00-20T08:53:56Z",
        "2026-11-00T08:53:56Z",
        "2026-11-32T08:53:56Z",
        "2026-11-20T08:60:56Z",
        "2026-11-20T08:53:61Z",
    ] {
        assert_eq!(parse_date_line(bad), None, "{bad:?}");
    }
    // The last of each range, and a leap second.
    assert_eq!(
        parse_date_line("2026-12-31T23:59:60Z"),
        Some(epoch_seconds(2026, 12, 31, 23, 59, 60))
    );
    assert!(parse_date_line("2026-01-01T00:00:00Z").is_some());
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

#[test]
fn each_day_from_1900_to_2200_is_a_day_after_the_one_before() {
    // The years 1900 and 2100 are not leap years, 2000 and 2200 would be, and so on: a day that
    // `epoch_seconds` gets wrong breaks the step of 86 400 seconds.
    let mut before = None;
    for year in 1900..=2200 {
        let february = if is_leap(year) { 29 } else { 28 };
        for (index, days) in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
            .into_iter()
            .enumerate()
        {
            let month = i64::try_from(index).unwrap() + 1;
            for day in 1..=days {
                let seconds = epoch_seconds(year, month, day, 0, 0, 0);
                if let Some(before) = before {
                    assert_eq!(seconds - before, 86_400, "{year}-{month}-{day}");
                }
                before = Some(seconds);
            }
        }
    }
}

#[test]
fn the_date_line_is_the_current_time_in_utc_with_whole_seconds() {
    let before = now_seconds();
    let line = utc_now_rfc3339();
    let after = now_seconds();
    let seconds = parse_date_line(&line).unwrap_or_else(|| panic!("not a date line: {line:?}"));
    assert!(
        before <= seconds && seconds <= after,
        "{line}: {before}..{after}"
    );
}

fn d2(args: &[&std::ffi::OsStr], dir: &Path) -> Output {
    Command::new(D2)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// What `d2` printed on standard output as lines, after checking the exit code, that nothing is on
/// standard error, and that the first line is the date line.
fn lines_of(output: &Output, exit_code: i32) -> Vec<String> {
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(exit_code), "{out}{err}");
    assert_eq!(err, "");
    let mut lines: Vec<String> = out.lines().map(str::to_owned).collect();
    assert!(!lines.is_empty(), "no date line");
    let date = lines.remove(0);
    assert!(parse_date_line(&date).is_some(), "{date:?}");
    lines
}

/// A scratch copy of what D2 reads, with one more entry in `accepted/` that D2 fails on.
fn scratch_with_a_stray_entry() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fill_scratch(dir.path());
    fs::write(
        dir.path().join("examples/exchange-a/accepted/stray.txt"),
        "",
    )
    .unwrap();
    dir
}

const STRAY: &str = "D2 fails: unexpected entry examples/exchange-a/accepted/stray.txt";

#[test]
fn the_date_line_comes_first_and_the_verdict_after_it() {
    let output = d2(&[], &repo());
    let lines = lines_of(&output, 0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("D2 passes: A "), "{lines:?}");
}

#[test]
fn the_root_is_the_current_directory_without_an_argument() {
    let dir = scratch_with_a_stray_entry();
    let output = d2(&[], dir.path());
    assert_eq!(lines_of(&output, 1), [STRAY]);
}

#[test]
fn root_names_the_repository_to_measure_whatever_the_current_directory_is() {
    let dir = scratch_with_a_stray_entry();
    // The current directory is the repository, which passes, and the root is the scratch copy.
    let output = d2(&["--root".as_ref(), dir.path().as_os_str()], &repo());
    assert_eq!(lines_of(&output, 1), [STRAY]);
    // The current directory is the scratch copy, which fails, and the root is the repository.
    let output = d2(&["--root".as_ref(), repo().as_os_str()], dir.path());
    let lines = lines_of(&output, 0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("D2 passes: A "), "{lines:?}");
}

#[test]
fn a_root_without_a_directory_is_unmeasured() {
    let output = d2(&["--root".as_ref()], &repo());
    assert_eq!(
        lines_of(&output, 2),
        ["unmeasured: --root needs a directory"]
    );
    // The argument that stands in its place is the directory, whatever it looks like.
    let dir = tempfile::tempdir().unwrap();
    let output = d2(&["--root".as_ref(), "--bogus".as_ref()], dir.path());
    assert_eq!(
        lines_of(&output, 2),
        [
            "unmeasured: cannot read --bogus/schemas: no such directory",
            "unmeasured: cannot read --bogus/examples: no such directory",
        ]
    );
}

#[test]
fn an_argument_that_is_not_root_is_unmeasured_and_names_the_argument() {
    let usage = "the only option is --root <dir>";
    for (args, shown) in [
        (vec!["--bogus"], "\"--bogus\""),
        (vec!["somewhere"], "\"somewhere\""),
        (vec!["--root=/x"], "\"--root=/x\""),
        (vec!["-r", "x"], "\"-r\""),
        (vec!["--bogus", "--root"], "\"--bogus\""),
        (vec!["--root", "x", "extra"], "\"extra\""),
        (vec![""], "\"\""),
        (vec!["a\"b"], "\"a\\\"b\""),
    ] {
        let args: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
        let output = d2(&args, &repo());
        assert_eq!(
            lines_of(&output, 2),
            [format!("unmeasured: unknown argument {shown}; {usage}")],
            "{args:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn an_argument_that_is_not_utf_8_is_unmeasured() {
    use std::os::unix::ffi::OsStrExt;
    let bad = std::ffi::OsStr::from_bytes(b"\xff");
    for args in [
        vec![bad],
        vec![std::ffi::OsStr::new("--root"), bad],
        vec![
            std::ffi::OsStr::new("--root"),
            std::ffi::OsStr::new("x"),
            bad,
        ],
    ] {
        let output = d2(&args, &repo());
        assert_eq!(
            lines_of(&output, 2),
            ["unmeasured: an argument is not valid UTF-8: \"\\xFF\""],
            "{args:?}"
        );
    }
}

#[test]
fn a_root_that_is_not_a_repository_is_unmeasured_for_each_directory_it_lacks() {
    let dir = tempfile::tempdir().unwrap();
    let output = d2(&["--root".as_ref(), dir.path().as_os_str()], &repo());
    let shown = dir.path().display();
    assert_eq!(
        lines_of(&output, 2),
        [
            format!("unmeasured: cannot read {shown}/schemas: no such directory"),
            format!("unmeasured: cannot read {shown}/examples: no such directory"),
        ]
    );
}

#[test]
fn a_current_directory_that_cannot_be_read_is_unmeasured() {
    // The shell enters the directory, removes it and starts the program in it. The directory is
    // the only entry of its parent: the system looks for the name of a removed current directory
    // by reading its parent, which is slow where the parent holds thousands of entries.
    let outer = tempfile::tempdir().unwrap();
    let dir = outer.path().join("cwd");
    fs::create_dir(&dir).unwrap();
    let output = Command::new("sh")
        .args(["-c", "cd \"$1\" && rmdir \"$1\" && exec \"$2\"", "sh"])
        .arg(&dir)
        .arg(D2)
        .output()
        .unwrap();
    let lines = lines_of(&output, 2);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("unmeasured: cannot read the current directory: "),
        "{lines:?}"
    );
}
