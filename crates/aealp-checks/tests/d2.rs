//! D2 on the real repository and on scratch copies of it that are broken in one way each.

#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;

use aealp_checks::d2::{run, Report};
use serde_json::{json, Value};

mod common;
use common::{
    fill_scratch, is_control_or_separator, plant_strays, read_json, repo, write_json, STRAY_PLACES,
};

/// A scratch copy of `schemas/`, `examples/` and the two lists of `checks/`.
fn scratch() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fill_scratch(dir.path());
    dir
}

fn text(report: &Report) -> String {
    report.lines.join("\n")
}

/// D2 reads `accepted/` and `refused/` of each exchange, and nothing of `changed/`. D4 reads those.
#[test]
fn the_changed_cases_of_a_report_are_not_read() {
    let baseline = run(&repo());
    assert_eq!(baseline.exit_code, 0, "{}", text(&baseline));
    assert!(
        baseline.lines[0].contains("B 3 accepted 39 refused"),
        "{}",
        baseline.lines[0]
    );

    // Gone: the directory of the changed cases.
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-b/changed")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, baseline.lines);

    // Broken: what is in it is not listed or parsed, so no entry in it is unexpected.
    let dir = scratch();
    let path = dir.path().join("examples/exchange-b/changed");
    fs::write(path.join(".DS_Store"), "").unwrap();
    fs::write(path.join("not-json.json"), "{").unwrap();
    fs::create_dir(path.join("a-directory")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, baseline.lines);
}

#[test]
fn the_repository_passes() {
    let report = run(&repo());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines.len(), 1);
    let line = &report.lines[0];
    assert!(line.starts_with("D2 passes: A "), "{line}");
    assert!(line.contains(", B ") && line.contains(", C "), "{line}");
    assert!(line.contains(", ACK "), "{line}");
    let controls = line.split("control ").nth(1).expect("control count");
    let mut words = controls.split(' ');
    let ok = words.next().unwrap();
    assert_eq!(words.next(), Some("of"));
    assert_eq!(words.next(), Some(ok));
    assert!(line.ends_with("accepted with the item restored"), "{line}");
    // Every refused example has an accepted base and so a control, and the repository has some:
    // `control 0 of 0` is no measurement.
    let controls: usize = ok.parse().expect("a number of controls");
    let words: Vec<&str> = line
        .split([' ', ',', ';'])
        .filter(|w| !w.is_empty())
        .collect();
    let refused: usize = words
        .windows(2)
        .filter(|pair| pair[1] == "refused")
        .map(|pair| {
            pair[0]
                .parse::<usize>()
                .expect("a number of refused examples")
        })
        .sum();
    assert!(controls > 0, "{line}");
    assert_eq!(controls, refused, "{line}");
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

/// The acknowledgement is read as an exchange of its own: its accepted and refused examples, its
/// schema and its two lists.
#[test]
fn the_acknowledgement_is_read_with_the_exchanges() {
    let baseline = run(&repo());
    assert_eq!(baseline.exit_code, 0, "{}", text(&baseline));
    assert!(
        baseline.lines[0].contains("ACK 4 accepted 20 refused"),
        "{}",
        baseline.lines[0]
    );
}

#[test]
fn a_required_item_deleted_from_the_schema_of_the_acknowledgement_fails() {
    let dir = scratch();
    let path = dir
        .path()
        .join("schemas/exchange-ack-acknowledgement.schema.json");
    let mut schema = read_json(&path);
    schema["required"]
        .as_array_mut()
        .unwrap()
        .retain(|item| item != "issued_at");
    write_json(&path, &schema);

    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    assert!(
        out.contains("D2 fails: refused example examples/exchange-ack/refused/missing-issued-at.json is accepted, but it lacks /issued_at (ACK6 issued at)"),
        "{out}"
    );
    // The list of chosen fields flags the member, so D2 says that the schema does not require it.
    assert!(
        out.contains("D2 fails: chosen item ACK6 issued at (/issued_at) is not required by the exchange ACK schema"),
        "{out}"
    );
}

#[test]
fn a_member_that_the_schema_of_the_acknowledgement_requires_and_no_refused_example_leaves_out_fails(
) {
    let dir = scratch();
    let path = dir
        .path()
        .join("schemas/exchange-ack-acknowledgement.schema.json");
    let mut schema = read_json(&path);
    schema["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("note"));
    schema["properties"]["note"] = json!({"type": "string"});
    write_json(&path, &schema);

    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D2 fails: no refused example for /note in exchange ACK"),
        "{}",
        text(&report)
    );
}

#[test]
fn a_status_that_a_report_has_and_the_acknowledgement_does_not_is_no_failure_of_d2() {
    // D2 reads no changed case, so it does not notice an enumeration that takes one value more. D5
    // does, with the case `requirement-acknowledgements-status-met.json`.
    let dir = scratch();
    let path = dir
        .path()
        .join("schemas/exchange-ack-acknowledgement.schema.json");
    let mut schema = read_json(&path);
    schema["properties"]["requirement_acknowledgements"]["items"]["properties"]["status"]["enum"]
        .as_array_mut()
        .unwrap()
        .push(json!("met"));
    write_json(&path, &schema);

    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn the_acknowledgement_without_refused_examples_or_accepted_examples_fails() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-ack/refused")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D2 fails: exchange ACK has no refused examples"),
        "{}",
        text(&report)
    );
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-ack/accepted")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D2 fails: exchange ACK has no accepted examples"),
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

/// The line of D2 for an expect file that says `pointer` is emptied and a refused example that
/// holds another value there.
fn not_emptied_line(file: &str, pointer: &str) -> String {
    format!(
        "D2 fails: expect file examples/{file}.expect.json says {pointer} is emptied, but refused example examples/{file}.json has a value there that is not an empty string, an empty list or an empty object"
    )
}

#[test]
fn an_emptied_item_that_is_not_empty_fails_and_says_so() {
    // `empty-method.json` has `method` set to the number 5: the example is still refused at
    // `/method`, as a string is due, and the control restores the base, so only the emptiness of
    // the value says that the expect file is untrue.
    // The other values that are not empty (a space, `null`, a list with an entry) are held to the
    // same rule by the unit test of `is_empty` in `src/d2.rs`, and each run here costs a scratch
    // copy of the corpus.
    let cases = [
        ("exchange-b/refused/empty-method", "/method", json!(5)),
        (
            "exchange-a/refused/empty-requirements",
            "/requirements",
            json!("none"),
        ),
        ("exchange-a/refused/empty-lineage", "/lineage", json!("x")),
        (
            "exchange-a/refused/empty-intended-outcome",
            "/intended_outcome",
            json!(0),
        ),
    ];
    for (file, pointer, value) in cases {
        let dir = scratch();
        let path = dir.path().join(format!("examples/{file}.json"));
        let mut record = read_json(&path);
        *record.pointer_mut(pointer).expect("pointer") = value.clone();
        write_json(&path, &record);
        let report = run(dir.path());
        assert_eq!(report.exit_code, 1, "{pointer} {value}: {}", text(&report));
        assert_eq!(
            report.lines,
            vec![not_emptied_line(file, pointer)],
            "{pointer} {value}"
        );
    }
}

