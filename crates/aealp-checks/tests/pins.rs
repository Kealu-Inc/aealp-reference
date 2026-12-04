//! The value-level constraints of the schemas and the cases that pin them: the list that the
//! program `pins` checks, `checks/constraint-pins.json`, is true, and it stops being true when a
//! case is removed, a class is added or a class is listed wrongly.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;
use std::sync::OnceLock;

use aealp_check::Exchange;
use aealp_checks::d2;
use aealp_checks::pins::{
    disagreements, load_cases, read_declared, report, sweep, Declared, Dir, Mutation, Row, FILE,
};
use serde_json::{json, Value};

mod common;
use common::{copy_tree, fill_scratch, read_json, repo, write_json};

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

/// Whether a class id is one of the schema of exchange B.
fn is_b(id: &str) -> bool {
    id.starts_with("B:")
}

/// Whether a class id is one of the schema of the acknowledgement.
fn is_ack(id: &str) -> bool {
    id.starts_with("ACK:")
}

#[test]
fn every_class_that_a_case_can_pin_is_pinned() {
    let declared = read_declared(&repo()).unwrap();
    let unpinned: BTreeSet<&str> = declared
        .iter()
        .filter(|(_, says)| says.unpinned.is_some())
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
    // The classes of exchange B are pinned by cases that D4 reads.
    for (id, says) in &declared {
        if is_b(id) {
            assert!(says.pinned_by.is_some(), "{id}");
        }
    }
}

#[test]
fn the_classes_that_d2_would_not_notice_are_pinned_by_cases_of_d3() {
    let survivors: Vec<&Row> = rows()
        .iter()
        .filter(|row| row.survives_d2 && !is_b(&row.class.id) && !is_ack(&row.class.id))
        .collect();
    // A floor and not a count: the classes change with the schemas. The sweep that stops reading
    // the schemas gives a number far below it, and the loop below would then pass over nothing.
    assert!(survivors.len() >= 50, "{}", survivors.len());
    let unpinned: Vec<&str> = survivors
        .iter()
        .filter(|row| row.pinned_by_d3().is_empty())
        .map(|row| row.class.id.as_str())
        .collect();
    assert_eq!(unpinned.len(), 3, "{unpinned:?}");
}

#[test]
fn the_classes_of_exchange_b_that_d2_would_not_notice_are_pinned_by_cases_of_d4() {
    // The schema of B is D2's: 52 classes, and 45 of them survive D2, which is what D3 left
    // unpinned.
    let count = |survivors: bool| {
        rows()
            .iter()
            .filter(|row| row.class.id.starts_with("B:") && (!survivors || row.survives_d2))
            .count()
    };
    assert_eq!((count(false), count(true)), (52, 45));
    for row in rows().iter().filter(|row| is_b(&row.class.id)) {
        assert!(
            !row.pinned_by_d4().is_empty(),
            "{} is pinned by no case of exchange B",
            row.class.id
        );
    }
    // No class of A or C is pinned by a case of exchange B: the schemas are not shared.
    for row in rows().iter().filter(|row| !is_b(&row.class.id)) {
        assert!(row.pinned_by_d4().is_empty(), "{}", row.class.id);
    }
}

