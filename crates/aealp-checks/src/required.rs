//! The items a schema requires, as JSON pointers.
//!
//! D2 uses this to demand a refused example for every required item, so that deleting one refused
//! example cannot pass silently. The cargo test `tests/corpus.rs` calls the same function.
//!
//! The walk follows `properties`, `items`, `allOf`, `$ref` (local, or by the `$id` of another
//! schema of this repository) and `then`. Every `required` entry it meets is a pointer. A list
//! index is written `0`, so `/requirements/0/text` stands for the text of any requirement.
//!
//! Three kinds of keyword are passed over on purpose:
//!
//! - `if`: its schema is a condition, so a `required` inside it is not a required item. The
//!   `required` inside the `then` that goes with it is.
//! - `anyOf` with two or more branches: its branches are alternatives, so a schema that asks for
//!   one of several items does not require any single one.
//! - `$defs` and `definitions`: a definition applies where a `$ref` reaches it, and the walk
//!   follows the `$ref`.
//!
//! Every other keyword is not followed, and a `required` below it would make an item required that
//! the walk does not list. That is unmeasured, not a pass: when the value of such a keyword
//! carries a `required` at any depth, or is `dependentRequired`, the result is an
//! [`Error::Unfollowed`] that names the keyword and the pointer of the schema it sits in. A
//! `anyOf` with a single branch is not an alternative and counts as such a keyword. Entries of
//! `const`, `enum`, `default` and `examples` are data and are not searched, and a property that is
//! named `required` is not the keyword.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use aealp_check::Exchange;
use serde_json::Value;

/// How deep the walk goes before it gives up. A schema that refers to itself in a loop is
/// unmeasured, not an endless walk.
const MAX_DEPTH: usize = 64;

/// A keyword that the walk does not follow, and a `required` below it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Unfollowed {
    pub keyword: String,
    /// The pointer of the schema the keyword sits in; `""` is the record itself.
    pub pointer: String,
}

impl fmt::Display for Unfollowed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = if self.pointer.is_empty() {
            "(root)"
        } else {
            &self.pointer
        };
        write!(
            f,
            "schema keyword {} at {at} carries required and is not followed",
            self.keyword
        )
    }
}

/// Why the required items of a schema could not be derived.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The schemas were walked, and at least one keyword that the walk does not follow carries a
    /// `required`. The list holds each such keyword once.
    Unfollowed(Vec<Unfollowed>),
    /// The schemas could not be read or walked.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unfollowed(list) => {
                let lines: Vec<String> = list.iter().map(ToString::to_string).collect();
                write!(f, "{}", lines.join("; "))
            }
            Error::Other(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(why: String) -> Self {
        Error::Other(why)
    }
}

/// What a walk has found so far.
#[derive(Default)]
struct Found {
    required: BTreeSet<String>,
    unfollowed: BTreeSet<Unfollowed>,
}

/// The JSON pointers of every item the schema of `exchange` requires, read from the schema files
/// in `schemas`. An error means the schemas could not be read or walked, or that a keyword the
/// walk does not follow carries a `required`.
pub fn required_pointers(schemas: &Path, exchange: Exchange) -> Result<BTreeSet<String>, Error> {
    let mut docs = BTreeMap::new();
    let mut start = None;
    for each in Exchange::ALL {
        let path = schemas.join(each.schema_file());
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let doc: Value = serde_json::from_str(&text)
            .map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?;
        let id = doc
            .get("$id")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{} has no $id", path.display()))?
            .to_owned();
        if each == exchange {
            start = Some(id.clone());
        }
        docs.insert(id, doc);
    }
    let start = start.ok_or_else(|| "the exchange has no schema".to_owned())?;
    required_in(&docs, &start)
}

/// The required pointers of the schema whose `$id` is `start`, among `docs` keyed by `$id`.
fn required_in(docs: &BTreeMap<String, Value>, start: &str) -> Result<BTreeSet<String>, Error> {
    let root = docs
        .get(start)
        .ok_or_else(|| format!("no schema has the $id {start}"))?;
    let mut found = Found::default();
    walk(docs, start, root, "", 0, &mut found)?;
    if found.unfollowed.is_empty() {
        Ok(found.required)
    } else {
        Err(Error::Unfollowed(found.unfollowed.into_iter().collect()))
    }
}

