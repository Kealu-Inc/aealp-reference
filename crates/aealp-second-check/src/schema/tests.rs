//! Tests of the compiler of schemas and of the resolution of references.

use serde_json::{json, Value};

use super::*;
use crate::exchange::SCHEMA_SOURCES;

fn compile_one(schema: Value) -> Result<Registry, SchemaError> {
    let mut schema = schema;
    schema["$id"] = json!("urn:test:one");
    Registry::compile(&[schema.to_string().as_str()])
}

fn error_of(schema: Value) -> String {
    match compile_one(schema) {
        Ok(_) => String::from("the schema compiled"),
        Err(problem) => problem.to_string(),
    }
}

#[test]
fn the_three_built_in_schemas_compile_together() {
    let registry = Registry::compile(&SCHEMA_SOURCES);
    assert!(
        registry.is_ok(),
        "{:?}",
        registry.err().map(|problem| problem.to_string())
    );
}

#[test]
fn every_built_in_schema_has_a_root() {
    let registry = Registry::compile(&SCHEMA_SOURCES).expect("the built-in schemas compile");
    for index in 0..SCHEMA_SOURCES.len() {
        assert!(registry.root(index).is_some(), "schema {index} has no root");
    }
    assert!(registry.root(SCHEMA_SOURCES.len()).is_none());
}

#[test]
fn a_keyword_that_is_not_implemented_is_refused_by_name() {
    assert!(error_of(json!({"maxLength": 3})).contains("the keyword maxLength is not implemented"));
}

#[test]
fn a_keyword_inside_a_property_is_refused_with_its_place() {
    let message = error_of(json!({"properties": {"name": {"minimum": 1}}}));
    assert!(
        message.contains("urn:test:one/properties/name/minimum"),
        "{message}"
    );
}

#[test]
fn the_annotation_keywords_are_accepted() {
    let schema = json!({"$schema": "x", "title": "t", "description": "d", "type": "object"});
    assert!(compile_one(schema).is_ok());
}

#[test]
fn then_without_if_is_refused() {
    assert!(error_of(json!({"then": {"required": ["a"]}})).contains("then"));
}

#[test]
fn if_without_then_is_accepted() {
    assert!(compile_one(json!({"if": {"required": ["a"]}})).is_ok());
}

#[test]
fn a_schema_that_is_not_an_object_is_refused() {
    assert!(error_of(json!({"properties": {"a": true}})).contains("a schema must be a JSON object"));
    assert!(error_of(json!({"items": "string"})).contains("a schema must be a JSON object"));
}

#[test]
fn a_keyword_with_an_argument_of_the_wrong_kind_is_refused() {
    let wrong = [
        (json!({"type": 1}), "type: the argument must be a string"),
        (json!({"type": "text"}), "type: text is not a type name"),
        (
            json!({"required": "a"}),
            "required: the argument must be a list of member names",
        ),
        (
            json!({"required": [1]}),
            "required: the argument must be a string",
        ),
        (
            json!({"enum": []}),
            "enum: the argument must be a list with at least one value",
        ),
        (
            json!({"enum": "a"}),
            "enum: the argument must be a list with at least one value",
        ),
        (
            json!({"allOf": []}),
            "allOf: the argument must be a list with at least one schema",
        ),
        (
            json!({"anyOf": {}}),
            "anyOf: the argument must be a list with at least one schema",
        ),
        (
            json!({"properties": []}),
            "properties: the argument must be an object of schemas",
        ),
        (
            json!({"minLength": -1}),
            "minLength: the argument must be a non-negative integer",
        ),
        (
            json!({"minItems": 1.5}),
            "minItems: the argument must be a non-negative integer",
        ),
        (
            json!({"pattern": 5}),
            "pattern: the argument must be a string",
        ),
        (
            json!({"format": 5}),
            "format: the argument must be a string",
        ),
        (json!({"$ref": 5}), "$ref: the argument must be a string"),
    ];
    for (schema, message) in wrong {
        assert_eq!(
            error_of(schema.clone()),
            format!("urn:test:one/{message}"),
            "{schema}"
        );
    }
}

#[test]
fn a_pattern_that_is_not_a_regular_expression_is_refused() {
    assert!(error_of(json!({"pattern": "("})).contains("not a regular expression"));
}

#[test]
fn a_format_that_is_not_implemented_is_refused() {
    assert!(error_of(json!({"format": "email"})).contains("the format email is not implemented"));
}

