//! Unit tests for `validate`, on the examples under `examples/` and on records changed in memory.

use aealp_check::{validate, validate_at, Checker, Exchange, Level, ViolationKind};
use serde_json::{json, Value};

mod common;
use common::{read_json, repo};

fn example(exchange: Exchange, kind: &str, name: &str) -> Value {
    let path = repo()
        .join("examples")
        .join(exchange.example_dir())
        .join(kind)
        .join(name);
    read_json(&path)
}

fn pointers(exchange: Exchange, record: &Value) -> Vec<(String, ViolationKind)> {
    match validate(exchange, record) {
        Ok(()) => Vec::new(),
        Err(violations) => violations
            .into_iter()
            .map(|v| (v.pointer, v.kind))
            .collect(),
    }
}

fn without(mut record: Value, pointer: &str) -> Value {
    let split = pointer.rfind('/').expect("pointer");
    let parent = record.pointer_mut(&pointer[..split]).expect("parent");
    parent
        .as_object_mut()
        .expect("object")
        .remove(&pointer[split + 1..]);
    record
}

#[test]
fn accepted_examples_are_accepted() {
    for (exchange, name) in [
        (Exchange::A, "task-original.json"),
        (Exchange::A, "task-derived.json"),
        (Exchange::B, "report-minimal.json"),
        (Exchange::B, "report-detailed.json"),
        (Exchange::C, "handoff-delegated.json"),
        (Exchange::C, "handoff-derived.json"),
    ] {
        let record = example(exchange, "accepted", name);
        assert_eq!(validate(exchange, &record), Ok(()), "{name}");
    }
}

#[test]
fn refused_example_names_the_missing_item() {
    let record = example(Exchange::A, "refused", "missing-task-id.json");
    assert_eq!(
        pointers(Exchange::A, &record),
        vec![("/task_id".to_owned(), ViolationKind::Missing)]
    );

    let record = example(Exchange::B, "refused", "missing-timestamps-issued-at.json");
    assert_eq!(
        pointers(Exchange::B, &record),
        vec![("/timestamps/issued_at".to_owned(), ViolationKind::Missing)]
    );

    let record = example(Exchange::C, "refused", "missing-requirements-0-origin.json");
    assert_eq!(
        pointers(Exchange::C, &record),
        vec![("/requirements/0/origin".to_owned(), ViolationKind::Missing)]
    );
}

#[test]
fn violation_line_reads_refused_missing_pointer() {
    let record = example(Exchange::A, "refused", "missing-task-id.json");
    let violations = validate(Exchange::A, &record).expect_err("refused");
    assert_eq!(violations[0].refusal_line(), "refused: missing /task_id");
}

#[test]
fn delegated_scope_must_say_what_the_recipient_may_change() {
    let accepted = example(Exchange::A, "accepted", "task-original.json");

    let removed = without(accepted.clone(), "/delegated_scope/may_change");
    assert_eq!(
        pointers(Exchange::A, &removed),
        vec![(
            "/delegated_scope/may_change".to_owned(),
            ViolationKind::Missing
        )]
    );

    for empty in [json!([]), json!([""]), json!(["   "])] {
        let mut record = accepted.clone();
        record["delegated_scope"]["may_change"] = empty;
        let found = pointers(Exchange::A, &record);
        assert!(
            found
                .iter()
                .any(|(p, _)| p.starts_with("/delegated_scope/may_change")),
            "{found:?}"
        );
    }
}

#[test]
fn emptied_item_is_reported_as_empty() {
    let mut record = example(Exchange::A, "accepted", "task-original.json");
    record["requirements"] = json!([]);
    assert_eq!(
        pointers(Exchange::A, &record),
        vec![("/requirements".to_owned(), ViolationKind::Empty)]
    );
}

