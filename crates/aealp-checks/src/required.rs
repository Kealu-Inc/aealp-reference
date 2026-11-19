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
//!
//! The search below a keyword that is not followed resolves every `$ref` it meets, by the same
//! rules as the walk, and the subtree counts as carrying a `required` when the target of a `$ref`
//! does. A `$ref` below `if` or below an `anyOf` of two or more branches is not resolved: nothing
//! below those keywords is read. A `$ref` that cannot be resolved, that leads back to a `$ref`
//! being resolved, or that stands more than [`MAX_DEPTH`] references deep is an [`Error::Other`].
//!
//! `$dynamicRef` and `$recursiveRef` are not resolved at all, as the target of a dynamic reference
//! depends on how the schema is reached. One that stands anywhere that the walk or a search reads,
//! the positions passed over above included, is an [`Error::Unfollowed`] that names the keyword
//! and the pointer of the schema it sits in, whatever its target holds.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use aealp_check::Exchange;
use serde_json::Value;

/// How deep the walk goes before it gives up. A schema that refers to itself in a loop is
/// unmeasured, not an endless walk. A search below a keyword that is not followed counts the
/// `$ref`s it has open against the same limit.
const MAX_DEPTH: usize = 64;

/// The keywords that refer to another schema and that the walk does not resolve.
const REFERENCES_NOT_FOLLOWED: [&str; 2] = ["$dynamicRef", "$recursiveRef"];

/// A keyword that the walk does not follow: either one with a `required` below it, or a reference
/// that it does not resolve.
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
        if REFERENCES_NOT_FOLLOWED.contains(&self.keyword.as_str()) {
            write!(f, "schema keyword {} at {at} is not followed", self.keyword)
        } else {
            write!(
                f,
                "schema keyword {} at {at} carries required and is not followed",
                self.keyword
            )
        }
    }
}

/// Why the required items of a schema could not be derived.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The schemas were walked, and at least one keyword that the walk does not follow carries a
    /// `required`, or is a `$dynamicRef` or `$recursiveRef`. The list holds each such keyword
    /// once.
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
        let (target_id, target) = resolve(docs, id, reference)?;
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
        let how = reading(keyword, value);
        if how == Reading::Followed {
            continue;
        }
        // Below a keyword that is passed over, only a reference that is not resolved matters.
        let read = how == Reading::Unfollowed;
        let mut search = Search::new(docs, prefix, read);
        search.keyword(id, keyword, value)?;
        if read && search.required {
            found.unfollowed.insert(Unfollowed {
                keyword: keyword.clone(),
                pointer: prefix.to_owned(),
            });
        }
        for reference in search.dynamic {
            found.unfollowed.insert(Unfollowed {
                keyword: reference.to_owned(),
                pointer: prefix.to_owned(),
            });
        }
    }
    Ok(())
}

/// The target of `reference`, written in the schema whose `$id` is `id`: the `$id` of the schema
/// that holds it and the schema node. A reference names a schema of this repository by its `$id`,
/// or `#` and a JSON pointer in the schema it is written in, or both.
fn resolve<'a>(
    docs: &'a BTreeMap<String, Value>,
    id: &str,
    reference: &str,
) -> Result<(&'a str, &'a Value), String> {
    let (target_id, fragment) = reference.split_once('#').unwrap_or((reference, ""));
    let target_id = if target_id.is_empty() { id } else { target_id };
    let (key, root) = docs
        .get_key_value(target_id)
        .ok_or_else(|| format!("$ref {reference:?} names no schema of this repository"))?;
    let target = if fragment.is_empty() {
        root
    } else {
        root.pointer(fragment)
            .ok_or_else(|| format!("$ref {reference:?} does not resolve"))?
    };
    Ok((key.as_str(), target))
}

/// What the walk does with a keyword of a schema.
#[derive(PartialEq)]
enum Reading {
    /// The walk follows it above: `$ref`, `required`, `properties`, `items`, `allOf` and `then`.
    Followed,
    /// It is passed over on purpose: `if` is a condition, `anyOf` with two or more branches holds
    /// alternatives, and `$defs` and `definitions` apply where a `$ref` reaches them. Nothing
    /// below it makes an item required, so no `$ref` below it is resolved.
    PassedOver,
    /// It is not followed, and a `required` below it, through a `$ref` or not, is unmeasured.
    Unfollowed,
}

