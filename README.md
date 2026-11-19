# AEALP reference implementation

This repository holds a checker for records of the AEALP exchanges (https://aealp.org), version 0.1, which the site marks "Proposed". The site describes three exchanges: A, a task with its Policy Package; B, the work product with an Evidence Record; C, under an authorized handoff, the applicable policy, prior evidence and a bounded task passed from one agent to another. The code checks that one record carries the items each exchange requires. It does not enforce behaviour at run time: the site says a policy message is not runtime enforcement.

The content at present is the record format of each exchange, examples of records a validator accepts and refuses, the validator, and a check that runs the validator over the examples.

## Boundary

The site lists the minimum information of the Policy Package (exchange A) and of the Evidence Record (exchange B). It gives that minimum information and illustrative examples and diagrams, and no schema, no serialized record examples and no conformance tests. The record formats in `schemas/` are this repository's reading of that minimum information. The site does not define them. Where this repository requires something that the written text of the site does not state, the section "Chosen by this repository" says so.

This repository does not claim conformance to AEALP. The site says "Conformance will not be advertised before its requirements and tests exist." A record that the validator accepts has the items this repository's schemas require; that says nothing about whether it conforms to AEALP.

The site gives exchange C no list of items of its own. The schema for C is this repository's reading of sections 04 and 08, in the table for C below.

## Layout

```
schemas/                      JSON Schema 2020-12, one file per exchange; the single source
examples/<exchange>/accepted/ records the validator accepts
examples/<exchange>/refused/  records the validator refuses, one per required item
crates/aealp-check/           library and binary: the validator
crates/aealp-checks/          one binary per repository check
checks/                       one shell launcher per check
```

`<exchange>` is `exchange-a`, `exchange-b` or `exchange-c`.

All code in this repository is Rust. The files under `checks/` are shell launchers that start Rust programs and hold no logic of their own.

## The records

The tables map each item of the site to the field of the schema that carries it. A pointer such as `policy.policy_id` names a field inside an object. `[]` marks a list. A field is required unless the table says it is optional. Every identifier is a non-empty string without whitespace, and every text is a string with at least one non-whitespace character.

Fields that the tables do not list are accepted and not checked.

### Exchange A, task plus Policy Package

Schema: `schemas/exchange-a-task.schema.json`. Site: section 05.

| Site item | Field |
| --- | --- |
| 1 Protocol version and record ID | `protocol_version` (the string `0.1`), `record_id` |
| 2 Task ID and intended outcome | `task_id`, `intended_outcome` |
| 3 Policy owner or authorized delegator | `policy_authority.party_id`, `policy_authority.capacity` (`owner` or `authorized_delegator`) |
| 4 Recipient and delegated scope | `recipient.party_id`, `delegated_scope.may_change` (at least one text), optional `delegated_scope.description` |
| 5 Policy ID with an immutable version reference or digest | `policy.policy_id`, `policy.immutable_ref` |
| 6 Individually identified requirements | `requirements[]` (at least one), each with `requirement_id`, `text` (the instruction), `scope` (text: the task or artifact scope), `mandatory` (true or false), `reference` (text: the instruction or policy reference) and `verification` (text: the expected verification or evidence); optional `enforcement` |
| 7 Expected evidence | `expected_evidence[]` (at least one), each with `description` and optional `requirement_ids[]` |
| 8 Parent-task or prior-evidence references, when work is derived or delegated | `lineage`, with `parent_task_ref`, `prior_evidence_refs[]` (at least one) or both. `lineage` is required when `derivation` is `derived` or `delegated`. `derivation` (`original`, `derived` or `delegated`) is optional: absent means original work, which needs no `lineage`. |

Section 05 says each requirement identifies its task or artifact scope, whether it is mandatory, the instruction or policy reference, and the expected verification or evidence. The schema carries each as a field and checks that it is present and, for a text, not blank.

`enforcement` is optional on a requirement: `{"kind": "narrative" | "deterministic", "control": text}`. When `kind` is `deterministic`, `control` is required. Section 05 says an obligation that needs deterministic enforcement must identify the implementing control, or be escalated as unsupported. The schema models the first half: it checks that a control is named, not that it exists. "Escalated as unsupported" is carried by the status `unsupported` in exchange B and is not checked across records.

The schemas check that an immutable reference is present and non-blank. They do not check that it is immutable: a label such as `latest` is accepted. This holds for `policy.immutable_ref` in A, `policy_addressed.immutable_ref` in B and `requirements[].origin.immutable_ref` in C.

A derived task that omits `derivation` is read as original and accepted: the record states it, and the repository cannot tell.

### Exchange B, artifact references plus Evidence Record

Schema: `schemas/exchange-b-report.schema.json`. Site: section 06.

| Site item | Field |
| --- | --- |
| 1 Record, task, run and attempt IDs | `record_id`, `task_id`, `run_id`, `attempt_id` |
| 2 The policy version addressed | `policy_addressed.policy_id`, `policy_addressed.immutable_ref` |
| 3 Issuer and issuer relationship | `issuer.party_id`, `issuer.relationship` (text; the site names no vocabulary) |
| 4 Exact input and output artifact identifiers or digests | `input_artifacts[]`, `output_artifacts[]`, each with `artifact_id` (the identifier, or the digest where the artifact is identified by it) and optional `digest`. An empty list states that there are none. |
| 5 Status for each requirement | `requirement_statuses[]` (at least one), each with `requirement_id` and `status` (`met`, `not_met`, `not_evaluated` or `unsupported`) |
| 6 Method and supporting record references | `method`, `supporting_record_refs[]` (an empty list states that there are none) |
| 7 Timestamps | `timestamps.started_at`, `timestamps.completed_at`, `timestamps.issued_at`, each an RFC 3339 date-time |
| 8 Exceptions and limitations | `exceptions_and_limitations[]` (an empty list states that there are none) |
| 9 Parent and input evidence references | `parent_evidence_refs[]`, `input_evidence_refs[]` (an empty list states that there are none) |

Optional fields: `protocol_version` (the string `0.1`), and on each entry of `requirement_statuses[]`, `assigned_by` (an identifier) and `basis` (text). Section 06 says every status names who assigned it and on what basis. The schema carries both fields and does not require them.

### Exchange C, handoff

Schema: `schemas/exchange-c-handoff.schema.json`. Site: sections 04 and 08.

The site gives exchange C no list of minimum items. It says in sentences what a handoff carries. The first table holds what the site says, and the second what this repository reads into it.

What the site says:

| Site statement | Where the schema carries it |
| --- | --- |
| A handoff reuses the Policy Package and the Evidence Record, or verifiable references to them (section 04) | The record of C is the Policy Package of the child task, inline. The schema for C takes the schema for A in by reference, so every field of the table for A applies. References are not modelled. |
| A child task carries the parent obligations that apply to it, each with its origin (section 08) | `requirements[]` as in A, and each entry has `origin`. What an origin consists of is this repository's reading, below. |
| A child cannot weaken the parent obligations, and cannot receive more authority than the parent holds without an authorized, recorded policy change (section 08) | Not checked by the schema, which sees one record. The fields that a comparison of the child's record with the parent's needs are `lineage.parent_task_ref`, `requirements[].origin` and `delegated_scope.may_change`. |

This repository's reading:

| Reading | Field |
| --- | --- |
| A handoff passes work on, so it is derived or delegated work | `derivation` is required and is `derived` or `delegated`. |
| Item 8 of the Policy Package applies to every handoff | `lineage` is required, with `parent_task_ref`, `prior_evidence_refs[]` (at least one) or both. The site's item 8 reads "parent-task or prior-evidence references". |
| The origin of an obligation is the policy it comes from and the version of that policy | `requirements[].origin.policy_id` and `requirements[].origin.immutable_ref` are required. The written text says "each with its origin" and no more. The site's diagram writes "origin: POLICY-01 v1", and the site labels its diagrams illustrative. `origin.task_id` and `origin.requirement_id` are optional: the task that stated the requirement and its ID there. |

## The validator

`aealp-check` checks one record against one schema.

```
cargo run -q -p aealp-check -- --exchange a|b|c <file>
```

It prints `accepted` and exits 0. When it refuses the record it prints one line per refused item, such as `refused: missing /task_id`, `refused: missing /requirements (empty)` or `refused: invalid /requirement_statuses/0/status: ...`, and exits 1. The item is a JSON pointer. A file that cannot be read or is not JSON prints `error: ...` and exits 2.

The library function is `aealp_check::validate(exchange, &serde_json::Value) -> Result<(), Vec<Violation>>`. A `Violation` holds the pointer, the kind (missing, empty, invalid) and the schema's message. The schemas are embedded at build time from `schemas/`. `Checker::from_dir` reads them from a directory instead.

### Not checked or not modelled

The validator checks one record. It does not check or model:

- That requirement IDs are unique, that every requirement of a task has a status in its report, that the `requirement_ids` of `expected_evidence[]` name requirements of the same record (a test checks the accepted examples, the validator does not check a record), that a reference can be resolved by an authorized recipient, that timestamps are in order, or that a child task keeps the obligations and authority of its parent.
- That an immutable reference is immutable. A mutable label such as `latest` is accepted.
- That a derived task says it is derived. A derived task that omits `derivation` is read as original and accepted.
- The requirement and enforcement rules of section 05, beyond presence. The schemas check that a requirement carries a scope, a mandatory flag, a reference and a verification, and that a deterministic obligation names a control. They do not check that a scope, a reference or a control exists or means anything. "Escalated as unsupported" is carried by the status `unsupported` in exchange B, and nothing compares the requirements of a task with the statuses of its report.
- Runtime observations and external issuers. Section 06 says that where relevant they are identified separately from the agent returning the record. `issuer.relationship` is free text.
- Handoff by reference. Section 04 says a handoff may reuse the records or verifiable references to them. The schema for C takes the Policy Package inline.
- `assigned_by` and `basis` on a status. Section 06 says every status names who assigned it and on what basis. Both are optional in exchange B.
- The rules of behaviour in section 07, such as the handling of unsupported obligations, the provenance of evidence and the separation of decision states. The code checks records and does not observe behaviour.

## Chosen by this repository

The site does not state any of the following. Each is this repository's choice, with its reason.

| Choice | Reason |
| --- | --- |
| Every field name | The site gives no schema. |
| `derivation` (optional in A; required in C, as `derived` or `delegated`) | The site states item 8 as conditional on the work being derived or delegated. A record needs a way to say which it is. In A it may be left out, so that an original task needs nothing beside the minimum information. |
| `delegated_scope.may_change` | The operator of this repository ruled that a task must say what the agent may change. The site's item 4 says "delegated scope" and no more. |
| `policy_authority.capacity` as `owner` or `authorized_delegator` | Item 3 reads "Policy owner or authorized delegator". A record says which of the two the party is. |
| The names `started_at`, `completed_at` and `issued_at` | Item 7 reads "Timestamps" and names none. These say when the work began and ended and when the record was issued. |
| The status values `met`, `not_met`, `not_evaluated` and `unsupported` as the closed set | The site lists them under "Illustrative statuses" and labels them illustrative. A status needs a fixed set to be checked. |
| `protocol_version` fixed to the string `0.1` in A | The schemas read version 0.1. A record of another version is refused. In B the field is optional. |
| The field names of the requirement attributes: `text`, `scope`, `mandatory`, `reference`, `verification` | The site names the attributes in a sentence and no fields. |
| `enforcement` with `kind` and `control` | It models one sentence of section 05 as a field. |
| `origin.policy_id` and `origin.immutable_ref` required in C | The site says each obligation has its origin and does not say what an origin consists of. The diagram writes a policy and a version. |
| Lengths and formats: identifiers without whitespace, texts that are not blank, RFC 3339 timestamps, at least one entry in `requirements`, `expected_evidence`, `requirement_statuses`, `delegated_scope.may_change` and `lineage.prior_evidence_refs` | A field that is present says something. |
| The lists of exchange B that may be empty | An empty list states that there are none, which a missing list does not. |

## The examples

Each refused example is the accepted example named in its `base` with one item removed or emptied. Next to `<name>.json` in `refused/` sits `<name>.expect.json`:

```json
{
  "base": "task-original.json",
  "item": "A2 task ID",
  "pointer": "/task_id",
  "change": "removed"
}
```

`base` is a file name in `accepted/`. `pointer` is the JSON pointer of the item, with `0` for the index of a list entry. `change` is `removed` (the item is absent from the refused example) or `emptied` (the item is present and empty; an emptied `lineage` is `{}`). `item` is the label of the site item, for reports. Every item that a schema requires, at any depth, has a refused example. Where an item can fail in two ways, as a text that is removed or blank, one refused example is enough for the check, and the corpus has both.

The accepted examples:

- Exchange A: `task-original.json` is an original task with no `derivation` and no `lineage`; one requirement has a deterministic `enforcement` with a control and the other a narrative one. `task-derived.json` is derived, and its `lineage` holds the parent task only.
- Exchange C: `handoff-delegated.json` is delegated, its `lineage` holds both references and every `origin` is complete. `handoff-derived.json` is derived, its `lineage` holds prior evidence only, and one `origin` names the policy and its version and nothing else.

Each accepted example of A and C names, in `expected_evidence[].requirement_ids`, only requirement IDs of its own record.

## Checks

`checks/d2` runs the validator over the corpus.

```
./checks/d2
```

It runs from any current directory and needs `cargo`. The launcher runs `cargo run` and maps its exit status, and this mapping is the whole of the launcher's logic: the status 0, 1 or 2 is passed on, and any other status prints `unmeasured: cargo exited <n>` and exits 2.

The program prints a date line (UTC, RFC 3339) and then one of:

- `D2 passes: A <n> accepted <m> refused, B ..., C ...; control <k> of <k> accepted with the item restored`, exit 0. It is printed only when no failure was observed and nothing was unmeasured.
- One line `D2 fails: <reason>` for each failure, exit 1. The failures are: an accepted example is refused; a refused example is accepted; a refused example is refused for an item other than the one it names, or has a defect beside it; an example or an expect file is not valid JSON; an exchange has no accepted or no refused example; an expect file is missing, has no refused example, or does not match its example; an item that the schema of an exchange requires is named by no expect file of that exchange (`D2 fails: no refused example for <pointer> in exchange <X>`).
- `unmeasured: <reason>`, exit 2. The repository cannot be read, an unreadable file among them, or a schema does not compile, or a control was refused, or the arguments are bad.

When a failure was observed the exit code is 1, even if something else could not be measured, and the `unmeasured:` lines are printed as well. The exit code is 2 only when no failure was observed and something could not be measured.

The check derives the required pointers of each exchange from its schema: every `required` entry at any depth, through `properties`, `items`, `allOf`, `$ref` and `if`/`then`. The alternatives of `anyOf` are not required items.

The control puts the named item back into each refused example, taking it from the base, and expects the validator to accept the result. A control that is refused means the check cannot measure.

## Development

```
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

The tests of the launcher start `cargo` in scratch copies of the workspace.

## Licence

Apache License 2.0, in `LICENSE`.
