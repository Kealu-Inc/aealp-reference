//! D2 on the real repository and on scratch copies of it that are broken in one way each.

use std::fs;
use std::path::{Path, PathBuf};

use aealp_checks::d2::{run, Report};
use serde_json::{json, Value};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A scratch copy of `schemas/` and `examples/`.
fn scratch() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for part in ["schemas", "examples"] {
        copy_tree(&repo().join(part), &dir.path().join(part));
    }
    dir
}

fn text(report: &Report) -> String {
    report.lines.join("\n")
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap();
}

#[test]
fn the_repository_passes() {
    let report = run(&repo());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines.len(), 1);
    let line = &report.lines[0];
    assert!(line.starts_with("D2 passes: A "), "{line}");
    assert!(line.contains(", B ") && line.contains(", C "), "{line}");
    let controls = line.split("control ").nth(1).expect("control count");
    let mut words = controls.split(' ');
    let ok = words.next().unwrap();
    assert_eq!(words.next(), Some("of"));
    assert_eq!(words.next(), Some(ok));
    assert!(line.ends_with("accepted with the item restored"), "{line}");
}

#[test]
fn a_scratch_copy_passes_too() {
    let dir = scratch();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn a_required_item_deleted_from_the_schema_fails() {
    let dir = scratch();
    let path = dir.path().join("schemas/exchange-a-task.schema.json");
    let mut schema = read_json(&path);
    schema["required"]
        .as_array_mut()
        .unwrap()
        .retain(|item| item != "task_id");
    write_json(&path, &schema);

    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains(
            "D2 fails: refused example examples/exchange-a/refused/missing-task-id.json is accepted"
        ),
        "{}",
        text(&report)
    );
}

#[test]
fn an_exchange_without_refused_examples_fails() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-c/refused")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D2 fails: exchange C has no refused examples"),
        "{}",
        text(&report)
    );
}

#[test]
fn an_exchange_without_accepted_examples_fails() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-b/accepted")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D2 fails: exchange B has no accepted examples"),
        "{}",
        text(&report)
    );
}

#[test]
fn an_accepted_example_that_lacks_an_item_fails() {
    let dir = scratch();
    let from = dir
        .path()
        .join("examples/exchange-a/refused/missing-task-id.json");
    let to = dir
        .path()
        .join("examples/exchange-a/accepted/lacks-task-id.json");
    fs::rename(from, to).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains(
            "D2 fails: accepted example examples/exchange-a/accepted/lacks-task-id.json is refused: missing /task_id"
        ),
        "{}",
        text(&report)
    );
}

#[test]
fn an_expect_file_that_names_an_item_the_example_still_has_fails() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-a/refused");
    fs::rename(
        refused.join("missing-record-id.expect.json"),
        refused.join("missing-task-id.expect.json"),
    )
    .unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    assert!(
        out.contains("missing-task-id.expect.json says /record_id is removed, but refused example examples/exchange-a/refused/missing-task-id.json still has it"),
        "{out}"
    );
    assert!(
        out.contains("missing-record-id.json has no expect file"),
        "{out}"
    );
}

#[test]
fn an_expect_file_that_names_another_emptied_item_fails_as_the_wrong_item() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-a/refused");
    fs::rename(
        refused.join("empty-expected-evidence.expect.json"),
        refused.join("empty-requirements.expect.json"),
    )
    .unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    assert!(
        out.contains(
            "empty-requirements.json is refused for the wrong item: expected /expected_evidence"
        ),
        "{out}"
    );
    assert!(
        out.contains("empty-expected-evidence.json has no expect file"),
        "{out}"
    );
}

#[test]
fn an_expect_file_without_a_refused_example_fails() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-b/refused");
    fs::copy(
        refused.join("missing-method.expect.json"),
        refused.join("missing-nothing.expect.json"),
    )
    .unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("missing-nothing.expect.json has no refused example"),
        "{}",
        text(&report)
    );
}

#[test]
fn an_untrue_expect_file_fails() {
    let dir = scratch();
    let path = dir
        .path()
        .join("examples/exchange-a/refused/missing-task-id.expect.json");
    let mut expect = read_json(&path);
    expect["change"] = Value::from("emptied");
    write_json(&path, &expect);
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("says /task_id is emptied"),
        "{}",
        text(&report)
    );
}

#[test]
fn a_refused_example_with_a_second_defect_fails() {
    let dir = scratch();
    let path = dir
        .path()
        .join("examples/exchange-a/refused/missing-task-id.json");
    let mut record = read_json(&path);
    record.as_object_mut().unwrap().remove("record_id");
    write_json(&path, &record);
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("is refused for the wrong item"),
        "{}",
        text(&report)
    );
}