#[test]
fn the_emptied_examples_of_the_repository_hold_an_empty_string_list_and_object() {
    // The examples of the repository hold each of the three, and pass. The check itself is held by
    // the test above.
    let mut kinds = std::collections::BTreeSet::new();
    for exchange in ["exchange-a", "exchange-b", "exchange-c", "exchange-ack"] {
        let refused = repo().join("examples").join(exchange).join("refused");
        for entry in fs::read_dir(refused).unwrap() {
            let path = entry.unwrap().path();
            if !path.to_string_lossy().ends_with(".expect.json") {
                continue;
            }
            let expect = read_json(&path);
            if expect["change"] != "emptied" {
                continue;
            }
            let example = path.to_string_lossy().replace(".expect.json", ".json");
            let record = read_json(Path::new(&example));
            let pointer = expect["pointer"]
                .as_str()
                .unwrap_or_else(|| panic!("{}: the pointer is not a string", path.display()));
            let value = record
                .pointer(pointer)
                .unwrap_or_else(|| panic!("{example}: no {pointer}"));
            kinds.insert(match value {
                Value::String(text) if text.is_empty() => "string",
                Value::Array(list) if list.is_empty() => "list",
                Value::Object(map) if map.is_empty() => "object",
                other => panic!("{}: {other}", path.display()),
            });
        }
    }
    assert_eq!(kinds, ["list", "object", "string"].into());
    let report = run(&repo());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn a_label_of_whitespace_in_an_expect_file_is_not_valid() {
    for blank in ["", " ", "\t \n"] {
        let dir = scratch();
        let path = dir
            .path()
            .join("examples/exchange-a/refused/missing-task-id.expect.json");
        let mut expect = read_json(&path);
        expect["item"] = json!(blank);
        write_json(&path, &expect);
        let report = run(dir.path());
        assert_eq!(report.exit_code, 1, "{blank:?}: {}", text(&report));
        assert!(
            report.lines.contains(&"D2 fails: expect file examples/exchange-a/refused/missing-task-id.expect.json is not valid: item must be a non-empty string".to_owned()),
            "{blank:?}: {}",
            text(&report)
        );
    }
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

/// A name or a message, and what to do to a scratch copy for it.
type Case = (&'static str, Box<dyn Fn(&Path)>);

fn remove_example(dir: &Path, exchange: &str, stem: &str) {
    let refused = dir.join("examples").join(exchange).join("refused");
    fs::remove_file(refused.join(format!("{stem}.json"))).unwrap();
    fs::remove_file(refused.join(format!("{stem}.expect.json"))).unwrap();
}

fn drop_required(dir: &Path, schema: &str, item: &str) {
    let path = dir.join("schemas").join(schema);
    let mut doc = read_json(&path);
    doc["required"]
        .as_array_mut()
        .unwrap()
        .retain(|entry| entry != item);
    write_json(&path, &doc);
}

/// Takes `item` out of the `required` of the schema node at `parent`, a JSON pointer in the schema
/// file.
fn drop_required_below(dir: &Path, schema: &str, parent: &str, item: &str) {
    let path = dir.join("schemas").join(schema);
    let mut doc = read_json(&path);
    doc.pointer_mut(parent).unwrap()["required"]
        .as_array_mut()
        .unwrap()
        .retain(|entry| entry != item);
    write_json(&path, &doc);
}

// Items that the site states: a schema that stops requiring one fails, with its examples gone too.

#[test]
fn a_site_item_that_the_schema_stops_requiring_fails_though_its_examples_are_deleted() {
    let dir = scratch();
    drop_required(
        dir.path(),
        "exchange-a-task.schema.json",
        "intended_outcome",
    );
    remove_example(dir.path(), "exchange-a", "missing-intended-outcome");
    remove_example(dir.path(), "exchange-c", "missing-intended-outcome");
    // The emptied examples stay and still name the pointer, so the item is "covered".
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: site item A2 intended outcome (/intended_outcome) is not required by the exchange A schema".to_owned(),
            "D2 fails: site item A2 intended outcome (/intended_outcome) is not required by the exchange C schema".to_owned(),
        ]
    );
}

#[test]
fn a_site_item_without_any_example_left_fails_the_same_way() {
    let dir = scratch();
    drop_required(dir.path(), "exchange-a-task.schema.json", "task_id");
    remove_example(dir.path(), "exchange-a", "missing-task-id");
    remove_example(dir.path(), "exchange-c", "missing-task-id");
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: site item A2 task ID (/task_id) is not required by the exchange A schema"
                .to_owned(),
            "D2 fails: site item A2 task ID (/task_id) is not required by the exchange C schema"
                .to_owned(),
        ]
    );
}

#[test]
fn a_site_item_of_exchange_b_that_the_schema_stops_requiring_fails() {
    let dir = scratch();
    drop_required(dir.path(), "exchange-b-report.schema.json", "method");
    remove_example(dir.path(), "exchange-b", "missing-method");
    remove_example(dir.path(), "exchange-b", "empty-method");
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: site item B6 method (/method) is not required by the exchange B schema"
                .to_owned()
        ]
    );
}

// Fields that this repository chose and requires: the same demand as for the items of the site.

#[test]
fn what_the_recipient_may_change_is_required_by_the_schemas_of_a_and_of_c() {
    // The schema of A stops requiring `may_change` and its refused examples go with it, in A and in
    // C, which takes the schema of A in. The emptied examples stay and still name the pointer.
    let dir = scratch();
    drop_required_below(
        dir.path(),
        "exchange-a-task.schema.json",
        "/properties/delegated_scope",
        "may_change",
    );
    remove_example(
        dir.path(),
        "exchange-a",
        "missing-delegated-scope-may-change",
    );
    remove_example(
        dir.path(),
        "exchange-c",
        "missing-delegated-scope-may-change",
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: chosen item A4 delegated scope: what the recipient may change (/delegated_scope/may_change) is not required by the exchange A schema".to_owned(),
            "D2 fails: chosen item A4 delegated scope: what the recipient may change (/delegated_scope/may_change) is not required by the exchange C schema".to_owned(),
        ]
    );
}

#[test]
fn who_assigned_a_status_and_the_basis_are_required_by_the_schema() {
    // The schema stops requiring both and the four examples that remove them go with it,
    // the two at the second status included.
    let dir = scratch();
    for field in ["assigned_by", "basis"] {
        drop_required_below(
            dir.path(),
            "exchange-b-report.schema.json",
            "/properties/requirement_statuses/items",
            field,
        );
    }
    for stem in [
        "missing-requirement-statuses-0-assigned-by",
        "missing-requirement-statuses-0-basis",
        "missing-requirement-statuses-1-assigned-by",
        "missing-requirement-statuses-1-basis",
    ] {
        remove_example(dir.path(), "exchange-b", stem);
    }
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: chosen item B5 status for each requirement: assigned by (/requirement_statuses/0/assigned_by) is not required by the exchange B schema".to_owned(),
            "D2 fails: chosen item B5 status for each requirement: basis (/requirement_statuses/0/basis) is not required by the exchange B schema".to_owned(),
        ]
    );
}

#[test]
fn a_chosen_field_that_is_optional_is_not_demanded() {
    // `delegated_scope.description` is in the chosen list without a flag: the schema does not
    // require it, and a schema that did would need a refused example and a flag.
    let list: Value = read_json(&repo().join("checks/chosen-items.json"));
    let flagged = |letter: &str, pointer: &str| {
        list["exchanges"][letter]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["pointer"] == pointer && entry.get("required").is_some())
    };
    assert!(!flagged("A", "/delegated_scope/description"));
    assert!(flagged("A", "/delegated_scope/may_change"));
    assert!(flagged("B", "/timestamps/started_at"));
    assert!(flagged("B", "/requirement_statuses/0/assigned_by"));
    assert!(!flagged("B", "/followed"));
}

