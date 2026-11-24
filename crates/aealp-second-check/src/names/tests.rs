//! Tests of the names, including the test that every field of a schema has one.

use std::collections::BTreeSet;

use super::*;
use crate::exchange::SCHEMA_SOURCES;
use crate::schema::{Registry, Schema};

const SITE: &str = r#"{"exchanges": {"A": [
    {"item": "A2 task ID", "pointer": "/task_id"},
    {"item": "A6 requirements", "pointer": "/requirements"},
    {"item": "A6 requirements: one requirement", "pointer": "/requirements/0"}
]}}"#;

const CHOSEN: &str = r#"{"exchanges": {"A": [
    {"item": "A6 requirements: text", "pointer": "/requirements/0/text"},
    {"item": "A2 a name that the site list already has", "pointer": "/task_id"}
]}}"#;

fn names() -> Names {
    Names::from_documents("A", &[SITE, CHOSEN]).expect("the test lists are valid")
}

fn path(keys_and_indexes: &[&str]) -> Path {
    let mut path = Path::root();
    for step in keys_and_indexes {
        match step.parse::<usize>() {
            Ok(index) => path.push_index(index),
            Err(_) => path.push_key(step),
        }
    }
    path
}

#[test]
fn a_field_has_the_name_that_a_list_gives_it() {
    assert_eq!(names().item(&path(&["requirements"])), "A6 requirements");
}

#[test]
fn a_list_entry_has_one_name_whatever_its_index() {
    let names = names();
    assert_eq!(
        names.item(&path(&["requirements", "0", "text"])),
        "A6 requirements: text"
    );
    assert_eq!(
        names.item(&path(&["requirements", "7", "text"])),
        "A6 requirements: text"
    );
    assert_eq!(
        names.item(&path(&["requirements", "7"])),
        "A6 requirements: one requirement"
    );
}

#[test]
fn the_record_as_a_whole_is_called_the_record() {
    assert_eq!(names().item(&Path::root()), "(record)");
}

#[test]
fn a_field_that_no_list_names_is_printed_as_its_pointer_with_the_real_index() {
    assert_eq!(
        names().item(&path(&["requirements", "3", "unknown"])),
        "/requirements/3/unknown"
    );
    assert_eq!(names().item(&path(&["other"])), "/other");
}

#[test]
fn a_key_that_looks_like_an_index_is_not_read_as_one() {
    let mut key_path = Path::root();
    key_path.push_key("requirements");
    key_path.push_key("7");
    assert_eq!(names().item(&key_path), "/requirements/7");
}

#[test]
fn the_earlier_list_keeps_a_pointer_that_both_lists_name() {
    assert_eq!(names().item(&path(&["task_id"])), "A2 task ID");
    let reversed = Names::from_documents("A", &[CHOSEN, SITE]).expect("the test lists are valid");
    assert_eq!(
        reversed.item(&path(&["task_id"])),
        "A2 a name that the site list already has"
    );
}

#[test]
fn a_list_for_another_exchange_is_not_read() {
    let document = r#"{"exchanges": {"A": [{"item": "x", "pointer": "/a"}], "B": [{"item": "y", "pointer": "/a"}]}}"#;
    let names = Names::from_documents("B", &[document]).expect("the list is valid");
    assert_eq!(names.item(&path(&["a"])), "y");
}

#[test]
fn a_list_may_leave_out_the_acknowledgement_and_no_other_exchange() {
    let document = r#"{"exchanges": {"A": [{"item": "x", "pointer": "/a"}]}}"#;
    let names =
        Names::from_documents("ACK", &[document]).expect("the acknowledgement may be left out");
    assert_eq!(names.pointers().count(), 0);
    let problem = Names::from_documents("B", &[document]).expect_err("B may not be left out");
    assert_eq!(
        problem.to_string(),
        "name list 0 has no list for exchange B"
    );
    // A list for the acknowledgement that is not a list is still refused.
    let broken = r#"{"exchanges": {"ACK": {}}}"#;
    let problem = Names::from_documents("ACK", &[broken]).expect_err("an object is not a list");
    assert_eq!(
        problem.to_string(),
        "name list 0 has no list for exchange ACK"
    );
}

#[test]
fn a_list_that_is_not_usable_is_refused() {
    let broken = [
        (
            "{",
            "name list 0 is not JSON: EOF while parsing an object at line 1 column 1",
        ),
        (
            r#"{"exchanges": {}}"#,
            "name list 0 has no list for exchange A",
        ),
        (
            r#"{"exchanges": {"A": {}}}"#,
            "name list 0 has no list for exchange A",
        ),
        (
            r#"{"exchanges": {"A": [{"item": "x"}]}}"#,
            "name list 0 has an entry without an item and a pointer",
        ),
        (
            r#"{"exchanges": {"A": [{"pointer": "/a"}]}}"#,
            "name list 0 has an entry without an item and a pointer",
        ),
        (
            r#"{"exchanges": {"A": [{"item": 1, "pointer": "/a"}]}}"#,
            "name list 0 has an entry without an item and a pointer",
        ),
    ];
    for (document, message) in broken {
        let problem = Names::from_documents("A", &[document]).expect_err(document);
        assert_eq!(problem.to_string(), message, "{document}");
    }
}

