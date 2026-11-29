//! The corpus covers the schemas: every item a schema requires has a refused example, and one in
//! which the item is removed. The required items are derived by the library function that D2
//! itself calls. The list of items that the site states, `checks/site-items.json`, agrees with the
//! lists of required items below, and equals the lists of site labels and pointers that this file
//! pins: D2 reads that list and cannot check its own input, so a pointer taken out of it, or put
//! into it, or a label changed in it, is caught here. The same holds for the fields that
//! `checks/chosen-items.json` marks as required, which D2 reads: the site items and those
//! fields are together every item that a schema requires.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::collections::BTreeSet;
use std::fs;

use aealp_check::Exchange;
use aealp_checks::chosen;
use aealp_checks::required::required_pointers;
use aealp_checks::site;
use serde_json::json;

mod common;
use common::{read_json, repo};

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

const C_ADDS: [&str; 4] = [
    "/derivation",
    "/requirements/0/origin",
    "/requirements/0/origin/immutable_ref",
    "/requirements/0/origin/policy_id",
];

const B_REQUIRED: [&str; 28] = [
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
    "/requirement_statuses/0/assigned_by",
    "/requirement_statuses/0/basis",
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

/// The items that the schema of the acknowledgement requires.
const ACK_REQUIRED: [&str; 14] = [
    "/issued_at",
    "/issuer",
    "/issuer/party_id",
    "/issuer/relationship",
    "/policy_addressed",
    "/policy_addressed/immutable_ref",
    "/policy_addressed/policy_id",
    "/record_id",
    "/requirement_acknowledgements",
    "/requirement_acknowledgements/0/assigned_by",
    "/requirement_acknowledgements/0/basis",
    "/requirement_acknowledgements/0/requirement_id",
    "/requirement_acknowledgements/0/status",
    "/task_id",
];

#[test]
fn the_required_items_are_derived_from_the_schemas() {
    let a = set(&A_REQUIRED);
    assert_eq!(required_of(Exchange::A), a);
    assert_eq!(required_of(Exchange::B), set(&B_REQUIRED));
    assert_eq!(required_of(Exchange::Ack), set(&ACK_REQUIRED));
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

#[test]
fn every_status_of_a_report_names_who_assigned_it_and_on_what_basis_in_a_refused_example() {
    let removed = named_by_refused_examples(Exchange::B, Some("removed"));
    for pointer in [
        "/requirement_statuses/0/assigned_by",
        "/requirement_statuses/0/basis",
    ] {
        assert!(removed.contains(pointer), "{pointer}");
    }
}

#[test]
fn the_schema_requires_the_statuses_and_in_each_status_who_assigned_it_and_the_basis() {
    let schema = read_json(&repo().join("schemas").join(Exchange::B.schema_file()));
    // The statuses are required of every report, with no condition that lets another field stand
    // for them: a bare `followed` is not a field of the schema.
    assert!(schema["required"]
        .as_array()
        .unwrap()
        .contains(&json!("requirement_statuses")));
    for keyword in ["if", "then", "else", "anyOf", "oneOf"] {
        assert!(schema.get(keyword).is_none(), "{keyword}");
    }
    assert!(schema["properties"].get("followed").is_none());
    let statuses = &schema["properties"]["requirement_statuses"];
    assert_eq!(statuses["type"], "array");
    assert_eq!(statuses["minItems"], 1);
    // Each entry names the requirement, the status, who assigned it and the basis.
    assert_eq!(
        statuses["items"]["required"],
        json!(["requirement_id", "status", "assigned_by", "basis"])
    );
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
    // The site states no item for the acknowledgement, so the list has none.
    assert_eq!(site_pairs(&items, Exchange::Ack), Vec::new());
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
        (Exchange::Ack, set(&ACK_REQUIRED)),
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

fn chosen_items() -> chosen::ChosenItems {
    chosen::read(&repo()).expect("checks/chosen-items.json is a valid list")
}

/// The label and the pointer of each chosen field that the schemas of A and C require, in the order
/// of `checks/chosen-items.json`. D2 demands that a schema requires each pointer. The file is what
/// it reads and nothing in it checks it, so this list pins it, the flag of each entry included: a
/// flag taken off an entry stops the demand for that field.
const CHOSEN_A: [(&str, &str); 6] = [
    (
        "A4 delegated scope: what the recipient may change",
        "/delegated_scope/may_change",
    ),
    (
        "A3 policy owner or authorized delegator: capacity",
        "/policy_authority/capacity",
    ),
    (
        "A6 individually identified requirements: requirement text",
        "/requirements/0/text",
    ),
    (
        "A6 individually identified requirements: enforcement kind",
        "/requirements/0/enforcement/kind",
    ),
    (
        "A6 individually identified requirements: implementing control of a deterministic obligation",
        "/requirements/0/enforcement/control",
    ),
    (
        "A7 expected evidence: description",
        "/expected_evidence/0/description",
    ),
];

/// The chosen fields that C requires beside those of A.
const CHOSEN_C_ADDS: [(&str, &str); 4] = [
    (
        "C derivation: a handoff is derived or delegated work",
        "/derivation",
    ),
    (
        "C origin of an inherited requirement",
        "/requirements/0/origin",
    ),
    (
        "C origin of an inherited requirement: policy",
        "/requirements/0/origin/policy_id",
    ),
    (
        "C origin of an inherited requirement: immutable version reference or digest",
        "/requirements/0/origin/immutable_ref",
    ),
];

/// The chosen fields that B requires.
const CHOSEN_B: [(&str, &str); 5] = [
    ("B7 timestamps: started", "/timestamps/started_at"),
    ("B7 timestamps: completed", "/timestamps/completed_at"),
    ("B7 timestamps: issued", "/timestamps/issued_at"),
    (
        "B5 status for each requirement: assigned by",
        "/requirement_statuses/0/assigned_by",
    ),
    (
        "B5 status for each requirement: basis",
        "/requirement_statuses/0/basis",
    ),
];

/// The chosen fields that the schema of the acknowledgement requires, which are all the items that
/// it requires: the site states no item for it. ACK1 to ACK6 number its members.
const CHOSEN_ACK: [(&str, &str); 14] = [
    ("ACK1 record ID", "/record_id"),
    ("ACK2 task ID", "/task_id"),
    ("ACK3 policy version addressed", "/policy_addressed"),
    (
        "ACK3 policy version addressed: policy ID",
        "/policy_addressed/policy_id",
    ),
    (
        "ACK3 policy version addressed: immutable version reference or digest",
        "/policy_addressed/immutable_ref",
    ),
    ("ACK4 issuer", "/issuer"),
    ("ACK4 issuer: party", "/issuer/party_id"),
    ("ACK4 issuer relationship", "/issuer/relationship"),
    (
        "ACK5 requirement acknowledgements",
        "/requirement_acknowledgements",
    ),
    (
        "ACK5 requirement acknowledgements: requirement ID",
        "/requirement_acknowledgements/0/requirement_id",
    ),
    (
        "ACK5 requirement acknowledgements: status",
        "/requirement_acknowledgements/0/status",
    ),
    (
        "ACK5 requirement acknowledgements: assigned by",
        "/requirement_acknowledgements/0/assigned_by",
    ),
    (
        "ACK5 requirement acknowledgements: basis",
        "/requirement_acknowledgements/0/basis",
    ),
    ("ACK6 issued at", "/issued_at"),
];

/// The label and the pointer of each chosen field of one exchange that the list marks as required,
/// in the order of the file.
fn chosen_pairs(items: &chosen::ChosenItems, exchange: Exchange) -> Vec<(String, String)> {
    items[&exchange.letter()]
        .iter()
        .map(|item| (item.item.clone(), item.pointer.clone()))
        .collect()
}

#[test]
fn the_chosen_items_that_are_required_are_the_pinned_lists() {
    let items = chosen_items();
    let pinned = |list: &[(&str, &str)]| {
        list.iter()
            .map(|(label, pointer)| ((*label).to_owned(), (*pointer).to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(chosen_pairs(&items, Exchange::A), pinned(&CHOSEN_A));
    assert_eq!(chosen_pairs(&items, Exchange::B), pinned(&CHOSEN_B));
    assert_eq!(
        chosen_pairs(&items, Exchange::C),
        pinned(&[CHOSEN_A.as_slice(), CHOSEN_C_ADDS.as_slice()].concat())
    );
    assert_eq!(chosen_pairs(&items, Exchange::Ack), pinned(&CHOSEN_ACK));
}

/// The pointers of the chosen fields of one exchange that the list marks as required.
fn chosen_pointers(items: &chosen::ChosenItems, exchange: Exchange) -> BTreeSet<String> {
    items[&exchange.letter()]
        .iter()
        .map(|item| item.pointer.clone())
        .collect()
}

#[test]
fn the_site_items_and_the_chosen_items_that_are_required_are_every_required_item() {
    // Nothing that a schema requires is outside both lists, so a schema cannot lose an item that no
    // check demands, and no field is in both.
    let site = site_items();
    let chosen = chosen_items();
    for exchange in Exchange::ALL {
        let site_here = site_pointers(&site, exchange);
        let chosen_here = chosen_pointers(&chosen, exchange);
        assert!(site_here.is_disjoint(&chosen_here), "{}", exchange.letter());
        let union: BTreeSet<String> = site_here.union(&chosen_here).cloned().collect();
        assert_eq!(union, required_of(exchange), "{}", exchange.letter());
    }
}

#[test]
fn the_site_items_hold_every_numbered_item_of_the_site() {
    let items = site_items();
    for (letter, count) in [("A", 8), ("B", 9), ("C", 8)] {
        // C reuses the Policy Package, so its items are numbered as the items of A.
        let prefix = if letter == "C" { "A" } else { letter };
        for number in 1..=count {
            let label = format!("{prefix}{number} ");
            assert!(
                items[letter]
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
    assert_eq!(items["C"], items["A"]);
}

#[test]
fn the_acknowledgement_has_no_item_that_the_site_states_and_numbers_its_own_members() {
    // The site states no numbered item for the acknowledgement, so `checks/site-items.json` names
    // none. The list of chosen fields numbers the members that the schema requires, ACK1 to ACK6,
    // and each number is on a member of the pinned list.
    assert!(site_items().get("ACK").is_none_or(Vec::is_empty));
    for number in 1..=6 {
        let label = format!("ACK{number} ");
        assert!(
            CHOSEN_ACK.iter().any(|(item, _)| item.starts_with(&label)),
            "no chosen field of the acknowledgement is {label}"
        );
    }
    // Nothing else of the acknowledgement is numbered: the other fields carry the word, and no number.
    let chosen = read_json(&repo().join("checks/chosen-items.json"));
    for entry in chosen["exchanges"]["ACK"].as_array().unwrap() {
        let item = entry["item"].as_str().unwrap();
        let rest = item.strip_prefix("ACK").unwrap();
        let numbered = rest.starts_with(|c: char| c.is_ascii_digit());
        let digit = rest.chars().next().and_then(|c| c.to_digit(10));
        assert!(
            !numbered || digit.is_some_and(|n| (1..=6).contains(&n)),
            "{item}"
        );
    }
}

#[test]
fn the_schema_of_the_acknowledgement_takes_three_statuses_and_defines_no_member_of_execution() {
    let schema = read_json(&repo().join("schemas").join(Exchange::Ack.schema_file()));
    assert_eq!(
        schema["$id"],
        "urn:aealp-reference:schema:exchange-ack-acknowledgement"
    );
    let entry = &schema["properties"]["requirement_acknowledgements"];
    assert_eq!(entry["type"], "array");
    assert_eq!(entry["minItems"], 1);
    assert_eq!(
        entry["items"]["required"],
        json!(["requirement_id", "status", "assigned_by", "basis"])
    );
    // The three statuses, and none of those of a report.
    assert_eq!(
        entry["items"]["properties"]["status"]["enum"],
        json!(["supported", "unsupported", "conflicting"])
    );
    // The four members that report execution are no member of the record: none is required, none
    // has a type or a reference of its own, and each is refused with whatever value it has.
    let required = schema["required"].as_array().unwrap();
    for member in ["run_id", "attempt_id", "output_artifacts", "timestamps"] {
        assert!(!required.contains(&json!(member)), "{member}");
        assert_eq!(schema["properties"][member]["not"], json!({}), "{member}");
        let keywords: BTreeSet<&str> = schema["properties"][member]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keywords, BTreeSet::from(["description", "not"]), "{member}");
    }
    for keyword in ["if", "then", "else", "anyOf", "oneOf", "allOf", "not"] {
        assert!(schema.get(keyword).is_none(), "{keyword}");
    }
}

#[test]
fn the_accepted_acknowledgements_hold_each_status_and_one_holds_all_three() {
    let dir = repo()
        .join("examples")
        .join(Exchange::Ack.example_dir())
        .join("accepted");
    let mut each: Vec<BTreeSet<String>> = Vec::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let record = read_json(&entry.unwrap().path());
        each.push(
            record["requirement_acknowledgements"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry["status"].as_str().unwrap().to_owned())
                .collect(),
        );
    }
    for status in ["supported", "unsupported", "conflicting"] {
        assert!(
            each.iter().any(|held| held.contains(status)),
            "no accepted acknowledgement holds {status}"
        );
        assert!(
            each.iter()
                .any(|held| held.len() == 1 && held.contains(status)),
            "no accepted acknowledgement holds {status} alone"
        );
    }
    assert!(each.iter().any(|held| held.len() == 3));
}

#[test]
fn the_site_items_do_not_hold_what_this_repository_chose() {
    // These are the choices of the README section "Where the protocol is silent" that name a field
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
        "/requirements/0/origin",
        "/requirements/0/origin/policy_id",
        "/requirements/0/origin/immutable_ref",
        "/timestamps/started_at",
        "/timestamps/completed_at",
        "/timestamps/issued_at",
        "/requirement_statuses/0/assigned_by",
        "/requirement_statuses/0/basis",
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
    // The test names nothing and passes for a corpus in which no example has a `requirement_ids`,
    // so each example must name at least one requirement.
    let mut examples = 0;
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
            let mut named = 0;
            for evidence in record["expected_evidence"].as_array().expect("evidence") {
                for id in evidence["requirement_ids"].as_array().into_iter().flatten() {
                    let id = id.as_str().expect("requirement id");
                    assert!(
                        own.contains(id),
                        "{} names {id}, which is not one of its requirements {own:?}",
                        path.display()
                    );
                    named += 1;
                }
            }
            assert!(
                named > 0,
                "{} names no requirement in its expected evidence",
                path.display()
            );
            examples += 1;
        }
    }
    assert!(
        examples > 0,
        "no accepted example of exchange A or C was read"
    );
}