#[test]
fn a_refused_example_that_differs_from_its_base_elsewhere_fails() {
    let dir = scratch();
    let path = dir
        .path()
        .join("examples/exchange-a/refused/missing-task-id.json");
    let mut record = read_json(&path);
    record["intended_outcome"] = Value::from("Another valid outcome.");
    write_json(&path, &record);
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("differs from its base"),
        "{}",
        text(&report)
    );
}

/// Adds to a scratch copy a refused example whose control is refused. It is the task-original
/// example with the whole of `enforcement` removed from the first requirement, and its expect
/// file names `kind`. Only `kind` is named, so the example is refused for the item it names and
/// for no other. The control puts `kind` back and gets `{"kind": "deterministic"}`, which still
/// lacks the control that a deterministic obligation names: the control is refused.
fn add_example_whose_control_is_refused(dir: &Path) {
    let refused = dir.join("examples/exchange-a/refused");
    let mut record = read_json(&dir.join("examples/exchange-a/accepted/task-original.json"));
    record["requirements"][0]["enforcement"] = json!({});
    write_json(
        &refused.join("missing-enforcement-kind-and-control.json"),
        &record,
    );
    write_json(
        &refused.join("missing-enforcement-kind-and-control.expect.json"),
        &json!({
            "base": "task-original.json",
            "item": "A6 requirements: enforcement kind",
            "pointer": "/requirements/0/enforcement/kind",
            "change": "removed"
        }),
    );
}

#[test]
fn a_refused_control_alone_is_unmeasured() {
    let dir = scratch();
    add_example_whose_control_is_refused(dir.path());
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 2, "{out}");
    assert!(!out.contains("D2 fails:"), "{out}");
    assert!(
        out.contains(
            "unmeasured: control refused for examples/exchange-a/refused/missing-enforcement-kind-and-control.json: /requirements/0/enforcement/kind restored from task-original.json, still refused: missing /requirements/0/enforcement/control"
        ),
        "{out}"
    );
}

#[test]
fn a_failure_decides_the_exit_code_over_something_unmeasured() {
    let dir = scratch();
    // Unmeasured: a refused control.
    add_example_whose_control_is_refused(dir.path());
    // A failure: with task_id no longer required, its refused example is accepted.
    let path = dir.path().join("schemas/exchange-a-task.schema.json");
    let mut schema = read_json(&path);
    schema["required"]
        .as_array_mut()
        .unwrap()
        .retain(|item| item != "task_id");
    write_json(&path, &schema);

    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains(
            "D2 fails: refused example examples/exchange-a/refused/missing-task-id.json is accepted"
        ),
        "{out}"
    );
    assert!(
        out.contains("unmeasured: control refused for examples/exchange-a/refused/missing-enforcement-kind-and-control.json"),
        "the unmeasured line is printed as well: {out}"
    );
    assert!(!out.contains("D2 passes:"), "{out}");
}

#[test]
fn a_required_item_without_a_refused_example_fails_and_names_the_pointer() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-a/refused");
    fs::remove_file(refused.join("missing-task-id.json")).unwrap();
    fs::remove_file(refused.join("missing-task-id.expect.json")).unwrap();
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert_eq!(
        report.lines,
        vec!["D2 fails: no refused example for /task_id in exchange A".to_owned()],
        "the refused examples of exchanges B and C for /task_id do not cover exchange A"
    );
}

#[test]
fn an_item_with_a_removed_and_an_emptied_example_survives_the_loss_of_one() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-a/refused");
    fs::remove_file(refused.join("empty-requirements.json")).unwrap();
    fs::remove_file(refused.join("empty-requirements.expect.json")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn a_required_item_added_to_a_schema_needs_a_refused_example() {
    let dir = scratch();
    let path = dir.path().join("schemas/exchange-b-report.schema.json");
    let mut schema = read_json(&path);
    schema["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("note"));
    write_json(&path, &schema);
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains("D2 fails: no refused example for /note in exchange B"),
        "{out}"
    );
}

#[test]
fn an_example_that_is_not_json_is_a_failure() {
    let dir = scratch();
    fs::write(
        dir.path()
            .join("examples/exchange-b/accepted/report-minimal.json"),
        "{",
    )
    .unwrap();
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains(
            "D2 fails: accepted example examples/exchange-b/accepted/report-minimal.json is not valid JSON"
        ),
        "{out}"
    );
}

#[test]
fn a_repository_that_cannot_be_read_is_unmeasured() {
    let dir = tempfile::tempdir().unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).starts_with("unmeasured: cannot read "),
        "{}",
        text(&report)
    );

    let dir = scratch();
    fs::remove_file(dir.path().join("schemas/exchange-b-report.schema.json")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).starts_with("unmeasured: cannot read "),
        "{}",
        text(&report)
    );

    let dir = scratch();
    fs::write(
        dir.path().join("schemas/exchange-b-report.schema.json"),
        "{",
    )
    .unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).contains("is not valid JSON"),
        "{}",
        text(&report)
    );
}
