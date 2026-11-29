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
//! [`Error::Unfollowed`] that names the keyword, the pointer of the schema it sits in and the
//! letter of the exchange whose schema file the walk was reading. An `anyOf` with a single branch
//! is not an alternative and counts as such a keyword. Entries of `const`, `enum`, `default` and
//! `examples` are data and are not searched, and a property that is named `required` is not the
//! keyword.
//!
//! The search below a keyword that is not followed resolves every `$ref` it meets, by the same
//! rules as the walk, and the subtree counts as carrying a `required` when the target of a `$ref`
//! does. A `$ref` below `if` or below an `anyOf` of two or more branches is not resolved: nothing
//! below those keywords is read. A `$ref` that cannot be resolved, that leads back to a `$ref`
//! being resolved, or that stands more than [`MAX_DEPTH`] references deep is an [`Error::Other`].
//!
//! `$dynamicRef` and `$recursiveRef` are not resolved at all, as the target of a dynamic reference
//! depends on how the schema is reached. One that stands anywhere that the walk or a search reads,
//! the positions passed over above included, is an [`Error::Unfollowed`] that names the keyword,
//! the pointer of the schema it sits in and the exchange, whatever its target holds.
//!
//! The walk resolves a `$ref` to the node that the validator reaches, or it is an
//! [`Error::Other`]. Two things make that uncertain, and each is unmeasured:
//!
//! - A `$ref` with a `%` in its fragment. The validator decodes the fragment as a URI reference
//!   does, and the walk reads it as a JSON pointer without decoding, so `#/$defs/a%41` is `aA` for
//!   the one and `a%41` for the other. It is not followed.
//! - A `$id` below the root of a schema, in any schema that the walk or a search reads or that a
//!   `$ref` passes through on its way to its target. A `$id` sets the base that the `$ref`s inside
//!   it resolve against, and the walk resolves them against the root. The `$id` that a schema
//!   file has at its root is the name the other schemas refer to it by, and is not that.
//!
//! A `$anchor`, a `$dynamicAnchor` or a `$schema` below the root is not one of these. The walk
//! resolves a `$ref` by a JSON pointer only, and an anchor name is not one, so a `$ref` to an
//! anchor is an [`Error::Other`] (it does not resolve). The validator resolves a JSON pointer to
//! the same node with or without an anchor or a `$schema` on the way.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use aealp_check::Exchange;
use serde_json::Value;