#[test]
fn a_chosen_item_that_names_no_required_pointer_fails() {
    let dir = scratch();
    let path = dir.path().join("checks/chosen-items.json");
    let mut list = read_json(&path);
    list["exchanges"]["B"]
        .as_array_mut()
        .unwrap()
        .push(json!({"item": "B note", "pointer": "/note", "required": true}));
    write_json(&path, &list);
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: chosen item B note (/note) is not required by the exchange B schema"
                .to_owned()
        ]
    );
}

#[test]
fn a_missing_or_invalid_chosen_list_is_unmeasured() {
    let path = "checks/chosen-items.json";
    let cases: [Case; 5] = [
        (
            "unmeasured: cannot read checks/chosen-items.json: ",
            Box::new(|file| fs::remove_file(file).unwrap()),
        ),
        (
            "unmeasured: checks/chosen-items.json is not valid JSON: ",
            Box::new(|file| fs::write(file, "{").unwrap()),
        ),
        (
            "unmeasured: checks/chosen-items.json is not a valid list of chosen items: ",
            Box::new(|file| fs::write(file, "{}").unwrap()),
        ),
        (
            "unmeasured: checks/chosen-items.json is not a valid list of chosen items: exchange C has no items",
            Box::new(|file| {
                let mut list = read_json(file);
                list["exchanges"].as_object_mut().unwrap().remove("C");
                write_json(file, &list);
            }),
        ),
        (
            "unmeasured: checks/chosen-items.json is not a valid list of chosen items: entry 0 of exchange A: required must be true",
            Box::new(|file| {
                let mut list = read_json(file);
                list["exchanges"]["A"][0]["required"] = json!(false);
                write_json(file, &list);
            }),
        ),
    ];
    for (line, damage) in cases {
        let dir = scratch();
        damage(&dir.path().join(path));
        let report = run(dir.path());
        let out = text(&report);
        assert_eq!(report.exit_code, 2, "{out}");
        assert_eq!(report.lines.len(), 1, "{out}");
        assert!(report.lines[0].starts_with(line), "{out}");
    }
}

#[test]
fn a_failure_decides_the_exit_code_over_an_unreadable_chosen_list() {
    let dir = scratch();
    fs::remove_file(dir.path().join("checks/chosen-items.json")).unwrap();
    remove_example(dir.path(), "exchange-a", "missing-task-id");
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains("D2 fails: no refused example for /task_id in exchange A"),
        "{out}"
    );
    assert!(
        out.contains("unmeasured: cannot read checks/chosen-items.json: "),
        "{out}"
    );
}

#[test]
fn a_chosen_item_that_the_schema_stops_requiring_fails_though_its_example_is_deleted() {
    // `derivation` is required in C by this repository's choice, and `checks/chosen-items.json`
    // says so. The schema and its example can both be gone, and D2 still names the item.
    let dir = scratch();
    drop_required(dir.path(), "exchange-c-handoff.schema.json", "derivation");
    remove_example(dir.path(), "exchange-c", "missing-derivation");
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: chosen item C derivation: a handoff is derived or delegated work (/derivation) is not required by the exchange C schema".to_owned()
        ]
    );
}

// The references of the lineage of a handoff: C takes either one, as A does, so neither is a
// required item.

/// Puts `required` back into the `lineage` of the schema of C, which is how C would require the
/// prior evidence.
fn require_prior_evidence(dir: &Path) {
    let path = dir.join("schemas/exchange-c-handoff.schema.json");
    let mut doc = read_json(&path);
    let lineage = doc["properties"]["lineage"].as_object_mut().unwrap();
    assert_eq!(
        lineage.insert("required".to_owned(), json!(["prior_evidence_refs"])),
        None
    );
    write_json(&path, &doc);
}

#[test]
fn neither_reference_of_a_lineage_is_a_required_item_of_a_or_of_c() {
    use aealp_check::Exchange;
    use aealp_checks::required::required_pointers;
    let schemas = repo().join("schemas");
    for exchange in [Exchange::A, Exchange::C] {
        let required = required_pointers(&schemas, exchange).unwrap();
        assert!(!required.contains("/lineage/prior_evidence_refs"));
        assert!(!required.contains("/lineage/parent_task_ref"));
    }
}

#[test]
fn a_schema_of_c_that_requires_the_prior_evidence_again_refuses_the_example_with_the_parent_task_only(
) {
    // The example is accepted and the schema now refuses it, and the item has no refused example.
    let dir = scratch();
    require_prior_evidence(dir.path());
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: accepted example examples/exchange-c/accepted/handoff-parent-task-only.json is refused: missing /lineage/prior_evidence_refs".to_owned(),
            "D2 fails: no refused example for /lineage/prior_evidence_refs in exchange C".to_owned(),
        ]
    );
}

#[test]
fn a_site_item_that_names_no_required_pointer_fails() {
    let dir = scratch();
    let path = dir.path().join("checks/site-items.json");
    let mut list = read_json(&path);
    list["exchanges"]["B"]
        .as_array_mut()
        .unwrap()
        .push(json!({"item": "B6 method", "pointer": "/methods"}));
    write_json(&path, &list);
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: site item B6 method (/methods) is not required by the exchange B schema"
                .to_owned()
        ]
    );
}

#[test]
fn a_missing_or_invalid_site_list_is_unmeasured() {
    let path = "checks/site-items.json";
    let cases: [Case; 5] = [
        (
            "unmeasured: cannot read checks/site-items.json: ",
            Box::new(|file| fs::remove_file(file).unwrap()),
        ),
        (
            "unmeasured: checks/site-items.json is not valid JSON: ",
            Box::new(|file| fs::write(file, "{").unwrap()),
        ),
        (
            "unmeasured: checks/site-items.json is not a valid list of site items: ",
            Box::new(|file| fs::write(file, "{}").unwrap()),
        ),
        (
            "unmeasured: checks/site-items.json is not a valid list of site items: exchange C has no items",
            Box::new(|file| {
                let mut list = read_json(file);
                list["exchanges"].as_object_mut().unwrap().remove("C");
                write_json(file, &list);
            }),
        ),
        (
            "unmeasured: checks/site-items.json is not a valid list of site items: entry 0 of exchange A: pointer must start with /",
            Box::new(|file| {
                let mut list = read_json(file);
                list["exchanges"]["A"][0]["pointer"] = json!("record_id");
                write_json(file, &list);
            }),
        ),
    ];
    for (line, damage) in cases {
        let dir = scratch();
        damage(&dir.path().join(path));
        let report = run(dir.path());
        let out = text(&report);
        assert_eq!(report.exit_code, 2, "{out}");
        assert_eq!(report.lines.len(), 1, "{out}");
        assert!(report.lines[0].starts_with(line), "{out}");
    }
}

#[test]
fn a_failure_decides_the_exit_code_over_an_unreadable_site_list() {
    let dir = scratch();
    fs::remove_file(dir.path().join("checks/site-items.json")).unwrap();
    remove_example(dir.path(), "exchange-a", "missing-task-id");
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains("D2 fails: no refused example for /task_id in exchange A"),
        "{out}"
    );
    assert!(
        out.contains("unmeasured: cannot read checks/site-items.json: "),
        "{out}"
    );
}

// Every required item has a refused example in which it is removed.

#[test]
fn a_required_item_with_only_an_emptied_example_fails() {
    let dir = scratch();
    remove_example(dir.path(), "exchange-a", "missing-requirements");
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec!["D2 fails: no removed example for /requirements in exchange A".to_owned()],
        "empty-requirements.json names /requirements, so only the removed one is missing"
    );
}

