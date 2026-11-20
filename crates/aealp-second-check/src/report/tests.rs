//! Tests of the choice and the order of the lines that the report prints.

use super::*;
use crate::violation::Reason;

const NAMES: &str = r#"{"exchanges": {"A": [
    {"item": "A1 record ID", "pointer": "/record_id"},
    {"item": "A2 task ID", "pointer": "/task_id"},
    {"item": "A8 lineage", "pointer": "/lineage"},
    {"item": "A8 lineage: prior evidence", "pointer": "/lineage/prior_evidence_refs"},
    {"item": "A6 requirements: text", "pointer": "/requirements/0/text"},
    {"item": "A6 requirements: mandatory", "pointer": "/requirements/0/mandatory"}
]}}"#;

fn names() -> Names {
    Names::from_documents("A", &[NAMES]).expect("the test list is valid")
}

fn path(steps: &[&str]) -> Path {
    let mut path = Path::root();
    for step in steps {
        match step.parse::<usize>() {
            Ok(index) => path.push_index(index),
            Err(_) => path.push_key(step),
        }
    }
    path
}

fn violation(steps: &[&str], finding: Finding) -> Violation {
    Violation::new(&path(steps), finding)
}

fn wrong(reason: Reason) -> Finding {
    Finding::Invalid(reason)
}

fn pattern() -> Reason {
    Reason::PatternMismatch("\\S".to_string())
}

#[test]
fn no_violation_gives_no_line() {
    assert!(lines(Vec::new(), &names()).is_empty());
}

#[test]
fn a_missing_item_is_printed_in_the_form_for_a_missing_item() {
    let found = vec![violation(&["task_id"], Finding::Missing)];
    assert_eq!(lines(found, &names()), vec!["refused: missing A2 task ID"]);
}

#[test]
fn an_empty_item_is_printed_as_missing_with_the_word_empty() {
    let found = vec![violation(&["task_id"], Finding::Empty)];
    assert_eq!(
        lines(found, &names()),
        vec!["refused: missing A2 task ID (empty)"]
    );
}

#[test]
fn a_wrong_item_is_printed_with_its_reason() {
    let found = vec![violation(&["task_id"], wrong(pattern()))];
    assert_eq!(
        lines(found, &names()),
        vec!["refused: invalid A2 task ID: does not match the pattern \\S"]
    );
}

#[test]
fn the_record_is_named_the_record() {
    let found = vec![Violation::invalid(
        &Path::root(),
        Reason::ExpectedType(crate::schema::TypeName::Object),
    )];
    assert_eq!(
        lines(found, &names()),
        vec!["refused: invalid (record): expected object"]
    );
}

#[test]
fn nothing_is_printed_below_an_item_that_is_missing() {
    let found = vec![
        violation(&["lineage"], Finding::Missing),
        violation(&["lineage", "prior_evidence_refs"], Finding::Missing),
    ];
    assert_eq!(lines(found, &names()), vec!["refused: missing A8 lineage"]);
}

#[test]
fn the_order_of_the_violations_does_not_change_what_is_hidden() {
    let found = vec![
        violation(&["lineage", "prior_evidence_refs"], Finding::Missing),
        violation(&["lineage"], Finding::Missing),
    ];
    assert_eq!(lines(found, &names()), vec!["refused: missing A8 lineage"]);
}

#[test]
fn an_item_below_one_that_is_only_wrong_is_still_printed() {
    let found = vec![
        violation(&["lineage"], wrong(Reason::ForbiddenValue)),
        violation(&["lineage", "prior_evidence_refs"], Finding::Missing),
    ];
    assert_eq!(
        lines(found, &names()),
        vec![
            "refused: invalid A8 lineage: is a value that the schema forbids",
            "refused: missing A8 lineage: prior evidence"
        ]
    );
}

#[test]
fn a_sibling_of_a_missing_item_is_printed() {
    let found = vec![
        violation(&["lineage"], Finding::Missing),
        violation(&["task_id"], Finding::Empty),
    ];
    assert_eq!(
        lines(found, &names()),
        vec![
            "refused: missing A8 lineage",
            "refused: missing A2 task ID (empty)"
        ]
    );
}

