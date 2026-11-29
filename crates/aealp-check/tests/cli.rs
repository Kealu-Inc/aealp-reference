//! The command line of `aealp-check`: what it prints on each stream and the exit code, for a task
//! (exchange A), a handoff (exchange C), a report (exchange B) and an acknowledgement.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

mod common;
use common::{read_json, repo};

fn example(exchange: &str, kind: &str, name: &str) -> PathBuf {
    repo()
        .join("examples")
        .join(format!("exchange-{exchange}"))
        .join(kind)
        .join(name)
}

fn check(exchange: &str, file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_aealp-check"))
        .args(["--exchange", exchange])
        .arg(file)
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
    output.status.code().expect("ended by a signal")
}

/// Writes `record` to a file of its own and checks it.
fn check_record(exchange: &str, record: &Value) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("record.json");
    std::fs::write(&file, serde_json::to_string_pretty(record).unwrap()).unwrap();
    check(exchange, &file)
}

/// What the command line prints for a refused record: the exit code is 1 and nothing is on the
/// error stream.
fn refusal(output: &Output) -> Vec<String> {
    assert_eq!(code(output), 1, "{}{}", stdout(output), stderr(output));
    assert_eq!(stderr(output), "");
    stdout(output).lines().map(str::to_owned).collect()
}

#[test]
fn an_accepted_record_prints_accepted_and_exits_0() {
    for (exchange, name) in [
        ("a", "task-original.json"),
        ("a", "task-derived.json"),
        ("b", "report-minimal.json"),
        ("b", "report-detailed.json"),
        ("c", "handoff-delegated.json"),
        ("c", "handoff-derived.json"),
        ("ack", "acknowledgement-supported.json"),
        ("ack", "acknowledgement-unsupported.json"),
        ("ack", "acknowledgement-conflicting.json"),
        ("ack", "acknowledgement-all-statuses.json"),
    ] {
        let output = check(exchange, &example(exchange, "accepted", name));
        assert_eq!(stdout(&output), "accepted\n", "{name}");
        assert_eq!(stderr(&output), "", "{name}");
        assert_eq!(code(&output), 0, "{name}");
    }
}

#[test]
fn a_missing_item_is_named_as_the_site_names_it() {
    let output = check("a", &example("a", "refused", "missing-task-id.json"));
    assert_eq!(refusal(&output), ["refused: missing A2 task ID"]);
    let output = check("a", &example("a", "refused", "missing-record-id.json"));
    assert_eq!(refusal(&output), ["refused: missing A1 record ID"]);
    let output = check(
        "a",
        &example("a", "refused", "missing-policy-policy-id.json"),
    );
    assert_eq!(refusal(&output), ["refused: missing A5 policy ID"]);
    // A list entry is named by the item of its list, whatever its index.
    let output = check(
        "a",
        &example("a", "refused", "missing-requirements-0-requirement-id.json"),
    );
    assert_eq!(
        refusal(&output),
        ["refused: missing A6 individually identified requirements: requirement ID"]
    );
}

#[test]
fn a_task_without_a_statement_of_what_the_agent_may_change_is_refused_for_that_item() {
    // The delegated scope is there, and says nothing about what may change.
    let output = check(
        "a",
        &example("a", "refused", "missing-delegated-scope-may-change.json"),
    );
    assert_eq!(
        refusal(&output),
        ["refused: missing A4 delegated scope: what the recipient may change"]
    );
    // The same item, emptied: an empty list, and one statement that is blank.
    let output = check(
        "a",
        &example("a", "refused", "empty-delegated-scope-may-change.json"),
    );
    assert_eq!(
        refusal(&output),
        ["refused: missing A4 delegated scope: what the recipient may change (empty)"]
    );
    let mut record = read_json(&example("a", "accepted", "task-original.json"));
    record["delegated_scope"]["may_change"] = json!(["   "]);
    assert_eq!(
        refusal(&check_record("a", &record)),
        ["refused: invalid A4 delegated scope: one statement of what the recipient may change: does not match the pattern \\S"]
    );
    // Without the delegated scope the site item is named, and the accepted case is accepted.
    let output = check(
        "a",
        &example("a", "refused", "missing-delegated-scope.json"),
    );
    assert_eq!(refusal(&output), ["refused: missing A4 delegated scope"]);
    let output = check("a", &example("a", "accepted", "task-original.json"));
    assert_eq!(stdout(&output), "accepted\n");
}

