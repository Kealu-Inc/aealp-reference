//! The corpus covers the schemas: every item a schema requires has a refused example, and one in
//! which the item is removed. The required items are derived by the library function that D2
//! itself calls. The list of items that the site states, `checks/site-items.json`, agrees with the
//! lists of required items below, and equals the lists of site labels and pointers that this file
//! pins: D2 reads that list and cannot check its own input, so a pointer taken out of it, or put
//! into it, or a label changed in it, is caught here.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use aealp_check::Exchange;
use aealp_checks::required::required_pointers;
use aealp_checks::site;
use serde_json::Value;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn required_of(exchange: Exchange) -> BTreeSet<String> {
    required_pointers(&repo().join("schemas"), exchange).expect("the schemas can be walked")
}

/// The pointers that the expect files of the refused examples of `exchange` name, with the change
/// each names (`removed` or `emptied`) when `change` is `None` or only those of that change.
fn named_by_refused_examples(exchange: Exchange, change: Option<&str>) -> BTreeSet<String> {
    let dir = repo()
        .join("examples")
        .join(exchange.example_dir())
        .join("refused");
    fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().ends_with(".expect.json"))
        .map(|path| read_json(&path))
        .filter(|expect| change.is_none_or(|wanted| expect["change"] == wanted))
        .map(|expect| expect["pointer"].as_str().expect("pointer").to_owned())
        .collect()
}

fn set(pointers: &[&str]) -> BTreeSet<String> {
    pointers.iter().map(|p| (*p).to_owned()).collect()
}

const A_REQUIRED: [&str; 26] = [
    "/delegated_scope",
    "/delegated_scope/may_change",
    "/expected_evidence",
    "/expected_evidence/0/description",
    "/intended_outcome",
    "/lineage",
    "/policy",
    "/policy/immutable_ref",
    "/policy/policy_id",
    "/policy_authority",
    "/policy_authority/capacity",
    "/policy_authority/party_id",
    "/protocol_version",
    "/recipient",
    "/recipient/party_id",
    "/record_id",
    "/requirements",
    "/requirements/0/enforcement/control",
    "/requirements/0/enforcement/kind",
    "/requirements/0/mandatory",
    "/requirements/0/reference",
    "/requirements/0/requirement_id",
    "/requirements/0/scope",
    "/requirements/0/text",
    "/requirements/0/verification",
    "/task_id",
];

const C_ADDS: [&str; 5] = [
    "/derivation",
    "/lineage/prior_evidence_refs",
    "/requirements/0/origin",
    "/requirements/0/origin/immutable_ref",
    "/requirements/0/origin/policy_id",
];

const B_REQUIRED: [&str; 26] = [
    "/attempt_id",
    "/exceptions_and_limitations",
    "/input_artifacts",
    "/input_artifacts/0/artifact_id",
    "/input_evidence_refs",
    "/issuer",
    "/issuer/party_id",
    "/issuer/relationship",
    "/method",
    "/output_artifacts",
    "/output_artifacts/0/artifact_id",
    "/parent_evidence_refs",
    "/policy_addressed",
    "/policy_addressed/immutable_ref",
    "/policy_addressed/policy_id",
    "/record_id",
    "/requirement_statuses",
    "/requirement_statuses/0/requirement_id",
    "/requirement_statuses/0/status",
    "/run_id",
    "/supporting_record_refs",
    "/task_id",
    "/timestamps",
    "/timestamps/completed_at",
    "/timestamps/issued_at",
    "/timestamps/started_at",
];

#[test]
fn the_required_items_are_derived_from_the_schemas() {
    let a = set(&A_REQUIRED);
    assert_eq!(required_of(Exchange::A), a);
    assert_eq!(required_of(Exchange::B), set(&B_REQUIRED));
    let mut c = a;
    c.extend(C_ADDS.iter().map(|p| (*p).to_owned()));
    assert_eq!(required_of(Exchange::C), c);
}

#[test]
fn every_required_item_has_a_refused_example() {
    for exchange in Exchange::ALL {
        let required = required_of(exchange);
        let named = named_by_refused_examples(exchange, None);
        let uncovered: Vec<_> = required.difference(&named).collect();
        assert!(
            uncovered.is_empty(),
            "exchange {}: no refused example for {uncovered:?}",
            exchange.letter()
        );
    }
}