#[test]
fn an_example_whose_expect_file_says_emptied_does_not_count_as_removed() {
    // The refused example really removes the item, and its expect file says so wrongly: that is
    // a failure of its own, and the item has no removed example either.
    let dir = scratch();
    let path = dir
        .path()
        .join("examples/exchange-b/refused/missing-method.expect.json");
    let mut expect = read_json(&path);
    expect["change"] = Value::from("emptied");
    write_json(&path, &expect);
    remove_example(dir.path(), "exchange-b", "empty-method");
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(out.contains("says /method is emptied"), "{out}");
    assert!(
        out.contains("D2 fails: no removed example for /method in exchange B"),
        "{out}"
    );
}

// An expect file that cannot be read leaves the coverage of its exchange unmeasured.

const UNREADABLE: &str = "examples/exchange-a/refused/missing-task-id.expect.json";
const COVERAGE_LINE: &str = "unmeasured: refused-example coverage of the required items of exchange A, because an expect file cannot be read";

/// Makes `path` unreadable by mode 000. A user for whom that does not deny reading, root, cannot
/// run the test.
fn make_unreadable(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    assert!(
        fs::read(path).is_err(),
        "this test needs a user for whom mode 000 denies reading; it cannot run as root"
    );
}

#[test]
fn an_unreadable_expect_file_alone_is_unmeasured() {
    let dir = scratch();
    make_unreadable(&dir.path().join(UNREADABLE));
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 2, "{out}");
    assert!(!out.contains("D2 fails:"), "{out}");
    assert!(!out.contains("no refused example"), "{out}");
    assert!(!out.contains("D2 passes:"), "{out}");
    assert_eq!(report.lines.len(), 2, "{out}");
    assert!(
        report.lines[0].starts_with(&format!("unmeasured: cannot read {UNREADABLE}: ")),
        "{out}"
    );
    assert_eq!(report.lines[1], COVERAGE_LINE, "{out}");
}

#[test]
fn an_unreadable_expect_file_does_not_hide_a_failure() {
    let dir = scratch();
    make_unreadable(&dir.path().join(UNREADABLE));
    drop_required(dir.path(), "exchange-a-task.schema.json", "record_id");
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains(
            "D2 fails: refused example examples/exchange-a/refused/missing-record-id.json is accepted"
        ),
        "{out}"
    );
    assert!(!out.contains("no refused example for /task_id"), "{out}");
    assert!(out.contains(COVERAGE_LINE), "{out}");
    assert!(
        out.contains(&format!("unmeasured: cannot read {UNREADABLE}: ")),
        "{out}"
    );
}

#[test]
fn an_expect_file_that_is_not_text_is_unreadable_too() {
    let dir = scratch();
    fs::write(dir.path().join(UNREADABLE), [0xff, 0xfe, 0x00]).unwrap();
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 2, "{out}");
    assert!(!out.contains("D2 fails:"), "{out}");
    assert!(out.contains(COVERAGE_LINE), "{out}");
}

#[test]
fn an_unreadable_expect_file_leaves_the_other_exchanges_measured() {
    let dir = scratch();
    make_unreadable(&dir.path().join(UNREADABLE));
    remove_example(dir.path(), "exchange-b", "missing-method");
    remove_example(dir.path(), "exchange-b", "empty-method");
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains("D2 fails: no refused example for /method in exchange B"),
        "{out}"
    );
    assert!(!out.contains("in exchange A"), "{out}");
}

#[test]
fn an_expect_file_that_is_not_json_is_still_a_failure_and_not_unmeasured() {
    let dir = scratch();
    fs::write(dir.path().join(UNREADABLE), "{").unwrap();
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains(&format!(
            "D2 fails: expect file {UNREADABLE} is not valid JSON"
        )),
        "{out}"
    );
    assert!(!out.contains("unmeasured:"), "{out}");
}

// A schema keyword that the derivation of the required items does not follow.

fn set_delegated_scope_keyword(dir: &Path, keyword: &str, value: Value) {
    let path = dir.join("schemas/exchange-a-task.schema.json");
    let mut schema = read_json(&path);
    schema["properties"]["delegated_scope"][keyword] = value;
    write_json(&path, &schema);
}

#[test]
fn a_required_item_made_through_a_keyword_that_is_not_followed_is_unmeasured() {
    let cases = [
        ("oneOf", json!([{"required": ["description"]}])),
        ("else", json!({"required": ["description"]})),
        ("anyOf", json!([{"required": ["description"]}])),
        (
            "dependentSchemas",
            json!({"may_change": {"required": ["description"]}}),
        ),
        ("dependentRequired", json!({"may_change": ["description"]})),
        ("not", json!({"not": {"required": ["description"]}})),
    ];
    for (keyword, value) in cases {
        let dir = scratch();
        set_delegated_scope_keyword(dir.path(), keyword, value);
        let report = run(dir.path());
        let out = text(&report);
        assert_eq!(report.exit_code, 2, "{keyword}: {out}");
        // Exchange C takes the schema of A in, and the reason is printed once.
        assert_eq!(
            report.lines,
            vec![format!(
                "unmeasured: schema keyword {keyword} at /delegated_scope carries required and is not followed in the schema of exchange A"
            )],
            "{keyword}"
        );
    }
}

/// Adds `oneOf` with a `required` to the schema `file` at `/task_id`, which the schemas of A and
/// of B both have.
fn add_one_of_at_task_id(dir: &Path, file: &str) {
    let path = dir.join("schemas").join(file);
    let mut schema = read_json(&path);
    schema["properties"]["task_id"]["oneOf"] = json!([{"required": ["x"]}]);
    write_json(&path, &schema);
}

#[test]
fn the_same_keyword_in_the_schemas_of_two_exchanges_is_a_line_for_each() {
    let line = |exchange: char| {
        format!(
            "unmeasured: schema keyword oneOf at /task_id carries required and is not followed in the schema of exchange {exchange}"
        )
    };
    // A and B hold the keyword at the same pointer: one line for each. The schema of C takes in
    // the one of A, so its walk meets the keyword of A, and that is A's line again.
    let dir = scratch();
    add_one_of_at_task_id(dir.path(), "exchange-a-task.schema.json");
    add_one_of_at_task_id(dir.path(), "exchange-b-report.schema.json");
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(report.lines, vec![line('A'), line('B')]);

    // Without the keyword in B, B's line is gone and A's stays: reverting B changes the report.
    let dir = scratch();
    add_one_of_at_task_id(dir.path(), "exchange-a-task.schema.json");
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(report.lines, vec![line('A')]);

    // The same for B alone.
    let dir = scratch();
    add_one_of_at_task_id(dir.path(), "exchange-b-report.schema.json");
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(report.lines, vec![line('B')]);
}

#[test]
fn a_keyword_in_the_identifier_of_a_is_named_for_a_at_each_pointer_of_c_that_refers_to_it() {
    let dir = scratch();
    let path = dir.path().join("schemas/exchange-a-task.schema.json");
    let mut schema = read_json(&path);
    schema["$defs"]["identifier"]["oneOf"] = json!([{"required": ["x"]}]);
    write_json(&path, &schema);
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    let line = |pointer: &str| {
        format!(
            "unmeasured: schema keyword oneOf at {pointer} carries required and is not followed in the schema of exchange A"
        )
    };
    // The four `origin` fields of C are `$ref`s to the identifier of A: the walk of C reaches the
    // keyword at each of them, and the letter is the schema the keyword sits in.
    for field in ["policy_id", "immutable_ref", "task_id", "requirement_id"] {
        let pointer = format!("/requirements/0/origin/{field}");
        assert!(report.lines.contains(&line(&pointer)), "{}", text(&report));
    }
    assert!(
        report.lines.iter().all(|line| line.ends_with("exchange A")),
        "{}",
        text(&report)
    );
}

