//! Tests of the interpreter, one keyword at a time, on small schemas and records made for the purpose.
//!
//! Several of these keywords are never reached by the corpus, so these tests are the only ones that run them.

use serde_json::{json, Value};

use super::*;
use crate::format::Format;
use crate::schema::TypeName;

/// What the interpreter found: the pointer of each violation and its finding, in the order found.
type Found = Vec<(String, Finding)>;

#[expect(
    clippy::needless_pass_by_value,
    reason = "the callers build both values in place with `json!`, and a reference would need a binding at each call"
)]
fn judge_many(schemas: Vec<Value>, instance: Value) -> Found {
    let sources: Vec<String> = schemas.iter().map(Value::to_string).collect();
    let texts: Vec<&str> = sources.iter().map(String::as_str).collect();
    let registry = Registry::compile(&texts).expect("the test schemas compile");
    let root = registry.root(0).expect("the first schema is the root");
    validate(&registry, root, &instance)
        .into_iter()
        .map(|violation| (violation.path.pointer(), violation.finding))
        .collect()
}

fn judge(mut schema: Value, instance: Value) -> Found {
    schema["$id"] = json!("urn:test:root");
    judge_many(vec![schema], instance)
}

fn invalid(pointer: &str, reason: Reason) -> (String, Finding) {
    (pointer.to_string(), Finding::Invalid(reason))
}

fn missing(pointer: &str) -> (String, Finding) {
    (pointer.to_string(), Finding::Missing)
}

fn empty(pointer: &str) -> (String, Finding) {
    (pointer.to_string(), Finding::Empty)
}

#[test]
fn an_empty_schema_accepts_everything() {
    for instance in [
        json!(null),
        json!(1),
        json!("a"),
        json!([1]),
        json!({"a": 1}),
    ] {
        assert!(judge(json!({}), instance).is_empty());
    }
}

#[test]
fn type_accepts_a_value_of_that_type_and_names_the_type_it_wanted() {
    let cases = [
        ("null", json!(null), json!("x")),
        ("boolean", json!(true), json!(1)),
        ("object", json!({}), json!([])),
        ("array", json!([]), json!({})),
        ("number", json!(2.5), json!("2.5")),
        ("integer", json!(2), json!(2.5)),
        ("string", json!("x"), json!(null)),
    ];
    for (name, good, bad) in cases {
        let schema = json!({"type": name});
        assert!(judge(schema.clone(), good).is_empty(), "{name}");
        let found = judge(schema, bad);
        assert_eq!(found.len(), 1, "{name}");
        assert_eq!(found[0].0, "");
        let Finding::Invalid(Reason::ExpectedType(wanted)) = &found[0].1 else {
            panic!("{name}: the finding is {:?}", found[0].1);
        };
        assert_eq!(wanted.name(), name);
    }
}

#[test]
fn const_accepts_only_the_one_value() {
    let schema = json!({"const": "0.1"});
    assert!(judge(schema.clone(), json!("0.1")).is_empty());
    let expected = invalid("", Reason::ExpectedValue(json!("0.1")));
    assert_eq!(judge(schema.clone(), json!("0.2")), vec![expected.clone()]);
    assert_eq!(judge(schema, json!(0.1)), vec![expected]);
}

#[test]
fn const_may_be_null_or_false() {
    assert!(judge(json!({"const": null}), json!(null)).is_empty());
    assert_eq!(judge(json!({"const": null}), json!(false)).len(), 1);
    assert!(judge(json!({"const": false}), json!(false)).is_empty());
    assert_eq!(judge(json!({"const": false}), json!(null)).len(), 1);
}

#[test]
fn const_compares_numbers_by_value_and_structures_member_by_member() {
    assert!(judge(json!({"const": 1}), json!(1.0)).is_empty());
    assert!(judge(json!({"const": [1, {"a": 2}]}), json!([1.0, {"a": 2}])).is_empty());
    assert_eq!(judge(json!({"const": [1, 2]}), json!([2, 1])).len(), 1);
    assert_eq!(
        judge(json!({"const": {"a": 1}}), json!({"a": 1, "b": 2})).len(),
        1
    );
    assert_eq!(judge(json!({"const": {"a": 1}}), json!({"b": 1})).len(), 1);
    assert_eq!(
        judge(
            json!({"const": 9_007_199_254_740_993_u64}),
            json!(9_007_199_254_740_992_u64)
        )
        .len(),
        1
    );
}