use crate::pointer::escape;
use crate::show_path;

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
    /// The letter of the exchange whose schema file the walk was reading where it found the
    /// keyword (`ACK` for the acknowledgement). The schema of C takes in the schema of A with a
    /// `$ref`, so a keyword that a walk of C meets in A is A's, and D2 prints it once.
    pub exchange: &'static str,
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
            write!(
                f,
                "schema keyword {} at {at} is not followed in the schema of exchange {}",
                self.keyword, self.exchange
            )
        } else {
            write!(
                f,
                "schema keyword {} at {at} carries required and is not followed in the schema of exchange {}",
                self.keyword, self.exchange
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
struct Found {
    required: BTreeSet<String>,
    unfollowed: BTreeSet<Unfollowed>,
    /// The letter of the exchange of each schema, by the `$id` of the schema.
    exchanges: BTreeMap<String, &'static str>,
}

impl Found {
    /// The exchange of the schema whose `$id` is `id`. `required_pointers` fills `exchanges`
    /// with a letter for each schema it reads, so a schema without one is an error of the caller
    /// and is reported, not given a letter.
    fn exchange_of(&self, id: &str) -> Result<&'static str, String> {
        self.exchanges
            .get(id)
            .copied()
            .ok_or_else(|| format!("no exchange is known for the schema {id}"))
    }
}

/// The JSON pointers of every item the schema of `exchange` requires, read from the schema files
/// in `schemas`. An error means the schemas could not be read or walked, or that a keyword the
/// walk does not follow carries a `required`.
///
/// # Errors
///
/// Returns [`Error::Unfollowed`] for a keyword that the walk does not follow and that carries a
/// `required`, or for a `$dynamicRef` or `$recursiveRef`, and [`Error::Other`] when a schema file
/// cannot be read or is not valid JSON, when a `$ref` cannot be resolved, leads back to a `$ref`
/// being resolved or stands more than [`MAX_DEPTH`] references deep, when a `$id` stands below the
/// root, when the fragment of a `$ref` has a `%`, or when a schema nests more than [`MAX_DEPTH`]
/// levels deep.
pub fn required_pointers(schemas: &Path, exchange: Exchange) -> Result<BTreeSet<String>, Error> {
    let mut docs = BTreeMap::new();
    let mut exchanges = BTreeMap::new();
    let mut start = None;
    for each in Exchange::ALL {
        let path = schemas.join(each.schema_file());
        let shown = show_path(&path);
        let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {shown}: {e}"))?;
        let doc: Value =
            serde_json::from_str(&text).map_err(|e| format!("{shown} is not valid JSON: {e}"))?;
        let id = doc
            .get("$id")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{shown} has no $id"))?
            .to_owned();
        if each == exchange {
            start = Some(id.clone());
        }
        exchanges.insert(id.clone(), each.letter());
        docs.insert(id, doc);
    }
    let start = start.ok_or_else(|| "the exchange has no schema".to_owned())?;
    required_in(&docs, exchanges, &start)
}

/// The required pointers of the schema whose `$id` is `start`, among `docs` keyed by `$id`.
/// `exchanges` holds the letter of the exchange of each of them, for the keywords that are not
/// followed.
fn required_in(
    docs: &BTreeMap<String, Value>,
    exchanges: BTreeMap<String, &'static str>,
    start: &str,
) -> Result<BTreeSet<String>, Error> {
    let root = docs
        .get(start)
        .ok_or_else(|| format!("no schema has the $id {start}"))?;
    let mut found = Found {
        required: BTreeSet::new(),
        unfollowed: BTreeSet::new(),
        exchanges,
    };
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
    let deeper = depth.saturating_add(1);
    let Some(object) = node.as_object() else {
        return Ok(());
    };
    if has_id(object) && !is_root(docs, node) {
        return Err(id_below_root(prefix));
    }
    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
        let (target_id, target) = resolve(docs, id, reference, prefix)?;
        walk(docs, target_id, target, prefix, deeper, found)?;
    }
    if let Some(required) = object.get("required").and_then(Value::as_array) {
        for name in required.iter().filter_map(Value::as_str) {
            found.required.insert(format!("{prefix}/{}", escape(name)));
        }
    }
    if let Some(properties) = object.get("properties").and_then(Value::as_object) {
        for (name, child) in properties {
            let at = format!("{prefix}/{}", escape(name));
            walk(docs, id, child, &at, deeper, found)?;
        }
    }
    if let Some(items) = object.get("items") {
        walk(docs, id, items, &format!("{prefix}/0"), deeper, found)?;
    }
    if let Some(all) = object.get("allOf").and_then(Value::as_array) {
        for part in all {
            walk(docs, id, part, prefix, deeper, found)?;
        }
    }
    if let Some(then) = object.get("then") {
        walk(docs, id, then, prefix, deeper, found)?;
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
        let exchange = found.exchange_of(id)?;
        if read && search.required {
            found.unfollowed.insert(Unfollowed {
                exchange,
                keyword: keyword.clone(),
                pointer: prefix.to_owned(),
            });
        }
        for reference in search.dynamic {
            found.unfollowed.insert(Unfollowed {
                exchange,
                keyword: reference.to_owned(),
                pointer: prefix.to_owned(),
            });
        }
    }
    Ok(())
}

/// The target of `reference`, written in the schema whose `$id` is `id`: the `$id` of the schema
/// that holds it and the schema node. A reference names a schema of this repository by its `$id`,
/// or `#` and a JSON pointer in the schema it is written in, or both. `at` is the pointer of the
/// schema that holds the reference, for messages.
///
/// A fragment with a `%` is an error, as is a `$id` on the way to the target: the validator
/// decodes the one and rebases on the other, and the walk does neither.
fn resolve<'a>(
    docs: &'a BTreeMap<String, Value>,
    id: &str,
    reference: &str,
    at: &str,
) -> Result<(&'a str, &'a Value), String> {
    let (target_id, fragment) = reference.split_once('#').unwrap_or((reference, ""));
    let target_id = if target_id.is_empty() { id } else { target_id };
    let (key, root) = docs
        .get_key_value(target_id)
        .ok_or_else(|| format!("$ref {reference:?} names no schema of this repository"))?;
    let target = if fragment.is_empty() {
        root
    } else {
        if fragment.contains('%') {
            return Err(format!(
                "$ref {reference:?} has a percent-encoded fragment, which is not followed"
            ));
        }
        // Every schema between the root and the target, the target excluded: the walk or the
        // search reads the target itself.
        for (end, _) in fragment.match_indices('/').filter(|(end, _)| *end > 0) {
            if root
                .pointer(&fragment[..end])
                .and_then(Value::as_object)
                .is_some_and(has_id)
            {
                return Err(id_below_root(at));
            }
        }
        root.pointer(fragment)
            .ok_or_else(|| format!("$ref {reference:?} does not resolve"))?
    };
    Ok((key.as_str(), target))
}