#[test]
fn the_classes_of_the_acknowledgement_are_all_pinned_by_cases_of_its_own_directories() {
    // The schema of the acknowledgement stands alone: 30 classes, 26 of which D2 would not notice.
    // The cases of D2 are all of its accepted and refused examples, so the four classes that fail D2
    // are those that make the schema stricter, and the others are pinned by changed cases.
    let count = |survivors: bool| {
        rows()
            .iter()
            .filter(|row| is_ack(&row.class.id) && (!survivors || row.survives_d2))
            .count()
    };
    assert_eq!((count(false), count(true)), (30, 26));
    for row in rows().iter().filter(|row| is_ack(&row.class.id)) {
        assert!(
            !row.pinned_by.is_empty(),
            "{} is pinned by no case",
            row.class.id
        );
        // No case of another exchange is pinned by a class of this schema, and the other way round:
        // C takes A in, and nothing takes the acknowledgement in.
        assert!(
            row.pinned_by
                .iter()
                .all(|path| path.starts_with("examples/exchange-ack/")),
            "{}: {:?}",
            row.class.id,
            row.pinned_by
        );
    }
    for row in rows().iter().filter(|row| !is_ack(&row.class.id)) {
        assert!(
            row.pinned_by
                .iter()
                .all(|path| !path.starts_with("examples/exchange-ack/")),
            "{}: {:?}",
            row.class.id,
            row.pinned_by
        );
    }
}

#[test]
fn the_constraints_that_the_acknowledgement_adds_are_pinned_by_these_cases() {
    let pinned = |id: &str, case: &str| {
        let row = row(rows(), id);
        assert!(
            row.pinned_by.iter().any(|path| path == case),
            "{id}: {:?}",
            row.pinned_by
        );
    };
    // The closed set of statuses: the case that holds a status of a report, and the cases that hold
    // each of the three that the acknowledgement takes.
    let status = "ACK:/properties/requirement_acknowledgements/items/properties/status/enum";
    pinned(
        status,
        "examples/exchange-ack/changed/requirement-acknowledgements-status-met.json",
    );
    for value in ["supported", "unsupported", "conflicting"] {
        pinned(
            &format!("{status} without \"{value}\""),
            "examples/exchange-ack/accepted/acknowledgement-all-statuses.json",
        );
    }
    pinned(
        "ACK:/properties/requirement_acknowledgements/minItems",
        "examples/exchange-ack/refused/empty-requirement-acknowledgements.json",
    );
    pinned(
        "ACK:/$defs/timestamp/format",
        "examples/exchange-ack/changed/issued-at-not-a-date-time.json",
    );
    pinned(
        "ACK:/$defs/identifier/minLength",
        "examples/exchange-ack/changed/task-id-empty.json",
    );
    pinned(
        "ACK:/$defs/text/type",
        "examples/exchange-ack/changed/issuer-relationship-not-a-string.json",
    );
}