fn reading(keyword: &str, value: &Value) -> Reading {
    match keyword {
        "$ref" | "required" | "properties" | "items" | "allOf" | "then" => Reading::Followed,
        "if" | "$defs" | "definitions" => Reading::PassedOver,
        "anyOf" if value.as_array().is_some_and(|branches| branches.len() >= 2) => {
            Reading::PassedOver
        }
        _ => Reading::Unfollowed,
    }
}

/// A search of the subtree below one keyword of a schema, for a `required` and for a reference
/// that the walk does not resolve. It does not stop at the first: a keyword can carry both.
struct Search<'a> {
    docs: &'a BTreeMap<String, Value>,
    /// The pointer of the schema the keyword sits in, for messages.
    prefix: &'a str,
    /// Whether a `$ref` is resolved and its target searched too.
    follow_refs: bool,
    /// The targets of the `$ref`s being resolved, the innermost last.
    open: Vec<&'a Value>,
    /// A `required` is there, or is reached through a `$ref`.
    required: bool,
    /// The `$dynamicRef` or `$recursiveRef` that is there, or is reached through a `$ref`.
    dynamic: BTreeSet<&'static str>,
}

impl<'a> Search<'a> {
    fn new(docs: &'a BTreeMap<String, Value>, prefix: &'a str, follow_refs: bool) -> Self {
        Search {
            docs,
            prefix,
            follow_refs,
            open: Vec::new(),
            required: false,
            dynamic: BTreeSet::new(),
        }
    }

    /// Searches the keyword `keyword` with the value `value`, written in the schema whose `$id` is
    /// `id`.
    fn keyword(&mut self, id: &str, keyword: &str, value: &Value) -> Result<(), String> {
        match keyword {
            "required" => {
                self.required |= !value.as_array().is_some_and(Vec::is_empty);
            }
            "dependentRequired" => {
                self.required |= value.as_object().is_none_or(|map| {
                    map.values()
                        .any(|names| !names.as_array().is_some_and(Vec::is_empty))
                });
            }
            // Draft 7 spelling: a list is a `dependentRequired` entry and a schema is a
            // `dependentSchemas` entry.
            "dependencies" => match value.as_object() {
                None => self.required = true,
                Some(map) => {
                    for entry in map.values() {
                        match entry {
                            Value::Array(names) => self.required |= !names.is_empty(),
                            other => self.schema(id, other)?,
                        }
                    }
                }
            },
            // Data, not schemas.
            "const" | "enum" | "default" | "examples" => {}
            // The keys of these maps are names, not keywords.
            "properties" | "patternProperties" | "dependentSchemas" | "$defs" | "definitions" => {
                match value.as_object() {
                    None => self.required = true,
                    Some(map) => {
                        for entry in map.values() {
                            self.schema(id, entry)?;
                        }
                    }
                }
            }
            "$ref" => {
                if let (true, Some(reference)) = (self.follow_refs, value.as_str()) {
                    self.reference(id, reference)?;
                }
            }
            _ => {
                if let Some(name) = REFERENCES_NOT_FOLLOWED
                    .iter()
                    .find(|name| **name == keyword)
                {
                    self.dynamic.insert(name);
                } else {
                    self.schema(id, value)?;
                }
            }
        }
        Ok(())
    }

