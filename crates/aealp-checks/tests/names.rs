//! The names under which the validator refuses an item: every field of the schemas has one, the
//! names that the site lists are the labels of `checks/site-items.json`, and the expect files of
//! the refused examples carry the names that the validator prints.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use aealp_check::{Exchange, Names};
use aealp_checks::required::required_pointers;
use serde_json::Value;

mod common;
use common::{read_json, repo};

/// The entries of `exchange` in a list file. The site list may leave out the acknowledgement, which
/// has no item that the site states; any other missing list is a fault.
fn entries_of(doc: &Value, file: &str, exchange: Exchange) -> Vec<Value> {
    let letter = exchange.letter().to_string();
    match doc["exchanges"].get(&letter) {
        Some(list) => list
            .as_array()
            .unwrap_or_else(|| panic!("{file} has no list for {letter}"))
            .clone(),
        None if exchange == Exchange::Ack && file == "site-items.json" => Vec::new(),
        None => panic!("{file} has no list for {letter}"),
    }
}

fn schemas() -> BTreeMap<String, Value> {
    Exchange::ALL
        .iter()
        .map(|exchange| {
            let doc = read_json(&repo().join("schemas").join(exchange.schema_file()));
            (doc["$id"].as_str().unwrap().to_owned(), doc)
        })
        .collect()
}

/// The pointers of every field of a record that the schema describes: each property, and each list
/// entry as `/0`. A `$ref` is followed to a schema of this repository.
fn walk(
    docs: &BTreeMap<String, Value>,
    id: &str,
    node: &Value,
    prefix: &str,
    depth: usize,
    out: &mut BTreeSet<String>,
) {
    assert!(depth < 64, "a schema nests too deep at {prefix}");
    if let Some(reference) = node.get("$ref").and_then(Value::as_str) {
        let (target, fragment) = reference.split_once('#').unwrap_or((reference, ""));
        let target = if target.is_empty() { id } else { target };
        let doc = &docs[target];
        let node = if fragment.is_empty() {
            doc
        } else {
            doc.pointer(fragment).unwrap()
        };
        walk(docs, target, node, prefix, depth.saturating_add(1), out);
    }
    if let Some(properties) = node.get("properties").and_then(Value::as_object) {
        for (name, child) in properties {
            let at = format!("{prefix}/{name}");
            out.insert(at.clone());
            walk(docs, id, child, &at, depth.saturating_add(1), out);
        }
    }
    if let Some(items) = node.get("items") {
        let at = format!("{prefix}/0");
        out.insert(at.clone());
        walk(docs, id, items, &at, depth.saturating_add(1), out);
    }
    for part in node
        .get("allOf")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        walk(docs, id, part, prefix, depth.saturating_add(1), out);
    }
}

/// The fields of the records of `exchange`: those of its schema.
fn fields(exchange: Exchange) -> BTreeSet<String> {
    let docs = schemas();
    let id = read_json(&repo().join("schemas").join(exchange.schema_file()))["$id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut out = BTreeSet::new();
    walk(&docs, &id, &docs[&id], "", 0, &mut out);
    out
}

fn names() -> &'static Names {
    Names::embedded().expect("the lists of names are valid")
}

#[test]
fn every_field_of_every_schema_has_a_name() {
    for exchange in Exchange::ALL {
        let all = fields(exchange);
        // A floor and not a count: a walk that stopped reading the schema gives a number far below
        // it. The schema of the acknowledgement has 20 fields, fewer than the three exchanges.
        let floor = if exchange == Exchange::Ack { 15 } else { 30 };
        assert!(all.len() > floor, "{}: {}", exchange.letter(), all.len());
        let unnamed: Vec<_> = all
            .iter()
            .filter(|pointer| names().lookup(exchange, pointer).is_none())
            .collect();
        assert!(
            unnamed.is_empty(),
            "exchange {}: no name for {unnamed:?}",
            exchange.letter()
        );
    }
}

#[test]
fn a_bare_followed_is_not_a_field_of_the_schema_and_has_no_name() {
    assert!(!fields(Exchange::B).contains("/followed"));
    for exchange in Exchange::ALL {
        assert_eq!(names().lookup(exchange, "/followed"), None);
    }
}