#[test]
fn the_built_in_lists_load_for_every_exchange() {
    for exchange in [Exchange::A, Exchange::B, Exchange::C, Exchange::Ack] {
        let names = Names::load(exchange).expect("the built-in lists are valid");
        assert!(names.pointers().count() > 10, "{exchange:?} has few names");
    }
}

/// Collects the pointer of every field that a schema describes, following references and combinators, with `0`
/// for the index of a list entry. A field counts when the schema lists it as a property or requires it.
fn described_pointers(
    registry: &Registry,
    schema: &Schema,
    prefix: &str,
    found: &mut BTreeSet<String>,
    depth: usize,
) {
    assert!(
        depth <= 32,
        "the schema nests deeper than 32 levels at {prefix}"
    );
    for name in &schema.required {
        found.insert(format!("{prefix}/{name}"));
    }
    for (name, member) in &schema.properties {
        let pointer = format!("{prefix}/{name}");
        found.insert(pointer.clone());
        described_pointers(registry, member, &pointer, found, depth + 1);
    }
    if let Some(items) = &schema.items {
        let pointer = format!("{prefix}/0");
        found.insert(pointer.clone());
        described_pointers(registry, items, &pointer, found, depth + 1);
    }
    let target = schema
        .reference
        .as_ref()
        .and_then(|reference| registry.resolve(reference));
    let mut same_place: Vec<&Schema> = target.into_iter().collect();
    same_place.extend(schema.all_of.iter().chain(&schema.any_of));
    same_place.extend(schema.not.as_deref());
    if let Some(conditional) = &schema.conditional {
        same_place.push(&conditional.condition);
        same_place.extend(conditional.then.as_ref());
    }
    for next in same_place {
        described_pointers(registry, next, prefix, found, depth + 1);
    }
}

fn pointers_of_schema(registry: &Registry, exchange: Exchange) -> BTreeSet<String> {
    let root = registry
        .root(exchange.schema_index())
        .expect("the schema of the exchange exists");
    let mut found = BTreeSet::new();
    described_pointers(registry, root, "", &mut found, 0);
    found
}

#[test]
fn every_field_that_a_schema_describes_has_a_name() {
    let registry = Registry::compile(&SCHEMA_SOURCES).expect("the built-in schemas compile");
    for exchange in [Exchange::A, Exchange::B, Exchange::C, Exchange::Ack] {
        let names = Names::load(exchange).expect("the built-in lists are valid");
        let named: BTreeSet<&String> = names.pointers().collect();
        for pointer in pointers_of_schema(&registry, exchange) {
            assert!(
                named.contains(&pointer),
                "exchange {exchange:?}: the field {pointer} has no name"
            );
        }
    }
}

#[test]
fn every_name_in_a_list_belongs_to_a_field_that_a_schema_describes() {
    let registry = Registry::compile(&SCHEMA_SOURCES).expect("the built-in schemas compile");
    for exchange in [Exchange::A, Exchange::B, Exchange::C, Exchange::Ack] {
        let described = pointers_of_schema(&registry, exchange);
        let names = Names::load(exchange).expect("the built-in lists are valid");
        for pointer in names.pointers() {
            assert!(
                described.contains(pointer),
                "exchange {exchange:?}: the list names {pointer}, which no schema describes"
            );
        }
    }
}

#[test]
fn the_two_built_in_lists_never_name_one_pointer_twice() {
    for exchange in [Exchange::A, Exchange::B, Exchange::C, Exchange::Ack] {
        let mut seen = BTreeSet::new();
        for document in NAME_SOURCES {
            let parsed: Value = serde_json::from_str(document).expect("the list is JSON");
            // The list of the site may leave out the acknowledgement, which has no item that the site states.
            let entries = match parsed["exchanges"].get(exchange.letter()) {
                Some(list) => list.as_array().expect("the list has entries"),
                None => {
                    assert_eq!(exchange, Exchange::Ack, "{exchange:?} has no list");
                    continue;
                }
            };
            for entry in entries {
                let pointer = entry["pointer"]
                    .as_str()
                    .expect("an entry has a pointer")
                    .to_string();
                assert!(
                    seen.insert(pointer.clone()),
                    "{exchange:?} names {pointer} twice"
                );
            }
        }
    }
}
