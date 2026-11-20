//! The names under which the validator refuses an item: every field of the schemas has one, the
//! names that the site lists are the labels of `checks/site-items.json`, and the expect files of
//! the refused examples carry the names that the validator prints.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use aealp_check::{Exchange, Level, Names};
use aealp_checks::required::required_pointers;
use serde_json::Value;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The schema files that describe the records of `exchange`: one, and for exchange B the schema of
/// the lighter level as well.
fn schema_files(exchange: Exchange) -> Vec<&'static str> {
    let mut files = vec![exchange.schema_file()];
    if exchange.schema_file_at(Level::Light) != exchange.schema_file() {
        files.push(exchange.schema_file_at(Level::Light));
    }
    files
}

fn schemas() -> BTreeMap<String, Value> {
    Exchange::ALL
        .iter()
        .flat_map(|exchange| schema_files(*exchange))
        .map(|file| {
            let doc = read_json(&repo().join("schemas").join(file));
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
        walk(docs, target, node, prefix, depth + 1, out);
    }
    if let Some(properties) = node.get("properties").and_then(Value::as_object) {
        for (name, child) in properties {
            let at = format!("{prefix}/{name}");
            out.insert(at.clone());
            walk(docs, id, child, &at, depth + 1, out);
        }
    }
    if let Some(items) = node.get("items") {
        let at = format!("{prefix}/0");
        out.insert(at.clone());
        walk(docs, id, items, &at, depth + 1, out);
    }
    for part in node
        .get("allOf")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        walk(docs, id, part, prefix, depth + 1, out);
    }
}

/// The fields of the records of `exchange`: those of each of its schemas, so that a field that
/// only the lighter level of a report describes is one of exchange B.
fn fields(exchange: Exchange) -> BTreeSet<String> {
    let docs = schemas();
    let mut out = BTreeSet::new();
    for file in schema_files(exchange) {
        let doc = read_json(&repo().join("schemas").join(file));
        let id = doc["$id"].as_str().unwrap().to_owned();
        walk(&docs, &id, &docs[&id], "", 0, &mut out);
    }
    out
}

/// The fields that the schema in `file` describes, for one schema alone.
fn fields_of(file: &str) -> BTreeSet<String> {
    let docs = schemas();
    let id = read_json(&repo().join("schemas").join(file))["$id"]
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
        assert!(all.len() > 30, "{}: {}", exchange.letter(), all.len());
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
fn every_field_of_the_lighter_schema_has_the_name_of_the_detailed_one_and_followed_is_named() {
    let light = fields_of(Exchange::B.schema_file_at(Level::Light));
    let detailed = fields_of(Exchange::B.schema_file());
    // The one field that the lighter level adds.
    assert_eq!(
        light.difference(&detailed).collect::<Vec<_>>(),
        ["/followed"]
    );
    assert_eq!(detailed.difference(&light).count(), 0);
    for pointer in &light {
        assert!(names().lookup(Exchange::B, pointer).is_some(), "{pointer}");
    }
    // `followed` belongs to site item 5, and the site does not state it.
    let name = names().lookup(Exchange::B, "/followed").unwrap();
    assert_eq!(
        name,
        "B5 status for each requirement: bare confirmation of the lighter level"
    );
    let status = names()
        .lookup(Exchange::B, "/requirement_statuses")
        .unwrap();
    assert!(name.starts_with(&format!("{status}: ")));
    let site = read_json(&repo().join("checks/site-items.json"));
    assert!(site["exchanges"]["B"]
        .as_array()
        .unwrap()
        .iter()
        .all(|entry| entry["pointer"] != "/followed"));
    // And it is a name of exchange B only.
    assert_eq!(names().lookup(Exchange::A, "/followed"), None);
    assert_eq!(names().lookup(Exchange::C, "/followed"), None);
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
            let list = doc["exchanges"][exchange.letter().to_string()]
                .as_array()
                .unwrap_or_else(|| panic!("{file} has no list for {}", exchange.letter()));
            for entry in list {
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
        for entry in doc["exchanges"][exchange.letter().to_string()]
            .as_array()
            .unwrap()
        {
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
        let site_here: BTreeSet<&str> = site["exchanges"][&letter]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["pointer"].as_str().unwrap())
            .collect();
        for entry in chosen["exchanges"][&letter].as_array().unwrap() {
            assert!(!site_here.contains(entry["pointer"].as_str().unwrap()));
        }
    }
}

/// The directories of refused cases, changed cases and accepted cases of exchange `exchange`, with
/// the exchange that the names are those of: the lighter level of exchange B is a directory of
/// its own.
fn case_dirs(exchange: Exchange, kind: &str) -> Vec<PathBuf> {
    let dir = repo().join("examples").join(exchange.example_dir());
    let mut dirs = vec![dir.join(kind)];
    if exchange == Exchange::B {
        dirs.push(dir.join("light").join(kind));
    }
    dirs
}

/// The number of cases, the `<name>.json` files that are no expect file, in the directories of
/// `kind` of `exchanges`.
fn cases_of(exchanges: &[Exchange], kind: &str) -> usize {
    exchanges
        .iter()
        .flat_map(|exchange| case_dirs(*exchange, kind))
        .flat_map(|dir| fs::read_dir(dir).unwrap())
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            let name = name.to_string_lossy();
            name.ends_with(".json") && !name.ends_with(".expect.json")
        })
        .count()
}

#[test]
fn the_expect_files_of_the_refused_examples_carry_the_names_that_the_validator_prints() {
    let mut checked = 0;
    for exchange in Exchange::ALL {
        for entry in case_dirs(exchange, "refused")
            .into_iter()
            .flat_map(|dir| fs::read_dir(dir).unwrap())
        {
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
            doc["exchanges"][exchange.letter().to_string()]
                .as_array()
                .unwrap()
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
        for entry in case_dirs(exchange, "changed")
            .into_iter()
            .flat_map(|dir| fs::read_dir(dir).unwrap())
        {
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
fn the_expect_file_of_a_report_that_is_read_at_the_detailed_level_names_an_item_of_the_lists() {
    // The bare-followed report is accepted at the lighter level, and the expect file beside it says
    // what the command prints for it at the detailed level.
    let dir = repo().join("examples/exchange-b/light/accepted");
    let mut checked = 0;
    let mut accepted = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.to_string_lossy().ends_with(".expect.json") {
            continue;
        }
        let expect = read_json(&path);
        // D4 takes `accepted` there too: the report is then accepted at the detailed level, and
        // names no item.
        if expect["verdict"] == "accepted" {
            accepted += 1;
            continue;
        }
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
        checked += 1;
    }
    // The reports that are read at the detailed level are the ones that have an expect file.
    assert_eq!((checked, accepted), (1, 0));
}