#[test]
fn every_required_item_has_a_name_and_no_name_is_for_a_field_that_does_not_exist() {
    for exchange in Exchange::ALL {
        let all = fields(exchange);
        let required = required_pointers(&repo().join("schemas"), exchange).unwrap();
        assert!(required.is_subset(&all), "{}", exchange.letter());
        for pointer in &required {
            assert!(
                names().lookup(exchange, pointer).is_some(),
                "{}: {pointer}",
                exchange.letter()
            );
        }
        // Both lists, read again: no pointer in them names a field that is not in the schema.
        for file in ["site-items.json", "chosen-items.json"] {
            let doc = read_json(&repo().join("checks").join(file));
            let list = entries_of(&doc, file, exchange);
            for entry in &list {
                let pointer = entry["pointer"].as_str().unwrap();
                assert!(
                    all.contains(pointer),
                    "{file}, exchange {}: {pointer} is no field of the schema",
                    exchange.letter()
                );
            }
        }
    }
}

#[test]
fn the_items_that_the_site_states_are_named_by_their_labels_in_the_site_list() {
    let doc = read_json(&repo().join("checks/site-items.json"));
    let mut seen = 0;
    for exchange in Exchange::ALL {
        for entry in &entries_of(&doc, "site-items.json", exchange) {
            let (item, pointer) = (
                entry["item"].as_str().unwrap(),
                entry["pointer"].as_str().unwrap(),
            );
            assert_eq!(names().lookup(exchange, pointer), Some(item));
            seen += 1;
        }
    }
    assert!(seen > 60, "{seen}");
}

#[test]
fn a_field_that_the_site_does_not_state_has_a_name_of_the_chosen_list() {
    let site = read_json(&repo().join("checks/site-items.json"));
    let site_pointers: BTreeSet<&str> = site["exchanges"]["A"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["pointer"].as_str().unwrap())
        .collect();
    // The limits statement is a field that this repository chose.
    assert!(!site_pointers.contains("/delegated_scope/may_change"));
    assert_eq!(
        names().lookup(Exchange::A, "/delegated_scope/may_change"),
        Some("A4 delegated scope: what the recipient may change")
    );
    // So are the origin of a requirement of a handoff and the derivation of a handoff.
    assert_eq!(
        names().lookup(Exchange::C, "/requirements/0/origin"),
        Some("C origin of an inherited requirement")
    );
    assert_eq!(
        names().lookup(Exchange::C, "/derivation"),
        Some("C derivation: a handoff is derived or delegated work")
    );
    // No pointer of the chosen list is one of the site list.
    let chosen = read_json(&repo().join("checks/chosen-items.json"));
    for exchange in Exchange::ALL {
        let letter = exchange.letter().to_string();
        let site_entries = entries_of(&site, "site-items.json", exchange);
        let site_here: BTreeSet<&str> = site_entries
            .iter()
            .map(|entry| entry["pointer"].as_str().unwrap())
            .collect();
        for entry in chosen["exchanges"][&letter].as_array().unwrap() {
            assert!(!site_here.contains(entry["pointer"].as_str().unwrap()));
        }
    }
}

/// The directory of refused cases, changed cases or accepted cases of exchange `exchange`.
fn case_dir(exchange: Exchange, kind: &str) -> PathBuf {
    repo()
        .join("examples")
        .join(exchange.example_dir())
        .join(kind)
}

/// The number of cases, the `<name>.json` files that are no expect file, in the directories of
/// `kind` of `exchanges`.
fn cases_of(exchanges: &[Exchange], kind: &str) -> usize {
    exchanges
        .iter()
        .flat_map(|exchange| fs::read_dir(case_dir(*exchange, kind)).unwrap())
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            let name = name.to_string_lossy();
            Path::new(&*name)
                .extension()
                .is_some_and(|ext| ext == "json")
                && !name.ends_with(".expect.json")
        })
        .count()
}

