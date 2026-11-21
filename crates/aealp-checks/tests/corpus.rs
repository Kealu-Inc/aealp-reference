//! The corpus covers the schemas: every item a schema requires has a refused example, and one in
//! which the item is removed. The required items are derived by the library function that D2
//! itself calls. The list of items that the site states, `checks/site-items.json`, agrees with the
//! lists of required items below, and equals the lists of site labels and pointers that this file
//! pins: D2 reads that list and cannot check its own input, so a pointer taken out of it, or put
//! into it, or a label changed in it, is caught here. The same holds for the fields that
//! `checks/chosen-items.json` marks as required, which D2 and D4 read: the site items and those
//! fields are together every item that a schema requires.

use std::collections::BTreeSet;
use std::fs;

use aealp_check::{Exchange, Level};
use aealp_checks::chosen::{self, RequiredAt};
use aealp_checks::required::{required_pointers, required_pointers_at};
use aealp_checks::site;
use serde_json::{json, Value};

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

const C_ADDS: [&str; 5] = [
    "/derivation",
    "/lineage/prior_evidence_refs",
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

/// What the lighter level of exchange B requires: the items of the detailed level, but for
/// `assigned_by` and `basis` of a status. The status of each requirement is required unless
/// `followed` stands for it (the `then` of the schema), and it is derived as required.
const B_LIGHT_REQUIRED: [&str; 26] = [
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

fn required_of_light() -> BTreeSet<String> {
    required_pointers_at(&repo().join("schemas"), Exchange::B, Level::Light)
        .expect("the schemas can be walked")
}

#[test]
fn the_required_items_of_the_lighter_level_are_derived_from_its_schema() {
    assert_eq!(required_of_light(), set(&B_LIGHT_REQUIRED));
    // The detailed level is the default, and the level is ignored for the other exchanges.
    assert_eq!(
        required_pointers_at(&repo().join("schemas"), Exchange::B, Level::Detailed).unwrap(),
        required_of(Exchange::B)
    );
    for exchange in [Exchange::A, Exchange::C] {
        assert_eq!(
            required_pointers_at(&repo().join("schemas"), exchange, Level::Light).unwrap(),
            required_of(exchange)
        );
    }
    // What the detailed level requires beyond the lighter one: who assigned a status and on what
    // basis.
    let detailed = required_of(Exchange::B);
    let light = required_of_light();
    assert!(light.is_subset(&detailed));
    assert_eq!(
        detailed.difference(&light).cloned().collect::<Vec<_>>(),
        [
            "/requirement_statuses/0/assigned_by",
            "/requirement_statuses/0/basis"
        ]
    );
}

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

/// The pointers that the expect files of the refused examples of the lighter level of exchange B
/// name, with the change that each names.
fn named_by_light_refused_examples(change: &str) -> BTreeSet<String> {
    let dir = repo().join("examples/exchange-b/light/refused");
    fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().ends_with(".expect.json"))
        .map(|path| read_json(&path))
        .filter(|expect| expect["change"] == change)
        .map(|expect| expect["pointer"].as_str().expect("pointer").to_owned())
        .collect()
}

/// `pointer` with the index of each list entry written `0`, as the required items are: the refused
/// examples at the second and the third entry of a list name `/requirement_statuses/1/status` for
/// the item `/requirement_statuses/0/status`.
fn at_the_first_entry(pointer: &str) -> String {
    pointer
        .split('/')
        .map(|token| {
            if !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit()) {
                "0"
            } else {
                token
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[test]
fn every_required_item_of_the_lighter_level_has_a_refused_example_in_which_it_is_removed() {
    let required = required_of_light();
    let removed = named_by_light_refused_examples("removed");
    let without: Vec<_> = required.difference(&removed).collect();
    assert!(without.is_empty(), "no removed example for {without:?}");
    // What the lighter level does not require has none, at any entry of a list: an example that
    // removes it is accepted.
    let removed: BTreeSet<String> = removed.iter().map(|p| at_the_first_entry(p)).collect();
    let outside: Vec<_> = removed.difference(&required).collect();
    assert!(
        outside.is_empty(),
        "{outside:?} is not required at the lighter level"
    );
}

#[test]
fn every_required_item_of_the_detailed_level_names_who_assigned_a_status_and_on_what_basis() {
    let removed = named_by_refused_examples(Exchange::B, Some("removed"));
    for pointer in [
        "/requirement_statuses/0/assigned_by",
        "/requirement_statuses/0/basis",
    ] {
        assert!(removed.contains(pointer), "{pointer}");
        assert!(!named_by_light_refused_examples("removed").contains(pointer));
    }
}

#[test]
fn the_lighter_schema_is_the_detailed_one_but_for_the_status_item() {
    let schemas = repo().join("schemas");
    let detailed = read_json(&schemas.join(Exchange::B.schema_file()));
    let light = read_json(&schemas.join(Exchange::B.schema_file_at(Level::Light)));
    let object = |doc: &Value, key: &str| doc[key].as_object().unwrap().clone();
    // Two schemas, two names; the rest of the root is the same but for the three keywords below.
    assert_ne!(detailed["$id"], light["$id"]);
    assert_ne!(detailed["title"], light["title"]);
    assert_eq!(detailed["type"], light["type"]);
    assert_eq!(detailed["$schema"], light["$schema"]);
    assert_eq!(detailed["$defs"], light["$defs"]);
    // Every property but the status item and `followed` is the same.
    let mut detailed_properties = object(&detailed, "properties");
    let mut light_properties = object(&light, "properties");
    let followed = light_properties.remove("followed").expect("followed");
    assert_eq!(followed["const"], true);
    assert!(followed.get("type").is_none());
    assert!(detailed_properties.get("followed").is_none());
    let detailed_statuses = detailed_properties.remove("requirement_statuses").unwrap();
    let light_statuses = light_properties.remove("requirement_statuses").unwrap();
    assert_eq!(detailed_properties, light_properties);
    // The status list is the same list, and its entries differ in what they require.
    for key in ["type", "minItems"] {
        assert_eq!(detailed_statuses[key], light_statuses[key], "{key}");
    }
    for field in ["requirement_id", "status", "assigned_by", "basis"] {
        let at = |doc: &Value| doc["items"]["properties"][field].clone();
        let (detailed_field, light_field) = (at(&detailed_statuses), at(&light_statuses));
        for key in ["$ref", "enum"] {
            assert_eq!(detailed_field[key], light_field[key], "{field} {key}");
        }
    }
    assert_eq!(
        detailed_statuses["items"]["required"],
        json!(["requirement_id", "status", "assigned_by", "basis"])
    );
    assert_eq!(
        light_statuses["items"]["required"],
        json!(["requirement_id", "status"])
    );
    // The required list is the same without the statuses, and the statuses are required when
    // `followed` is not there.
    let without_statuses: Vec<&Value> = detailed["required"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|name| *name != "requirement_statuses")
        .collect();
    let light_required: Vec<&Value> = light["required"].as_array().unwrap().iter().collect();
    assert_eq!(without_statuses, light_required);
    assert_eq!(light["if"], json!({"not": {"required": ["followed"]}}));
    assert_eq!(light["then"], json!({"required": ["requirement_statuses"]}));
    // Nothing else is in either schema.
    let keys =
        |doc: &Value| -> BTreeSet<String> { doc.as_object().unwrap().keys().cloned().collect() };
    let mut expected = keys(&detailed);
    expected.insert("if".to_owned());
    expected.insert("then".to_owned());
    assert_eq!(keys(&light), expected);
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
    // The lighter level requires the nine items of the Evidence Record too.
    let site = site_pointers(&items, Exchange::B);
    let light = required_of_light();
    let outside: Vec<_> = site.difference(&light).collect();
    assert!(
        outside.is_empty(),
        "site items that the lighter level does not require: {outside:?}"
    );
}

fn chosen_items() -> chosen::ChosenItems {
    chosen::read(&repo()).expect("checks/chosen-items.json is a valid list")
}

/// The label and the pointer of each chosen field that the schemas of A and C require, in the order
/// of `checks/chosen-items.json`. D2 and D4 demand that a schema requires each pointer. The file is
/// what they read and nothing in them checks it, so this list pins it, the flag of each entry
/// included: a flag taken off an entry stops the demand for that field.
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
const CHOSEN_C_ADDS: [(&str, &str); 5] = [
    (
        "A8 parent-task or prior-evidence references: prior evidence references",
        "/lineage/prior_evidence_refs",
    ),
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

/// The chosen fields that B requires, with the levels that require them: the lighter level leaves
/// who assigned a status and the basis optional.
const CHOSEN_B: [(&str, &str, RequiredAt); 5] = [
    (
        "B7 timestamps: started",
        "/timestamps/started_at",
        RequiredAt::Every,
    ),
    (
        "B7 timestamps: completed",
        "/timestamps/completed_at",
        RequiredAt::Every,
    ),
    (
        "B7 timestamps: issued",
        "/timestamps/issued_at",
        RequiredAt::Every,
    ),
    (
        "B5 status for each requirement: assigned by",
        "/requirement_statuses/0/assigned_by",
        RequiredAt::Detailed,
    ),
    (
        "B5 status for each requirement: basis",
        "/requirement_statuses/0/basis",
        RequiredAt::Detailed,
    ),
];

/// The label, the pointer and the levels of each chosen field of one exchange that the list marks
/// as required, in the order of the file.
fn chosen_triples(
    items: &chosen::ChosenItems,
    exchange: Exchange,
) -> Vec<(String, String, RequiredAt)> {
    items[&exchange.letter()]
        .iter()
        .map(|item| (item.item.clone(), item.pointer.clone(), item.at))
        .collect()
}

#[test]
fn the_chosen_items_that_are_required_are_the_pinned_lists() {
    let items = chosen_items();
    let every = |list: &[(&str, &str)]| {
        list.iter()
            .map(|(label, pointer)| {
                (
                    (*label).to_owned(),
                    (*pointer).to_owned(),
                    RequiredAt::Every,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(chosen_triples(&items, Exchange::A), every(&CHOSEN_A));
    assert_eq!(
        chosen_triples(&items, Exchange::B),
        CHOSEN_B
            .iter()
            .map(|(label, pointer, at)| ((*label).to_owned(), (*pointer).to_owned(), *at))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        chosen_triples(&items, Exchange::C),
        every(&[CHOSEN_A.as_slice(), CHOSEN_C_ADDS.as_slice()].concat())
    );
}

/// The pointers of the chosen fields of one exchange that the list marks as required at `level`.
fn chosen_pointers(
    items: &chosen::ChosenItems,
    exchange: Exchange,
    level: Level,
) -> BTreeSet<String> {
    items[&exchange.letter()]
        .iter()
        .filter(|item| item.at.holds_at(level))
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
        let chosen_here = chosen_pointers(&chosen, exchange, Level::Detailed);
        assert!(site_here.is_disjoint(&chosen_here), "{}", exchange.letter());
        let union: BTreeSet<String> = site_here.union(&chosen_here).cloned().collect();
        assert_eq!(union, required_of(exchange), "{}", exchange.letter());
    }
    // The lighter level: the site items and the chosen fields that it requires.
    let union: BTreeSet<String> = site_pointers(&site, Exchange::B)
        .union(&chosen_pointers(&chosen, Exchange::B, Level::Light))
        .cloned()
        .collect();
    assert_eq!(union, required_of_light());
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
        "/requirement_statuses/0/assigned_by",
        "/requirement_statuses/0/basis",
        "/followed",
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