#[test]
fn parent_references_are_required_only_for_derived_or_delegated_work() {
    // Original work needs no lineage, with the derivation stated or left out.
    let original = example(Exchange::A, "accepted", "task-original.json");
    assert!(original.get("derivation").is_none());
    assert!(original.get("lineage").is_none());
    assert_eq!(validate(Exchange::A, &original), Ok(()));
    let mut declared = original;
    declared["derivation"] = json!("original");
    assert_eq!(validate(Exchange::A, &declared), Ok(()));

    // Derived or delegated work needs it.
    let derived = example(Exchange::A, "accepted", "task-derived.json");
    let lacking = without(derived.clone(), "/lineage");
    assert_eq!(
        pointers(Exchange::A, &lacking),
        vec![("/lineage".to_owned(), ViolationKind::Missing)]
    );
    let mut delegated = lacking;
    delegated["derivation"] = json!("delegated");
    assert_eq!(
        pointers(Exchange::A, &delegated),
        vec![("/lineage".to_owned(), ViolationKind::Missing)]
    );

    // Either reference is enough, and so are both.
    assert_eq!(derived["lineage"], json!({"parent_task_ref": "task-0001"}));
    assert_eq!(validate(Exchange::A, &derived), Ok(()));
    let mut only_evidence = derived.clone();
    only_evidence["lineage"] = json!({"prior_evidence_refs": ["rec-b-0001"]});
    assert_eq!(validate(Exchange::A, &only_evidence), Ok(()));
    let mut both = derived.clone();
    both["lineage"] =
        json!({"parent_task_ref": "task-0001", "prior_evidence_refs": ["rec-b-0001"]});
    assert_eq!(validate(Exchange::A, &both), Ok(()));

    // Neither is not enough.
    let mut neither = derived;
    neither["lineage"] = json!({});
    assert_eq!(
        pointers(Exchange::A, &neither),
        vec![("/lineage".to_owned(), ViolationKind::Missing)]
    );
}

#[test]
fn a_derived_task_that_leaves_out_derivation_is_read_as_original_and_accepted() {
    // The record states whether it is derived, and the schema cannot tell. This test records that.
    let derived = example(Exchange::A, "accepted", "task-derived.json");
    let silent = without(without(derived, "/derivation"), "/lineage");
    assert_eq!(validate(Exchange::A, &silent), Ok(()));
}

#[test]
fn a_site_valid_minimal_original_task_is_accepted() {
    let record = json!({
        "protocol_version": "0.1",
        "record_id": "rec-1",
        "task_id": "task-1",
        "intended_outcome": "An outcome.",
        "policy_authority": {"party_id": "owner-1", "capacity": "owner"},
        "recipient": {"party_id": "agent-1"},
        "delegated_scope": {"may_change": ["nothing"]},
        "policy": {"policy_id": "policy-1", "immutable_ref": "v1"},
        "requirements": [{
            "requirement_id": "req-1",
            "text": "Do the work.",
            "scope": "The artifact.",
            "mandatory": true,
            "reference": "policy-1 rule 1",
            "verification": "A review."
        }],
        "expected_evidence": [{"description": "A review record."}]
    });
    assert_eq!(validate(Exchange::A, &record), Ok(()));
}

#[test]
fn a_requirement_identifies_scope_obligation_reference_and_verification() {
    let accepted = example(Exchange::A, "accepted", "task-original.json");
    for field in [
        "requirement_id",
        "text",
        "scope",
        "mandatory",
        "reference",
        "verification",
    ] {
        let pointer = format!("/requirements/0/{field}");
        assert_eq!(
            pointers(Exchange::A, &without(accepted.clone(), &pointer)),
            vec![(pointer, ViolationKind::Missing)],
            "{field}"
        );
    }
    for field in ["scope", "reference", "verification"] {
        for blank in ["", "   "] {
            let mut record = accepted.clone();
            record["requirements"][0][field] = json!(blank);
            let found = pointers(Exchange::A, &record);
            assert!(
                found
                    .iter()
                    .any(|(p, _)| p == &format!("/requirements/0/{field}")),
                "{field} {blank:?}: {found:?}"
            );
        }
    }
    // Mandatory is a boolean, in either value.
    for good in [json!(true), json!(false)] {
        let mut record = accepted.clone();
        record["requirements"][0]["mandatory"] = good;
        assert_eq!(validate(Exchange::A, &record), Ok(()));
    }
    for bad in [json!("yes"), json!(1), json!(null)] {
        let mut record = accepted.clone();
        record["requirements"][0]["mandatory"] = bad.clone();
        assert_eq!(
            pointers(Exchange::A, &record),
            vec![(
                "/requirements/0/mandatory".to_owned(),
                ViolationKind::Invalid
            )],
            "{bad}"
        );
    }
}