#[test]
fn every_required_item_has_a_refused_example_in_which_it_is_removed() {
    for exchange in Exchange::ALL {
        let required = required_of(exchange);
        let removed = named_by_refused_examples(exchange, Some("removed"));
        let without: Vec<_> = required.difference(&removed).collect();
        assert!(
            without.is_empty(),
            "exchange {}: no removed example for {without:?}",
            exchange.letter()
        );
    }
}

fn site_items() -> site::SiteItems {
    site::read(&repo()).expect("checks/site-items.json is a valid list")
}

/// The pointers of the site items of one exchange.
fn site_pointers(items: &site::SiteItems, exchange: Exchange) -> BTreeSet<String> {
    items[&exchange.letter()]
        .iter()
        .map(|item| item.pointer.clone())
        .collect()
}

/// The label and the pointer of each item that the site states for exchange A, in the order of
/// `checks/site-items.json`. D2 demands that the schema of A requires each pointer, and prints
/// each label in its reports. The file is what D2 reads and nothing in D2 checks it, so this list
/// pins it: a change to the file, to a label as much as to a pointer, changes what D2 demands or
/// says and fails the test below until this list changes with it, in the same review.
const SITE_A: [(&str, &str); 20] = [
    ("A1 protocol version", "/protocol_version"),
    ("A1 record ID", "/record_id"),
    ("A2 task ID", "/task_id"),
    ("A2 intended outcome", "/intended_outcome"),
    (
        "A3 policy owner or authorized delegator",
        "/policy_authority",
    ),
    (
        "A3 policy owner or authorized delegator: party",
        "/policy_authority/party_id",
    ),
    ("A4 recipient", "/recipient"),
    ("A4 recipient: party", "/recipient/party_id"),
    ("A4 delegated scope", "/delegated_scope"),
    (
        "A5 policy ID with immutable version reference or digest",
        "/policy",
    ),
    ("A5 policy ID", "/policy/policy_id"),
    (
        "A5 immutable version reference or digest",
        "/policy/immutable_ref",
    ),
    ("A6 individually identified requirements", "/requirements"),
    (
        "A6 individually identified requirements: requirement ID",
        "/requirements/0/requirement_id",
    ),
    (
        "A6 individually identified requirements: task or artifact scope",
        "/requirements/0/scope",
    ),
    (
        "A6 individually identified requirements: whether mandatory",
        "/requirements/0/mandatory",
    ),
    (
        "A6 individually identified requirements: instruction or policy reference",
        "/requirements/0/reference",
    ),
    (
        "A6 individually identified requirements: expected verification or evidence",
        "/requirements/0/verification",
    ),
    ("A7 expected evidence", "/expected_evidence"),
    ("A8 parent-task or prior-evidence references", "/lineage"),
];

/// The same for exchange B. The site gives exchange C no list, and a handoff reuses the Policy
/// Package, so the list of C is `SITE_A`.
const SITE_B: [(&str, &str); 23] = [
    ("B1 record ID", "/record_id"),
    ("B1 task ID", "/task_id"),
    ("B1 run ID", "/run_id"),
    ("B1 attempt ID", "/attempt_id"),
    ("B2 policy version addressed", "/policy_addressed"),
    (
        "B2 policy version addressed: policy ID",
        "/policy_addressed/policy_id",
    ),
    (
        "B2 policy version addressed: immutable version reference or digest",
        "/policy_addressed/immutable_ref",
    ),
    ("B3 issuer", "/issuer"),
    ("B3 issuer: party", "/issuer/party_id"),
    ("B3 issuer relationship", "/issuer/relationship"),
    (
        "B4 exact input artifact identifiers or digests",
        "/input_artifacts",
    ),
    (
        "B4 exact input artifact identifiers or digests: artifact",
        "/input_artifacts/0/artifact_id",
    ),
    (
        "B4 exact output artifact identifiers or digests",
        "/output_artifacts",
    ),
    (
        "B4 exact output artifact identifiers or digests: artifact",
        "/output_artifacts/0/artifact_id",
    ),
    ("B5 status for each requirement", "/requirement_statuses"),
    (
        "B5 status for each requirement: requirement ID",
        "/requirement_statuses/0/requirement_id",
    ),
    (
        "B5 status for each requirement: status",
        "/requirement_statuses/0/status",
    ),
    ("B6 method", "/method"),
    ("B6 supporting record references", "/supporting_record_refs"),
    ("B7 timestamps", "/timestamps"),
    (
        "B8 exceptions and limitations",
        "/exceptions_and_limitations",
    ),
    ("B9 parent evidence references", "/parent_evidence_refs"),
    ("B9 input evidence references", "/input_evidence_refs"),
];