#[test]
fn the_constraints_that_d3_left_unpinned_in_exchange_b_are_pinned_by_changed_cases() {
    let pinned = |id: &str, case: &str| {
        let row = row(rows(), id);
        assert!(row.survives_d2, "{id}");
        assert!(
            row.pinned_by_d4().contains(&case),
            "{id}: {:?}",
            row.pinned_by_d4()
        );
    };
    // A format of a timestamp, a pattern of an identifier, and the version of the protocol.
    pinned(
        "B:/$defs/timestamp/format",
        "examples/exchange-b/changed/timestamps-started-at-not-a-date-time.json",
    );
    pinned(
        "B:/$defs/timestamp/pattern",
        "examples/exchange-b/changed/timestamps-completed-at-without-a-t.json",
    );
    pinned(
        "B:/$defs/identifier/pattern",
        "examples/exchange-b/changed/record-id-with-a-space.json",
    );
    pinned(
        "B:/properties/protocol_version/const",
        "examples/exchange-b/changed/protocol-version-wrong.json",
    );
    // An enumeration value that no accepted example holds is held by a changed case.
    pinned(
        "B:/properties/requirement_statuses/items/properties/status/enum without \"not_met\"",
        "examples/exchange-b/changed/requirement-statuses-status-not-met.json",
    );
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

/// D2 run on a scratch copy of the repository whose schema of exchange A lacks the keyword at
/// `pointer`: the class `A:<pointer>`, applied to the files that D2 reads.
fn d2_without_the_keyword_of_a(pointer: &str) -> d2::Report {
    let dir = tempfile::tempdir().unwrap();
    fill_scratch(dir.path());
    let file = dir.path().join("schemas").join(Exchange::A.schema_file());
    let mut schema = read_json(&file);
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    schema
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .and_then(|object| object.remove(key))
        .unwrap_or_else(|| panic!("the schema of A has no {pointer}"));
    write_json(&file, &schema);
    d2::run(dir.path())
}

#[test]
fn survives_d2_is_what_a_run_of_d2_on_the_changed_schema_says() {
    // `survives_d2` applies the rule of D2 to the changed schema in memory. For classes of each
    // kind, D2 itself reads the changed schema from a scratch copy and its exit code agrees.
    for (pointer, survives) in [
        ("/$defs/identifier/pattern", true),
        ("/properties/protocol_version/const", true),
        (
            "/properties/requirements/items/properties/mandatory/type",
            true,
        ),
        ("/properties/requirements/minItems", false),
    ] {
        let id = format!("A:{pointer}");
        assert_eq!(row(rows(), &id).survives_d2, survives, "{id}");
        let report = d2_without_the_keyword_of_a(pointer);
        assert_eq!(
            report.exit_code,
            u8::from(!survives),
            "{id}: {:?}",
            report.lines
        );
    }
}

#[test]
fn the_classes_are_the_deletion_of_a_keyword_and_the_removal_of_an_enumeration_value() {
    let rows = rows();
    let deletions = rows
        .iter()
        .filter(|row| row.class.mutation == Mutation::Delete)
        .count();
    let drops = rows.len() - deletions;
    // Floors and not counts, for the reason given at the first of them in this file.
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
        differences.iter().any(|line| line.starts_with(&format!(
            "{class}: the list says examples/exchange-a/changed/protocol-version-wrong.json pins it"
        ))),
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
        [
            "A:/properties/requirements/minItems: the list says D2 passes with the mutant in place, and it does fail"
        ]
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
    assert_eq!(in_dir("a", "accepted"), 3);
    assert_eq!(in_dir("c", "accepted"), 4);
    assert_eq!(in_dir("a", "refused"), 46);
    assert_eq!(in_dir("b", "refused"), 39);
    assert_eq!(in_dir("c", "refused"), 53);
    // Floors, which the changed cases of A and C may grow past: the files that pin a class are
    // added with the keyword that it is about. The counts of the other directories are exact.
    assert!(in_dir("a", "changed") > 30 && in_dir("c", "changed") > 5);
    assert_eq!(in_dir("b", "changed"), 42);
    assert_eq!(in_dir("ack", "accepted"), 4);
    assert_eq!(in_dir("ack", "refused"), 20);
    assert_eq!(in_dir("ack", "changed"), 35);
    // A refused case carries the pointer of its expect file, and the others do not.
    let refused = cases
        .iter()
        .find(|case| case.path == "examples/exchange-a/refused/missing-task-id.json")
        .unwrap();
    assert_eq!(refused.expect_pointer.as_deref(), Some("/task_id"));
    assert!(cases
        .iter()
        .filter(|case| case.dir != Dir::Refused)
        .all(|case| case.expect_pointer.is_none()));
}

#[test]
fn a_case_is_read_once_from_its_own_directory() {
    let cases = load_cases(&repo()).unwrap();
    let paths: BTreeSet<&str> = cases.iter().map(|case| case.path.as_str()).collect();
    assert_eq!(paths.len(), cases.len());
    // The bare-followed report is a changed case of exchange B, as D4 reads it.
    let followed = cases
        .iter()
        .find(|case| case.path == "examples/exchange-b/changed/followed-instead-of-statuses.json")
        .unwrap();
    assert_eq!(followed.exchange, Exchange::B);
    assert_eq!(followed.dir, Dir::Changed);
    // The refused cases carry the pointer of their expect file, and no other case does.
    let refused: Vec<_> = cases
        .iter()
        .filter(|case| case.dir == Dir::Refused)
        .collect();
    assert_eq!(refused.len(), 46 + 39 + 53 + 20);
    assert!(refused.iter().all(|case| case.expect_pointer.is_some()));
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
        .any(|line| line.starts_with("unpinned C:/type: Equivalent:")));
    // A case of exchange B is named too, with the classes that it pins.
    assert!(
        lines.iter().any(|line| line
            .starts_with("case examples/exchange-b/changed/record-id-with-a-space.json pins ")
            && line.contains("B:/$defs/identifier/pattern")),
        "no line for the case of exchange B"
    );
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
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        out.lines().nth(1),
        Some("unmeasured: unknown argument \"--nope\"; the options are --root <dir> and --classes"),
        "{out}"
    );
}