#[test]
fn the_same_item_made_required_through_allof_fails_for_want_of_an_example() {
    let dir = scratch();
    set_delegated_scope_keyword(dir.path(), "allOf", json!([{"required": ["description"]}]));
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: no refused example for /delegated_scope/description in exchange A"
                .to_owned(),
            "D2 fails: no refused example for /delegated_scope/description in exchange C"
                .to_owned(),
        ]
    );
}

#[test]
fn alternatives_of_anyof_and_the_condition_of_if_are_not_a_problem() {
    let dir = scratch();
    set_delegated_scope_keyword(
        dir.path(),
        "anyOf",
        json!([{"required": ["description"]}, {"required": ["may_change"]}]),
    );
    set_delegated_scope_keyword(dir.path(), "if", json!({"required": ["description"]}));
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn a_keyword_that_is_not_followed_in_one_exchange_leaves_the_others_measured() {
    let dir = scratch();
    set_delegated_scope_keyword(dir.path(), "oneOf", json!([{"required": ["description"]}]));
    remove_example(dir.path(), "exchange-b", "missing-method");
    remove_example(dir.path(), "exchange-b", "empty-method");
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains("D2 fails: no refused example for /method in exchange B"),
        "{out}"
    );
    assert!(
        out.contains("unmeasured: schema keyword oneOf at /delegated_scope carries required and is not followed in the schema of exchange A"),
        "{out}"
    );
}

// A required that a keyword reaches through `$ref` or `$dynamicRef` is the same as an inline one.

/// Adds the definition `name` to the schema of A.
fn add_definition(dir: &Path, name: &str, definition: Value) {
    let path = dir.join("schemas/exchange-a-task.schema.json");
    let mut schema = read_json(&path);
    schema["$defs"][name] = definition;
    write_json(&path, &schema);
}

/// Adds the definition `required_description`, which requires the `description` of
/// `delegated_scope`. `extra` holds more keywords of the definition.
fn add_definition_that_requires_description(dir: &Path, extra: &Value) {
    let mut definition = json!({"required": ["description"]});
    for (key, value) in extra.as_object().unwrap() {
        definition[key] = value.clone();
    }
    add_definition(dir, "required_description", definition);
}

fn to_required_description() -> Value {
    json!({"$ref": "#/$defs/required_description"})
}

#[test]
fn a_required_reached_through_a_ref_below_a_keyword_that_is_not_followed_is_unmeasured() {
    let cases = [
        ("oneOf", json!([to_required_description()])),
        ("anyOf", json!([to_required_description()])),
        ("not", json!({"not": to_required_description()})),
        (
            "dependentSchemas",
            json!({"may_change": to_required_description()}),
        ),
    ];
    for (keyword, value) in cases {
        let dir = scratch();
        add_definition_that_requires_description(dir.path(), &json!({}));
        set_delegated_scope_keyword(dir.path(), keyword, value);
        let report = run(dir.path());
        let out = text(&report);
        assert_eq!(report.exit_code, 2, "{keyword}: {out}");
        assert_eq!(
            report.lines,
            vec![format!(
                "unmeasured: schema keyword {keyword} at /delegated_scope carries required and is not followed in the schema of exchange A"
            )],
            "{keyword}"
        );
    }
}

#[test]
fn a_dynamic_ref_is_unmeasured_whatever_its_target_holds() {
    let dir = scratch();
    add_definition_that_requires_description(
        dir.path(),
        &json!({"$dynamicAnchor": "required_description"}),
    );
    set_delegated_scope_keyword(dir.path(), "$dynamicRef", json!("#required_description"));
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "unmeasured: schema keyword $dynamicRef at /delegated_scope is not followed in the schema of exchange A"
                .to_owned()
        ]
    );

    // A target without a required is no different: the reference is not followed.
    let dir = scratch();
    set_delegated_scope_keyword(dir.path(), "$recursiveRef", json!("#"));
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "unmeasured: schema keyword $recursiveRef at /delegated_scope is not followed in the schema of exchange A"
                .to_owned()
        ]
    );
}

#[test]
fn a_dynamic_ref_below_a_keyword_that_is_not_followed_is_unmeasured() {
    let dir = scratch();
    add_definition_that_requires_description(
        dir.path(),
        &json!({"$dynamicAnchor": "required_description"}),
    );
    set_delegated_scope_keyword(
        dir.path(),
        "oneOf",
        json!([{"$dynamicRef": "#required_description"}]),
    );
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "unmeasured: schema keyword $dynamicRef at /delegated_scope is not followed in the schema of exchange A"
                .to_owned()
        ]
    );
}

#[test]
fn a_ref_below_a_keyword_that_is_not_followed_to_a_target_without_a_required_is_no_problem() {
    // `an_object` has no required and every example satisfies it, so the schema still accepts
    // and refuses what it did.
    let to_object = || json!({"$ref": "#/$defs/an_object"});
    for (keyword, value) in [
        ("oneOf", json!([to_object()])),
        ("anyOf", json!([to_object()])),
        ("not", json!({"not": to_object()})),
        ("dependentSchemas", json!({"may_change": to_object()})),
    ] {
        let dir = scratch();
        add_definition(dir.path(), "an_object", json!({"type": "object"}));
        set_delegated_scope_keyword(dir.path(), keyword, value);
        let report = run(dir.path());
        assert_eq!(report.exit_code, 0, "{keyword}: {}", text(&report));
    }
}

#[test]
fn alternatives_of_anyof_and_the_condition_of_if_stay_so_through_a_ref() {
    let dir = scratch();
    add_definition_that_requires_description(dir.path(), &json!({}));
    set_delegated_scope_keyword(
        dir.path(),
        "anyOf",
        json!([to_required_description(), {"required": ["may_change"]}]),
    );
    set_delegated_scope_keyword(dir.path(), "if", to_required_description());
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn a_ref_in_then_is_followed_where_the_one_below_other_keywords_is_not() {
    let dir = scratch();
    add_definition_that_requires_description(dir.path(), &json!({}));
    set_delegated_scope_keyword(dir.path(), "then", to_required_description());
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: no refused example for /delegated_scope/description in exchange A"
                .to_owned(),
            "D2 fails: no refused example for /delegated_scope/description in exchange C"
                .to_owned(),
        ]
    );
}