/// The label and the pointer of each site item of one exchange, in the order of the file.
fn site_pairs(items: &site::SiteItems, exchange: Exchange) -> Vec<(String, String)> {
    items[&exchange.letter()]
        .iter()
        .map(|item| (item.item.clone(), item.pointer.clone()))
        .collect()
}

#[test]
fn the_site_items_are_the_pinned_lists() {
    let items = site_items();
    let pinned = |list: &[(&str, &str)]| {
        list.iter()
            .map(|(label, pointer)| ((*label).to_owned(), (*pointer).to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(site_pairs(&items, Exchange::A), pinned(&SITE_A));
    assert_eq!(site_pairs(&items, Exchange::B), pinned(&SITE_B));
    assert_eq!(site_pairs(&items, Exchange::C), pinned(&SITE_A));
}

#[test]
fn the_site_items_are_items_that_the_schemas_require() {
    let items = site_items();
    for (exchange, required) in [
        (Exchange::A, set(&A_REQUIRED)),
        (Exchange::B, set(&B_REQUIRED)),
        (Exchange::C, {
            let mut c = set(&A_REQUIRED);
            c.extend(C_ADDS.iter().map(|p| (*p).to_owned()));
            c
        }),
    ] {
        let site = site_pointers(&items, exchange);
        let outside: Vec<_> = site.difference(&required).collect();
        assert!(
            outside.is_empty(),
            "exchange {}: site items that the required items of the schema do not hold: {outside:?}",
            exchange.letter()
        );
        // The required items that D2 derives are the lists above, so the check D2 makes against the
        // site items holds for the same set.
        assert!(site.is_subset(&required_of(exchange)));
    }
}

#[test]
fn the_site_items_hold_every_numbered_item_of_the_site() {
    let items = site_items();
    for (letter, count) in [('A', 8), ('B', 9), ('C', 8)] {
        // C reuses the Policy Package, so its items are numbered as the items of A.
        let prefix = if letter == 'C' { 'A' } else { letter };
        for number in 1..=count {
            let label = format!("{prefix}{number} ");
            assert!(
                items[&letter]
                    .iter()
                    .any(|item| item.item.starts_with(&label)),
                "exchange {letter} has no site item {label}"
            );
        }
    }
}

#[test]
fn the_site_items_of_c_are_those_of_the_policy_package() {
    let items = site_items();
    assert_eq!(items[&'C'], items[&'A']);
}

#[test]
fn the_site_items_do_not_hold_what_this_repository_chose() {
    // These are the choices of the README section "Chosen by this repository" that name a field
    // of a record: the site states no field name, so the required status of each is the
    // repository's.
    let chosen = [
        "/policy_authority/capacity",
        "/delegated_scope/may_change",
        "/requirements/0/text",
        "/requirements/0/enforcement/kind",
        "/requirements/0/enforcement/control",
        "/expected_evidence/0/description",
        "/derivation",
        "/lineage/prior_evidence_refs",
        "/requirements/0/origin",
        "/requirements/0/origin/policy_id",
        "/requirements/0/origin/immutable_ref",
        "/timestamps/started_at",
        "/timestamps/completed_at",
        "/timestamps/issued_at",
    ];
    let items = site_items();
    for exchange in Exchange::ALL {
        let site = site_pointers(&items, exchange);
        for pointer in chosen {
            assert!(
                !site.contains(pointer),
                "exchange {}: {pointer} is the repository's choice and is not a site item",
                exchange.letter()
            );
        }
    }
}

#[test]
fn accepted_examples_name_only_requirements_of_their_own_record() {
    for exchange in [Exchange::A, Exchange::C] {
        let dir = repo()
            .join("examples")
            .join(exchange.example_dir())
            .join("accepted");
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let record = read_json(&path);
            let own: BTreeSet<&str> = record["requirements"]
                .as_array()
                .expect("requirements")
                .iter()
                .map(|r| r["requirement_id"].as_str().expect("requirement_id"))
                .collect();
            for evidence in record["expected_evidence"].as_array().expect("evidence") {
                for id in evidence["requirement_ids"].as_array().into_iter().flatten() {
                    let id = id.as_str().expect("requirement id");
                    assert!(
                        own.contains(id),
                        "{} names {id}, which is not one of its requirements {own:?}",
                        path.display()
                    );
                }
            }
        }
    }
}
