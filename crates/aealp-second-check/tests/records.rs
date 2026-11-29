//! Tests of records that are not what an exchange expects: values that are not objects, and objects with many
//! faults at once.

#![allow(
    clippy::expect_used,
    reason = "a test reports a failure by panicking at the failed expect or assertion"
)]

mod common;

use std::fs;

use serde_json::{json, Value};

use common::{repository_root, run, scratch_file, stderr_of, stdout_of};

const EXCHANGES: [&str; 4] = ["a", "b", "c", "ack"];

fn judge(name: &str, record: &Value, exchange: &str) -> (String, Option<i32>, String) {
    let file = scratch_file(name, record.to_string().as_bytes())
        .display()
        .to_string();
    let output = run(&["--exchange", exchange, &file]);
    (stdout_of(&output), output.status.code(), stderr_of(&output))
}

fn load(example: &str) -> Value {
    let path = repository_root().join("examples").join(example);
    let text = fs::read_to_string(&path).expect("the example can be read");
    serde_json::from_str(&text).expect("the example is JSON")
}

#[test]
fn a_record_that_is_not_an_object_is_refused_for_the_record_as_a_whole() {
    let records = [
        ("string", json!("a string")),
        ("list", json!([1, 2])),
        ("empty-list", json!([])),
        ("null", json!(null)),
        ("number", json!(3)),
        ("boolean", json!(true)),
    ];
    for (kind, record) in records {
        for exchange in EXCHANGES {
            let name = format!("not-an-object-{kind}-{exchange}.json");
            let (stdout, code, stderr) = judge(&name, &record, exchange);
            assert_eq!(
                stdout, "refused: invalid (record): expected object\n",
                "{kind} as {exchange}"
            );
            assert_eq!(code, Some(1), "{kind} as {exchange}");
            assert!(stderr.is_empty(), "{kind} as {exchange}");
        }
    }
}

#[test]
fn an_empty_object_lists_every_item_that_a_task_requires_in_the_order_of_the_pointers() {
    let (stdout, code, _) = judge("empty-object-a.json", &json!({}), "a");
    let expected = "\
refused: missing A4 delegated scope
refused: missing A7 expected evidence
refused: missing A2 intended outcome
refused: missing A5 policy ID with immutable version reference or digest
refused: missing A3 policy owner or authorized delegator
refused: missing A1 protocol version
refused: missing A4 recipient
refused: missing A1 record ID
refused: missing A6 individually identified requirements
refused: missing A2 task ID
";
    assert_eq!(stdout, expected);
    assert_eq!(code, Some(1));
}

#[test]
fn an_empty_object_is_refused_for_a_handoff_and_names_what_a_handoff_adds() {
    let (stdout, code, _) = judge("empty-object-c.json", &json!({}), "c");
    assert_eq!(code, Some(1));
    assert!(
        stdout.contains("refused: missing C derivation: a handoff is derived or delegated work\n")
    );
    assert!(stdout.contains("refused: missing A8 parent-task or prior-evidence references\n"));
    assert_eq!(stdout.lines().count(), 12, "{stdout}");
}

#[test]
fn faults_in_several_places_each_give_a_line_and_the_same_fault_in_two_entries_gives_a_line_for_each(
) {
    let mut record = load("exchange-a/accepted/task-original.json");
    record["record_id"] = json!("has a space");
    record["requirements"][0]["text"] = json!("  ");
    record["requirements"][1]["text"] = json!("\t");
    record["policy"]["immutable_ref"] = json!("");
    let (stdout, code, _) = judge("several-faults-a.json", &record, "a");
    let expected = "\
refused: missing A5 immutable version reference or digest (empty)
refused: invalid A1 record ID: does not match the pattern ^\\S+$
refused: invalid A6 individually identified requirements: requirement text: does not match the pattern \\S
refused: invalid A6 individually identified requirements: requirement text: does not match the pattern \\S
";
    assert_eq!(stdout, expected);
    assert_eq!(code, Some(1));
}

#[test]
fn a_member_that_the_schema_does_not_list_is_accepted() {
    let mut record = load("exchange-a/accepted/task-original.json");
    record["not_in_the_schema"] = json!({"anything": [1, 2, 3]});
    record["requirements"][0]["extra"] = json!(null);
    let (stdout, code, _) = judge("extra-members-a.json", &record, "a");
    assert_eq!(stdout, "accepted\n");
    assert_eq!(code, Some(0));
}

#[test]
fn an_empty_object_is_refused_for_a_report_with_its_item_five() {
    let (stdout, code, _) = judge("empty-object-b.json", &json!({}), "b");
    assert_eq!(code, Some(1));
    assert!(stdout.contains("refused: missing B5 status for each requirement\n"));
    assert_eq!(stdout.lines().count(), 15);
}

#[test]
fn an_empty_object_is_refused_for_an_acknowledgement_with_each_item_that_it_requires() {
    let (stdout, code, stderr) = judge("empty-object-ack.json", &json!({}), "ack");
    let expected = "\
refused: missing ACK6 issued at
refused: missing ACK4 issuer
refused: missing ACK3 policy version addressed
refused: missing ACK1 record ID
refused: missing ACK5 requirement acknowledgements
refused: missing ACK2 task ID
";
    assert_eq!(stdout, expected);
    assert_eq!(code, Some(1));
    assert!(stderr.is_empty());
}

#[test]
fn an_acknowledgement_that_reports_execution_has_a_line_for_each_member_that_does() {
    let mut record = load("exchange-ack/accepted/acknowledgement-supported.json");
    record["run_id"] = json!("run-1");
    record["attempt_id"] = json!("attempt-1");
    record["output_artifacts"] = json!([]);
    record["timestamps"] =
        json!({"started_at": "2026-11-19T08:45:00Z", "completed_at": "2026-11-19T09:20:00Z"});
    let (stdout, code, stderr) = judge("execution-members-ack.json", &record, "ack");
    let expected = "\
refused: invalid ACK execution: attempt ID: is a value that the schema forbids
refused: invalid ACK execution: output artifacts: is a value that the schema forbids
refused: invalid ACK execution: run ID: is a value that the schema forbids
refused: invalid ACK execution: timestamps: is a value that the schema forbids
";
    assert_eq!(stdout, expected);
    assert_eq!(code, Some(1));
    assert!(stderr.is_empty());
}

#[test]
fn the_statuses_of_a_report_are_refused_in_an_acknowledgement_and_its_own_are_accepted() {
    let mut record = load("exchange-ack/accepted/acknowledgement-supported.json");
    for (status, accepted) in [
        ("supported", true),
        ("unsupported", true),
        ("conflicting", true),
        ("met", false),
        ("not_met", false),
        ("not_evaluated", false),
    ] {
        record["requirement_acknowledgements"][0]["status"] = json!(status);
        let (stdout, code, _) = judge("status-ack.json", &record, "ack");
        if accepted {
            assert_eq!(stdout, "accepted\n", "{status}");
            assert_eq!(code, Some(0), "{status}");
        } else {
            assert_eq!(
                stdout,
                "refused: invalid ACK5 requirement acknowledgements: status: expected one of \"supported\", \"unsupported\", \"conflicting\"\n",
                "{status}"
            );
            assert_eq!(code, Some(1), "{status}");
        }
    }
}
