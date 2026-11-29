//! The exact lines and codes of `aealp-check` where a looser test of `cli.rs` or `validate.rs`
//! reads a prefix, an exit code or a list of the examples: the reason of a timestamp that fails the
//! pattern and of one that fails the format, and the lines that no text of a record can forge.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use aealp_check::{Checker, Exchange, ViolationKind};
use serde_json::{json, Value};

mod common;
use common::{read_json, repo};

fn run(args: &[&str], file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_aealp-check"))
        .args(args)
        .arg(file)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The command on a report of `record`, given as it is.
fn check_report(record: &Value) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("record.json");
    fs::write(&file, serde_json::to_string_pretty(record).unwrap()).unwrap();
    run(&["--exchange", "b"], &file)
}

#[test]
fn a_timestamp_is_named_by_its_pattern_when_it_fails_the_pattern_and_by_its_format_when_it_fails_the_format(
) {
    // `yesterday` fails the pattern and the format at once, and the line holds one reason: the one
    // that sorts first. A timestamp that has the form of one and is no date fails the format only.
    let mut record = read_json(&repo().join("examples/exchange-b/accepted/report-minimal.json"));
    record["timestamps"]["started_at"] = json!("yesterday");
    let output = check_report(&record);
    assert_eq!(
        stdout(&output),
        "refused: invalid B7 timestamps: started: does not match the pattern ^\\d{4}-\\d{2}-\\d{2}[Tt]\\d{2}:\\d{2}:\\d{2}(\\.\\d+)?([Zz]|[+-]\\d{2}:\\d{2})$\n"
    );
    assert_eq!(output.status.code(), Some(1));
    record["timestamps"]["started_at"] = json!("2026-13-45T25:61:61Z");
    let output = check_report(&record);
    assert_eq!(
        stdout(&output),
        "refused: invalid B7 timestamps: started: is not a valid date-time\n"
    );
    assert_eq!(output.status.code(), Some(1));
}

/// `value` with every string, at any depth, replaced by `text`.
fn with_every_string(value: &mut Value, text: &str) {
    match value {
        Value::String(string) => text.clone_into(string),
        Value::Array(list) => list
            .iter_mut()
            .for_each(|item| with_every_string(item, text)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|item| with_every_string(item, text)),
        _ => {}
    }
}

#[test]
fn no_text_of_a_record_reaches_a_line_that_the_command_prints() {
    // Every string of an accepted example is a newline, a line that looks like a refusal, an escape
    // sequence and a control character of the C1 range. The lines hold the words of the crate and
    // the names of the items, so none holds a control character, and each violation has one line.
    let text = "x\nrefused: missing /task_id\u{1b}[31m\u{85}";
    for (exchange, letter, example) in [
        (Exchange::A, "a", "exchange-a/accepted/task-original.json"),
        (Exchange::B, "b", "exchange-b/accepted/report-detailed.json"),
        (Exchange::C, "c", "exchange-c/accepted/handoff-derived.json"),
    ] {
        let mut record = read_json(&repo().join("examples").join(example));
        with_every_string(&mut record, text);
        let violations = Checker::embedded()
            .unwrap()
            .validate(exchange, &record)
            .unwrap_err();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("record.json");
        fs::write(&file, serde_json::to_string(&record).unwrap()).unwrap();
        let output = run(&["--exchange", letter], &file);
        let printed = stdout(&output);
        assert_eq!(output.status.code(), Some(1), "{example}");
        assert_eq!(output.stderr, b"", "{example}");
        assert_eq!(printed.lines().count(), violations.len(), "{example}");
        for line in printed.lines() {
            assert!(line.starts_with("refused: "), "{example}: {line:?}");
        }
        assert!(
            printed.chars().all(|c| c == '\n' || !c.is_control()),
            "{example}: {printed:?}"
        );
    }
}

#[test]
fn a_type_that_is_a_list_of_names_is_told_as_the_names_joined_by_or() {
    // The schemas of this repository give one type to each field, so the reason of a field of a
    // schema that gives two is read from a checker compiled from such a schema.
    let schemas = repo().join("schemas");
    let read_text = |file: &str| fs::read_to_string(schemas.join(file)).unwrap();
    let mut a = read_json(&schemas.join(Exchange::A.schema_file()));
    a["$defs"]["identifier"]["type"] = json!(["string", "null"]);
    let checker = Checker::from_sources(
        &a.to_string(),
        &read_text(Exchange::B.schema_file()),
        &read_text(Exchange::C.schema_file()),
        &read_text(Exchange::Ack.schema_file()),
    )
    .unwrap();
    let mut record = read_json(&repo().join("examples/exchange-a/accepted/task-original.json"));
    record["task_id"] = json!(5);
    let violations = checker.validate(Exchange::A, &record).unwrap_err();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].pointer, "/task_id");
    assert_eq!(violations[0].kind, ViolationKind::Invalid);
    assert_eq!(violations[0].reason, "expected null or string");
}