/// True when the schema object has a `$id`. The value of `$id` is a string: a map of definitions
/// or of properties that holds a name `$id` holds a schema under it.
fn has_id(object: &serde_json::Map<String, Value>) -> bool {
    object.get("$id").is_some_and(Value::is_string)
}

/// True when `node` is the root of one of the schemas, the one place a `$id` is the name of the
/// schema file and not a base for the references inside it.
fn is_root(docs: &BTreeMap<String, Value>, node: &Value) -> bool {
    docs.values().any(|doc| std::ptr::eq(doc, node))
}

/// The reason for a `$id` that the walk or a search meets below the root, at the schema `at`.
fn id_below_root(at: &str) -> String {
    let at = if at.is_empty() { "(root)" } else { at };
    format!("schema keyword $id at {at} below the root is not followed")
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
                if has_id(map) && !is_root(self.docs, node) {
                    return Err(id_below_root(self.prefix));
                }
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
        let (target_id, target) = resolve(self.docs, id, reference, self.prefix)?;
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

#[cfg(test)]
mod tests {
    use super::{Error, Unfollowed};
    use serde_json::{json, Value};
    use std::collections::{BTreeMap, BTreeSet};

    /// `required_in` for schemas whose `$id` ends in the letter of their exchange: `urn:a` is the
    /// schema of exchange A and `urn:b` that of exchange B.
    fn required_in(docs: &BTreeMap<String, Value>, start: &str) -> Result<BTreeSet<String>, Error> {
        let exchanges = docs
            .keys()
            .filter_map(|id| {
                let letter = id.chars().last()?.to_ascii_uppercase().to_string();
                Some((id.clone(), &*Box::leak(letter.into_boxed_str())))
            })
            .collect();
        super::required_in(docs, exchanges, start)
    }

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
    fn a_required_beside_the_anyof_of_a_schema_that_is_taken_in_is_a_required_item() {
        // Exchange A asks for one of two members of the lineage, and exchange C takes A in and
        // asks for one of them: the one is a required item of C and the alternatives are none of A.
        let docs = docs(vec![
            json!({
                "$id": "urn:a",
                "properties": {"lineage": {
                    "anyOf": [{"required": ["parent"]}, {"required": ["evidence"]}]
                }}
            }),
            json!({
                "$id": "urn:c",
                "allOf": [{"$ref": "urn:a"}],
                "required": ["lineage"],
                "properties": {"lineage": {"required": ["evidence"]}}
            }),
        ]);
        assert!(pointers(&docs, "urn:a").is_empty());
        assert_eq!(
            pointers(&docs, "urn:c"),
            ["/lineage", "/lineage/evidence"].map(String::from)
        );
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
        assert_eq!(
            error_text(&missing),
            "$ref \"urn:nowhere\" names no schema of this repository"
        );
        let dangling = docs(vec![json!({"$id": "urn:a", "$ref": "#/$defs/none"})]);
        assert_eq!(
            error_text(&dangling),
            "$ref \"#/$defs/none\" does not resolve"
        );
        let looping = docs(vec![json!({
            "$id": "urn:a",
            "$ref": "#/$defs/loop",
            "$defs": {"loop": {"$ref": "#/$defs/loop"}}
        })]);
        assert_eq!(
            error_text(&looping),
            "the schema nests deeper than 64 levels at \"\""
        );
        assert_eq!(
            required_in(&looping, "urn:other"),
            Err(Error::Other("no schema has the $id urn:other".to_owned()))
        );
        let unknown = docs(vec![
            json!({"$id": "urn:a", "oneOf": [{"required": ["x"]}]}),
        ]);
        assert_eq!(
            super::required_in(&unknown, BTreeMap::new(), "urn:a"),
            Err(Error::Other(
                "no exchange is known for the schema urn:a".to_owned()
            ))
        );
    }

    /// A schema with an object property `p`, which holds `keyword` with `value`.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the callers build the value in place with `json!`, and a reference would need a binding at each call"
    )]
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
        format!(
            "schema keyword {keyword} at {at} carries required and is not followed in the schema of exchange A"
        )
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
            exchange: "B",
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
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the callers build the value in place with `json!`, and a reference would need a binding at each call"
    )]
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
            exchange: "A",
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
        let last = refs.saturating_sub(1);
        for hop in 0..last {
            defs[format!("h{hop}")] = reference(&format!("#/$defs/h{}", hop.saturating_add(1)));
        }
        defs[format!("h{last}")] = json!({"required": ["q"]});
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

    fn message_without_required(keyword: &str, at: &str, exchange: &str) -> String {
        format!(
            "schema keyword {keyword} at {at} is not followed in the schema of exchange {exchange}"
        )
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
                // The walk follows a `$ref` into `urn:b` and walks it as schema B. A search below
                // `oneOf` reads `urn:b` for a keyword and stays in the schema of exchange A.
                let held_by = if case["properties"]["p"] == reference("urn:b") {
                    "B"
                } else {
                    "A"
                };
                assert_eq!(
                    found,
                    [message_without_required(keyword, at, held_by)],
                    "{case}"
                );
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
                message_without_required("$dynamicRef", "(root)", "A"),
                message_without_required("$dynamicRef", "/p", "A")
            ]
        );
    }

    #[test]
    fn a_dynamic_ref_at_the_root_names_the_root() {
        let docs = docs(vec![json!({"$id": "urn:a", "$dynamicRef": "#anchor"})]);
        assert_eq!(
            unfollowed(&docs),
            [message_without_required("$dynamicRef", "(root)", "A")]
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
                message_without_required("$dynamicRef", "/p", "A"),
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
            [message_without_required("$dynamicRef", "/p", "A")]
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

    /// A schema with an object property `p`, which holds `keyword` with `value`, and the
    /// definitions `a%41` (requires nothing) and `aA` (requires `q`): the validator reads
    /// `#/$defs/a%41` as the second.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the callers build the value in place with `json!`, and a reference would need a binding at each call"
    )]
    fn with_percent_defs(keyword: &str, value: Value) -> BTreeMap<String, Value> {
        docs(vec![json!({
            "$id": "urn:a",
            "properties": {"p": {"properties": {"q": {}}, keyword: value}},
            "$defs": {"a%41": {}, "aA": {"required": ["q"]}}
        })])
    }

    fn percent_message(reference: &str) -> String {
        format!("$ref {reference:?} has a percent-encoded fragment, which is not followed")
    }

    #[test]
    fn a_ref_with_a_percent_encoded_fragment_is_an_error_wherever_it_is_resolved() {
        let to = |reference: &str| reference_to(reference);
        for reference in [
            "#/$defs/a%41",
            "#/$defs/a%7E0b",
            "#/%24defs/a",
            "#/$defs/a%2Fb",
            "#/$defs/100%25",
            "#/$defs/a%",
            "urn:a#/$defs/a%41",
        ] {
            let cases = [
                // Where the walk follows the `$ref`.
                ("$ref", Value::from(reference)),
                ("allOf", json!([to(reference)])),
                ("then", to(reference)),
                ("items", to(reference)),
                // Below a keyword that is not followed, with a `required` or without.
                ("oneOf", json!([to(reference)])),
                ("not", json!({"not": to(reference)})),
                ("else", to(reference)),
                ("anyOf", json!([to(reference)])),
                ("additionalProperties", to(reference)),
            ];
            for (keyword, value) in cases {
                let docs = with_percent_defs(keyword, value.clone());
                assert_eq!(
                    error_text(&docs),
                    percent_message(reference),
                    "{keyword}: {value}"
                );
            }
        }
        // At the root.
        let docs = docs(vec![
            json!({"$id": "urn:a", "$ref": "#/$defs/a%41", "$defs": {"a%41": {}}}),
        ]);
        assert_eq!(error_text(&docs), percent_message("#/$defs/a%41"));
    }

    #[test]
    fn a_percent_sign_in_a_ref_that_nothing_resolves_is_no_problem() {
        let cases = [
            ("if", reference_to("#/$defs/a%41")),
            ("anyOf", json!([reference_to("#/$defs/a%41"), {}])),
            ("$defs", json!({"d": reference_to("#/$defs/a%41")})),
            ("definitions", json!({"d": reference_to("#/$defs/a%41")})),
        ];
        for (keyword, value) in cases {
            let docs = with_percent_defs(keyword, value.clone());
            assert!(pointers(&docs, "urn:a").is_empty(), "{keyword}: {value}");
        }
    }

    #[test]
    fn a_percent_sign_outside_the_fragment_is_not_the_percent_error() {
        // The part before the `#` is looked up by its text, and no schema has that `$id`.
        let docs = with_defs("oneOf", json!([reference("urn:a%41#/$defs/plain")]));
        let text = error_text(&docs);
        assert!(
            text.contains("names no schema of this repository"),
            "{text}"
        );
    }

    fn reference_to(target: &str) -> Value {
        json!({"$ref": target})
    }

    fn id_message(at: &str) -> String {
        format!("schema keyword $id at {at} below the root is not followed")
    }

    #[test]
    fn an_id_below_the_root_is_an_error_wherever_the_walk_or_a_search_reads() {
        let id = || json!({"$id": "urn:inner"});
        let cases = [
            // On a schema that the walk follows.
            (json!({"properties": {"p": id()}}), "/p"),
            (json!({"properties": {"p": {"items": id()}}}), "/p/0"),
            (json!({"properties": {"p": {"allOf": [id()]}}}), "/p"),
            (json!({"properties": {"p": {"then": id()}}}), "/p"),
            (json!({"allOf": [id()]}), "(root)"),
            // Below a keyword that is not followed, whether it carries a required or not.
            (json!({"properties": {"p": {"oneOf": [id()]}}}), "/p"),
            (json!({"properties": {"p": {"not": {"not": id()}}}}), "/p"),
            (json!({"properties": {"p": {"else": id()}}}), "/p"),
            (
                json!({"properties": {"p": {"patternProperties": {"^x": id()}}}}),
                "/p",
            ),
            (
                json!({"properties": {"p": {"dependentSchemas": {"x": id()}}}}),
                "/p",
            ),
            // Below the positions that the walk passes over.
            (json!({"properties": {"p": {"if": id()}}}), "/p"),
            (json!({"properties": {"p": {"anyOf": [id(), {}]}}}), "/p"),
            (json!({"properties": {"p": {"$defs": {"d": id()}}}}), "/p"),
            (
                json!({"properties": {"p": {"definitions": {"d": id()}}}}),
                "/p",
            ),
            (json!({"$defs": {"d": id()}}), "(root)"),
            // At any depth below a definition.
            (
                json!({"$defs": {"d": {"items": {"allOf": [id()]}}}}),
                "(root)",
            ),
        ];
        for (case, at) in cases {
            let mut doc = case.clone();
            doc["$id"] = json!("urn:a");
            let docs = docs(vec![doc]);
            assert_eq!(error_text(&docs), id_message(at), "{case}");
        }
    }

    #[test]
    fn an_id_in_the_target_of_a_ref_is_an_error_from_where_the_walk_follows_and_from_a_search() {
        for (keyword, value) in [
            ("$ref", Value::from("#/$defs/held")),
            ("allOf", json!([reference_to("#/$defs/held")])),
            ("oneOf", json!([reference_to("#/$defs/held")])),
            ("not", json!({"not": reference_to("#/$defs/held")})),
        ] {
            let docs = docs(vec![json!({
                "$id": "urn:a",
                "properties": {"p": {keyword: value.clone()}},
                "$defs": {"held": {"$id": "urn:inner", "type": "object"}}
            })]);
            // The walk meets the reference before the search of `$defs` reads the definition.
            assert_eq!(error_text(&docs), id_message("/p"), "{keyword}: {value}");
        }
        // The target is in another schema of this repository.
        let docs = docs(vec![
            json!({"$id": "urn:a", "properties": {"p": reference_to("urn:b#/$defs/held")}}),
            json!({"$id": "urn:b", "$defs": {"held": {"$id": "urn:inner"}}}),
        ]);
        assert_eq!(error_text(&docs), id_message("/p"));
    }

    #[test]
    fn an_id_on_the_way_to_the_target_of_a_ref_is_an_error() {
        // `z` has no `$id`, and the `$ref`s inside it would resolve against the `$id` of `holder`.
        for target in ["#/$defs/holder/$defs/z", "#/$defs/holder/$defs/z/items"] {
            let docs = docs(vec![json!({
                "$id": "urn:a",
                "properties": {"p": reference_to(target)},
                "$defs": {"holder": {"$id": "urn:inner", "$defs": {"z": {"items": {}}}}}
            })]);
            assert_eq!(error_text(&docs), id_message("/p"), "{target}");
        }
        // Below a keyword that is not followed.
        let docs = docs(vec![json!({
            "$id": "urn:a",
            "properties": {"p": {"oneOf": [reference_to("#/$defs/holder/$defs/z")]}},
            "$defs": {"holder": {"$id": "urn:inner", "$defs": {"z": {}}}}
        })]);
        assert_eq!(error_text(&docs), id_message("/p"));
    }

    #[test]
    fn the_id_of_a_schema_at_its_root_is_not_below_the_root() {
        // A reference to the whole of another schema, from where the walk follows and from below a
        // keyword that is not followed, and a reference to a definition of it.
        let docs = docs(vec![
            json!({
                "$id": "urn:a",
                "properties": {
                    "p": reference_to("urn:c"),
                    "q": {"oneOf": [reference_to("urn:c")]},
                    "r": reference_to("urn:b#/$defs/d")
                }
            }),
            json!({"$id": "urn:b", "$defs": {"d": {"required": ["x"]}}}),
            json!({"$id": "urn:c", "type": "object"}),
        ]);
        assert_eq!(pointers(&docs, "urn:a"), ["/r/x"].map(String::from));
    }

    #[test]
    fn a_name_that_is_id_and_data_that_holds_one_are_not_the_keyword() {
        // A property and a definition called `$id` are schemas under a name, and a `$ref` to the
        // definition passes through the map that holds it.
        let docs_named = docs(vec![json!({
            "$id": "urn:a",
            "properties": {"$id": {"type": "string"}, "p": reference_to("#/$defs/$id")},
            "$defs": {"$id": {"type": "string"}},
            "required": ["x"]
        })]);
        assert_eq!(pointers(&docs_named, "urn:a"), ["/x"].map(String::from));
        for (keyword, value) in [
            ("const", json!({"$id": "urn:inner"})),
            ("enum", json!([{"$id": "urn:inner"}])),
            ("default", json!({"$id": "urn:inner"})),
            ("examples", json!([{"$id": "urn:inner"}])),
            ("description", json!("$id")),
            (
                "oneOf",
                json!([{"properties": {"$id": {"type": "string"}}}]),
            ),
        ] {
            let docs = with_keyword_at_p(keyword, value.clone());
            assert!(pointers(&docs, "urn:a").is_empty(), "{keyword}: {value}");
        }
    }

    #[test]
    fn an_anchor_or_a_schema_below_the_root_changes_nothing_that_is_resolved() {
        // Nothing refers to them, and they are no problem. A `$ref` by JSON pointer reaches the
        // node that it names, with an anchor of the same name beside it.
        let docs_with = docs(vec![json!({
            "$id": "urn:a",
            "properties": {"p": reference_to("#/$defs/y")},
            "$defs": {
                "y": {},
                "h": {"$anchor": "y", "$dynamicAnchor": "y", "$schema": "https://json-schema.org/draft/2020-12/schema", "required": ["q"]}
            }
        })]);
        assert!(pointers(&docs_with, "urn:a").is_empty());
        // A reference by anchor name is not a JSON pointer: it does not resolve.
        for anchor in ["$anchor", "$dynamicAnchor"] {
            let docs = docs(vec![json!({
                "$id": "urn:a",
                "properties": {"p": reference_to("#n")},
                "$defs": {"n": {anchor: "n", "required": ["q"]}}
            })]);
            let text = error_text(&docs);
            assert!(text.contains("\"#n\" does not resolve"), "{anchor}: {text}");
        }
    }
}