#[test]
fn enum_accepts_a_listed_value_and_lists_all_of_them_in_order() {
    let schema = json!({"enum": ["owner", "authorized_delegator"]});
    assert!(judge(schema.clone(), json!("owner")).is_empty());
    let found = judge(schema, json!("guest"));
    let expected = Reason::ExpectedOneOf(vec![json!("owner"), json!("authorized_delegator")]);
    assert_eq!(found, vec![invalid("", expected)]);
}

#[test]
fn enum_may_hold_values_of_more_than_one_type() {
    let schema = json!({"enum": [1, "a", null]});
    for good in [json!(1), json!("a"), json!(null)] {
        assert!(judge(schema.clone(), good).is_empty());
    }
    assert_eq!(judge(schema, json!(2)).len(), 1);
}

#[test]
fn min_length_counts_characters_and_not_bytes() {
    let schema = json!({"minLength": 2});
    assert!(judge(schema.clone(), json!("\u{e9}\u{e9}")).is_empty());
    assert!(judge(schema.clone(), json!("ab")).is_empty());
    assert_eq!(
        judge(schema, json!("a")),
        vec![invalid("", Reason::TooShort { minimum: 2 })]
    );
}

#[test]
fn min_length_calls_the_empty_string_empty() {
    assert_eq!(judge(json!({"minLength": 1}), json!("")), vec![empty("")]);
    assert_eq!(judge(json!({"minLength": 3}), json!("")), vec![empty("")]);
}

#[test]
fn min_length_does_not_apply_to_other_types() {
    assert!(judge(json!({"minLength": 5}), json!(12)).is_empty());
    assert!(judge(json!({"minLength": 5}), json!([])).is_empty());
}

#[test]
fn pattern_looks_for_a_match_anywhere_in_the_string() {
    let schema = json!({"pattern": "\\S"});
    assert!(judge(schema.clone(), json!("  x  ")).is_empty());
    let expected = vec![invalid("", Reason::PatternMismatch("\\S".to_string()))];
    assert_eq!(judge(schema.clone(), json!("   ")), expected);
    assert_eq!(judge(schema, json!("\t\n")), expected);
}

#[test]
fn pattern_with_anchors_must_match_the_whole_string() {
    let schema = json!({"pattern": "^\\S+$"});
    assert!(judge(schema.clone(), json!("abc")).is_empty());
    assert_eq!(judge(schema.clone(), json!("a b")).len(), 1);
    assert_eq!(judge(schema.clone(), json!("abc\n")).len(), 1);
    assert_eq!(judge(schema, json!("\u{a0}x")).len(), 1);
}

#[test]
fn pattern_does_not_apply_to_other_types() {
    assert!(judge(json!({"pattern": "^x$"}), json!(5)).is_empty());
    assert!(judge(json!({"pattern": "^x$"}), json!(null)).is_empty());
}

#[test]
fn format_date_time_accepts_a_date_time_and_names_the_format() {
    let schema = json!({"format": "date-time"});
    assert!(judge(schema.clone(), json!("2026-11-19T10:00:00Z")).is_empty());
    assert_eq!(
        judge(schema.clone(), json!("2026-13-45T10:00:00Z")),
        vec![invalid("", Reason::NotValidFormat(Format::DateTime))]
    );
    assert!(judge(schema, json!(20_261_119)).is_empty());
}

#[test]
fn min_items_calls_the_empty_list_empty() {
    assert_eq!(judge(json!({"minItems": 1}), json!([])), vec![empty("")]);
    assert!(judge(json!({"minItems": 1}), json!([0])).is_empty());
}

#[test]
fn min_items_reports_a_short_list_that_is_not_empty() {
    assert_eq!(
        judge(json!({"minItems": 3}), json!([1, 2])),
        vec![invalid("", Reason::TooFewItems { minimum: 3 })]
    );
}

#[test]
fn min_items_does_not_apply_to_other_types() {
    assert!(judge(json!({"minItems": 2}), json!("a")).is_empty());
}

#[test]
fn items_checks_every_entry_and_names_it_by_its_index() {
    let schema = json!({"items": {"type": "string"}});
    assert!(judge(schema.clone(), json!(["a", "b"])).is_empty());
    let found = judge(schema.clone(), json!(["a", 1, "c", null]));
    assert_eq!(
        found,
        vec![
            invalid("/1", Reason::ExpectedType(TypeName::String)),
            invalid("/3", Reason::ExpectedType(TypeName::String)),
        ]
    );
    assert!(judge(schema, json!("not a list")).is_empty());
}