fn walk(
    docs: &BTreeMap<String, Value>,
    id: &str,
    node: &Value,
    prefix: &str,
    depth: usize,
    found: &mut Found,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!(
            "the schema nests deeper than {MAX_DEPTH} levels at {prefix:?}"
        ));
    }
    let Some(object) = node.as_object() else {
        return Ok(());
    };
    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
        let (target_id, fragment) = reference.split_once('#').unwrap_or((reference, ""));
        let target_id = if target_id.is_empty() { id } else { target_id };
        let root = docs
            .get(target_id)
            .ok_or_else(|| format!("$ref {reference:?} names no schema of this repository"))?;
        let target = if fragment.is_empty() {
            root
        } else {
            root.pointer(fragment)
                .ok_or_else(|| format!("$ref {reference:?} does not resolve"))?
        };
        walk(docs, target_id, target, prefix, depth + 1, found)?;
    }
    if let Some(required) = object.get("required").and_then(Value::as_array) {
        for name in required.iter().filter_map(Value::as_str) {
            found.required.insert(format!("{prefix}/{}", escape(name)));
        }
    }
    if let Some(properties) = object.get("properties").and_then(Value::as_object) {
        for (name, child) in properties {
            let at = format!("{prefix}/{}", escape(name));
            walk(docs, id, child, &at, depth + 1, found)?;
        }
    }
    if let Some(items) = object.get("items") {
        walk(docs, id, items, &format!("{prefix}/0"), depth + 1, found)?;
    }
    if let Some(all) = object.get("allOf").and_then(Value::as_array) {
        for part in all {
            walk(docs, id, part, prefix, depth + 1, found)?;
        }
    }
    if let Some(then) = object.get("then") {
        walk(docs, id, then, prefix, depth + 1, found)?;
    }
    for (keyword, value) in object {
        if passed_over(keyword, value) || !carries_required(keyword, value) {
            continue;
        }
        found.unfollowed.insert(Unfollowed {
            keyword: keyword.clone(),
            pointer: prefix.to_owned(),
        });
    }
    Ok(())
}

/// True for a keyword that the walk follows above, or passes over on purpose: `if` is a
/// condition, `anyOf` with two or more branches holds alternatives, and `$defs` and `definitions`
/// apply where a `$ref` reaches them.
fn passed_over(keyword: &str, value: &Value) -> bool {
    match keyword {
        "$ref" | "required" | "properties" | "items" | "allOf" | "then" | "if" | "$defs"
        | "definitions" => true,
        "anyOf" => value.as_array().is_some_and(|branches| branches.len() >= 2),
        _ => false,
    }
}

/// True when the keyword `keyword` with the value `value` makes an item required, or holds a
/// schema that does, at any depth.
fn carries_required(keyword: &str, value: &Value) -> bool {
    match keyword {
        "required" => !value.as_array().is_some_and(Vec::is_empty),
        "dependentRequired" => value.as_object().is_none_or(|map| {
            map.values()
                .any(|names| !names.as_array().is_some_and(Vec::is_empty))
        }),
        // Draft 7 spelling: a list is a `dependentRequired` entry and a schema is a
        // `dependentSchemas` entry.
        "dependencies" => value.as_object().is_none_or(|map| {
            map.values().any(|entry| match entry {
                Value::Array(names) => !names.is_empty(),
                other => schema_carries_required(other),
            })
        }),
        // Data, not schemas.
        "const" | "enum" | "default" | "examples" => false,
        // The keys of these maps are names, not keywords.
        "properties" | "patternProperties" | "dependentSchemas" | "$defs" | "definitions" => value
            .as_object()
            .is_none_or(|map| map.values().any(schema_carries_required)),
        _ => schema_carries_required(value),
    }
}

fn schema_carries_required(node: &Value) -> bool {
    match node {
        Value::Object(map) => map
            .iter()
            .any(|(keyword, value)| carries_required(keyword, value)),
        Value::Array(list) => list.iter().any(schema_carries_required),
        _ => false,
    }
}

fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use super::{required_in, Error, Unfollowed};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;

    fn docs(list: Vec<Value>) -> BTreeMap<String, Value> {
        list.into_iter()
            .map(|doc| (doc["$id"].as_str().unwrap().to_owned(), doc))
            .collect()
    }

    fn pointers(docs: &BTreeMap<String, Value>, start: &str) -> Vec<String> {
        required_in(docs, start).unwrap().into_iter().collect()
    }

    #[test]
    fn required_entries_at_every_depth_are_pointers() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "required": ["x"],
            "properties": {
                "x": {"required": ["y"], "properties": {"y": {"required": ["z"]}}},
                "list": {"items": {"required": ["id"]}}
            }
        })]);
        assert_eq!(
            pointers(&docs, "urn:a"),
            ["/list/0/id", "/x", "/x/y", "/x/y/z"].map(String::from)
        );
    }

    #[test]
    fn local_references_allof_and_then_are_followed() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "allOf": [{"required": ["a"]}, {"$ref": "#/$defs/part"}],
            "if": {"required": ["kind"]},
            "then": {"required": ["control"]},
            "properties": {"p": {"$ref": "#/$defs/part"}},
            "$defs": {"part": {"required": ["b"]}}
        })]);
        assert_eq!(
            pointers(&docs, "urn:a"),
            ["/a", "/b", "/control", "/p/b"].map(String::from)
        );
    }

    #[test]
    fn a_reference_by_id_reaches_another_schema() {
        let docs = docs(vec![
            json!({"$id": "urn:a", "required": ["a"], "properties": {"t": {"required": ["u"]}}}),
            json!({
                "$id": "urn:c",
                "allOf": [{"$ref": "urn:a"}],
                "required": ["c"],
                "properties": {"t": {"required": ["v"]}}
            }),
        ]);
        assert_eq!(
            pointers(&docs, "urn:c"),
            ["/a", "/c", "/t/u", "/t/v"].map(String::from)
        );
        assert_eq!(pointers(&docs, "urn:a"), ["/a", "/t/u"].map(String::from));
    }

    #[test]
    fn the_alternatives_of_anyof_and_the_condition_of_if_are_not_required_items() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "properties": {"l": {"anyOf": [{"required": ["p"]}, {"required": ["q"]}]}},
            "if": {"required": ["d"]}
        })]);
        assert!(pointers(&docs, "urn:a").is_empty());
    }

    #[test]
    fn names_are_escaped_as_pointer_tokens() {
        let docs = docs(vec![json!({"$id": "urn:a", "required": ["a/b", "c~d"]})]);
        assert_eq!(
            pointers(&docs, "urn:a"),
            ["/a~1b", "/c~0d"].map(String::from)
        );
    }

    #[test]
    fn what_cannot_be_walked_is_an_error() {
        let missing = docs(vec![json!({"$id": "urn:a", "$ref": "urn:nowhere"})]);
        assert!(required_in(&missing, "urn:a").is_err());
        let dangling = docs(vec![json!({"$id": "urn:a", "$ref": "#/$defs/none"})]);
        assert!(required_in(&dangling, "urn:a").is_err());
        let looping = docs(vec![json!({
            "$id": "urn:a",
            "$ref": "#/$defs/loop",
            "$defs": {"loop": {"$ref": "#/$defs/loop"}}
        })]);
        assert!(required_in(&looping, "urn:a").is_err());
        assert!(required_in(&looping, "urn:other").is_err());
    }

    /// A schema with an object property `p`, which holds `keyword` with `value`.
    fn with_keyword_at_p(keyword: &str, value: Value) -> BTreeMap<String, Value> {
        docs(vec![json!({
            "$id": "urn:a",
            "properties": {"p": {"properties": {"q": {}}, keyword: value}}
        })])
    }

    fn unfollowed(docs: &BTreeMap<String, Value>) -> Vec<String> {
        match required_in(docs, "urn:a") {
            Err(Error::Unfollowed(list)) => list.iter().map(ToString::to_string).collect(),
            other => panic!("expected an unfollowed keyword, got {other:?}"),
        }
    }

    fn message(keyword: &str, at: &str) -> String {
        format!("schema keyword {keyword} at {at} carries required and is not followed")
    }

    #[test]
    fn a_required_below_a_keyword_that_is_not_followed_is_unmeasured() {
        let cases = [
            ("oneOf", json!([{"required": ["q"]}])),
            ("oneOf", json!([{"required": ["q"]}, {"required": ["r"]}])),
            ("else", json!({"required": ["q"]})),
            ("anyOf", json!([{"required": ["q"]}])),
            ("dependentSchemas", json!({"q": {"required": ["r"]}})),
            ("dependentRequired", json!({"q": ["r"]})),
            ("not", json!({"not": {"required": ["q"]}})),
            ("contains", json!({"required": ["q"]})),
            ("prefixItems", json!([{"required": ["q"]}])),
            ("additionalProperties", json!({"required": ["q"]})),
            ("patternProperties", json!({"^x": {"required": ["q"]}})),
            ("unevaluatedProperties", json!({"required": ["q"]})),
            ("propertyNames", json!({"required": ["q"]})),
            ("dependencies", json!({"q": ["r"]})),
            ("dependencies", json!({"q": {"required": ["r"]}})),
        ];
        for (keyword, value) in cases {
            let docs = with_keyword_at_p(keyword, value.clone());
            assert_eq!(
                unfollowed(&docs),
                [message(keyword, "/p")],
                "{keyword}: {value}"
            );
        }
    }

    #[test]
    fn the_required_may_sit_at_any_depth_below_the_keyword() {
        let docs = with_keyword_at_p(
            "oneOf",
            json!([{"properties": {"x": {"items": {"allOf": [{"required": ["y"]}]}}}}]),
        );
        assert_eq!(unfollowed(&docs), [message("oneOf", "/p")]);
    }

    #[test]
    fn a_keyword_at_the_root_and_in_a_list_item_names_its_pointer() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "dependentRequired": {"x": ["y"]},
            "properties": {"list": {"items": {"else": {"required": ["z"]}}}}
        })]);
        assert_eq!(
            unfollowed(&docs),
            [
                message("dependentRequired", "(root)"),
                message("else", "/list/0")
            ]
        );
    }

    #[test]
    fn every_unfollowed_keyword_is_reported_once() {
        let docs = docs(vec![
            json!({"$id": "urn:a", "allOf": [{"$ref": "urn:b"}, {"$ref": "urn:b"}]}),
            json!({"$id": "urn:b", "oneOf": [{"required": ["x"]}], "not": {"required": ["y"]}}),
        ]);
        let Err(Error::Unfollowed(list)) = required_in(&docs, "urn:a") else {
            panic!("expected unfollowed keywords");
        };
        let expected = ["not", "oneOf"].map(|keyword| Unfollowed {
            keyword: keyword.to_owned(),
            pointer: String::new(),
        });
        assert_eq!(list, expected);
    }

    #[test]
    fn a_required_through_allof_is_followed_where_the_others_are_not() {
        let followed = with_keyword_at_p("allOf", json!([{"required": ["q"]}]));
        assert_eq!(pointers(&followed, "urn:a"), ["/p/q"].map(String::from));
    }

    #[test]
    fn keywords_without_a_required_are_not_a_problem() {
        let cases = [
            ("oneOf", json!([{"type": "object"}, {"type": "null"}])),
            ("else", json!({"type": "object"})),
            ("not", json!({"type": "null"})),
            ("dependentSchemas", json!({"q": {"type": "object"}})),
            ("dependentRequired", json!({})),
            ("dependentRequired", json!({"q": []})),
            ("anyOf", json!([{"type": "object"}])),
            ("anyOf", json!([])),
            ("additionalProperties", json!(false)),
        ];
        for (keyword, value) in cases {
            let docs = with_keyword_at_p(keyword, value.clone());
            assert!(pointers(&docs, "urn:a").is_empty(), "{keyword}: {value}");
        }
    }

    #[test]
    fn two_or_more_alternatives_of_anyof_are_allowed_at_any_depth() {
        let docs = with_keyword_at_p(
            "anyOf",
            json!([
                {"properties": {"x": {"required": ["y"]}}},
                {"required": ["q"]},
            ]),
        );
        assert!(pointers(&docs, "urn:a").is_empty());
    }

    #[test]
    fn a_required_in_the_condition_of_if_is_not_a_required_item_and_one_in_then_is() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "properties": {"p": {
                "if": {"required": ["d"], "properties": {"d": {"required": ["e"]}}},
                "then": {"required": ["t"]}
            }}
        })]);
        assert_eq!(pointers(&docs, "urn:a"), ["/p/t"].map(String::from));
    }

    #[test]
    fn a_required_in_else_is_unmeasured_where_the_one_in_then_is_followed() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "if": {"required": ["d"]},
            "then": {"required": ["t"]},
            "else": {"required": ["e"]}
        })]);
        assert_eq!(unfollowed(&docs), [message("else", "(root)")]);
    }

    #[test]
    fn definitions_apply_where_a_ref_reaches_them() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "$defs": {"unused": {"required": ["never"]}},
            "definitions": {"old": {"required": ["never"]}},
            "required": ["x"]
        })]);
        assert_eq!(pointers(&docs, "urn:a"), ["/x"].map(String::from));
    }

    #[test]
    fn data_and_property_names_are_not_the_keyword() {
        let cases = [
            ("const", json!({"required": ["q"]})),
            ("enum", json!([{"required": ["q"]}])),
            ("default", json!({"required": ["q"]})),
            ("examples", json!([{"required": ["q"]}])),
            (
                "not",
                json!({"properties": {"required": {"type": "string"}}}),
            ),
            ("description", json!("required")),
            ("oneOf", json!([{"properties": {"dependentRequired": {}}}])),
        ];
        for (keyword, value) in cases {
            let docs = with_keyword_at_p(keyword, value.clone());
            assert!(pointers(&docs, "urn:a").is_empty(), "{keyword}: {value}");
        }
    }

    #[test]
    fn an_unfollowed_keyword_does_not_hide_a_hard_error() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "oneOf": [{"required": ["x"]}],
            "$ref": "urn:nowhere"
        })]);
        assert!(matches!(required_in(&docs, "urn:a"), Err(Error::Other(_))));
    }
}