#[test]
fn an_emptied_item_is_missing_and_empty() {
    let output = check("a", &example("a", "refused", "empty-intended-outcome.json"));
    assert_eq!(
        refusal(&output),
        ["refused: missing A2 intended outcome (empty)"]
    );
    let output = check("a", &example("a", "refused", "empty-requirements.json"));
    assert_eq!(
        refusal(&output),
        ["refused: missing A6 individually identified requirements (empty)"]
    );
}

#[test]
fn a_handoff_without_references_to_its_parent_or_without_an_origin_is_refused() {
    for name in ["missing-lineage.json", "empty-lineage.json"] {
        let output = check("c", &example("c", "refused", name));
        assert_eq!(
            refusal(&output),
            ["refused: missing A8 parent-task or prior-evidence references"],
            "{name}"
        );
    }
    let output = check(
        "c",
        &example("c", "refused", "missing-requirements-0-origin.json"),
    );
    assert_eq!(
        refusal(&output),
        ["refused: missing C origin of an inherited requirement"]
    );
    let output = check("c", &example("c", "refused", "missing-derivation.json"));
    assert_eq!(
        refusal(&output),
        ["refused: missing C derivation: a handoff is derived or delegated work"]
    );
    // Either reference alone is enough: a lineage that holds the prior evidence only is accepted,
    // and so is one that holds the parent task only.
    let mut record = read_json(&example("c", "accepted", "handoff-delegated.json"));
    let mut evidence_only = record.clone();
    evidence_only["lineage"]
        .as_object_mut()
        .unwrap()
        .remove("parent_task_ref");
    let output = check_record("c", &evidence_only);
    assert_eq!(stdout(&output), "accepted\n");
    assert_eq!(code(&output), 0);
    let mut parent_only = record.clone();
    parent_only["lineage"]
        .as_object_mut()
        .unwrap()
        .remove("prior_evidence_refs");
    let output = check_record("c", &parent_only);
    assert_eq!(stdout(&output), "accepted\n");
    assert_eq!(code(&output), 0);
    let output = check(
        "c",
        &example("c", "accepted", "handoff-parent-task-only.json"),
    );
    assert_eq!(stdout(&output), "accepted\n");
    assert_eq!(code(&output), 0);
    // A task of exchange A takes the parent task alone.
    assert_eq!(stdout(&check_record("a", &parent_only)), "accepted\n");
    // Neither reference is one line, for the lineage as a whole.
    record["lineage"] = json!({"note": "neither reference"});
    assert_eq!(
        refusal(&check_record("c", &record)),
        ["refused: missing A8 parent-task or prior-evidence references"]
    );
}

#[test]
fn a_wrong_value_is_invalid_and_says_what_is_wrong() {
    let task = read_json(&example("a", "accepted", "task-original.json"));
    let cases: [(&str, Value, &str); 8] = [
        (
            "/protocol_version",
            json!("0.2"),
            "refused: invalid A1 protocol version: expected the value \"0.1\"",
        ),
        (
            "/task_id",
            json!(5),
            "refused: invalid A2 task ID: expected string",
        ),
        (
            "/task_id",
            json!("task 1"),
            "refused: invalid A2 task ID: does not match the pattern ^\\S+$",
        ),
        (
            "/intended_outcome",
            json!("  "),
            "refused: invalid A2 intended outcome: does not match the pattern \\S",
        ),
        (
            "/policy_authority/capacity",
            json!("member"),
            "refused: invalid A3 policy owner or authorized delegator: capacity: expected one of \"owner\", \"authorized_delegator\"",
        ),
        (
            "/requirements/0/mandatory",
            json!("yes"),
            "refused: invalid A6 individually identified requirements: whether mandatory: expected boolean",
        ),
        (
            "/requirements",
            json!("req-1"),
            "refused: invalid A6 individually identified requirements: expected array",
        ),
        (
            "/policy",
            json!(["x"]),
            "refused: invalid A5 policy ID with immutable version reference or digest: expected object",
        ),
    ];
    for (pointer, value, line) in cases {
        let mut record = task.clone();
        *record.pointer_mut(pointer).unwrap() = value;
        assert_eq!(refusal(&check_record("a", &record)), [line], "{pointer}");
    }
}

