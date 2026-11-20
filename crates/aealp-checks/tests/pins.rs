//! The value-level constraints of the schemas and the cases that pin them: the list that the
//! program `pins` checks, `checks/constraint-pins.json`, is true, and it stops being true when a
//! case is removed, a class is added or a class is listed wrongly.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use aealp_checks::pins::{
    disagreements, load_cases, read_declared, report, sweep, Declared, Mutation, Row, FILE,
};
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

/// A scratch copy of `schemas/`, `examples/` and the list of classes.
fn scratch() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for part in ["schemas", "examples"] {
        copy_tree(&repo().join(part), &dir.path().join(part));
    }
    fs::create_dir(dir.path().join("checks")).unwrap();
    fs::copy(repo().join(FILE), dir.path().join(FILE)).unwrap();
    dir
}

fn rows() -> &'static Vec<Row> {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| sweep(&repo()).expect("the sweep runs"))
}

fn row<'a>(rows: &'a [Row], id: &str) -> &'a Row {
    rows.iter()
        .find(|row| row.class.id == id)
        .unwrap_or_else(|| panic!("no class {id}"))
}

#[test]
fn the_list_of_classes_is_true() {
    let declared = read_declared(&repo()).unwrap();
    assert_eq!(disagreements(rows(), &declared), Vec::<String>::new());
}

#[test]
fn every_class_of_a_or_c_that_a_case_can_pin_is_pinned() {
    let declared = read_declared(&repo()).unwrap();
    let unpinned: BTreeSet<&str> = declared
        .iter()
        .filter(|(id, says)| !id.starts_with("B:") && says.unpinned.is_some())
        .map(|(id, _)| id.as_str())
        .collect();
    // The schema of C holds three keywords that the schema of A, which it takes in, holds too.
    assert_eq!(
        unpinned,
        BTreeSet::from([
            "C:/properties/requirements/items/type",
            "C:/properties/requirements/type",
            "C:/type",
        ])
    );
    // The classes of exchange B are not pinned: D3 does not read exchange B.
    for (id, says) in &declared {
        if id.starts_with("B:") {
            assert!(says.unpinned.is_some(), "{id}");
        }
    }
}

#[test]
fn the_classes_that_d2_would_not_notice_are_pinned_by_cases_of_d3() {
    let survivors: Vec<&Row> = rows()
        .iter()
        .filter(|row| row.survives_d2 && !row.class.id.starts_with("B:"))
        .collect();
    assert!(survivors.len() >= 50, "{}", survivors.len());
    let unpinned: Vec<&str> = survivors
        .iter()
        .filter(|row| row.pinned_by_d3().is_empty())
        .map(|row| row.class.id.as_str())
        .collect();
    assert_eq!(unpinned.len(), 3, "{unpinned:?}");
}

#[test]
fn the_examples_of_the_task_that_d2_cannot_tell_apart_are_told_apart() {
    // With the pattern of an identifier gone, D2 still passes, as every refused example of it names
    // an item that is missing. A case that holds a blank identifier does not pass.
    let pattern = row(rows(), "A:/$defs/identifier/pattern");
    assert!(pattern.survives_d2);
    assert!(pattern
        .pinned_by_d3()
        .contains(&"examples/exchange-a/changed/record-id-with-a-space.json"));
    // A wrong protocol version and a wrong type are in the same position.
    let version = row(rows(), "A:/properties/protocol_version/const");
    assert!(version.survives_d2);
    assert!(version
        .pinned_by_d3()
        .contains(&"examples/exchange-a/changed/protocol-version-wrong.json"));
    let kind = row(
        rows(),
        "A:/properties/requirements/items/properties/mandatory/type",
    );
    assert!(kind.survives_d2);
    assert_eq!(
        kind.pinned_by_d3(),
        ["examples/exchange-a/changed/mandatory-not-a-boolean.json"]
    );
}

#[test]
fn a_constraint_that_d2_tests_is_one_that_d2_notices() {
    // Without minItems on `requirements`, an emptied list is accepted, and D2 says so.
    let min_items = row(rows(), "A:/properties/requirements/minItems");
    assert!(!min_items.survives_d2);
    assert!(min_items
        .pinned_by_d3()
        .contains(&"examples/exchange-a/refused/empty-requirements.json"));
}