#[test]
fn a_reference_that_leads_nowhere_is_refused_when_the_schemas_load() {
    assert!(error_of(json!({"$ref": "#/$defs/gone"})).contains("leads to no schema"));
    assert!(error_of(json!({"$ref": "urn:test:other"})).contains("leads to no schema"));
    assert!(
        error_of(json!({"properties": {"a": {"$ref": "#/properties/a"}}}))
            .contains("leads to no schema")
    );
}

#[test]
fn a_document_without_an_id_is_refused() {
    let problem = Registry::compile(&["{}"]).expect_err("a schema needs an $id");
    assert!(problem.to_string().contains("has no $id"));
}

#[test]
fn a_document_that_is_not_json_is_refused() {
    let problem = Registry::compile(&["{"]).expect_err("the text is not JSON");
    assert!(problem.to_string().contains("is not JSON"));
}

#[test]
fn two_documents_with_one_id_are_refused() {
    let document = json!({"$id": "urn:test:same"}).to_string();
    let problem =
        Registry::compile(&[document.as_str(), document.as_str()]).expect_err("the ids clash");
    assert!(problem.to_string().contains("is used by two schemas"));
}

#[test]
fn a_reference_names_a_whole_document_or_a_definition() {
    let first = json!({"$id": "urn:test:first", "$defs": {"name": {"type": "string"}}}).to_string();
    let second =
        json!({"$id": "urn:test:second", "$defs": {"name": {"type": "number"}}}).to_string();
    let registry =
        Registry::compile(&[first.as_str(), second.as_str()]).expect("both documents compile");
    let reference = |resource: usize, target: &str| Reference {
        resource,
        target: target.to_string(),
    };
    let type_of = |reference: Reference| {
        registry
            .resolve(&reference)
            .map(|schema| schema.type_name)
            .expect("the reference resolves")
    };
    assert_eq!(
        type_of(reference(0, "#/$defs/name")),
        Some(TypeName::String)
    );
    assert_eq!(
        type_of(reference(1, "#/$defs/name")),
        Some(TypeName::Number)
    );
    assert_eq!(
        type_of(reference(0, "urn:test:second#/$defs/name")),
        Some(TypeName::Number)
    );
    assert_eq!(type_of(reference(0, "urn:test:second")), None);
    assert!(registry
        .resolve(&reference(0, "urn:test:missing"))
        .is_none());
    assert!(registry.resolve(&reference(0, "#/$defs/missing")).is_none());
}

#[test]
fn the_children_of_a_schema_are_the_schemas_written_inside_it() {
    // Each child requires a member of its own name, so that the list says which child is which.
    let registry = compile_one(json!({
        "$defs": {"d": {"required": ["defs"]}},
        "allOf": [{"required": ["all-of"]}],
        "anyOf": [{"required": ["any-of-0"]}, {"required": ["any-of-1"]}],
        "not": {"required": ["not"]},
        "if": {"required": ["if"]},
        "then": {"required": ["then"]},
        "properties": {"p": {"required": ["properties"]}},
        "items": {"required": ["items"]}
    }))
    .expect("the schema compiles");
    let root = registry.root(0).expect("the root exists");
    let children: Vec<&str> = root
        .children()
        .iter()
        .map(|child| child.required[0].as_str())
        .collect();
    assert_eq!(
        children,
        [
            "defs",
            "all-of",
            "any-of-0",
            "any-of-1",
            "not",
            "if",
            "then",
            "properties",
            "items"
        ]
    );
}

#[test]
fn each_type_name_matches_values_of_its_own_type() {
    let cases = [
        (TypeName::Null, json!(null), json!(0)),
        (TypeName::Boolean, json!(false), json!("false")),
        (TypeName::Object, json!({}), json!([])),
        (TypeName::Array, json!([]), json!({})),
        (TypeName::Number, json!(1.5), json!("1.5")),
        (TypeName::Integer, json!(3), json!(1.5)),
        (TypeName::String, json!(""), json!(null)),
    ];
    for (type_name, good, bad) in cases {
        assert!(
            type_name.matches(&good),
            "{} should match {good}",
            type_name.name()
        );
        assert!(
            !type_name.matches(&bad),
            "{} should not match {bad}",
            type_name.name()
        );
    }
}

#[test]
fn a_float_with_no_fraction_is_an_integer() {
    assert!(TypeName::Integer.matches(&json!(1.0)));
    assert!(TypeName::Integer.matches(&json!(-7)));
    assert!(!TypeName::Integer.matches(&json!(0.5)));
    assert!(!TypeName::Integer.matches(&json!("1")));
}

#[test]
fn every_type_name_is_found_by_its_own_name() {
    for type_name in TypeName::ALL {
        assert_eq!(TypeName::from_name(type_name.name()), Some(type_name));
    }
    assert_eq!(TypeName::from_name("float"), None);
}