#[test]
fn a_record_that_is_not_an_object_is_refused_as_a_whole() {
    for record in [json!([]), json!("a string"), json!(3), json!(null)] {
        assert_eq!(
            refusal(&check_record("a", &record)),
            ["refused: invalid (record): expected object"],
            "{record}"
        );
    }
}

#[test]
fn an_empty_string_is_missing_and_empty_and_a_blank_one_is_invalid() {
    let mut record = read_json(&example("a", "accepted", "task-original.json"));
    record["task_id"] = json!("");
    assert_eq!(
        refusal(&check_record("a", &record)),
        ["refused: missing A2 task ID (empty)"]
    );
    record["task_id"] = json!(" ");
    assert_eq!(
        refusal(&check_record("a", &record)),
        ["refused: invalid A2 task ID: does not match the pattern ^\\S+$"]
    );
}

#[test]
fn every_refused_item_has_a_line_of_its_own_in_the_order_of_the_pointers() {
    let mut record = read_json(&example("a", "accepted", "task-original.json"));
    let object = record.as_object_mut().unwrap();
    object.remove("task_id");
    object.remove("record_id");
    object["protocol_version"] = json!("1");
    assert_eq!(
        refusal(&check_record("a", &record)),
        [
            "refused: invalid A1 protocol version: expected the value \"0.1\"",
            "refused: missing A1 record ID",
            "refused: missing A2 task ID",
        ]
    );
}

#[test]
fn a_wrong_enumeration_value_of_a_handoff_is_judged_by_the_schema_of_the_handoff() {
    // The schema of A allows `original`, the schema of C does not, and the line is the same
    // whichever of the two schemas the validator finds first.
    let mut record = read_json(&example("c", "accepted", "handoff-delegated.json"));
    for value in ["original", "inherited"] {
        record["derivation"] = json!(value);
        assert_eq!(
            refusal(&check_record("c", &record)),
            ["refused: invalid C derivation: a handoff is derived or delegated work: expected one of \"derived\", \"delegated\""],
            "{value}"
        );
    }
}

#[test]
fn a_report_is_named_in_the_same_way() {
    let mut record = read_json(&example("b", "accepted", "report-minimal.json"));
    record["timestamps"]
        .as_object_mut()
        .unwrap()
        .remove("issued_at");
    assert_eq!(
        refusal(&check_record("b", &record)),
        ["refused: missing B7 timestamps: issued"]
    );
    let mut record = read_json(&example("b", "accepted", "report-minimal.json"));
    record["timestamps"]["started_at"] = json!("yesterday");
    // `yesterday` fails the pattern and the format, and the line holds the reason that sorts first.
    assert_eq!(
        refusal(&check_record("b", &record)),
        ["refused: invalid B7 timestamps: started: does not match the pattern ^\\d{4}-\\d{2}-\\d{2}[Tt]\\d{2}:\\d{2}:\\d{2}(\\.\\d+)?([Zz]|[+-]\\d{2}:\\d{2})$"]
    );
    let mut record = read_json(&example("b", "accepted", "report-minimal.json"));
    record["requirement_statuses"][0]["status"] = json!("followed");
    assert_eq!(
        refusal(&check_record("b", &record)),
        ["refused: invalid B5 status for each requirement: status: expected one of \"met\", \"not_met\", \"not_evaluated\", \"unsupported\""]
    );
}

