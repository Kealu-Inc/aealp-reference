//! The exact lines and codes of `aealp-check` where a looser test of `cli.rs` or `validate.rs`
//! reads a prefix, an exit code or a list of the examples: the reason of a timestamp that fails the
//! pattern and of one that fails the format, the last of two levels, every accepted report at the
//! lighter level, and a checker without the schema of the lighter level.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use aealp_check::{Checker, Exchange, Level, ViolationKind};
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
        Value::String(string) => *string = text.to_owned(),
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
            .validate_at(exchange, Level::Detailed, &record)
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
fn of_two_levels_the_last_is_the_one_that_judges_and_either_order_gives_its_line() {
    let file = repo().join("examples/exchange-b/light/accepted/report-followed.json");
    let output = run(
        &["--exchange", "b", "--level", "detailed", "--level", "light"],
        &file,
    );
    assert_eq!(stdout(&output), "accepted\n");
    assert_eq!(output.status.code(), Some(0));
    let output = run(
        &["--exchange", "b", "--level", "light", "--level", "detailed"],
        &file,
    );
    assert_eq!(
        stdout(&output),
        "refused: missing B5 status for each requirement\n"
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn every_accepted_report_of_the_examples_is_accepted_at_the_lighter_level() {
    let dir = repo().join("examples/exchange-b/accepted");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let checker = Checker::embedded().unwrap();
    for name in names {
        let record = read_json(&dir.join(&name));
        assert_eq!(
            checker.validate_at(Exchange::B, Level::Light, &record),
            Ok(()),
            "{name}"
        );
        let output = run(&["--exchange", "b", "--level", "light"], &dir.join(&name));
        assert_eq!(stdout(&output), "accepted\n", "{name}");
    }
}

#[test]
fn a_checker_without_the_lighter_schema_judges_tasks_and_handoffs_at_the_lighter_level_as_at_the_detailed_one(
) {
    let checker = Checker::from_dir(&repo().join("schemas")).unwrap();
    for (exchange, dir, accepted, refused) in [
        (
            Exchange::A,
            "exchange-a",
            "task-original.json",
            "missing-task-id.json",
        ),
        (
            Exchange::C,
            "exchange-c",
            "handoff-derived.json",
            "missing-task-id.json",
        ),
    ] {
        let base = repo().join("examples").join(dir);
        let record = read_json(&base.join("accepted").join(accepted));
        assert_eq!(
            checker.validate_at(exchange, Level::Light, &record),
            Ok(()),
            "{dir}"
        );
        let record = read_json(&base.join("refused").join(refused));
        let at_light = checker.validate_at(exchange, Level::Light, &record);
        assert_eq!(
            at_light,
            checker.validate_at(exchange, Level::Detailed, &record),
            "{dir}"
        );
        let violations = at_light.unwrap_err();
        assert_eq!(violations.len(), 1, "{dir}");
        assert_eq!(violations[0].kind, ViolationKind::Missing, "{dir}");
        assert_eq!(violations[0].pointer, "/task_id", "{dir}");
    }
    // A report at the lighter level is the one that it cannot judge.
    let record = read_json(&repo().join("examples/exchange-b/accepted/report-minimal.json"));
    let violations = checker
        .validate_at(Exchange::B, Level::Light, &record)
        .unwrap_err();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].kind, ViolationKind::Schema);
    assert_eq!(
        violations[0].reason,
        "the checker holds no schema for the lighter level"
    );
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

#[test]
fn both_levels_are_listed_with_the_default_first_and_named_as_the_command_line_names_them() {
    assert_eq!(Level::ALL, [Level::Detailed, Level::Light]);
    assert_eq!(Level::default(), Level::Detailed);
    for level in Level::ALL {
        assert_eq!(Level::parse(level.name()), Some(level));
    }
    assert_eq!(Level::parse("Light"), None);
}
