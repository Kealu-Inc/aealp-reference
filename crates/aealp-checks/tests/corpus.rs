//! The corpus covers the schemas: every item a schema requires has a refused example. The required
//! items are derived by the library function that D2 itself calls.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use aealp_check::Exchange;
use aealp_checks::required::required_pointers;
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

fn named_by_refused_examples(exchange: Exchange) -> BTreeSet<String> {
    let dir = repo()
        .join("examples")
        .join(exchange.example_dir())
        .join("refused");
    fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().ends_with(".expect.json"))
        .map(|path| {
            read_json(&path)["pointer"]
                .as_str()
                .expect("pointer")
                .to_owned()
        })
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
        let named = named_by_refused_examples(exchange);
        let uncovered: Vec<_> = required.difference(&named).collect();
        assert!(
            uncovered.is_empty(),
            "exchange {}: no refused example for {uncovered:?}",
            exchange.letter()
        );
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