#[test]
fn an_unreadable_file_and_a_file_that_is_not_json_exit_2_with_error_on_standard_error() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("none.json");
    let output = check("a", &missing);
    assert_eq!(code(&output), 2);
    assert_eq!(stdout(&output), "");
    // One line, that names the file; the rest is the text of the system.
    let message = stderr(&output);
    assert!(
        message.starts_with(&format!("error: cannot read {}: ", missing.display())),
        "{message}"
    );
    assert_eq!(message.lines().count(), 1, "{message}");

    let broken = dir.path().join("broken.json");
    std::fs::write(&broken, "{not json").unwrap();
    let output = check("a", &broken);
    assert_eq!(code(&output), 2);
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains("is not valid JSON"),
        "{}",
        stderr(&output)
    );
}

#[cfg(unix)]
#[test]
fn a_file_name_with_a_newline_cannot_start_a_line_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("a\nerror: accepted.json");
    std::fs::write(&broken, "{not json").unwrap();
    let output = check("a", &broken);
    assert_eq!(code(&output), 2);
    assert_eq!(stdout(&output), "");
    let message = stderr(&output);
    assert_eq!(message.lines().count(), 1, "{message}");
    assert!(
        message.contains("a\\nerror: accepted.json\" is not valid JSON: "),
        "{message}"
    );

    let missing = dir.path().join("b\nerror: none.json");
    let message = stderr(&check("a", &missing));
    assert_eq!(message.lines().count(), 1, "{message}");
    assert!(message.contains("b\\nerror: none.json\": "), "{message}");
}

#[test]
fn an_option_with_a_newline_cannot_start_a_line_of_its_own() {
    let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
        .arg("-x\nerror: forged")
        .output()
        .unwrap();
    assert_eq!(code(&output), 2);
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("error: unknown option \"-x\\nerror: forged\". {USAGE}\n")
    );
}

/// Each character that `shown` writes out, with the text that stands for it inside the quotes. A
/// line splits at a newline, and a reader that splits lines splits at U+2028 and U+2029 and at
/// U+0085 as well; the others are control characters that a terminal acts on.
const WRITTEN_OUT: [(char, &str); 8] = [
    ('\n', "\\n"),
    ('\r', "\\r"),
    ('\t', "\\t"),
    ('\u{1b}', "\\u{1b}"),
    ('\u{7f}', "\\u{7f}"),
    ('\u{85}', "\\u{85}"),
    ('\u{2028}', "\\u{2028}"),
    ('\u{2029}', "\\u{2029}"),
];

/// Asserts that the message is one line and holds no control character and no line separator.
fn assert_one_line(message: &str) {
    let line = message.strip_suffix('\n').unwrap_or(message);
    assert!(
        !line
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}'),
        "{message:?}"
    );
}

#[test]
fn an_option_with_any_control_character_or_line_separator_is_written_out() {
    for (c, written) in WRITTEN_OUT {
        let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
            .arg(format!("-x{c}error: forged"))
            .output()
            .unwrap();
        assert_eq!(code(&output), 2, "{c:?}");
        assert_eq!(stdout(&output), "", "{c:?}");
        let message = stderr(&output);
        assert_eq!(
            message,
            format!("error: unknown option \"-x{written}error: forged\". {USAGE}\n"),
            "{c:?}"
        );
        assert_one_line(&message);
    }
}