#[test]
fn a_deterministic_obligation_names_its_control() {
    let accepted = example(Exchange::A, "accepted", "task-original.json");
    assert_eq!(
        accepted["requirements"][0]["enforcement"]["kind"],
        "deterministic"
    );
    assert_eq!(
        accepted["requirements"][1]["enforcement"],
        json!({"kind": "narrative"})
    );
    assert_eq!(validate(Exchange::A, &accepted), Ok(()));

    // Enforcement is optional.
    assert_eq!(
        validate(
            Exchange::A,
            &without(accepted.clone(), "/requirements/0/enforcement")
        ),
        Ok(())
    );

    // A deterministic obligation without a control, or with a blank one, is refused.
    let lacking = without(accepted.clone(), "/requirements/0/enforcement/control");
    assert_eq!(
        pointers(Exchange::A, &lacking),
        vec![(
            "/requirements/0/enforcement/control".to_owned(),
            ViolationKind::Missing
        )]
    );
    for blank in ["", "  "] {
        let mut record = accepted.clone();
        record["requirements"][0]["enforcement"]["control"] = json!(blank);
        let found = pointers(Exchange::A, &record);
        assert!(
            found
                .iter()
                .all(|(p, _)| p == "/requirements/0/enforcement/control")
                && !found.is_empty(),
            "{blank:?}: {found:?}"
        );
    }

    // A narrative obligation needs none, and may name one.
    let mut narrative = accepted.clone();
    narrative["requirements"][0]["enforcement"] = json!({"kind": "narrative"});
    assert_eq!(validate(Exchange::A, &narrative), Ok(()));
    narrative["requirements"][0]["enforcement"] =
        json!({"kind": "narrative", "control": "a-check"});
    assert_eq!(validate(Exchange::A, &narrative), Ok(()));

    // The kind is one of the two, and present when enforcement is.
    let mut other = accepted.clone();
    other["requirements"][0]["enforcement"]["kind"] = json!("manual");
    assert_eq!(
        pointers(Exchange::A, &other),
        vec![(
            "/requirements/0/enforcement/kind".to_owned(),
            ViolationKind::Invalid
        )]
    );
    let kindless = without(accepted, "/requirements/0/enforcement/kind");
    assert_eq!(
        pointers(Exchange::A, &kindless),
        vec![(
            "/requirements/0/enforcement/kind".to_owned(),
            ViolationKind::Missing
        )]
    );
}

#[test]
fn an_immutable_reference_is_checked_for_presence_and_not_for_being_immutable() {
    let accepted = example(Exchange::A, "accepted", "task-original.json");
    let mut mutable = accepted.clone();
    mutable["policy"]["immutable_ref"] = json!("latest");
    assert_eq!(validate(Exchange::A, &mutable), Ok(()));
    for (blank, kind) in [
        ("", ViolationKind::Empty),
        (" ", ViolationKind::Invalid),
        ("v 1", ViolationKind::Invalid),
    ] {
        let mut record = accepted.clone();
        record["policy"]["immutable_ref"] = json!(blank);
        assert_eq!(
            pointers(Exchange::A, &record),
            vec![("/policy/immutable_ref".to_owned(), kind)],
            "{blank:?}"
        );
    }
}

/// Which identifiers of a record to hold to the rule, and in which schema.
struct IdentifierCase {
    schema: &'static str,
    exchange: Exchange,
    level: Level,
    /// A record that is accepted at `level`, in `examples/<exchange>/accepted/`.
    example: &'static str,
    /// Fields of it that hold an identifier, as JSON pointers.
    pointers: &'static [&'static str],
}

