//! The command line of `aealp-check`: what it prints on each stream and the exit code, for a task
//! (exchange A), a handoff (exchange C) and a report (exchange B).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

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

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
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
    let mut record = read(&example("a", "accepted", "task-original.json"));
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
    // The prior evidence is required and the parent task is not: a lineage that holds the prior
    // evidence only is accepted, and one that holds the parent task only is refused for the prior
    // evidence.
    let mut record = read(&example("c", "accepted", "handoff-delegated.json"));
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
    let missing_evidence = [
        "refused: missing A8 parent-task or prior-evidence references: prior evidence references",
    ];
    assert_eq!(refusal(&check_record("c", &parent_only)), missing_evidence);
    let output = check(
        "c",
        &example("c", "refused", "missing-lineage-prior-evidence-refs.json"),
    );
    assert_eq!(refusal(&output), missing_evidence);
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
    let task = read(&example("a", "accepted", "task-original.json"));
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
    let mut record = read(&example("a", "accepted", "task-original.json"));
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
    let mut record = read(&example("a", "accepted", "task-original.json"));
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
    let mut record = read(&example("c", "accepted", "handoff-delegated.json"));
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
    let mut record = read(&example("b", "accepted", "report-minimal.json"));
    record["timestamps"]
        .as_object_mut()
        .unwrap()
        .remove("issued_at");
    assert_eq!(
        refusal(&check_record("b", &record)),
        ["refused: missing B7 timestamps: issued"]
    );
    let mut record = read(&example("b", "accepted", "report-minimal.json"));
    record["timestamps"]["started_at"] = json!("yesterday");
    let lines = refusal(&check_record("b", &record));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("refused: invalid B7 timestamps: started: "),
        "{lines:?}"
    );
    let mut record = read(&example("b", "accepted", "report-minimal.json"));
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
    assert!(
        stderr(&output).starts_with("error: cannot read "),
        "{}",
        stderr(&output)
    );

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

#[test]
fn a_usage_error_exits_2_with_error_on_standard_error() {
    let file = example("a", "accepted", "task-original.json");
    let runs: [Vec<&std::ffi::OsStr>; 5] = [
        vec![file.as_os_str()],
        vec!["--exchange".as_ref()],
        vec!["--exchange".as_ref(), "d".as_ref(), file.as_os_str()],
        vec!["--exchange".as_ref(), "a".as_ref()],
        vec!["--nope".as_ref(), file.as_os_str()],
    ];
    for args in runs {
        let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(code(&output), 2, "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(
            stderr(&output).starts_with("error: "),
            "{args:?}: {}",
            stderr(&output)
        );
    }
    let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
        .args(["--exchange", "a"])
        .arg(&file)
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("one file only"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn help_prints_the_usage_and_exits_0() {
    let output = Command::new(env!("CARGO_BIN_EXE_aealp-check"))
        .arg("--help")
        .output()
        .unwrap();
    assert_eq!(code(&output), 0);
    assert_eq!(
        stdout(&output),
        "usage: aealp-check --exchange a|b|c <file>\n"
    );
}