#[test]
fn a_loop_of_refs_below_a_keyword_that_is_not_followed_is_unmeasured() {
    let dir = scratch();
    add_definition(dir.path(), "ring", json!({"$ref": "#/$defs/ring"}));
    set_delegated_scope_keyword(dir.path(), "oneOf", json!([{"$ref": "#/$defs/ring"}]));
    let report = run(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    let line = |letter: char| {
        format!(
            "unmeasured: cannot derive the required items of exchange {letter} from its schema: $ref \"#/$defs/ring\" below a keyword at \"/delegated_scope\" leads back to itself"
        )
    };
    assert_eq!(report.lines, vec![line('A'), line('C')]);
}

// A `$ref` that D2 cannot be sure to resolve to the node that the validator reaches is unmeasured.

/// A change to the schema of A.
type Edit = Box<dyn Fn(&mut Value)>;

/// Applies `edit` to the schema of A in a scratch copy.
fn edit_schema_of_a(dir: &Path, edit: impl FnOnce(&mut Value)) {
    let path = dir.join("schemas/exchange-a-task.schema.json");
    let mut schema = read_json(&path);
    edit(&mut schema);
    write_json(&path, &schema);
}

/// The lines of D2 for a cause that is unmeasured in the schema of A, which the schema of C takes
/// in, so that the line is printed for both.
fn cannot_derive(why: &str) -> Vec<String> {
    ['A', 'C']
        .map(|letter| {
            format!(
                "unmeasured: cannot derive the required items of exchange {letter} from its schema: {why}"
            )
        })
        .to_vec()
}

#[test]
fn a_ref_with_a_percent_encoded_fragment_is_unmeasured() {
    let required_description = || json!({"required": ["description"]});
    // Each case: the `$ref`, and what to add to the schema so that the validator reads it as a
    // definition that requires `description` where D2, reading it without decoding, finds one that
    // requires nothing.
    let cases: Vec<(&str, Edit)> = vec![
        (
            "#/$defs/a%41",
            Box::new(move |schema| {
                schema["$defs"]["a%41"] = json!({});
                schema["$defs"]["aA"] = required_description();
            }),
        ),
        (
            "#/$defs/a%7E0b",
            Box::new(move |schema| {
                schema["$defs"]["a%7E0b"] = json!({});
                schema["$defs"]["a~b"] = required_description();
            }),
        ),
        (
            "#/%24defs/x",
            Box::new(move |schema| {
                schema["%24defs"] = json!({"x": {}});
                schema["$defs"]["x"] = required_description();
            }),
        ),
        (
            "#/$defs/a%2Fb",
            Box::new(move |schema| {
                schema["$defs"]["a%2Fb"] = json!({});
                schema["$defs"]["a"] = json!({"b": required_description()});
            }),
        ),
    ];
    for (reference, add_definitions) in cases {
        // Where D2 follows the `$ref`: on the schema itself and in `allOf`. Below a keyword that
        // it does not follow: `oneOf`.
        let positions: [(&str, Value); 3] = [
            ("$ref", json!(reference)),
            ("allOf", json!([{"$ref": reference}])),
            ("oneOf", json!([{"$ref": reference}])),
        ];
        for (keyword, value) in positions {
            let dir = scratch();
            edit_schema_of_a(dir.path(), |schema| {
                add_definitions(schema);
                schema["properties"]["delegated_scope"][keyword] = value;
            });
            let report = run(dir.path());
            let out = text(&report);
            assert_eq!(report.exit_code, 2, "{reference} in {keyword}: {out}");
            assert_eq!(
                report.lines,
                cannot_derive(&format!(
                    "$ref {reference:?} has a percent-encoded fragment, which is not followed"
                )),
                "{reference} in {keyword}"
            );
        }
    }
}

#[test]
fn a_percent_sign_in_a_ref_that_d2_does_not_resolve_is_no_problem() {
    let dir = scratch();
    edit_schema_of_a(dir.path(), |schema| {
        schema["$defs"]["a%41"] = json!({});
        schema["$defs"]["aA"] = json!({});
        schema["$defs"]["unused"] = json!({"$ref": "#/$defs/a%41"});
        schema["properties"]["delegated_scope"]["if"] = json!({"$ref": "#/$defs/a%41"});
    });
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

/// What the validator makes of a `$id` below the root: it rebases the `$ref`s inside it. In each
/// case the schema of A is changed so that the validator reads `#/$defs/y` inside `holder` as the
/// definition that requires `description`, where D2, resolving against the root, finds the one that
/// requires nothing.
fn add_holder_with_id(schema: &mut Value) {
    schema["$defs"]["y"] = json!({});
    schema["$defs"]["holder"] = json!({
        "$id": "urn:inner:holder",
        "$defs": {"y": {"required": ["description"]}, "z": {"oneOf": [{"$ref": "#/$defs/y"}]}},
        "oneOf": [{"$ref": "#/$defs/y"}]
    });
}

#[test]
fn an_id_below_the_root_is_unmeasured() {
    let id = || json!({"$id": "urn:inner:x"});
    let cases: Vec<(&str, &str, Edit)> = vec![
        (
            "the rebased reference of the repro, through a $ref to the holder",
            "/delegated_scope",
            Box::new(|schema| {
                add_holder_with_id(schema);
                schema["properties"]["delegated_scope"]["$ref"] = json!("#/$defs/holder");
            }),
        ),
        (
            "a $ref to a schema on the way to which there is a $id",
            "/delegated_scope",
            Box::new(|schema| {
                add_holder_with_id(schema);
                schema["properties"]["delegated_scope"]["$ref"] = json!("#/$defs/holder/$defs/z");
            }),
        ),
        (
            "a $id on a schema that the walk follows",
            "/delegated_scope/note",
            Box::new(move |schema| {
                schema["properties"]["delegated_scope"]["properties"]["note"] =
                    json!({"$id": "urn:inner:x", "type": "string"});
            }),
        ),
        (
            "a $id below a keyword that is not followed",
            "/delegated_scope",
            Box::new(move |schema| {
                schema["properties"]["delegated_scope"]["oneOf"] = json!([id()]);
            }),
        ),
        (
            "a $id below an if",
            "/delegated_scope",
            Box::new(move |schema| {
                schema["properties"]["delegated_scope"]["if"] = id();
            }),
        ),
        (
            "a $id in a definition that nothing refers to",
            "(root)",
            Box::new(move |schema| {
                schema["$defs"]["unused"] = id();
            }),
        ),
    ];
    for (what, at, change) in cases {
        let dir = scratch();
        edit_schema_of_a(dir.path(), change);
        let report = run(dir.path());
        let out = text(&report);
        assert_eq!(report.exit_code, 2, "{what}: {out}");
        assert_eq!(
            report.lines,
            cannot_derive(&format!(
                "schema keyword $id at {at} below the root is not followed"
            )),
            "{what}"
        );
    }
}

#[test]
fn the_ids_at_the_roots_of_the_schemas_are_not_below_the_root() {
    // The schemas of the repository have a `$id` at the root of each, and the schema of C refers
    // to the one of A by it. Nothing else of them has one.
    let report = run(&repo());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    for file in ["exchange-a-task", "exchange-b-report", "exchange-c-handoff"] {
        let schema = read_json(&repo().join(format!("schemas/{file}.schema.json")));
        assert_eq!(
            count_ids(&schema),
            1,
            "{file} has a $id below its root, or none at its root"
        );
        assert!(schema["$id"].is_string(), "{file}");
    }
}

/// How many times the key `$id` stands in a schema with a string value, at any depth.
fn count_ids(value: &Value) -> usize {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, entry)| {
                usize::from(key == "$id" && entry.is_string()).saturating_add(count_ids(entry))
            })
            .sum(),
        Value::Array(list) => list.iter().map(count_ids).sum(),
        _ => 0,
    }
}

