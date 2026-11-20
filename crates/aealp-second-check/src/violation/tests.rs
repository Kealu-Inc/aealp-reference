//! Tests of the paths, the wording of the reasons and the ranking of the findings.

use serde_json::json;

use super::*;

fn path_of(steps: &[Step]) -> Path {
    let mut path = Path::root();
    for step in steps {
        match step {
            Step::Key(key) => path.push_key(key),
            Step::Index(index) => path.push_index(*index),
        }
    }
    path
}

fn key(text: &str) -> Step {
    Step::Key(text.to_string())
}

#[test]
fn the_root_has_an_empty_pointer() {
    assert!(Path::root().is_root());
    assert_eq!(Path::root().pointer(), "");
    assert_eq!(Path::root().normalized_pointer(), "");
}

#[test]
fn a_pointer_names_keys_and_the_real_indexes() {
    let path = path_of(&[key("requirements"), Step::Index(3), key("text")]);
    assert_eq!(path.pointer(), "/requirements/3/text");
}

#[test]
fn a_normalized_pointer_writes_zero_for_each_index() {
    let path = path_of(&[key("requirements"), Step::Index(3), key("text")]);
    assert_eq!(path.normalized_pointer(), "/requirements/0/text");
}

#[test]
fn a_key_that_looks_like_an_index_is_not_normalized() {
    let path = path_of(&[key("members"), key("7")]);
    assert_eq!(path.normalized_pointer(), "/members/7");
}

#[test]
fn tilde_and_slash_are_escaped_in_a_key() {
    let path = path_of(&[key("a/b"), key("c~d")]);
    assert_eq!(path.pointer(), "/a~1b/c~0d");
}

#[test]
fn popping_a_step_returns_to_the_parent() {
    let mut path = path_of(&[key("a"), Step::Index(1)]);
    path.pop();
    assert_eq!(path.pointer(), "/a");
}

#[test]
fn with_key_leaves_the_original_path_alone() {
    let path = path_of(&[key("a")]);
    assert_eq!(path.with_key("b").pointer(), "/a/b");
    assert_eq!(path.pointer(), "/a");
}

#[test]
fn a_path_is_below_another_only_when_it_is_longer_and_starts_with_it() {
    let parent = path_of(&[key("lineage")]);
    let child = path_of(&[key("lineage"), key("prior_evidence_refs")]);
    let sibling = path_of(&[key("lineage_other")]);
    assert!(child.is_below(&parent));
    assert!(!parent.is_below(&child));
    assert!(!parent.is_below(&parent));
    assert!(!sibling.is_below(&parent));
    assert!(child.is_below(&Path::root()));
}

#[test]
fn each_reason_has_the_wording_of_the_specification() {
    let cases = [
        (Reason::ExpectedType(TypeName::Array), "expected array"),
        (
            Reason::ExpectedValue(json!("0.1")),
            "expected the value \"0.1\"",
        ),
        (
            Reason::ExpectedValue(json!(true)),
            "expected the value true",
        ),
        (
            Reason::ExpectedOneOf(vec![json!("met"), json!("not_met")]),
            "expected one of \"met\", \"not_met\"",
        ),
        (
            Reason::PatternMismatch("^\\S+$".to_string()),
            "does not match the pattern ^\\S+$",
        ),
        (
            Reason::NotValidFormat(Format::DateTime),
            "is not a valid date-time",
        ),
    ];
    for (reason, wording) in cases {
        assert_eq!(reason.to_string(), wording);
    }
}

#[test]
fn the_reasons_without_wording_in_the_specification_read_as_sentences() {
    assert_eq!(
        Reason::TooShort { minimum: 3 }.to_string(),
        "is shorter than 3 characters"
    );
    assert_eq!(
        Reason::TooFewItems { minimum: 2 }.to_string(),
        "has fewer than 2 entries"
    );
    assert_eq!(
        Reason::NoAlternativeMatched.to_string(),
        "is not valid under any of the alternatives"
    );
    assert_eq!(
        Reason::ForbiddenValue.to_string(),
        "is a value that the schema forbids"
    );
    assert_eq!(
        Reason::UnresolvedReference("#/$defs/gone".to_string()).to_string(),
        "refers to the schema #/$defs/gone, which does not exist"
    );
}

#[test]
fn a_finding_that_is_missing_outranks_an_empty_one_and_an_empty_one_a_wrong_one() {
    let wrong = Finding::Invalid(Reason::ForbiddenValue);
    assert!(Finding::Missing.precedence() < Finding::Empty.precedence());
    assert!(Finding::Empty.precedence() < wrong.precedence());
}

#[test]
fn among_the_wrong_findings_the_type_outranks_the_pattern_and_the_pattern_the_format() {
    let rank = |reason: Reason| Finding::Invalid(reason).precedence();
    let pattern = rank(Reason::PatternMismatch("x".to_string()));
    assert!(rank(Reason::ExpectedType(TypeName::String)) < pattern);
    assert!(pattern < rank(Reason::NotValidFormat(Format::DateTime)));
}

#[test]
fn a_violation_remembers_where_it_was_found() {
    let path = path_of(&[key("a")]);
    let violation = Violation::invalid(&path, Reason::ForbiddenValue);
    assert_eq!(violation.path, path);
    assert_eq!(violation.finding, Finding::Invalid(Reason::ForbiddenValue));
}