#[cfg(unix)]
#[test]
fn a_file_name_with_any_control_character_or_line_separator_is_written_out() {
    for (c, written) in WRITTEN_OUT {
        let dir = tempfile::tempdir().unwrap();
        let broken = dir.path().join(format!("a{c}error: accepted.json"));
        std::fs::write(&broken, "{not json").unwrap();
        let output = check("a", &broken);
        assert_eq!(code(&output), 2, "{c:?}");
        assert_eq!(stdout(&output), "", "{c:?}");
        let message = stderr(&output);
        assert!(
            message.contains(&format!(
                "a{written}error: accepted.json\" is not valid JSON: "
            )),
            "{c:?}: {message}"
        );
        assert_one_line(&message);

        let missing = dir.path().join(format!("b{c}error: none.json"));
        let message = stderr(&check("a", &missing));
        assert!(
            message.contains(&format!("b{written}error: none.json\": ")),
            "{c:?}: {message}"
        );
        assert_one_line(&message);
    }
}

#[test]
fn a_name_with_no_control_character_is_shown_as_it_is() {
    let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
        .arg("-x\u{2027}\u{202a}ü日 \\y")
        .output()
        .unwrap();
    assert_eq!(
        stderr(&output),
        format!("error: unknown option -x\u{2027}\u{202a}ü日 \\y. {USAGE}\n")
    );
}

#[test]
fn an_argument_that_is_not_utf_8_exits_2_with_error_and_no_panic() {
    use std::os::unix::ffi::OsStrExt;
    let file = example("b", "accepted", "report-minimal.json");
    let bad = std::ffi::OsStr::from_bytes(b"li\xffght");
    let runs: [Vec<&std::ffi::OsStr>; 3] = [
        vec!["--exchange".as_ref(), "b".as_ref(), bad, file.as_os_str()],
        vec!["--exchange".as_ref(), bad, file.as_os_str()],
        vec!["--exchange".as_ref(), "b".as_ref(), bad],
    ];
    for args in runs {
        let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(code(&output), 2, "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(
            stderr(&output).starts_with("error: an argument is not valid UTF-8: "),
            "{args:?}: {}",
            stderr(&output)
        );
        assert!(!stderr(&output).contains("panicked"), "{}", stderr(&output));
    }
}

const USAGE: &str = "usage: aealp-check --exchange a|b|c|ack <file>";

#[test]
fn help_prints_the_usage_and_exits_0() {
    for flag in ["--help", "-h"] {
        let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
            .arg(flag)
            .output()
            .unwrap();
        assert_eq!(code(&output), 0, "{flag}");
        assert_eq!(stdout(&output), format!("{USAGE}\n"), "{flag}");
        assert_eq!(stderr(&output), "", "{flag}");
    }
}

/// The error of a run: the exit code is 2, nothing is on standard output, and standard error is
/// one line.
fn error_of(args: &[&std::ffi::OsStr]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{args:?}: {}", stderr(&output));
    assert_eq!(stdout(&output), "", "{args:?}");
    let message = stderr(&output);
    assert_eq!(message.lines().count(), 1, "{args:?}: {message}");
    assert!(message.ends_with('\n'), "{args:?}: {message:?}");
    message.trim_end().to_owned()
}

#[test]
fn a_usage_error_is_one_line_that_says_what_is_wrong() {
    let file = example("a", "accepted", "task-original.json");
    let file = file.as_os_str();
    let a = std::ffi::OsStr::new("a");
    let exchange = std::ffi::OsStr::new("--exchange");
    assert_eq!(
        error_of(&[]),
        format!("error: --exchange is required. {USAGE}")
    );
    assert_eq!(
        error_of(&[file]),
        format!("error: --exchange is required. {USAGE}")
    );
    assert_eq!(
        error_of(&[exchange]),
        format!("error: --exchange needs a value. {USAGE}")
    );
    assert_eq!(
        error_of(&[exchange, std::ffi::OsStr::new("d"), file]),
        "error: unknown exchange \"d\", use a, b, c or ack"
    );
    assert_eq!(
        error_of(&[exchange, a]),
        format!("error: a file is required. {USAGE}")
    );
    assert_eq!(
        error_of(&[std::ffi::OsStr::new("--nope"), exchange, a, file]),
        format!("error: unknown option --nope. {USAGE}")
    );
    // An unknown option is the first error, whether or not the exchange is given.
    assert_eq!(
        error_of(&[std::ffi::OsStr::new("--nope"), file]),
        format!("error: unknown option --nope. {USAGE}")
    );
    assert_eq!(
        error_of(&[exchange, a, file, file]),
        format!("error: one file only. {USAGE}")
    );
}