#[test]
fn the_classes_are_the_deletion_of_a_keyword_and_the_removal_of_an_enumeration_value() {
    let rows = rows();
    let deletions = rows
        .iter()
        .filter(|row| row.class.mutation == Mutation::Delete)
        .count();
    let drops = rows.len() - deletions;
    assert!(deletions > 100 && drops >= 10, "{deletions} {drops}");
    for row in rows {
        match &row.class.mutation {
            Mutation::Delete => assert!(
                row.class.id == format!("{}:{}", row.class.schema.letter(), row.class.pointer),
                "{}",
                row.class.id
            ),
            Mutation::DropEnumValue(value) => assert_eq!(
                row.class.id,
                format!(
                    "{}:{} without {value}",
                    row.class.schema.letter(),
                    row.class.pointer
                )
            ),
        }
    }
    // A keyword that is a `$ref` is a class, one for each field that names a definition.
    assert!(rows
        .iter()
        .any(|row| row.class.id == "A:/properties/task_id/$ref"));
}

#[test]
fn a_case_that_is_removed_unpins_its_class_and_the_list_says_so() {
    let dir = scratch();
    let changed = dir.path().join("examples/exchange-a/changed");
    for stem in ["protocol-version-wrong", "protocol-version-a-number"] {
        fs::remove_file(changed.join(format!("{stem}.json"))).unwrap();
        fs::remove_file(changed.join(format!("{stem}.expect.json"))).unwrap();
    }
    let rows = sweep(dir.path()).unwrap();
    let declared = read_declared(dir.path()).unwrap();
    let differences = disagreements(&rows, &declared);
    let class = "A:/properties/protocol_version/const";
    assert!(
        differences
            .iter()
            .any(|line| line.starts_with(&format!("{class}: the list says examples/exchange-a/changed/protocol-version-wrong.json pins it"))),
        "{differences:?}"
    );
    // The same class is pinned by the handoff that holds a wrong version, which the list does not
    // name: the list is still wrong about the two cases that are gone, and about nothing else.
    assert_eq!(differences.len(), 2, "{differences:?}");
}

#[test]
fn a_class_that_nothing_pins_but_the_list_says_is_pinned_is_a_disagreement() {
    let rows = rows();
    let mut declared = read_declared(&repo()).unwrap();
    // A class of B that the list claims a case of A pins.
    declared.insert(
        "B:/$defs/identifier/pattern".to_owned(),
        Declared {
            survives_d2: true,
            pinned_by: Some(vec![
                "examples/exchange-a/changed/task-id-empty.json".to_owned()
            ]),
            unpinned: None,
        },
    );
    let differences = disagreements(rows, &declared);
    assert_eq!(differences.len(), 1, "{differences:?}");
    assert!(differences[0].starts_with("B:/$defs/identifier/pattern: the list says examples/exchange-a/changed/task-id-empty.json pins it"));
}

#[test]
fn a_class_that_a_case_pins_but_the_list_says_is_unpinned_is_a_disagreement() {
    let rows = rows();
    let mut declared = read_declared(&repo()).unwrap();
    declared.insert(
        "A:/$defs/identifier/type".to_owned(),
        Declared {
            survives_d2: true,
            pinned_by: None,
            unpinned: Some("no case".to_owned()),
        },
    );
    let differences = disagreements(rows, &declared);
    assert_eq!(differences.len(), 1, "{differences:?}");
    assert!(
        differences[0].starts_with("A:/$defs/identifier/type: the list says no case pins it, and ")
    );
}

#[test]
fn a_class_that_is_missing_from_the_list_and_one_that_is_not_a_class_are_disagreements() {
    let rows = rows();
    let mut declared = read_declared(&repo()).unwrap();
    declared.remove("A:/properties/protocol_version/const");
    declared.insert(
        "A:/properties/nothing/type".to_owned(),
        Declared {
            survives_d2: true,
            pinned_by: None,
            unpinned: Some("x".to_owned()),
        },
    );
    let differences = disagreements(rows, &declared);
    assert_eq!(
        differences,
        [
            "A:/properties/nothing/type is listed and is not a class of the schemas",
            "A:/properties/protocol_version/const is a class of the schemas and is not listed",
        ]
    );
}

#[test]
fn a_wrong_statement_about_d2_is_a_disagreement() {
    let rows = rows();
    let mut declared = read_declared(&repo()).unwrap();
    declared
        .get_mut("A:/properties/requirements/minItems")
        .unwrap()
        .survives_d2 = true;
    let differences = disagreements(rows, &declared);
    assert_eq!(
        differences,
        ["A:/properties/requirements/minItems: the list says D2 passes with the mutant in place, and it does fail"]
    );
}