#[test]
fn required_reports_each_absent_member_at_its_own_pointer() {
    let schema = json!({"required": ["a", "b", "c"]});
    assert_eq!(
        judge(schema.clone(), json!({"b": null})),
        vec![missing("/a"), missing("/c")]
    );
    assert!(judge(schema.clone(), json!({"a": 1, "b": 2, "c": 3})).is_empty());
    assert!(judge(schema, json!([1])).is_empty());
}

#[test]
fn required_escapes_a_member_name_in_the_pointer() {
    let found = judge(json!({"required": ["a/b"]}), json!({}));
    assert_eq!(found, vec![missing("/a~1b")]);
}

#[test]
fn properties_checks_the_members_that_are_present_and_only_those() {
    let schema = json!({"properties": {"a": {"type": "string"}, "b": {"type": "string"}}});
    assert!(judge(schema.clone(), json!({})).is_empty());
    assert!(judge(schema.clone(), json!({"c": 1})).is_empty());
    assert_eq!(
        judge(schema.clone(), json!({"a": 1})),
        vec![invalid("/a", Reason::ExpectedType(TypeName::String))]
    );
    assert!(judge(schema, json!("text")).is_empty());
}

#[test]
fn properties_nest_and_the_pointer_follows_the_nesting() {
    let schema =
        json!({"properties": {"a": {"properties": {"b": {"items": {"required": ["c"]}}}}}});
    let found = judge(schema, json!({"a": {"b": [{"c": 1}, {}]}}));
    assert_eq!(found, vec![missing("/a/b/1/c")]);
}

#[test]
fn a_reference_to_a_definition_applies_that_definition() {
    let schema = json!({
        "properties": {"a": {"$ref": "#/$defs/name"}},
        "$defs": {"name": {"type": "string", "minLength": 1}}
    });
    assert!(judge(schema.clone(), json!({"a": "x"})).is_empty());
    assert_eq!(judge(schema.clone(), json!({"a": ""})), vec![empty("/a")]);
    assert_eq!(
        judge(schema, json!({"a": 1})),
        vec![invalid("/a", Reason::ExpectedType(TypeName::String))]
    );
}

#[test]
fn a_reference_keeps_the_keywords_written_beside_it() {
    let schema = json!({
        "properties": {"a": {"$ref": "#/$defs/name", "minLength": 3}},
        "$defs": {"name": {"type": "string"}}
    });
    assert_eq!(
        judge(schema, json!({"a": "ab"})),
        vec![invalid("/a", Reason::TooShort { minimum: 3 })]
    );
}

#[test]
fn a_reference_to_another_document_reads_its_definitions_in_that_document() {
    let root = json!({
        "$id": "urn:test:root",
        "allOf": [{"$ref": "urn:test:other"}],
        "$defs": {"name": {"type": "number"}}
    });
    let other = json!({
        "$id": "urn:test:other",
        "properties": {"a": {"$ref": "#/$defs/name"}},
        "$defs": {"name": {"type": "string"}}
    });
    let found = judge_many(vec![root, other], json!({"a": 5}));
    assert_eq!(
        found,
        vec![invalid("/a", Reason::ExpectedType(TypeName::String))]
    );
}

#[test]
fn all_of_applies_every_branch_and_keeps_every_violation() {
    let schema = json!({"allOf": [{"required": ["a"]}, {"required": ["b"]}, {"type": "object"}]});
    assert_eq!(
        judge(schema.clone(), json!({})),
        vec![missing("/a"), missing("/b")]
    );
    assert!(judge(schema, json!({"a": 1, "b": 2})).is_empty());
}

#[test]
fn any_of_accepts_when_one_branch_accepts() {
    let schema = json!({"anyOf": [{"required": ["a"]}, {"required": ["b"]}]});
    assert!(judge(schema.clone(), json!({"a": 1})).is_empty());
    assert!(judge(schema.clone(), json!({"b": 1})).is_empty());
    assert!(judge(schema, json!({"a": 1, "b": 1})).is_empty());
}

#[test]
fn any_of_that_fails_only_for_absent_members_is_one_missing_item_at_the_value() {
    let schema =
        json!({"properties": {"lineage": {"anyOf": [{"required": ["a"]}, {"required": ["b"]}]}}});
    assert_eq!(
        judge(schema.clone(), json!({"lineage": {}})),
        vec![missing("/lineage")]
    );
    assert_eq!(
        judge(schema, json!({"lineage": {"c": 1}})),
        vec![missing("/lineage")]
    );
}

#[test]
fn any_of_that_fails_for_another_reason_is_no_alternative() {
    let schema = json!({"anyOf": [{"type": "string"}, {"type": "number"}]});
    assert!(judge(schema.clone(), json!(1)).is_empty());
    assert_eq!(
        judge(schema, json!(null)),
        vec![invalid("", Reason::NoAlternativeMatched)]
    );
}