/// An identifier is a string of at least one character and no whitespace. The rule is written in
/// `$defs/identifier` of the schema of A, of the schema of B and of the schema of B at the lighter
/// level, and the schema of C reads the four identifiers of an origin through the one of A. A
/// blank, a whitespace and a value that is not a string is refused for an identifier of each of
/// them, so that weakening the rule in any one of the four schemas fails here.
#[test]
fn every_identifier_is_a_string_of_one_character_or_more_without_whitespace() {
    let cases = [
        IdentifierCase {
            schema: "A",
            exchange: Exchange::A,
            level: Level::Detailed,
            example: "task-original.json",
            pointers: &["/record_id", "/task_id", "/policy/policy_id"],
        },
        IdentifierCase {
            schema: "B",
            exchange: Exchange::B,
            level: Level::Detailed,
            example: "report-minimal.json",
            pointers: &["/record_id", "/policy_addressed/immutable_ref"],
        },
        IdentifierCase {
            schema: "B at the lighter level",
            exchange: Exchange::B,
            level: Level::Light,
            example: "report-minimal.json",
            pointers: &["/record_id", "/policy_addressed/immutable_ref"],
        },
        IdentifierCase {
            schema: "C",
            exchange: Exchange::C,
            level: Level::Detailed,
            example: "handoff-delegated.json",
            pointers: &[
                "/requirements/0/origin/policy_id",
                "/requirements/0/origin/immutable_ref",
                "/requirements/0/origin/task_id",
                "/requirements/0/origin/requirement_id",
            ],
        },
    ];
    // Every case is run, so that a weakened rule shows each schema that reads it.
    let mut wrong = Vec::new();
    for case in cases {
        let accepted = example(case.exchange, "accepted", case.example);
        assert_eq!(
            validate_at(case.exchange, case.level, &accepted),
            Ok(()),
            "{}",
            case.schema
        );
        for pointer in case.pointers {
            for (value, kind) in [
                (json!(""), ViolationKind::Empty),
                (json!(" "), ViolationKind::Invalid),
                (json!("a b"), ViolationKind::Invalid),
                (json!("\t"), ViolationKind::Invalid),
                (json!(5), ViolationKind::Invalid),
            ] {
                let mut record = accepted.clone();
                *record.pointer_mut(pointer).expect("pointer") = value.clone();
                let found: Vec<(String, ViolationKind)> =
                    match validate_at(case.exchange, case.level, &record) {
                        Ok(()) => Vec::new(),
                        Err(violations) => violations
                            .into_iter()
                            .map(|v| (v.pointer, v.kind))
                            .collect(),
                    };
                if found != [((*pointer).to_owned(), kind)] {
                    wrong.push(format!("{}: {pointer} {value}: {found:?}", case.schema));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_handoff_is_derived_or_delegated_and_names_a_parent_task_or_prior_evidence() {
    let handoff = example(Exchange::C, "accepted", "handoff-delegated.json");
    assert_eq!(validate(Exchange::C, &handoff), Ok(()));

    // Either reference alone is enough in A. In C the prior evidence is required and the parent
    // task is optional.
    for item in ["/lineage/parent_task_ref", "/lineage/prior_evidence_refs"] {
        let record = without(handoff.clone(), item);
        assert_eq!(validate(Exchange::A, &record), Ok(()), "A, without {item}");
    }
    let without_parent = without(handoff.clone(), "/lineage/parent_task_ref");
    assert_eq!(validate(Exchange::C, &without_parent), Ok(()));
    let derived = example(Exchange::C, "accepted", "handoff-derived.json");
    assert_eq!(
        derived["lineage"],
        json!({"prior_evidence_refs": ["rec-b-0001"]})
    );
    assert_eq!(validate(Exchange::C, &derived), Ok(()));

    // A lineage with the parent task only is refused in C, for the prior evidence, and is the
    // refused example of that item.
    let parent_only = without(handoff.clone(), "/lineage/prior_evidence_refs");
    assert_eq!(
        parent_only["lineage"],
        json!({"parent_task_ref": "task-0001"})
    );
    assert_eq!(
        pointers(Exchange::C, &parent_only),
        vec![(
            "/lineage/prior_evidence_refs".to_owned(),
            ViolationKind::Missing
        )]
    );
    assert_eq!(
        example(
            Exchange::C,
            "refused",
            "missing-lineage-prior-evidence-refs.json"
        ),
        parent_only
    );
    // The prior evidence that is there is held to the rules of A: at least one entry, and
    // identifiers without whitespace.
    let mut no_entries = handoff.clone();
    no_entries["lineage"]["prior_evidence_refs"] = json!([]);
    assert_eq!(
        pointers(Exchange::C, &no_entries),
        vec![(
            "/lineage/prior_evidence_refs".to_owned(),
            ViolationKind::Empty
        )]
    );
    let mut spaced = handoff.clone();
    spaced["lineage"]["prior_evidence_refs"] = json!(["rec b"]);
    assert_eq!(
        pointers(Exchange::C, &spaced),
        vec![(
            "/lineage/prior_evidence_refs/0".to_owned(),
            ViolationKind::Invalid
        )]
    );

    // Neither is refused: the lineage is removed, or empty. An empty lineage lacks the prior
    // evidence too, and is one violation, for the lineage.
    let removed = without(handoff.clone(), "/lineage");
    assert_eq!(
        pointers(Exchange::C, &removed),
        vec![("/lineage".to_owned(), ViolationKind::Missing)]
    );
    let mut emptied = handoff.clone();
    emptied["lineage"] = json!({});
    assert_eq!(
        pointers(Exchange::C, &emptied),
        vec![("/lineage".to_owned(), ViolationKind::Missing)]
    );
    assert_eq!(
        pointers(Exchange::A, &emptied),
        vec![("/lineage".to_owned(), ViolationKind::Missing)]
    );

    // The derivation is required in C, and is not original.
    let record = without(handoff.clone(), "/derivation");
    assert_eq!(validate(Exchange::A, &record), Ok(()));
    assert_eq!(
        pointers(Exchange::C, &record),
        vec![("/derivation".to_owned(), ViolationKind::Missing)]
    );
    let mut record = handoff;
    record["derivation"] = json!("original");
    assert_eq!(
        pointers(Exchange::C, &record),
        vec![("/derivation".to_owned(), ViolationKind::Invalid)]
    );
}

#[test]
fn a_handoff_names_the_policy_and_version_each_requirement_comes_from() {
    let handoff = example(Exchange::C, "accepted", "handoff-delegated.json");

    // A requirement without an origin is refused in C and accepted in A.
    let record = without(handoff.clone(), "/requirements/1/origin");
    assert_eq!(validate(Exchange::A, &record), Ok(()));
    assert_eq!(
        pointers(Exchange::C, &record),
        vec![("/requirements/1/origin".to_owned(), ViolationKind::Missing)]
    );

    // The policy and its version are required.
    for item in ["policy_id", "immutable_ref"] {
        let pointer = format!("/requirements/0/origin/{item}");
        let record = without(handoff.clone(), &pointer);
        assert_eq!(
            pointers(Exchange::C, &record),
            vec![(pointer, ViolationKind::Missing)],
            "{item}"
        );
    }

    // The task and the requirement there are optional.
    let mut record = handoff;
    record["requirements"][0]["origin"] = json!({"policy_id": "POLICY-01", "immutable_ref": "v1"});
    assert_eq!(validate(Exchange::C, &record), Ok(()));
    let derived = example(Exchange::C, "accepted", "handoff-derived.json");
    assert_eq!(
        derived["requirements"][1]["origin"],
        json!({"policy_id": "policy-release-notes", "immutable_ref": derived["policy"]["immutable_ref"]})
    );
}

#[test]
fn status_is_one_of_the_four_values() {
    for status in ["met", "not_met", "not_evaluated", "unsupported"] {
        let mut record = example(Exchange::B, "accepted", "report-minimal.json");
        record["requirement_statuses"][0]["status"] = json!(status);
        assert_eq!(validate(Exchange::B, &record), Ok(()), "{status}");
    }
    for status in ["followed", "Met", ""] {
        let mut record = example(Exchange::B, "accepted", "report-minimal.json");
        record["requirement_statuses"][0]["status"] = json!(status);
        assert_eq!(
            pointers(Exchange::B, &record),
            vec![(
                "/requirement_statuses/0/status".to_owned(),
                ViolationKind::Invalid
            )],
            "{status:?}"
        );
    }
}

#[test]
fn at_the_detailed_level_each_status_names_who_assigned_it_and_on_what_basis() {
    for name in ["report-detailed.json", "report-minimal.json"] {
        let record = example(Exchange::B, "accepted", name);
        for entry in record["requirement_statuses"].as_array().unwrap() {
            assert!(entry.get("assigned_by").is_some(), "{name}");
            assert!(entry.get("basis").is_some(), "{name}");
        }
        assert_eq!(validate(Exchange::B, &record), Ok(()), "{name}");
    }
    for field in ["assigned_by", "basis"] {
        let record = example(Exchange::B, "accepted", "report-minimal.json");
        let pointer = format!("/requirement_statuses/1/{field}");
        assert_eq!(
            pointers(Exchange::B, &without(record, &pointer)),
            vec![(pointer, ViolationKind::Missing)],
            "{field}"
        );
    }
}

#[test]
fn a_status_without_an_assigner_or_a_basis_is_one_line_for_each_status_and_each_field() {
    let record = example(Exchange::B, "light/accepted", "report-statuses.json");
    assert_eq!(
        pointers(Exchange::B, &record),
        vec![
            (
                "/requirement_statuses/0/assigned_by".to_owned(),
                ViolationKind::Missing
            ),
            (
                "/requirement_statuses/0/basis".to_owned(),
                ViolationKind::Missing
            ),
            (
                "/requirement_statuses/1/assigned_by".to_owned(),
                ViolationKind::Missing
            ),
            (
                "/requirement_statuses/1/basis".to_owned(),
                ViolationKind::Missing
            ),
        ]
    );
}

#[test]
fn timestamps_are_rfc_3339() {
    let mut record = example(Exchange::B, "accepted", "report-minimal.json");
    record["timestamps"]["issued_at"] = json!("yesterday");
    assert_eq!(
        pointers(Exchange::B, &record),
        vec![("/timestamps/issued_at".to_owned(), ViolationKind::Invalid)]
    );
}

#[test]
fn a_record_that_is_not_an_object_is_refused_as_a_whole() {
    for exchange in Exchange::ALL {
        assert_eq!(
            pointers(exchange, &json!("a string")),
            vec![(String::new(), ViolationKind::Invalid)]
        );
    }
}

#[test]
fn a_wrong_protocol_version_is_refused() {
    let mut record = example(Exchange::A, "accepted", "task-original.json");
    record["protocol_version"] = json!("0.2");
    assert_eq!(
        pointers(Exchange::A, &record),
        vec![("/protocol_version".to_owned(), ViolationKind::Invalid)]
    );
}

#[test]
fn a_member_of_an_object_that_is_missing_as_a_whole_is_not_a_line_of_its_own() {
    let handoff = example(Exchange::C, "accepted", "handoff-delegated.json");
    // An empty lineage lacks both references and the prior evidence: one line, for the lineage.
    // What else is wrong with the record is still reported.
    let mut record = handoff.clone();
    record["lineage"] = json!({});
    record["task_id"] = json!("task 3");
    assert_eq!(
        pointers(Exchange::C, &record),
        vec![
            ("/lineage".to_owned(), ViolationKind::Missing),
            ("/task_id".to_owned(), ViolationKind::Invalid),
        ]
    );
    // A lineage that is not empty is not missing as a whole: a parent task that is wrong and
    // prior evidence that is absent are two lines.
    let mut record = handoff;
    record["lineage"] = json!({"parent_task_ref": "task 1"});
    assert_eq!(
        pointers(Exchange::C, &record),
        vec![
            (
                "/lineage/parent_task_ref".to_owned(),
                ViolationKind::Invalid
            ),
            (
                "/lineage/prior_evidence_refs".to_owned(),
                ViolationKind::Missing
            ),
        ]
    );
}

#[test]
fn schemas_on_disk_compile_and_match_the_embedded_ones() {
    let on_disk = Checker::from_dir(&repo().join("schemas")).expect("schemas compile");
    let embedded = Checker::embedded().expect("embedded schemas compile");
    let record = example(Exchange::C, "refused", "empty-lineage.json");
    assert_eq!(
        on_disk.validate(Exchange::C, &record),
        embedded.validate(Exchange::C, &record)
    );
    // The schema of the lighter level too, read with the others or embedded.
    let with_light =
        Checker::from_dir_with_light(&repo().join("schemas")).expect("the four schemas compile");
    for name in ["report-followed.json", "report-statuses.json"] {
        let record = example(Exchange::B, "light/accepted", name);
        for level in Level::ALL {
            assert_eq!(
                with_light.validate_at(Exchange::B, level, &record),
                embedded.validate_at(Exchange::B, level, &record),
                "{name} at {level:?}"
            );
        }
    }
}

// The two levels of a report.

fn light(record: &Value) -> Vec<(String, ViolationKind)> {
    match validate_at(Exchange::B, Level::Light, record) {
        Ok(()) => Vec::new(),
        Err(violations) => violations
            .into_iter()
            .map(|v| (v.pointer, v.kind))
            .collect(),
    }
}

fn bare_followed() -> Value {
    example(Exchange::B, "light/accepted", "report-followed.json")
}

#[test]
fn the_detailed_level_is_the_default_and_the_level_is_ignored_for_a_task_and_a_handoff() {
    assert_eq!(Level::default(), Level::Detailed);
    assert_eq!(Level::parse("light"), Some(Level::Light));
    assert_eq!(Level::parse("detailed"), Some(Level::Detailed));
    for text in ["", "Light", "DETAILED", "lighter", "a"] {
        assert_eq!(Level::parse(text), None, "{text:?}");
    }
    assert_eq!(Level::Light.name(), "light");
    assert_eq!(Level::Detailed.name(), "detailed");
    let report = bare_followed();
    assert_eq!(
        validate(Exchange::B, &report),
        validate_at(Exchange::B, Level::Detailed, &report)
    );
    assert!(validate(Exchange::B, &report).is_err());
    for (exchange, kind, name) in [
        (Exchange::A, "accepted", "task-original.json"),
        (Exchange::A, "refused", "missing-task-id.json"),
        (Exchange::C, "accepted", "handoff-delegated.json"),
        (Exchange::C, "refused", "missing-lineage.json"),
    ] {
        let record = example(exchange, kind, name);
        assert_eq!(
            validate_at(exchange, Level::Light, &record),
            validate(exchange, &record),
            "{name}"
        );
    }
}

#[test]
fn a_bare_followed_stands_for_the_statuses_at_the_lighter_level_only() {
    let record = bare_followed();
    assert_eq!(record["followed"], json!(true));
    assert!(record.get("requirement_statuses").is_none());
    assert_eq!(light(&record), vec![]);
    assert_eq!(
        pointers(Exchange::B, &record),
        vec![("/requirement_statuses".to_owned(), ViolationKind::Missing)]
    );
}

#[test]
fn both_levels_require_the_nine_items_of_the_evidence_record() {
    let record = example(Exchange::B, "light/accepted", "report-statuses.json");
    for pointer in [
        "/record_id",
        "/task_id",
        "/run_id",
        "/attempt_id",
        "/policy_addressed",
        "/issuer",
        "/input_artifacts",
        "/output_artifacts",
        "/method",
        "/supporting_record_refs",
        "/timestamps",
        "/exceptions_and_limitations",
        "/parent_evidence_refs",
        "/input_evidence_refs",
    ] {
        assert_eq!(
            light(&without(record.clone(), pointer)),
            vec![(pointer.to_owned(), ViolationKind::Missing)],
            "{pointer}"
        );
        let mut followed = bare_followed();
        followed.as_object_mut().unwrap().remove(&pointer[1..]);
        assert_eq!(
            light(&followed),
            vec![(pointer.to_owned(), ViolationKind::Missing)],
            "{pointer} of a bare followed"
        );
    }
}

/// The lists of a report that may be empty: an empty list states that there are none, and a list
/// that is absent says nothing. Both levels hold the rule.
const LISTS_THAT_MAY_BE_EMPTY: [&str; 6] = [
    "/input_artifacts",
    "/output_artifacts",
    "/supporting_record_refs",
    "/exceptions_and_limitations",
    "/parent_evidence_refs",
    "/input_evidence_refs",
];

#[test]
fn an_empty_list_states_that_there_are_none_and_an_absent_list_is_missing_at_both_levels() {
    // The detailed report holds all six lists with an entry, so that setting one to `[]` changes it.
    let report = example(Exchange::B, "accepted", "report-detailed.json");
    for pointer in LISTS_THAT_MAY_BE_EMPTY {
        let list = report.pointer(pointer).and_then(Value::as_array);
        assert!(list.is_some_and(|list| !list.is_empty()), "{pointer}");
    }
    for level in Level::ALL {
        assert_eq!(
            validate_at(Exchange::B, level, &report),
            Ok(()),
            "{level:?}"
        );
        for pointer in LISTS_THAT_MAY_BE_EMPTY {
            let mut empty = report.clone();
            *empty.pointer_mut(pointer).expect("pointer") = json!([]);
            assert_eq!(
                validate_at(Exchange::B, level, &empty),
                Ok(()),
                "{pointer} at {level:?}"
            );
            assert_eq!(
                validate_at(Exchange::B, level, &without(report.clone(), pointer))
                    .unwrap_err()
                    .iter()
                    .map(|v| (v.pointer.as_str(), v.kind))
                    .collect::<Vec<_>>(),
                [(pointer, ViolationKind::Missing)],
                "{pointer} at {level:?}"
            );
        }
        // All six together are empty in one report.
        let mut none = report.clone();
        for pointer in LISTS_THAT_MAY_BE_EMPTY {
            *none.pointer_mut(pointer).expect("pointer") = json!([]);
        }
        assert_eq!(validate_at(Exchange::B, level, &none), Ok(()), "{level:?}");
    }
}

#[test]
fn a_report_with_neither_statuses_nor_followed_is_refused_for_the_statuses() {
    let mut record = bare_followed();
    record.as_object_mut().unwrap().remove("followed");
    assert_eq!(
        light(&record),
        vec![("/requirement_statuses".to_owned(), ViolationKind::Missing)]
    );
    assert_eq!(
        pointers(Exchange::B, &record),
        vec![("/requirement_statuses".to_owned(), ViolationKind::Missing)]
    );
}

#[test]
fn followed_has_one_value_and_it_is_true() {
    for value in [
        json!(false),
        json!("true"),
        json!(1),
        json!(null),
        json!([true]),
    ] {
        let mut record = bare_followed();
        record["followed"] = value.clone();
        assert_eq!(
            light(&record),
            vec![("/followed".to_owned(), ViolationKind::Invalid)],
            "{value}"
        );
        let violations = validate_at(Exchange::B, Level::Light, &record).unwrap_err();
        assert_eq!(violations[0].reason, "expected the value true", "{value}");
        // Beside statuses it is wrong too: a field that is present is held to its value.
        let mut with_statuses = example(Exchange::B, "light/accepted", "report-statuses.json");
        with_statuses["followed"] = value.clone();
        assert_eq!(
            light(&with_statuses),
            vec![("/followed".to_owned(), ViolationKind::Invalid)],
            "{value}"
        );
    }
}

#[test]
fn statuses_at_the_lighter_level_are_a_list_of_entries_with_an_id_and_a_status() {
    let statuses = example(Exchange::B, "light/accepted", "report-statuses.json");
    assert_eq!(light(&statuses), vec![]);
    // A bare followed beside statuses: both are there, and the statuses are held to their form.
    let mut both = statuses.clone();
    both["followed"] = json!(true);
    assert_eq!(light(&both), vec![]);
    both["requirement_statuses"][0]["status"] = json!("followed");
    assert_eq!(
        light(&both),
        vec![(
            "/requirement_statuses/0/status".to_owned(),
            ViolationKind::Invalid
        )]
    );
    // An empty list is empty even when followed is there.
    let mut empty = bare_followed();
    empty["requirement_statuses"] = json!([]);
    assert_eq!(
        light(&empty),
        vec![("/requirement_statuses".to_owned(), ViolationKind::Empty)]
    );
    // An entry needs its identifier and its status, and may have an assigner and a basis.
    for field in ["requirement_id", "status"] {
        let pointer = format!("/requirement_statuses/0/{field}");
        assert_eq!(
            light(&without(statuses.clone(), &pointer)),
            vec![(pointer, ViolationKind::Missing)],
            "{field}"
        );
    }
    let mut attributed = statuses;
    attributed["requirement_statuses"][0]["assigned_by"] = json!("agent-checker-1");
    attributed["requirement_statuses"][0]["basis"] = json!("A basis.");
    assert_eq!(light(&attributed), vec![]);
    attributed["requirement_statuses"][0]["basis"] = json!("   ");
    assert_eq!(
        light(&attributed),
        vec![(
            "/requirement_statuses/0/basis".to_owned(),
            ViolationKind::Invalid
        )]
    );
}

#[test]
fn every_accepted_report_of_the_detailed_level_is_accepted_at_the_lighter_level() {
    for name in ["report-detailed.json", "report-minimal.json"] {
        let record = example(Exchange::B, "accepted", name);
        assert_eq!(validate(Exchange::B, &record), Ok(()), "{name}");
        assert_eq!(light(&record), vec![], "{name}");
    }
}

#[test]
fn the_same_item_has_the_same_name_at_both_levels() {
    let names = aealp_check::Names::embedded().unwrap();
    let mut record = example(Exchange::B, "accepted", "report-detailed.json");
    record["timestamps"]["issued_at"] = json!("yesterday");
    for level in Level::ALL {
        let lines: Vec<String> = validate_at(Exchange::B, level, &record)
            .unwrap_err()
            .iter()
            .map(|v| v.item_line(Exchange::B, names))
            .collect();
        assert_eq!(lines.len(), 1, "{level:?}");
        assert!(
            lines[0].starts_with("refused: invalid B7 timestamps: issued: "),
            "{level:?}: {lines:?}"
        );
    }
    let mut record = bare_followed();
    record["followed"] = json!(false);
    let lines: Vec<String> = validate_at(Exchange::B, Level::Light, &record)
        .unwrap_err()
        .iter()
        .map(|v| v.item_line(Exchange::B, names))
        .collect();
    assert_eq!(
        lines,
        ["refused: invalid B5 status for each requirement: bare confirmation of the lighter level: expected the value true"]
    );
}

#[test]
fn a_checker_without_the_schema_of_the_lighter_level_cannot_judge_at_that_level() {
    let read = |name: &str| std::fs::read_to_string(repo().join("schemas").join(name)).unwrap();
    let checker = Checker::from_sources(
        &read(Exchange::A.schema_file()),
        &read(Exchange::B.schema_file()),
        &read(Exchange::C.schema_file()),
    )
    .unwrap();
    let violations = checker
        .validate_at(Exchange::B, Level::Light, &bare_followed())
        .unwrap_err();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].kind, ViolationKind::Schema);
    assert!(violations[0].reason.contains("lighter level"));
    // The other levels and exchanges are judged as ever.
    assert!(checker.validate(Exchange::B, &bare_followed()).is_err());
    assert_eq!(
        checker.validate_at(
            Exchange::B,
            Level::Detailed,
            &example(Exchange::B, "accepted", "report-minimal.json")
        ),
        Ok(())
    );
    // A schema of the lighter level that is not valid is an error of its own.
    let broken = Checker::from_sources_with_light(
        &read(Exchange::A.schema_file()),
        &read(Exchange::B.schema_file()),
        &read(Exchange::C.schema_file()),
        "not json",
    );
    assert!(broken.err().is_some_and(
        |why| why.contains("exchange B schema at the lighter level is not valid JSON")
    ));
}