#[test]
fn a_keyword_added_to_a_schema_is_a_class_that_the_list_does_not_have() {
    let dir = scratch();
    let path = dir.path().join("schemas/exchange-a-task.schema.json");
    let mut schema: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    schema["$defs"]["identifier"]["maxLength"] = json!(1000);
    schema["properties"]["record_id"]["minLength"] = json!(3);
    fs::write(&path, serde_json::to_string_pretty(&schema).unwrap()).unwrap();
    let rows = sweep(dir.path()).unwrap();
    let declared = read_declared(dir.path()).unwrap();
    // maxLength is not one of the keywords; minLength on a field is.
    assert_eq!(
        disagreements(&rows, &declared),
        ["A:/properties/record_id/minLength is a class of the schemas and is not listed"]
    );
}

#[test]
fn cases_are_read_from_the_three_directories_of_each_exchange() {
    let cases = load_cases(&repo()).unwrap();
    let in_dir = |exchange: &str, dir: &str| {
        cases
            .iter()
            .filter(|case| {
                case.path
                    .starts_with(&format!("examples/exchange-{exchange}/{dir}/"))
            })
            .count()
    };
    assert_eq!(in_dir("a", "accepted"), 2);
    assert_eq!(in_dir("a", "refused"), 35);
    assert_eq!(in_dir("b", "refused"), 28);
    assert_eq!(in_dir("c", "refused"), 40);
    assert!(in_dir("a", "changed") > 30 && in_dir("c", "changed") > 5);
    assert_eq!(in_dir("b", "changed"), 0);
    // A refused case carries the pointer of its expect file, and the others do not.
    let refused = cases
        .iter()
        .find(|case| case.path == "examples/exchange-a/refused/missing-task-id.json")
        .unwrap();
    assert_eq!(refused.expect_pointer.as_deref(), Some("/task_id"));
    assert!(cases
        .iter()
        .filter(|case| case.dir != "refused")
        .all(|case| case.expect_pointer.is_none()));
}

#[test]
fn the_report_names_each_case_with_the_classes_it_pins_and_each_class_that_nothing_pins() {
    let declared = read_declared(&repo()).unwrap();
    let (lines, agrees) = report(rows(), &declared, false);
    assert!(agrees);
    assert!(lines[0].starts_with("pins: "), "{}", lines[0]);
    assert!(
        lines.iter().any(|line| line
            .starts_with("case examples/exchange-a/changed/protocol-version-wrong.json pins ")
            && line.contains("A:/properties/protocol_version/const")),
        "no line for the case of the protocol version"
    );
    assert!(lines
        .iter()
        .any(|line| line.starts_with("unpinned C:/type: Equivalent mutant")));
    assert!(lines.iter().all(|line| !line.starts_with("class ")));
    assert!(lines.iter().all(|line| !line.starts_with("pins differ")));
    let (with_classes, _) = report(rows(), &declared, true);
    assert_eq!(
        with_classes
            .iter()
            .filter(|line| line.starts_with("class "))
            .count(),
        rows().len()
    );
    // A list that is wrong is reported, and the report says that it is not true.
    let mut wrong = declared;
    wrong.remove("C:/type");
    let (lines, agrees) = report(rows(), &wrong, false);
    assert!(!agrees);
    assert!(lines
        .iter()
        .any(|line| line == "pins differ: C:/type is a class of the schemas and is not listed"));
}

#[test]
fn the_program_prints_the_report_and_exits_with_whether_the_list_is_true() {
    let output = Command::new(env!("CARGO_BIN_EXE_pins"))
        .current_dir(repo())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{out}");
    assert!(
        out.lines()
            .nth(1)
            .is_some_and(|line| line.starts_with("pins: ")),
        "{out}"
    );

    let dir = scratch();
    fs::remove_file(
        dir.path()
            .join("examples/exchange-a/changed/protocol-version-wrong.json"),
    )
    .unwrap();
    fs::remove_file(
        dir.path()
            .join("examples/exchange-a/changed/protocol-version-wrong.expect.json"),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pins"))
        .arg("--root")
        .arg(dir.path())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{out}");
    assert!(
        out.contains("pins differ: A:/properties/protocol_version/const: the list says"),
        "{out}"
    );

    // Without the list nothing can be said.
    fs::remove_file(dir.path().join(FILE)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pins"))
        .arg("--root")
        .arg(dir.path())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{out}");
    assert!(out.contains("unmeasured: cannot read "), "{out}");
    let output = Command::new(env!("CARGO_BIN_EXE_pins"))
        .arg("--nope")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
}