    fn schema(&mut self, id: &str, node: &Value) -> Result<(), String> {
        match node {
            Value::Object(map) => {
                for (keyword, value) in map {
                    self.keyword(id, keyword, value)?;
                }
            }
            Value::Array(list) => {
                for entry in list {
                    self.schema(id, entry)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Searches the target of `reference`. A target that is already being searched is a loop, and a
    /// chain of more than [`MAX_DEPTH`] references is too deep: both are errors, not a pass.
    fn reference(&mut self, id: &str, reference: &str) -> Result<(), String> {
        let (target_id, target) = resolve(self.docs, id, reference)?;
        if self.open.iter().any(|open| std::ptr::eq(*open, target)) {
            return Err(format!(
                "$ref {reference:?} below a keyword at {:?} leads back to itself",
                self.prefix
            ));
        }
        if self.open.len() >= MAX_DEPTH {
            return Err(format!(
                "the schema nests deeper than {MAX_DEPTH} levels at {:?}",
                self.prefix
            ));
        }
        self.open.push(target);
        let result = self.schema(target_id, target);
        self.open.pop();
        result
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

    /// A schema with an object property `p` that holds `keyword` with `value`, and the definitions
    /// `needs` (requires `q`), `hop` (refers to `needs`) and `plain` (requires nothing).
    fn with_defs(keyword: &str, value: Value) -> BTreeMap<String, Value> {
        docs(vec![json!({
            "$id": "urn:a",
            "properties": {"p": {"properties": {"q": {}}, keyword: value}},
            "$defs": {
                "needs": {"required": ["q"]},
                "hop": {"$ref": "#/$defs/needs"},
                "plain": {"type": "string", "minLength": 1}
            }
        })])
    }

    fn reference(to: &str) -> Value {
        json!({"$ref": to})
    }

    #[test]
    fn a_required_reached_through_a_ref_below_a_keyword_that_is_not_followed_is_unmeasured() {
        let needs = || reference("#/$defs/needs");
        let cases = [
            ("oneOf", json!([needs()])),
            ("oneOf", json!([{"type": "null"}, needs()])),
            ("anyOf", json!([needs()])),
            ("not", json!({"not": needs()})),
            ("dependentSchemas", json!({"q": needs()})),
            ("dependencies", json!({"q": needs()})),
            ("else", needs()),
            ("contains", needs()),
            ("prefixItems", json!([needs()])),
            ("additionalProperties", needs()),
            ("patternProperties", json!({"^x": needs()})),
            ("oneOf", json!([reference("#/$defs/hop")])),
            (
                "oneOf",
                json!([{"properties": {"x": {"items": {"allOf": [needs()]}}}}]),
            ),
        ];
        for (keyword, value) in cases {
            let docs = with_defs(keyword, value.clone());
            assert_eq!(
                unfollowed(&docs),
                [message(keyword, "/p")],
                "{keyword}: {value}"
            );
        }
    }

    #[test]
    fn a_ref_below_a_keyword_that_is_not_followed_is_resolved_in_the_schema_that_holds_it() {
        let docs = docs(vec![
            json!({
                "$id": "urn:a",
                "oneOf": [{"$ref": "urn:b"}],
                "not": {"$ref": "urn:b#/$defs/part"},
                "else": {"$ref": "urn:b#/$defs/plain"}
            }),
            json!({
                "$id": "urn:b",
                "$ref": "#/$defs/part",
                "$defs": {"part": {"required": ["x"]}, "plain": {"type": "string"}}
            }),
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
    fn a_ref_below_a_keyword_that_is_not_followed_to_a_target_without_a_required_is_no_problem() {
        let plain = || reference("#/$defs/plain");
        let cases = [
            ("oneOf", json!([plain()])),
            ("oneOf", json!([plain(), plain()])),
            ("anyOf", json!([plain()])),
            ("not", json!({"not": plain()})),
            ("dependentSchemas", json!({"q": plain()})),
            ("else", plain()),
            ("additionalProperties", plain()),
            ("oneOf", json!([{"allOf": [plain(), plain()]}])),
        ];
        for (keyword, value) in cases {
            let docs = with_defs(keyword, value.clone());
            assert!(pointers(&docs, "urn:a").is_empty(), "{keyword}: {value}");
        }
    }

    #[test]
    fn a_ref_to_a_required_is_still_no_problem_where_the_walk_passes_the_keyword_over() {
        let needs = || reference("#/$defs/needs");
        let cases = [
            ("anyOf", json!([needs(), needs()])),
            ("anyOf", json!([needs(), {"type": "null"}])),
            ("if", needs()),
        ];
        for (keyword, value) in cases {
            let docs = with_defs(keyword, value.clone());
            assert!(pointers(&docs, "urn:a").is_empty(), "{keyword}: {value}");
        }
    }

    #[test]
    fn a_ref_below_the_condition_of_if_is_not_resolved_and_one_in_then_is_followed() {
        let docs = with_defs("if", reference("#/$defs/none"));
        assert!(pointers(&docs, "urn:a").is_empty());
        let docs = with_defs("anyOf", json!([reference("#/$defs/none"), {}]));
        assert!(pointers(&docs, "urn:a").is_empty());
        let docs = with_defs("then", reference("#/$defs/needs"));
        assert_eq!(pointers(&docs, "urn:a"), ["/p/q"].map(String::from));
    }

    #[test]
    fn a_ref_that_cannot_be_resolved_below_a_keyword_that_is_not_followed_is_an_error() {
        for target in ["#/$defs/none", "urn:nowhere", "#anchor"] {
            let docs = with_defs("oneOf", json!([reference(target)]));
            assert!(
                matches!(required_in(&docs, "urn:a"), Err(Error::Other(_))),
                "{target}"
            );
        }
    }

    fn error_text(docs: &BTreeMap<String, Value>) -> String {
        match required_in(docs, "urn:a") {
            Err(Error::Other(why)) => why,
            other => panic!("expected an error that is not an unfollowed keyword, got {other:?}"),
        }
    }

    #[test]
    fn a_loop_of_refs_below_a_keyword_that_is_not_followed_is_an_error() {
        let mut docs = with_defs("oneOf", json!([reference("#/$defs/ring")]));
        docs.get_mut("urn:a").unwrap()["$defs"]["ring"] = reference("#/$defs/ring");
        assert!(
            error_text(&docs).contains("leads back to itself"),
            "{}",
            error_text(&docs)
        );

        let mut docs = with_defs("not", json!({"not": reference("#/$defs/one")}));
        docs.get_mut("urn:a").unwrap()["$defs"]["one"] =
            json!({"properties": {"x": reference("#/$defs/two")}});
        docs.get_mut("urn:a").unwrap()["$defs"]["two"] = json!({"items": reference("#/$defs/one")});
        assert!(
            error_text(&docs).contains("leads back to itself"),
            "{}",
            error_text(&docs)
        );

        // The reference to the schema itself is a loop too.
        let docs = with_defs("oneOf", json!([reference("#")]));
        assert!(
            error_text(&docs).contains("leads back to itself"),
            "{}",
            error_text(&docs)
        );
    }

    #[test]
    fn a_loop_of_refs_below_the_condition_of_if_is_not_searched() {
        let mut docs = with_defs("if", reference("#/$defs/ring"));
        docs.get_mut("urn:a").unwrap()["$defs"]["ring"] = reference("#/$defs/ring");
        assert!(pointers(&docs, "urn:a").is_empty());
    }

    #[test]
    fn a_target_that_two_refs_reach_is_not_a_loop() {
        let mut docs = with_defs(
            "oneOf",
            json!([{"allOf": [reference("#/$defs/shared"), reference("#/$defs/shared")]}]),
        );
        docs.get_mut("urn:a").unwrap()["$defs"]["shared"] =
            json!({"items": reference("#/$defs/plain")});
        assert!(pointers(&docs, "urn:a").is_empty());
    }

    /// `h0` refers to `h1`, and so on, and `h<last>` requires `q`: `refs` references from `oneOf`
    /// to the end.
    fn with_chain(refs: usize) -> BTreeMap<String, Value> {
        let mut docs = with_defs("oneOf", json!([reference("#/$defs/h0")]));
        let defs = &mut docs.get_mut("urn:a").unwrap()["$defs"];
        for hop in 0..refs - 1 {
            defs[format!("h{hop}")] = reference(&format!("#/$defs/h{}", hop + 1));
        }
        defs[format!("h{}", refs - 1)] = json!({"required": ["q"]});
        docs
    }

    #[test]
    fn a_chain_of_refs_is_followed_up_to_the_depth_limit_and_an_error_beyond() {
        for refs in [1, 10, 64] {
            assert_eq!(unfollowed(&with_chain(refs)), [message("oneOf", "/p")]);
        }
        for refs in [65, 70] {
            let text = error_text(&with_chain(refs));
            assert!(text.contains("nests deeper than 64 levels"), "{text}");
        }
    }

    fn message_without_required(keyword: &str, at: &str) -> String {
        format!("schema keyword {keyword} at {at} is not followed")
    }

    #[test]
    fn a_dynamic_or_recursive_ref_is_unmeasured_wherever_it_stands() {
        for keyword in ["$dynamicRef", "$recursiveRef"] {
            let cases = [
                // On a schema that the walk follows.
                (json!({"properties": {"p": {keyword: "#anchor"}}}), "/p"),
                (
                    json!({"properties": {"p": {"items": {keyword: "#anchor"}}}}),
                    "/p/0",
                ),
                (
                    json!({"properties": {"p": {"allOf": [{keyword: "#anchor"}]}}}),
                    "/p",
                ),
                (
                    json!({"properties": {"p": {"then": {keyword: "#anchor"}}}}),
                    "/p",
                ),
                // Below a keyword that the walk does not follow, a required or not.
                (
                    json!({"properties": {"p": {"oneOf": [{keyword: "#anchor"}]}}}),
                    "/p",
                ),
                (
                    json!({"properties": {"p": {"not": {"not": {keyword: "#anchor"}}}}}),
                    "/p",
                ),
                // Below the positions that the walk passes over.
                (
                    json!({"properties": {"p": {"if": {keyword: "#anchor"}}}}),
                    "/p",
                ),
                (
                    json!({"properties": {"p": {"anyOf": [{keyword: "#anchor"}, {}]}}}),
                    "/p",
                ),
                (
                    json!({"properties": {"p": {"$defs": {"d": {keyword: "#anchor"}}}}}),
                    "/p",
                ),
                (json!({"$defs": {"d": {keyword: "#anchor"}}}), "(root)"),
                // Through a `$ref`, from where the walk follows and from below a keyword that it
                // does not.
                (json!({"properties": {"p": reference("urn:b")}}), "/p"),
                (
                    json!({
                        "properties": {"p": {"oneOf": [reference("urn:b")]}}
                    }),
                    "/p",
                ),
            ];
            for (case, at) in cases {
                let mut doc = case.clone();
                doc["$id"] = json!("urn:a");
                let docs = docs(vec![doc, json!({"$id": "urn:b", keyword: "#anchor"})]);
                let found = match required_in(&docs, "urn:a") {
                    Err(Error::Unfollowed(list)) => {
                        list.iter().map(ToString::to_string).collect::<Vec<_>>()
                    }
                    other => panic!("{case}: expected an unfollowed keyword, got {other:?}"),
                };
                assert_eq!(found, [message_without_required(keyword, at)], "{case}");
            }
        }
    }

    #[test]
    fn a_dynamic_ref_in_a_definition_is_reported_there_and_where_a_ref_reaches_it() {
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "properties": {"p": reference("#/$defs/d")},
            "$defs": {"d": {"$dynamicRef": "#anchor"}}
        })]);
        assert_eq!(
            unfollowed(&docs),
            [
                message_without_required("$dynamicRef", "(root)"),
                message_without_required("$dynamicRef", "/p")
            ]
        );
    }

    #[test]
    fn a_dynamic_ref_at_the_root_names_the_root() {
        let docs = docs(vec![json!({"$id": "urn:a", "$dynamicRef": "#anchor"})]);
        assert_eq!(
            unfollowed(&docs),
            [message_without_required("$dynamicRef", "(root)")]
        );
    }

    #[test]
    fn a_dynamic_ref_below_a_keyword_with_a_required_is_reported_with_that_keyword() {
        let docs = with_defs(
            "oneOf",
            json!([{"$dynamicRef": "#anchor"}, reference("#/$defs/needs")]),
        );
        assert_eq!(
            unfollowed(&docs),
            [
                message_without_required("$dynamicRef", "/p"),
                message("oneOf", "/p")
            ]
        );
        // The reference stays unmeasured though the other keyword is a pass.
        let mut docs = with_defs("oneOf", json!([reference("urn:b")]));
        docs.insert(
            "urn:b".to_owned(),
            json!({"$id": "urn:b", "$dynamicRef": "#anchor"}),
        );
        assert_eq!(
            unfollowed(&docs),
            [message_without_required("$dynamicRef", "/p")]
        );
    }

    #[test]
    fn a_property_named_dynamic_ref_is_not_the_keyword() {
        let cases = [
            ("properties", json!({"$dynamicRef": {"type": "string"}})),
            ("not", json!({"properties": {"$recursiveRef": {}}})),
            (
                "dependentSchemas",
                json!({"$dynamicRef": {"type": "object"}}),
            ),
            ("patternProperties", json!({"$recursiveRef": {}})),
            ("$defs", json!({"$dynamicRef": {"type": "string"}})),
            ("const", json!({"$dynamicRef": "x"})),
            ("enum", json!([{"$recursiveRef": "x"}])),
            ("default", json!({"$dynamicRef": "x"})),
            ("examples", json!([{"$dynamicRef": "x"}])),
            ("description", json!("$dynamicRef")),
        ];
        for (keyword, value) in cases {
            let docs = with_defs(keyword, value.clone());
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