#[test]
fn a_file_that_cannot_be_read_as_json_text_is_an_error_of_one_line_that_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let exchange = std::ffi::OsStr::new("--exchange");
    let a = std::ffi::OsStr::new("a");
    // A file that is not text, and a directory.
    let binary = dir.path().join("binary.json");
    std::fs::write(&binary, b"\xff\xfe{}").unwrap();
    let message = error_of(&[exchange, a, binary.as_os_str()]);
    assert!(
        message.starts_with(&format!("error: cannot read {}: ", binary.display())),
        "{message}"
    );
    let message = error_of(&[exchange, a, dir.path().as_os_str()]);
    assert!(
        message.starts_with(&format!("error: cannot read {}: ", dir.path().display())),
        "{message}"
    );
    // A file that is not JSON, and one that is empty.
    for (name, text) in [("broken.json", "{not json"), ("empty.json", "")] {
        let file = dir.path().join(name);
        std::fs::write(&file, text).unwrap();
        let message = error_of(&[exchange, a, file.as_os_str()]);
        assert!(
            message.starts_with(&format!("error: {} is not valid JSON: ", file.display())),
            "{name}: {message}"
        );
    }
}

#[test]
fn a_string_that_is_not_a_date_time_is_invalid_and_says_what_format_it_is_not() {
    // The pattern lets a date that does not exist through, and the format of the schema does not.
    let mut record = read_json(&example("b", "accepted", "report-minimal.json"));
    record["timestamps"]["started_at"] = json!("2026-13-45T25:61:61Z");
    assert_eq!(
        refusal(&check_record("b", &record)),
        ["refused: invalid B7 timestamps: started: is not a valid date-time"]
    );
}

// A report.

#[test]
fn the_bare_followed_report_is_refused_for_the_status_of_each_requirement() {
    let file = example("b", "changed", "followed-instead-of-statuses.json");
    let output = check("b", &file);
    assert_eq!(
        refusal(&output),
        ["refused: missing B5 status for each requirement"]
    );
}

#[test]
fn a_report_with_neither_statuses_nor_followed_is_refused_for_the_statuses() {
    let mut record = read_json(&example(
        "b",
        "changed",
        "followed-instead-of-statuses.json",
    ));
    record.as_object_mut().unwrap().remove("followed");
    assert_eq!(
        refusal(&check_record("b", &record)),
        ["refused: missing B5 status for each requirement"]
    );
}

#[test]
fn a_followed_of_any_value_is_not_read_and_the_statuses_are_missing() {
    for value in [
        json!(true),
        json!(false),
        json!("true"),
        json!(null),
        json!(1),
    ] {
        let mut record = read_json(&example(
            "b",
            "changed",
            "followed-instead-of-statuses.json",
        ));
        record["followed"] = value.clone();
        assert_eq!(
            refusal(&check_record("b", &record)),
            ["refused: missing B5 status for each requirement"],
            "{value}"
        );
    }
}

#[test]
fn statuses_without_an_assigner_or_a_basis_are_refused_for_each_entry_and_field() {
    let mut record = read_json(&example("b", "accepted", "report-detailed.json"));
    for entry in record["requirement_statuses"].as_array_mut().unwrap() {
        let entry = entry.as_object_mut().unwrap();
        entry.remove("assigned_by");
        entry.remove("basis");
    }
    assert_eq!(
        refusal(&check_record("b", &record)),
        [
            "refused: missing B5 status for each requirement: assigned by",
            "refused: missing B5 status for each requirement: basis",
            "refused: missing B5 status for each requirement: assigned by",
            "refused: missing B5 status for each requirement: basis",
        ]
    );
    // A report that holds them is accepted.
    let output = check("b", &example("b", "accepted", "report-minimal.json"));
    assert_eq!(stdout(&output), "accepted\n");
    assert_eq!(code(&output), 0);
}

