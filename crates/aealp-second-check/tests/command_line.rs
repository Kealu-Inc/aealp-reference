//! Tests of the command line of the built program: the usage errors, `--help`, and the files that cannot be
//! judged. Every error must exit 2, print `error:` on standard error and print nothing on standard output.

#![allow(
    clippy::expect_used,
    reason = "a test reports a failure by panicking at the failed expect or assertion"
)]

mod common;

use std::ffi::OsString;
use std::process::{Command, Output, Stdio};

use common::{repository_root, run, scratch_file, stderr_of, stdout_of};

fn accepted_task() -> String {
    repository_root()
        .join("examples/exchange-a/accepted/task-original.json")
        .display()
        .to_string()
}

fn accepted_acknowledgement() -> String {
    repository_root()
        .join("examples/exchange-ack/accepted/acknowledgement-supported.json")
        .display()
        .to_string()
}

fn bare_followed_report() -> String {
    repository_root()
        .join("examples/exchange-b/changed/followed-instead-of-statuses.json")
        .display()
        .to_string()
}

fn assert_error(output: &Output, context: &str) {
    assert_eq!(output.status.code(), Some(2), "{context}: the exit code");
    assert!(
        stdout_of(output).is_empty(),
        "{context}: standard output must be empty"
    );
    let message = stderr_of(output);
    assert!(
        message.starts_with("error: "),
        "{context}: standard error is {message:?}"
    );
    assert_eq!(
        message.lines().count(),
        1,
        "{context}: the error is one line: {message:?}"
    );
    // The one line ends with the newline that closes it and holds no character that a reader takes
    // for the end of a line or acts on: no control character, and neither U+2028 nor U+2029.
    assert!(
        message.ends_with('\n'),
        "{context}: the error does not end with the newline that closes it: {message:?}"
    );
    let line = message
        .strip_suffix('\n')
        .expect("the message ends with a newline, which the assert above holds");
    assert!(
        !line
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}'),
        "{context}: the error holds a control character or a line separator: {message:?}"
    );
}

fn assert_usage_error(arguments: &[&str]) {
    assert_error(&run(arguments), &format!("{arguments:?}"));
}

#[test]
fn no_arguments_is_a_usage_error() {
    assert_usage_error(&[]);
}

#[test]
fn a_missing_exchange_is_a_usage_error() {
    assert_usage_error(&[&accepted_task()]);
}

#[test]
fn an_exchange_without_a_value_is_a_usage_error() {
    assert_usage_error(&["--exchange"]);
    assert_usage_error(&[&accepted_task(), "--exchange"]);
}

#[test]
fn an_unknown_exchange_is_a_usage_error() {
    for value in ["d", "A", "ab", "", "Ack", "ACK", "acknowledgement"] {
        assert_usage_error(&["--exchange", value, &accepted_task()]);
    }
}

#[test]
fn an_acknowledgement_is_checked_with_ack_in_lower_case() {
    let output = run(&["--exchange", "ack", &accepted_acknowledgement()]);
    assert_eq!(stdout_of(&output), "accepted\n");
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr_of(&output).is_empty());
}