#[test]
fn the_expect_files_of_the_refused_examples_carry_the_names_that_the_validator_prints() {
    let mut checked = 0;
    for exchange in Exchange::ALL {
        for entry in fs::read_dir(case_dir(exchange, "refused")).unwrap() {
            let path = entry.unwrap().path();
            if !path.to_string_lossy().ends_with(".expect.json") {
                continue;
            }
            let expect = read_json(&path);
            let pointer = expect["pointer"].as_str().unwrap();
            assert_eq!(
                names().lookup(exchange, pointer),
                expect["item"].as_str(),
                "{}",
                path.display()
            );
            checked += 1;
        }
    }
    // Every refused case has an expect file that names an item.
    assert_eq!(checked, cases_of(&Exchange::ALL, "refused"));
}

/// Every name that the lists give to an item of `exchange`.
fn labels(exchange: Exchange) -> BTreeSet<String> {
    ["site-items.json", "chosen-items.json"]
        .iter()
        .flat_map(|file| {
            let doc = read_json(&repo().join("checks").join(file));
            entries_of(&doc, file, exchange)
                .iter()
                .map(|entry| entry["item"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The pointers that the lists of exchanges A and C of `file` both hold, and those of them that the
/// two lists name differently.
fn shared_by_a_and_c(file: &str) -> (usize, Vec<String>) {
    let doc = read_json(&repo().join("checks").join(file));
    let items = |letter: &str| -> BTreeMap<String, String> {
        doc["exchanges"][letter]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                (
                    entry["pointer"].as_str().unwrap().to_owned(),
                    entry["item"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let (a, c) = (items("A"), items("C"));
    let shared: Vec<&String> = a
        .keys()
        .filter(|pointer| c.contains_key(*pointer))
        .collect();
    let different = shared
        .iter()
        .filter(|pointer| a[**pointer] != c[**pointer])
        .map(|pointer| (*pointer).clone())
        .collect();
    (shared.len(), different)
}

#[test]
fn a_pointer_that_the_lists_of_a_and_of_c_both_hold_has_one_name_but_the_derivation() {
    // A handoff is a task, so the fields of A are the fields of C and are named alike. The
    // derivation is the one field that a handoff states otherwise: it is derived or delegated.
    assert_eq!(shared_by_a_and_c("site-items.json"), (20, vec![]));
    assert_eq!(
        shared_by_a_and_c("chosen-items.json"),
        (17, vec!["/derivation".to_owned()])
    );
}

#[test]
fn the_expect_files_of_the_changed_cases_name_an_item_of_the_lists() {
    // The item of a changed case is the item that the line names, which can be another field than
    // the one that was changed: the field that the change made missing, or an entry of a list.
    let mut checked = 0;
    let mut accepted = 0;
    for exchange in Exchange::ALL {
        let known = labels(exchange);
        for entry in fs::read_dir(case_dir(exchange, "changed")).unwrap() {
            let path = entry.unwrap().path();
            if !path.to_string_lossy().ends_with(".expect.json") {
                continue;
            }
            let expect = read_json(&path);
            match expect["item"].as_str() {
                None => {
                    assert_eq!(expect["verdict"], "accepted", "{}", path.display());
                    accepted += 1;
                }
                Some(item) => {
                    let whole_record = item == "(record)" && expect["pointer"] == "";
                    assert!(
                        whole_record || known.contains(item),
                        "{}: {item}",
                        path.display()
                    );
                    checked += 1;
                }
            }
        }
    }
    // Every changed case has an expect file, and a verdict of accepted names no item.
    assert_eq!(
        checked + accepted,
        cases_of(&Exchange::ALL, "changed"),
        "{checked} named, {accepted} accepted"
    );
}

#[test]
fn the_expect_file_of_the_bare_followed_report_names_the_item_of_the_statuses() {
    // A bare followed does not stand for the status of each requirement, and the expect file beside
    // the report says which item the command prints for it.
    let path = case_dir(Exchange::B, "changed").join("followed-instead-of-statuses.expect.json");
    let expect = read_json(&path);
    assert_eq!(expect["verdict"], "missing", "{}", path.display());
    assert!(
        labels(Exchange::B).contains(expect["item"].as_str().unwrap()),
        "{}",
        path.display()
    );
    assert_eq!(
        expect["item"].as_str(),
        names().lookup(Exchange::B, "/requirement_statuses")
    );
}