// An acknowledgement.

#[test]
fn the_acknowledgement_is_named_by_ack_in_either_case() {
    let file = example("ack", "accepted", "acknowledgement-supported.json");
    for exchange in ["ack", "ACK"] {
        let output = check(exchange, &file);
        assert_eq!(stdout(&output), "accepted\n", "{exchange}");
        assert_eq!(stderr(&output), "", "{exchange}");
        assert_eq!(code(&output), 0, "{exchange}");
    }
    // The other spellings are not an exchange.
    for exchange in ["Ack", "acknowledgement", "ack "] {
        let output = check(exchange, &file);
        assert_eq!(code(&output), 2, "{exchange}");
        assert_eq!(stdout(&output), "", "{exchange}");
        assert_eq!(
            stderr(&output),
            format!("error: unknown exchange {exchange:?}, use a, b, c or ack\n")
        );
    }
}

#[test]
fn an_acknowledgement_is_named_by_ack_and_the_number_of_its_item() {
    let missing = |name: &str| {
        refusal(&check(
            "ack",
            &example("ack", "refused", &format!("missing-{name}.json")),
        ))
    };
    assert_eq!(missing("record-id"), ["refused: missing ACK1 record ID"]);
    assert_eq!(missing("task-id"), ["refused: missing ACK2 task ID"]);
    assert_eq!(
        missing("policy-addressed"),
        ["refused: missing ACK3 policy version addressed"]
    );
    assert_eq!(
        missing("issuer-relationship"),
        ["refused: missing ACK4 issuer relationship"]
    );
    assert_eq!(
        missing("requirement-acknowledgements"),
        ["refused: missing ACK5 requirement acknowledgements"]
    );
    // A list entry is named by the item of its list, whatever its index.
    for entry in 0..3 {
        assert_eq!(
            missing(&format!(
                "requirement-acknowledgements-{entry}-requirement-id"
            )),
            ["refused: missing ACK5 requirement acknowledgements: requirement ID"],
            "{entry}"
        );
    }
    assert_eq!(missing("issued-at"), ["refused: missing ACK6 issued at"]);
    let output = check(
        "ack",
        &example("ack", "refused", "empty-requirement-acknowledgements.json"),
    );
    assert_eq!(
        refusal(&output),
        ["refused: missing ACK5 requirement acknowledgements (empty)"]
    );
}

#[test]
fn a_status_of_a_report_is_refused_in_an_acknowledgement() {
    // An acknowledgement does not say whether work was done, so the statuses of a report are not
    // its statuses. The line holds the three that it takes, in the order of the schema.
    for status in ["met", "not_met", "not_evaluated", "done", ""] {
        let mut record = read_json(&example(
            "ack",
            "accepted",
            "acknowledgement-supported.json",
        ));
        record["requirement_acknowledgements"][0]["status"] = json!(status);
        assert_eq!(
            refusal(&check_record("ack", &record)),
            ["refused: invalid ACK5 requirement acknowledgements: status: expected one of \"supported\", \"unsupported\", \"conflicting\""],
            "{status:?}"
        );
    }
    for status in ["supported", "unsupported", "conflicting"] {
        let mut record = read_json(&example(
            "ack",
            "accepted",
            "acknowledgement-supported.json",
        ));
        record["requirement_acknowledgements"][0]["status"] = json!(status);
        let output = check_record("ack", &record);
        assert_eq!(stdout(&output), "accepted\n", "{status}");
        assert_eq!(code(&output), 0, "{status}");
    }
}