#[test]
fn any_of_with_one_absence_and_one_other_failure_is_no_alternative() {
    let schema = json!({"anyOf": [{"required": ["a"]}, {"properties": {"x": {"type": "string"}}}]});
    assert_eq!(
        judge(schema, json!({"x": 1})),
        vec![invalid("", Reason::NoAlternativeMatched)]
    );
}

#[test]
fn not_refuses_a_value_that_the_inner_schema_accepts() {
    let schema = json!({"not": {"type": "string"}});
    assert!(judge(schema.clone(), json!(1)).is_empty());
    assert_eq!(
        judge(schema, json!("a")),
        vec![invalid("", Reason::ForbiddenValue)]
    );
}

#[test]
fn not_of_the_empty_schema_forbids_a_member_whatever_its_value_and_is_silent_when_it_is_absent() {
    // How the schema of the acknowledgement refuses the members that report execution: the member
    // is listed with a schema that no value satisfies, so the record is refused where it carries one.
    let schema = json!({"properties": {"run_id": {"not": {}}}});
    for value in [
        json!("x"),
        json!(""),
        json!(null),
        json!(0),
        json!([]),
        json!({}),
    ] {
        assert_eq!(
            judge(schema.clone(), json!({"run_id": value})),
            vec![invalid("/run_id", Reason::ForbiddenValue)]
        );
    }
    assert!(judge(schema.clone(), json!({})).is_empty());
    assert!(judge(schema, json!({"other": 1})).is_empty());
}

#[test]
fn if_applies_then_when_the_condition_holds() {
    let schema = json!({
        "if": {"required": ["kind"], "properties": {"kind": {"const": "deterministic"}}},
        "then": {"required": ["control"]}
    });
    assert_eq!(
        judge(schema.clone(), json!({"kind": "deterministic"})),
        vec![missing("/control")]
    );
    assert!(judge(schema, json!({"kind": "deterministic", "control": "c"})).is_empty());
}

#[test]
fn if_leaves_then_alone_when_the_condition_fails() {
    let schema = json!({
        "if": {"required": ["kind"], "properties": {"kind": {"const": "deterministic"}}},
        "then": {"required": ["control"]}
    });
    assert!(judge(schema.clone(), json!({"kind": "narrative"})).is_empty());
    assert!(judge(schema, json!({})).is_empty());
}

#[test]
fn the_violations_of_the_condition_are_not_reported() {
    let schema = json!({"if": {"required": ["a"]}, "then": {"type": "object"}});
    assert!(judge(schema, json!({})).is_empty());
}

#[test]
fn if_without_then_has_no_effect() {
    assert!(judge(json!({"if": {"required": ["a"]}}), json!({"a": 1})).is_empty());
}

#[test]
fn if_with_not_applies_then_when_a_member_is_absent() {
    let schema =
        json!({"if": {"not": {"required": ["followed"]}}, "then": {"required": ["statuses"]}});
    assert_eq!(judge(schema.clone(), json!({})), vec![missing("/statuses")]);
    assert!(judge(schema.clone(), json!({"followed": true})).is_empty());
    assert!(judge(schema, json!({"statuses": []})).is_empty());
}

#[test]
fn the_violations_come_in_the_order_in_which_the_rules_are_applied() {
    let schema = json!({
        "allOf": [{"required": ["z"]}],
        "type": "object",
        "required": ["y"],
        "properties": {"a": {"type": "string"}}
    });
    let found = judge(schema, json!({"a": 1}));
    assert_eq!(
        found,
        vec![
            missing("/z"),
            missing("/y"),
            invalid("/a", Reason::ExpectedType(TypeName::String)),
        ]
    );
}

#[test]
fn a_reference_that_cannot_be_resolved_at_run_time_is_a_violation_and_not_a_crash() {
    let registry =
        Registry::compile(&[r#"{"$id": "urn:test:x", "$defs": {"a": {}}}"#]).expect("it compiles");
    let broken = crate::schema::Reference {
        resource: 0,
        target: "#/$defs/gone".to_string(),
    };
    let schema = Schema {
        reference: Some(broken),
        ..Schema::default()
    };
    let found = validate(&registry, &schema, &json!(1));
    assert_eq!(
        found.len(),
        1,
        "one violation is expected, and {found:?} was found"
    );
    assert_eq!(
        found[0].finding,
        Finding::Invalid(Reason::UnresolvedReference("#/$defs/gone".to_string()))
    );
}