#[test]
fn an_acknowledgement_is_not_judged_by_the_schema_of_an_exchange() {
    let acknowledgement = accepted_acknowledgement();
    for exchange in ["a", "b", "c"] {
        let output = run(&["--exchange", exchange, &acknowledgement]);
        assert_eq!(output.status.code(), Some(1), "{exchange}");
        assert!(stderr_of(&output).is_empty(), "{exchange}");
        assert_ne!(stdout_of(&output), "accepted\n", "{exchange}");
    }
    let output = run(&["--exchange", "ack", &accepted_task()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr_of(&output).is_empty());
}

#[test]
fn an_exchange_given_twice_is_a_usage_error() {
    assert_usage_error(&["--exchange", "a", "--exchange", "a", &accepted_task()]);
}

/// The word that an option of an earlier version of this program began with. The program takes no such option.
const REMOVED_OPTION: &str = "--level";

#[test]
fn an_option_of_the_removed_kind_is_a_usage_error_for_every_exchange() {
    let report = bare_followed_report();
    let task = accepted_task();
    for exchange in ["a", "b", "c", "ack"] {
        let file = if exchange == "b" { &report } else { &task };
        for value in ["detailed", "x", ""] {
            assert_usage_error(&["--exchange", exchange, REMOVED_OPTION, value, file]);
        }
        // Without a value, before the exchange, and with no file.
        assert_usage_error(&["--exchange", exchange, file, REMOVED_OPTION]);
        assert_usage_error(&[REMOVED_OPTION, "detailed", "--exchange", exchange, file]);
        assert_usage_error(&["--exchange", exchange, REMOVED_OPTION, "detailed"]);
    }
}

#[test]
fn an_option_of_the_removed_kind_is_named_as_an_option_that_is_not_known() {
    let output = run(&[
        "--exchange",
        "b",
        REMOVED_OPTION,
        "x",
        &bare_followed_report(),
    ]);
    assert_error(&output, "an option that is not known");
    assert_eq!(
        stderr_of(&output),
        format!(
            "error: The option {REMOVED_OPTION} is not known. Run with --help for the usage.\n"
        )
    );
}

#[test]
fn a_missing_file_argument_is_a_usage_error() {
    assert_usage_error(&["--exchange", "a"]);
    assert_usage_error(&["--exchange", "b"]);
}

#[test]
fn two_files_are_a_usage_error() {
    assert_usage_error(&["--exchange", "a", &accepted_task(), &accepted_task()]);
}

#[test]
fn an_unknown_option_is_a_usage_error() {
    for option in ["--bogus", "-h", "--exchange=a", "--"] {
        assert_usage_error(&["--exchange", "a", option, &accepted_task()]);
    }
}

#[test]
fn an_argument_that_is_not_utf_8_is_a_usage_error() {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let broken = || OsString::from_vec(vec![b'a', 0xff, b'b']);
        let task = OsString::from(accepted_task());
        let as_file = run(&[OsString::from("--exchange"), OsString::from("a"), broken()]);
        assert_error(&as_file, "a file name that is not UTF-8");
        let as_value = run(&[OsString::from("--exchange"), broken(), task.clone()]);
        assert_error(&as_value, "an exchange that is not UTF-8");
        let after_help = run(&[OsString::from("--help"), broken()]);
        assert_error(&after_help, "an argument that is not UTF-8 after --help");
    }
}

#[test]
fn help_prints_the_usage_and_exits_0() {
    let output = run(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr_of(&output).is_empty());
    let usage = stdout_of(&output);
    assert!(usage.starts_with("Usage: aealp-second-check --exchange a|b|c|ack <file>"));
    for word in ["--exchange", "--help"] {
        assert!(usage.contains(word), "the usage does not mention {word}");
    }
    assert!(
        !usage.contains(REMOVED_OPTION),
        "the usage names an option that the program does not take"
    );
}