#[test]
fn a_member_that_reports_execution_is_refused_in_an_acknowledgement_whatever_its_value() {
    for (member, name) in [
        ("run_id", "ACK execution: run ID"),
        ("attempt_id", "ACK execution: attempt ID"),
        ("output_artifacts", "ACK execution: output artifacts"),
        ("timestamps", "ACK execution: timestamps"),
    ] {
        for value in [
            json!("x"),
            json!(""),
            json!(null),
            json!(1),
            json!([]),
            json!({}),
            json!([{"artifact_id": "a"}]),
        ] {
            let mut record = read_json(&example(
                "ack",
                "accepted",
                "acknowledgement-supported.json",
            ));
            record[member] = value.clone();
            assert_eq!(
                refusal(&check_record("ack", &record)),
                [format!(
                    "refused: invalid {name}: is a value that the schema forbids"
                )],
                "{member} {value}"
            );
        }
    }
}

#[test]
fn an_acknowledgement_that_carries_several_members_of_execution_has_a_line_for_each() {
    let mut record = read_json(&example(
        "ack",
        "accepted",
        "acknowledgement-supported.json",
    ));
    record["run_id"] = json!("run-1");
    record["output_artifacts"] = json!([]);
    record["timestamps"] = json!({"completed_at": "2026-11-20T10:00:00Z"});
    record.as_object_mut().unwrap().remove("record_id");
    assert_eq!(
        refusal(&check_record("ack", &record)),
        [
            "refused: invalid ACK execution: output artifacts: is a value that the schema forbids",
            "refused: missing ACK1 record ID",
            "refused: invalid ACK execution: run ID: is a value that the schema forbids",
            "refused: invalid ACK execution: timestamps: is a value that the schema forbids",
        ]
    );
}

#[test]
fn an_acknowledgement_is_judged_by_its_own_schema_and_the_exchanges_by_theirs() {
    // The members of an acknowledgement are not those of a report, a task or a handoff, and the
    // other way round.
    let acknowledgement = example("ack", "accepted", "acknowledgement-supported.json");
    for exchange in ["a", "b", "c"] {
        let output = check(exchange, &acknowledgement);
        assert_eq!(code(&output), 1, "{exchange}");
        assert_ne!(stdout(&output), "accepted\n", "{exchange}");
    }
    for (exchange, name) in [
        ("a", "task-original.json"),
        ("b", "report-detailed.json"),
        ("c", "handoff-derived.json"),
    ] {
        let output = check("ack", &example(exchange, "accepted", name));
        assert_eq!(code(&output), 1, "{name}");
        assert_ne!(stdout(&output), "accepted\n", "{name}");
    }
}

// The command line has one option beside the exchange and the file.

#[test]
fn the_option_level_is_an_unknown_option_whatever_follows_it_and_whatever_the_exchange() {
    let task = example("a", "accepted", "task-original.json");
    let report = example("b", "accepted", "report-minimal.json");
    let handoff = example("c", "accepted", "handoff-derived.json");
    let (task, report, handoff) = (task.as_os_str(), report.as_os_str(), handoff.as_os_str());
    let (exchange, level) = ("--exchange".as_ref(), "--level".as_ref());
    let runs: Vec<Vec<&std::ffi::OsStr>> = vec![
        vec![exchange, "b".as_ref(), level, "detailed".as_ref(), report],
        vec![exchange, "b".as_ref(), level, "x".as_ref(), report],
        vec![exchange, "b".as_ref(), level, "".as_ref(), report],
        vec![exchange, "b".as_ref(), report, level],
        vec![exchange, "a".as_ref(), level, "detailed".as_ref(), task],
        vec![exchange, "c".as_ref(), level, "detailed".as_ref(), handoff],
        vec![level, "detailed".as_ref(), exchange, "b".as_ref(), report],
        vec![level],
    ];
    for args in runs {
        assert_eq!(
            error_of(&args),
            format!("error: unknown option --level. {USAGE}"),
            "{args:?}"
        );
    }
    // The option written with a value of its own is an unknown option as well.
    assert_eq!(
        error_of(&[exchange, "b".as_ref(), "--level=detailed".as_ref(), report]),
        format!("error: unknown option --level=detailed. {USAGE}")
    );
}