/// Each character that a line of `pins` writes out in a name, and the text that stands for it. The
/// characters after the backslash are ones that a line must not hold as they are. A backslash is
/// written doubled, so that a name that holds the two characters `\n` cannot be read as one that
/// holds a newline.
const WRITTEN_OUT: [(char, &str); 9] = [
    ('\\', "\\\\"),
    ('\n', "\\n"),
    ('\r', "\\r"),
    ('\t', "\\x09"),
    ('\u{1b}', "\\x1b"),
    ('\u{7f}', "\\x7f"),
    ('\u{85}', "\\x85"),
    ('\u{2028}', "\\u{2028}"),
    ('\u{2029}', "\\u{2029}"),
];

/// The same characters in the one line that is not written as the checks write a name: the line for
/// an argument that `pins` does not take quotes it in the debug form of a Rust string. The two
/// forms differ for the tab, ESC, DEL and U+0085, and a backslash is doubled in both.
const QUOTED: [(char, &str); 9] = [
    ('\\', "\\\\"),
    ('\n', "\\n"),
    ('\r', "\\r"),
    ('\t', "\\t"),
    ('\u{1b}', "\\u{1b}"),
    ('\u{7f}', "\\u{7f}"),
    ('\u{85}', "\\u{85}"),
    ('\u{2028}', "\\u{2028}"),
    ('\u{2029}', "\\u{2029}"),
];

/// The lines of the output of `pins` without the date line, and the exit code. The text of each
/// line holds no control character and no line separator.
fn pins_lines(arguments: &[&std::ffi::OsStr]) -> (Option<i32>, Vec<String>) {
    let output = Command::new(env!("CARGO_BIN_EXE_pins"))
        .args(arguments)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    for line in out.lines() {
        assert!(
            !line
                .chars()
                .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}'),
            "{out:?}"
        );
    }
    assert!(
        !out.contains('\u{2028}') && !out.contains('\u{2029}'),
        "{out:?}"
    );
    let lines = out.lines().skip(1).map(str::to_owned).collect();
    (output.status.code(), lines)
}

#[test]
fn a_root_whose_name_holds_a_backslash_control_character_or_line_separator_is_written_out_in_the_unmeasured_line(
) {
    for (c, shown) in WRITTEN_OUT {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(format!("a{c}error: root"));
        fs::create_dir(&root).unwrap();
        let (code, lines) = pins_lines(&["--root".as_ref(), root.as_os_str()]);
        assert_eq!(code, Some(2), "{c:?}: {lines:?}");
        assert_eq!(lines.len(), 1, "{c:?}: {lines:?}");
        assert!(
            lines[0].starts_with("unmeasured: cannot read "),
            "{c:?}: {lines:?}"
        );
        assert!(
            lines[0].contains(&format!("a{shown}error: root/schemas")),
            "{c:?}: {lines:?}"
        );
    }
}

