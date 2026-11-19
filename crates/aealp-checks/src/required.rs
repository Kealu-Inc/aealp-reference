//! The items a schema requires, as JSON pointers.
//!
//! D2 uses this to demand a refused example for every required item, so that deleting one refused
//! example cannot pass silently. The cargo test `tests/corpus.rs` calls the same function.
//!
//! The walk follows `properties`, `items`, `allOf`, `$ref` (local, or by the `$id` of another
//! schema of this repository) and `then`. Every `required` entry it meets is a pointer. A list
//! index is written `0`, so `/requirements/0/text` stands for the text of any requirement. The
//! alternatives of `anyOf` are not followed: a schema that asks for one of several items does not
//! require any single one.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use aealp_check::Exchange;
use serde_json::Value;

/// How deep the walk goes before it gives up. A schema that refers to itself in a loop is
/// unmeasured, not an endless walk.
const MAX_DEPTH: usize = 64;

/// The JSON pointers of every item the schema of `exchange` requires, read from the schema files
/// in `schemas`. An error means the schemas could not be read or walked.
pub fn required_pointers(schemas: &Path, exchange: Exchange) -> Result<BTreeSet<String>, String> {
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
    let start = start.ok_or("the exchange has no schema")?;
    required_in(&docs, &start)
}

/// The required pointers of the schema whose `$id` is `start`, among `docs` keyed by `$id`.
fn required_in(docs: &BTreeMap<String, Value>, start: &str) -> Result<BTreeSet<String>, String> {
    let root = docs
        .get(start)
        .ok_or_else(|| format!("no schema has the $id {start}"))?;
    let mut out = BTreeSet::new();
    walk(docs, start, root, "", 0, &mut out)?;
    Ok(out)
}

fn walk(
    docs: &BTreeMap<String, Value>,
    id: &str,
    node: &Value,
    prefix: &str,
    depth: usize,
    out: &mut BTreeSet<String>,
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
        walk(docs, target_id, target, prefix, depth + 1, out)?;
    }
    if let Some(required) = object.get("required").and_then(Value::as_array) {
        for name in required.iter().filter_map(Value::as_str) {
            out.insert(format!("{prefix}/{}", escape(name)));
        }
    }
    if let Some(properties) = object.get("properties").and_then(Value::as_object) {
        for (name, child) in properties {
            let at = format!("{prefix}/{}", escape(name));
            walk(docs, id, child, &at, depth + 1, out)?;
        }
    }
    if let Some(items) = object.get("items") {
        walk(docs, id, items, &format!("{prefix}/0"), depth + 1, out)?;
    }
    if let Some(all) = object.get("allOf").and_then(Value::as_array) {
        for part in all {
            walk(docs, id, part, prefix, depth + 1, out)?;
        }
    }
    if let Some(then) = object.get("then") {
        walk(docs, id, then, prefix, depth + 1, out)?;
    }
    Ok(())
}

fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use super::required_in;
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
}