#[test]
fn a_ref_to_an_anchor_is_unmeasured_and_a_ref_by_pointer_ignores_the_anchors() {
    // D2 resolves a `$ref` as a JSON pointer only, so the name of an anchor does not resolve.
    for anchor in ["$anchor", "$dynamicAnchor"] {
        let dir = scratch();
        edit_schema_of_a(dir.path(), |schema| {
            schema["$defs"]["n"] = json!({anchor: "n", "required": ["description"]});
            schema["properties"]["delegated_scope"]["$ref"] = json!("#n");
        });
        let report = run(dir.path());
        assert_eq!(report.exit_code, 2, "{anchor}: {}", text(&report));
        assert_eq!(
            report.lines,
            cannot_derive("$ref \"#n\" does not resolve"),
            "{anchor}"
        );
    }
    // An anchor and a `$schema` below the root change nothing that a pointer reaches.
    let dir = scratch();
    edit_schema_of_a(dir.path(), |schema| {
        schema["$defs"]["y"] = json!({});
        schema["$defs"]["h"] = json!({
            "$anchor": "y",
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "required": ["description"]
        });
        schema["properties"]["delegated_scope"]["$ref"] = json!("#/$defs/y");
    });
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn a_schema_below_the_root_that_makes_the_validator_ignore_a_sibling_of_a_ref_fails() {
    // Under a `$schema` of draft 7 the validator ignores the keywords beside a `$ref`, which D2
    // reads. D2 then derives an item that the validator does not require, and the refused
    // example of that item is accepted: a failure, not a pass.
    let dir = scratch();
    edit_schema_of_a(dir.path(), |schema| {
        schema["$defs"]["an_object"] = json!({"type": "object"});
        let scope = &mut schema["properties"]["delegated_scope"];
        scope["$schema"] = json!("http://json-schema.org/draft-07/schema#");
        scope["$ref"] = json!("#/$defs/an_object");
    });
    let report = run(dir.path());
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{out}");
    assert!(
        out.contains("D2 fails: refused example examples/exchange-a/refused/missing-delegated-scope-may-change.json is accepted, but it lacks /delegated_scope/may_change"),
        "{out}"
    );
}

// A name or text that holds a control character cannot make a line of its own.

/// A name that holds a newline, then a line that D2 prints only on success, a carriage return, an
/// escape, a backslash, a line separator and a paragraph separator.
const NASTY: &str = "x\nD2 passes: A 1 accepted 1 refused\r\u{1b}[2J\\n\u{2028}\u{2029}";
/// What a line prints of [`NASTY`].
const NASTY_SHOWN: &str = "x\\nD2 passes: A 1 accepted 1 refused\\r\\x1b[2J\\\\n\\u{2028}\\u{2029}";

/// Asserts that no line of the report holds a control character, U+2028 or U+2029, and that none
/// begins with a verdict that D2 did not give.
fn assert_lines_are_safe(report: &Report) {
    for line in &report.lines {
        assert!(!line.chars().any(is_control_or_separator), "{line:?}");
    }
    let out = text(report);
    assert!(
        !out.lines().any(|line| line.starts_with("D2 passes:")),
        "{out}"
    );
}

#[test]
fn a_name_in_accepted_with_control_characters_is_printed_escaped() {
    let dir = scratch();
    let accepted = dir.path().join("examples/exchange-a/accepted");
    fs::write(accepted.join(format!("{NASTY}.txt")), "").unwrap();
    // A name that is a valid example, with content that is not JSON.
    fs::write(accepted.join(format!("{NASTY}.json")), "{").unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    let shown = format!("examples/exchange-a/accepted/{NASTY_SHOWN}");
    assert!(
        report
            .lines
            .contains(&format!("D2 fails: unexpected entry {shown}.txt")),
        "{}",
        text(&report)
    );
    assert!(
        report.lines.iter().any(|line| line.starts_with(&format!(
            "D2 fails: accepted example {shown}.json is not valid JSON: "
        ))),
        "{}",
        text(&report)
    );
}

/// What stands around the directories that hold cases is read too: `examples/` holds the directory
/// of each exchange and an exchange directory holds `accepted/`, `refused/` and `changed/`, and
/// each holds nothing else. D2 reads the four exchange directories and `examples/`.
#[test]
fn a_stray_entry_of_examples_or_of_an_exchange_directory_is_an_unexpected_entry() {
    for place in &STRAY_PLACES {
        let dir = scratch();
        let planted = plant_strays(dir.path(), place);
        let report = run(dir.path());
        assert_eq!(report.exit_code, 1, "{place}: {}", text(&report));
        let expected: Vec<String> = planted
            .iter()
            .map(|path| format!("D2 fails: unexpected entry {path}"))
            .collect();
        assert_eq!(report.lines, expected, "{place}");
    }
}

#[test]
fn a_link_with_the_name_of_a_directory_of_an_exchange_is_an_unexpected_entry() {
    let dir = scratch();
    let exchange = dir.path().join("examples/exchange-c");
    fs::rename(exchange.join("changed"), dir.path().join("changed-moved")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("changed-moved"), exchange.join("changed")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec!["D2 fails: unexpected entry examples/exchange-c/changed"]
    );
}

/// The example that `docs/checks.md` gives for a name that holds a newline: a file `a`, a newline and
/// `D2 passes: x.txt` in `accepted/`. The same name that ends in `.json` is an example.
#[test]
fn the_name_that_the_documents_give_as_their_example_is_printed_as_one_line() {
    let dir = scratch();
    let accepted = dir.path().join("examples/exchange-a/accepted");
    fs::write(accepted.join("a\nD2 passes: x.txt"), "").unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec!["D2 fails: unexpected entry examples/exchange-a/accepted/a\\nD2 passes: x.txt"]
    );

    let dir = scratch();
    let accepted = dir.path().join("examples/exchange-a/accepted");
    fs::write(accepted.join("a\nD2 passes: x.json"), "{").unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(report.lines.len(), 1, "{}", text(&report));
    assert!(
        report.lines[0].starts_with(
            "D2 fails: accepted example examples/exchange-a/accepted/a\\nD2 passes: x.json is not valid JSON: "
        ),
        "{}",
        text(&report)
    );
}

#[test]
fn a_name_in_refused_with_control_characters_is_printed_escaped() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-a/refused");
    let shown = format!("examples/exchange-a/refused/{NASTY_SHOWN}");
    // An example with no expect file, an expect file with no example, and an entry that is neither.
    fs::write(refused.join(format!("{NASTY}.json")), "{}").unwrap();
    fs::write(refused.join(format!("other-{NASTY}.expect.json")), "{}").unwrap();
    fs::create_dir(refused.join(format!("dir-{NASTY}"))).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    let lines = &report.lines;
    let other = format!("examples/exchange-a/refused/other-{NASTY_SHOWN}");
    let dir_shown = format!("examples/exchange-a/refused/dir-{NASTY_SHOWN}");
    for expected in [
        format!("D2 fails: refused example {shown}.json has no expect file {shown}.expect.json"),
        format!("D2 fails: expect file {other}.expect.json has no refused example"),
        format!("D2 fails: unexpected entry {dir_shown}"),
    ] {
        assert!(lines.contains(&expected), "{expected}\n{}", text(&report));
    }
}

#[test]
fn an_expect_file_name_and_its_base_with_control_characters_are_printed_escaped() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-a/refused");
    let name = "missing-task-id";
    // The expect file has a name of its own that no example answers to, and names a base that is
    // not an example.
    fs::rename(
        refused.join(format!("{name}.expect.json")),
        refused.join(format!("{NASTY}.expect.json")),
    )
    .unwrap();
    fs::rename(
        refused.join(format!("{name}.json")),
        refused.join(format!("{NASTY}.json")),
    )
    .unwrap();
    let path = refused.join(format!("{NASTY}.expect.json"));
    let mut expect = read_json(&path);
    expect["base"] = json!(format!("task-original.json{NASTY}"));
    write_json(&path, &expect);
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    let shown = format!("examples/exchange-a/refused/{NASTY_SHOWN}");
    let expected = format!(
        "D2 fails: expect file {shown}.expect.json names base task-original.json{NASTY_SHOWN}, which is not an accepted example of exchange A"
    );
    assert!(
        report.lines.contains(&expected),
        "{expected}\n{}",
        text(&report)
    );
}