#[test]
fn a_root_named_with_a_backslash_and_one_named_with_a_newline_print_different_lines() {
    let base = tempfile::tempdir().unwrap();
    let backslash = base.path().join("a\\nb");
    let newline = base.path().join("a\nb");
    fs::create_dir(&backslash).unwrap();
    fs::create_dir(&newline).unwrap();
    let (code, with_backslash) = pins_lines(&["--root".as_ref(), backslash.as_os_str()]);
    assert_eq!(code, Some(2), "{with_backslash:?}");
    let (code, with_newline) = pins_lines(&["--root".as_ref(), newline.as_os_str()]);
    assert_eq!(code, Some(2), "{with_newline:?}");
    assert_ne!(with_backslash, with_newline);
    assert_eq!(with_backslash.len(), 1, "{with_backslash:?}");
    assert_eq!(with_newline.len(), 1, "{with_newline:?}");
    assert!(
        with_backslash[0].contains("/a\\\\nb/schemas/"),
        "{with_backslash:?}"
    );
    assert!(
        with_newline[0].contains("/a\\nb/schemas/"),
        "{with_newline:?}"
    );
}

/// The line for a case in the report of `pins` on a scratch repository whose `accepted/` of exchange
/// A holds a copy of `task-original.json` named `name`, which begins with `e`: the one line for
/// that case.
fn case_line_of_a_copy_named(name: &str) -> String {
    let dir = scratch();
    let accepted = dir.path().join("examples/exchange-a/accepted");
    fs::copy(accepted.join("task-original.json"), accepted.join(name)).unwrap();
    let (code, lines) = pins_lines(&["--root".as_ref(), dir.path().as_os_str()]);
    assert_eq!(code, Some(0), "{name:?}: {lines:?}");
    let own: Vec<String> = lines
        .into_iter()
        .filter(|line| line.starts_with("case examples/exchange-a/accepted/e"))
        .collect();
    assert_eq!(own.len(), 1, "{name:?}: {own:?}");
    own.into_iter().next().unwrap()
}

/// The last sentence of the paragraph on the lines of the report in `docs/checker.md`: the line for
/// a case leaves a backslash as it is, so a case file named `e`, a backslash, `n` and `f.json` and
/// one named `e`, a newline and `f.json` print the same line.
#[test]
fn a_case_file_named_with_a_backslash_and_one_named_with_a_newline_print_the_same_case_line() {
    let with_backslash = case_line_of_a_copy_named("e\\nf.json");
    let with_newline = case_line_of_a_copy_named("e\nf.json");
    assert_eq!(with_backslash, with_newline);
    // The backslash is written once, as it stands in the name, and not doubled.
    assert!(
        with_backslash.starts_with("case examples/exchange-a/accepted/e\\nf.json pins "),
        "{with_backslash}"
    );
}

#[test]
fn a_corpus_file_whose_name_holds_a_backslash_control_character_or_line_separator_is_written_out_in_the_unmeasured_line(
) {
    for (c, shown) in WRITTEN_OUT {
        let dir = scratch();
        fs::write(
            dir.path().join(format!(
                "examples/exchange-a/refused/zz{c}error: forged.json"
            )),
            "{",
        )
        .unwrap();
        let (code, lines) = pins_lines(&["--root".as_ref(), dir.path().as_os_str()]);
        assert_eq!(code, Some(2), "{c:?}: {lines:?}");
        assert_eq!(lines.len(), 1, "{c:?}: {lines:?}");
        assert!(
            lines[0].starts_with("unmeasured: ")
                && lines[0].contains(&format!("zz{shown}error: forged.json is not valid JSON: ")),
            "{c:?}: {lines:?}"
        );
    }
}

#[test]
fn an_argument_with_a_backslash_control_character_or_line_separator_is_quoted_in_the_form_the_documents_give(
) {
    for (c, shown) in QUOTED {
        let argument = format!("--x{c}error: forged");
        let (code, lines) = pins_lines(&[argument.as_ref()]);
        assert_eq!(code, Some(2), "{c:?}");
        assert_eq!(
            lines,
            [format!(
                "unmeasured: unknown argument \"--x{shown}error: forged\"; the options are --root <dir> and --classes"
            )],
            "{c:?}"
        );
    }
}