#[test]
fn help_after_other_valid_arguments_still_prints_the_usage() {
    let output = run(&["--exchange", "a", &accepted_task(), "--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout_of(&output).starts_with("Usage:"));
}

#[test]
fn a_file_that_does_not_exist_is_an_error_and_not_a_refusal() {
    let output = run(&["--exchange", "a", "this-file-does-not-exist.json"]);
    assert_error(&output, "a file that does not exist");
    assert!(stderr_of(&output).contains("this-file-does-not-exist.json"));
}

#[test]
fn a_directory_in_place_of_a_file_is_an_error() {
    let directory = repository_root().join("examples").display().to_string();
    assert_error(&run(&["--exchange", "a", &directory]), "a directory");
}

#[test]
fn a_file_that_is_not_json_is_an_error() {
    let cases: [(&str, &[u8]); 5] = [
        ("not-json-text.json", b"this is not JSON"),
        ("not-json-empty.json", b""),
        ("not-json-cut-short.json", b"{\"record_id\": "),
        ("not-json-two-values.json", b"{} {}"),
        ("not-json-bytes.json", &[b'"', 0xff, 0xfe, b'"']),
    ];
    for (name, contents) in cases {
        let file = scratch_file(name, contents).display().to_string();
        for exchange in ["a", "b", "c", "ack"] {
            assert_error(
                &run(&["--exchange", exchange, &file]),
                &format!("{name} as exchange {exchange}"),
            );
        }
    }
}

/// A name that holds a newline, a carriage return, another control character, or U+2028 or U+2029 is
/// written out in the message, so that the message is one line and no line of it starts with `error:`
/// but the one that the program wrote.
const FORGED: [(&str, &str); 4] = [
    ("x\nerror: forged", "x\\nerror: forged"),
    ("x\r\u{1b}[2Jy", "x\\r\\x1b[2Jy"),
    ("x\u{85}\ty", "x\\x85\\x09y"),
    ("x\u{2028}y\u{2029}z", "x\\u{2028}y\\u{2029}z"),
];

#[test]
fn an_unknown_option_that_holds_a_control_character_or_line_separator_is_written_on_one_line() {
    let task = accepted_task();
    for (name, shown) in FORGED {
        let output = run(&["--exchange", "a", &format!("-{name}"), &task]);
        assert_error(&output, &format!("{shown:?}"));
        assert_eq!(
            stderr_of(&output),
            format!("error: The option -{shown} is not known. Run with --help for the usage.\n")
        );
    }
}

#[test]
fn an_exchange_that_holds_a_control_character_or_line_separator_is_written_on_one_line() {
    let task = accepted_task();
    for (name, shown) in FORGED {
        let output = run(&["--exchange", name, &task]);
        assert_error(&output, &format!("{shown:?}"));
        assert_eq!(
            stderr_of(&output),
            format!("error: The exchange {shown} is not known: use a, b, c or ack. Run with --help for the usage.\n")
        );
    }
}

#[test]
fn a_file_name_that_holds_a_control_character_or_line_separator_is_written_on_one_line() {
    for (name, shown) in FORGED {
        // A file that does not exist, and a file that is not JSON.
        let missing = scratch_file("forged-name-anchor.json", b"")
            .with_file_name(format!("no-such-{name}.json"));
        let output = run(&[
            OsString::from("--exchange"),
            OsString::from("a"),
            missing.into_os_string(),
        ]);
        assert_error(&output, &format!("missing {shown:?}"));
        assert!(
            stderr_of(&output).contains(&format!("no-such-{shown}.json cannot be read: ")),
            "{}",
            stderr_of(&output)
        );
        let broken = scratch_file(&format!("not-json-{name}.json"), b"{");
        let output = run(&[
            OsString::from("--exchange"),
            OsString::from("a"),
            broken.into_os_string(),
        ]);
        assert_error(&output, &format!("broken {shown:?}"));
        assert!(
            stderr_of(&output).contains(&format!("not-json-{shown}.json is not JSON: ")),
            "{}",
            stderr_of(&output)
        );
    }
}

#[test]
fn a_report_with_a_bare_followed_and_no_statuses_is_refused_for_the_statuses() {
    let output = run(&["--exchange", "b", &bare_followed_report()]);
    assert_eq!(
        stdout_of(&output),
        "refused: missing B5 status for each requirement\n"
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr_of(&output).is_empty());
}

#[test]
fn the_options_and_the_file_may_come_in_any_order() {
    let file = accepted_task();
    let output = run(&[file.as_str(), "--exchange", "a"]);
    assert_eq!(stdout_of(&output), "accepted\n");
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr_of(&output).is_empty());
}

#[test]
fn a_refusal_prints_nothing_on_standard_error() {
    let output = run(&["--exchange", "b", &bare_followed_report()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr_of(&output).is_empty());
}

/// The standard stream that a run makes unwritable.
#[derive(Clone, Copy)]
enum Stream {
    Output,
    Error,
}

/// Runs the program with one of its standard streams on a regular file that nothing can be written to.
/// The shell sets the size limit of files to 0 and ignores the signal that a write over the limit raises,
/// so the first write to the file fails with "File too large" and the program is not killed. A pipe whose
/// reader is gone would do the same, but on macOS a program that another test thread starts while the pipe
/// is being made can hold the reader open, and then the write succeeds; a file has no reader to hold.
/// After the run the file is read again and must still be empty: a byte in it means that the stream could
/// be written, and then the run proves nothing about a stream that cannot.
fn run_with_an_unwritable(stream: Stream, file_name: &str, arguments: &[&str]) -> Output {
    let path = scratch_file(file_name, b"");
    let sink = std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("the scratch file opens for writing");
    let mut command = Command::new("sh");
    command
        .args([
            "-c",
            r#"trap '' XFSZ; ulimit -f 0; exec "$@""#,
            "sh",
            common::BINARY,
        ])
        .args(arguments);
    match stream {
        Stream::Output => command.stdout(Stdio::from(sink)),
        Stream::Error => command.stderr(Stdio::from(sink)),
    };
    let output = command.output().expect("the shell starts");
    let written = std::fs::read(&path).expect("the scratch file can be read");
    assert!(
        written.is_empty(),
        "the stream took {} bytes, so the size limit of the shell was not in force: {:?}",
        written.len(),
        String::from_utf8_lossy(&written)
    );
    output
}

#[test]
fn a_verdict_that_cannot_be_written_is_an_error_and_exits_2() {
    let output = run_with_an_unwritable(
        Stream::Output,
        "command-line-unwritable-standard-output",
        &["--exchange", "a", &accepted_task()],
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let message = stderr_of(&output);
    assert!(
        message.starts_with("error: The result cannot be written: "),
        "standard error is {message:?}"
    );
    assert_eq!(message.lines().count(), 1, "{message:?}");
}

#[test]
fn an_error_that_cannot_be_reported_still_exits_2_and_leaves_standard_output_empty() {
    let output = run_with_an_unwritable(
        Stream::Error,
        "command-line-unwritable-standard-error",
        &["--exchange"],
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
}