#[test]
fn text_read_from_a_file_with_control_characters_is_escaped_in_the_line() {
    // The label of an expect file is text, not the name of a file. A backslash in it is the
    // text's own and stays.
    let dir = scratch();
    let path = dir
        .path()
        .join("examples/exchange-a/refused/missing-task-id.expect.json");
    let mut expect = read_json(&path);
    expect["item"] = json!("A2 task\nD2 passes: fake\\d");
    write_json(&path, &expect);
    // The schema no longer requires `task_id`, so the refused example is accepted and the line
    // prints the label.
    drop_required(dir.path(), "exchange-a-task.schema.json", "task_id");
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert!(
        report.lines.contains(
            &"D2 fails: refused example examples/exchange-a/refused/missing-task-id.json is accepted, but it lacks /task_id (A2 task\\nD2 passes: fake\\d)".to_owned()
        ),
        "{}",
        text(&report)
    );
}

#[test]
fn a_repository_whose_own_name_has_control_characters_is_printed_escaped() {
    let outer = tempfile::tempdir().unwrap();
    let shown = |suffix: &str| format!("{}/{NASTY_SHOWN}{suffix}", outer.path().display());

    // Nothing in it: the directories that D2 reads are missing.
    let empty = outer.path().join(NASTY);
    fs::create_dir(&empty).unwrap();
    let report = run(&empty);
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert_eq!(
        report.lines,
        vec![
            format!(
                "unmeasured: cannot read {}/schemas: no such directory",
                shown("")
            ),
            format!(
                "unmeasured: cannot read {}/examples: no such directory",
                shown("")
            ),
        ]
    );

    // A schema file that cannot be read.
    let missing = outer.path().join(format!("{NASTY}-missing"));
    fs::create_dir(&missing).unwrap();
    fill_scratch(&missing);
    fs::remove_file(missing.join("schemas/exchange-b-report.schema.json")).unwrap();
    let report = run(&missing);
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert_eq!(report.lines.len(), 1, "{}", text(&report));
    assert!(
        report.lines[0].starts_with(&format!(
            "unmeasured: cannot read {}/schemas/exchange-b-report.schema.json: ",
            shown("-missing")
        )),
        "{}",
        text(&report)
    );

    // A schema file that has no `$id`, which the derivation of the required items reads.
    let no_id = outer.path().join(format!("{NASTY}-no-id"));
    fs::create_dir(&no_id).unwrap();
    fill_scratch(&no_id);
    let path = no_id.join("schemas/exchange-b-report.schema.json");
    let mut schema = read_json(&path);
    schema.as_object_mut().unwrap().remove("$id");
    write_json(&path, &schema);
    let report = run(&no_id);
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert_eq!(
        report.lines,
        ["A", "B", "C", "ACK"]
            .map(|letter| format!(
                "unmeasured: cannot derive the required items of exchange {letter} from its schema: {}/schemas/exchange-b-report.schema.json has no $id",
                shown("-no-id")
            ))
            .to_vec()
    );
}

// Entries that D2 would otherwise skip without a word.

fn entry_fails(dir: &Path, entry: &str) {
    let report = run(dir);
    let out = text(&report);
    assert_eq!(report.exit_code, 1, "{entry}: {out}");
    assert_eq!(
        report.lines,
        vec![format!("D2 fails: unexpected entry {entry}")],
        "{entry}"
    );
}

#[test]
fn an_entry_of_accepted_that_is_not_a_json_example_fails() {
    let accepted = "examples/exchange-a/accepted";
    let cases: [Case; 7] = [
        (
            "bad.expect.json",
            Box::new(|dir| fs::write(dir.join("bad.expect.json"), "{").unwrap()),
        ),
        (
            "bad.JSON",
            Box::new(|dir| fs::write(dir.join("bad.JSON"), "{").unwrap()),
        ),
        (
            "bad.txt",
            Box::new(|dir| fs::write(dir.join("bad.txt"), "{").unwrap()),
        ),
        (
            ".json",
            Box::new(|dir| fs::write(dir.join(".json"), "{").unwrap()),
        ),
        (
            "sub",
            Box::new(|dir| {
                fs::create_dir(dir.join("sub")).unwrap();
                fs::write(dir.join("sub/bad.json"), "{").unwrap();
            }),
        ),
        (
            "link.json",
            Box::new(|dir| symlink("task-original.json", dir.join("link.json")).unwrap()),
        ),
        (
            "dangling.json",
            Box::new(|dir| symlink("nowhere.json", dir.join("dangling.json")).unwrap()),
        ),
    ];
    for (name, make) in cases {
        let dir = scratch();
        make(&dir.path().join(accepted));
        entry_fails(dir.path(), &format!("{accepted}/{name}"));
    }
}

#[test]
fn an_entry_of_refused_that_is_not_an_example_or_an_expect_file_fails() {
    let refused = "examples/exchange-a/refused";
    let cases: [Case; 8] = [
        (
            "dangling.json",
            Box::new(|dir| symlink("nowhere.json", dir.join("dangling.json")).unwrap()),
        ),
        (
            "link.json",
            Box::new(|dir| symlink("missing-task-id.json", dir.join("link.json")).unwrap()),
        ),
        (
            "link.expect.json",
            Box::new(|dir| {
                symlink("missing-task-id.expect.json", dir.join("link.expect.json")).unwrap();
            }),
        ),
        (
            "dir.json",
            Box::new(|dir| fs::create_dir(dir.join("dir.json")).unwrap()),
        ),
        (
            "dir.expect.json",
            Box::new(|dir| fs::create_dir(dir.join("dir.expect.json")).unwrap()),
        ),
        (
            "other.JSON",
            Box::new(|dir| fs::write(dir.join("other.JSON"), "{}").unwrap()),
        ),
        (
            "notes.txt",
            Box::new(|dir| fs::write(dir.join("notes.txt"), "x").unwrap()),
        ),
        (
            ".expect.json",
            Box::new(|dir| fs::write(dir.join(".expect.json"), "{}").unwrap()),
        ),
    ];
    for (name, make) in cases {
        let dir = scratch();
        make(&dir.path().join(refused));
        entry_fails(dir.path(), &format!("{refused}/{name}"));
    }
}

#[test]
fn every_unexpected_entry_is_listed_in_order() {
    let dir = scratch();
    let accepted = dir.path().join("examples/exchange-b/accepted");
    let refused = dir.path().join("examples/exchange-b/refused");
    fs::write(refused.join("z.txt"), "").unwrap();
    fs::write(accepted.join("b.JSON"), "").unwrap();
    fs::create_dir(refused.join("a")).unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        report.lines,
        vec![
            "D2 fails: unexpected entry examples/exchange-b/accepted/b.JSON".to_owned(),
            "D2 fails: unexpected entry examples/exchange-b/refused/a".to_owned(),
            "D2 fails: unexpected entry examples/exchange-b/refused/z.txt".to_owned(),
        ]
    );
}

#[test]
fn one_more_example_of_an_allowed_name_in_a_scratch_copy_is_not_an_unexpected_entry() {
    // The repository itself has no unexpected entry because it passes (the_repository_passes). A
    // scratch copy with one more regular file of an allowed name passes the entry rule too.
    let dir = scratch();
    let accepted = dir.path().join("examples/exchange-a/accepted");
    fs::copy(
        accepted.join("task-original.json"),
        accepted.join("second.json"),
    )
    .unwrap();
    let report = run(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}