#[test]
fn one_location_gives_one_line_and_an_empty_item_outranks_a_wrong_one() {
    let found = vec![
        violation(&["task_id"], wrong(pattern())),
        violation(&["task_id"], Finding::Empty),
        violation(&["task_id"], wrong(Reason::TooShort { minimum: 3 })),
    ];
    assert_eq!(
        lines(found, &names()),
        vec!["refused: missing A2 task ID (empty)"]
    );
}

#[test]
fn among_wrong_findings_the_type_outranks_the_pattern() {
    let found = vec![
        violation(&["task_id"], wrong(pattern())),
        violation(
            &["task_id"],
            wrong(Reason::ExpectedType(crate::schema::TypeName::String)),
        ),
    ];
    assert_eq!(
        lines(found, &names()),
        vec!["refused: invalid A2 task ID: expected string"]
    );
}

#[test]
fn the_pattern_outranks_the_format() {
    let found = vec![
        violation(
            &["task_id"],
            wrong(Reason::NotValidFormat(crate::format::Format::DateTime)),
        ),
        violation(&["task_id"], wrong(pattern())),
    ];
    assert_eq!(
        lines(found, &names()),
        vec!["refused: invalid A2 task ID: does not match the pattern \\S"]
    );
}

#[test]
fn of_two_findings_that_rank_the_same_the_later_one_is_printed() {
    let first = Reason::ExpectedOneOf(vec![
        serde_json::json!("original"),
        serde_json::json!("derived"),
    ]);
    let second = Reason::ExpectedOneOf(vec![serde_json::json!("derived")]);
    let found = vec![
        violation(&["task_id"], wrong(first)),
        violation(&["task_id"], wrong(second)),
    ];
    assert_eq!(
        lines(found, &names()),
        vec!["refused: invalid A2 task ID: expected one of \"derived\""]
    );
}

#[test]
fn entries_with_the_same_name_and_the_same_fault_give_a_line_each() {
    let found = vec![
        violation(&["requirements", "0", "text"], wrong(pattern())),
        violation(&["requirements", "1", "text"], wrong(pattern())),
    ];
    assert_eq!(
        lines(found, &names()),
        vec![
            "refused: invalid A6 requirements: text: does not match the pattern \\S",
            "refused: invalid A6 requirements: text: does not match the pattern \\S",
        ]
    );
}

#[test]
fn entries_with_the_same_name_and_different_faults_give_a_line_each() {
    let found = vec![
        violation(&["requirements", "0", "text"], wrong(pattern())),
        violation(&["requirements", "1", "text"], Finding::Missing),
    ];
    assert_eq!(
        lines(found, &names()),
        vec![
            "refused: invalid A6 requirements: text: does not match the pattern \\S",
            "refused: missing A6 requirements: text"
        ]
    );
}

#[test]
fn the_lines_follow_the_order_of_the_pointers_and_not_the_order_of_the_findings() {
    let found = vec![
        violation(&["task_id"], Finding::Missing),
        violation(&["requirements", "0", "text"], Finding::Empty),
        violation(&["record_id"], Finding::Missing),
        violation(&["lineage"], Finding::Missing),
    ];
    assert_eq!(
        lines(found, &names()),
        vec![
            "refused: missing A8 lineage",
            "refused: missing A1 record ID",
            "refused: missing A6 requirements: text (empty)",
            "refused: missing A2 task ID",
        ]
    );
}

#[test]
fn a_pointer_that_no_list_names_is_printed_as_the_pointer() {
    let mut unnamed = Path::root();
    unnamed.push_key("requirements");
    unnamed.push_index(4);
    unnamed.push_key("extra");
    let found = vec![Violation::new(&unnamed, Finding::Missing)];
    assert_eq!(
        lines(found, &names()),
        vec!["refused: missing /requirements/4/extra"]
    );
}
