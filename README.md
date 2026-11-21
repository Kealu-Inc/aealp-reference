# AEALP reference implementation

This repository holds a checker for records of the AEALP exchanges (https://aealp.org), version 0.1, which the site marks "Proposed". The site describes three exchanges: A, a task with its Policy Package; B, the work product with an Evidence Record; C, under an authorized handoff, the applicable policy, prior evidence and a bounded task passed from one agent to another. The code checks that one record carries the items each exchange requires. It does not enforce behaviour at run time: the site says a policy message is not runtime enforcement.

The content at present is the record format of each exchange, examples of records a validator accepts and refuses, the validator, five checks, a skill that tells an agent how to follow the exchanges, and an installer for that skill. D2 runs the validator over the examples. D3 runs the command line of the validator over the cases of exchanges A and C and compares what it prints. D4 does the same for the reports of exchange B. D5 runs a second program, written apart from the validator, over all of those cases and compares its verdicts with the validator's. D6 runs the four steps of the installer and then three delegation prompts, each with an agent that has the skill and with an agent that does not, and passes the task that each writes through the validator.

## Boundary

The site lists the minimum information of the Policy Package (exchange A) and of the Evidence Record (exchange B). It gives that minimum information and illustrative examples and diagrams, and no schema, no serialized record examples and no conformance tests. The record formats in `schemas/` are this repository's reading of that minimum information. The site does not define them. Where this repository requires something that the written text of the site does not state, the section "Chosen by this repository" says so.

This repository does not claim conformance to AEALP. The site says "Conformance will not be advertised before its requirements and tests exist." A record that the validator accepts has the items this repository's schemas require; that says nothing about whether it conforms to AEALP.

The site gives exchange C no list of items of its own. The schema for C is this repository's reading of sections 04 and 08, in the table for C below. The site describes a handoff as passing the applicable policy, prior evidence and a bounded task, and the schema for C reads that as requiring prior evidence: a record of C without prior evidence is not a handoff in this repository's reading. That is stricter than item 8 of the site for a task, "parent-task or prior-evidence references", which exchange A takes as either.

## Layout

```
schemas/                      JSON Schema 2020-12, one file per exchange; the single source
examples/<exchange>/accepted/ records the validator accepts
examples/<exchange>/refused/  records the validator refuses, one per required item, and for a list one per required item at its second entry and one at its third
examples/<exchange>/changed/  accepted records with one item replaced or added, which D3 reads for exchanges A and C and D4 for exchange B
crates/aealp-check/           library and binary: the validator
crates/aealp-checks/          one binary per repository check (d2, d3, d4, d5, d6 and d6-install), and the program pins
crates/aealp-install/         library and binary: the installer of the skill
crates/aealp-second-check/    binary: a second validator, written apart from the first and held to the same cases by D5; outside the workspace, with its own Cargo.lock
checks/                       one shell launcher for each of D2 to D6 (`d6-install` has none), and the data files below
skill/aealp/                  the agent skill, SKILL.md, for Claude Code and Cursor
trials/prompts/               the three delegation prompts that D6 gives an agent, one file each
install.sh                    the launcher of the installer
```

`<exchange>` is `exchange-a`, `exchange-b` or `exchange-c`.

All code in this repository is Rust. `install.sh` and the executable files under `checks/` are shell launchers that start Rust programs and hold no logic of their own. The other files under `checks/` are data files: `site-items.json`, the items that the site states, which D2 reads and the validator embeds; `chosen-items.json`, the names of the fields that the site does not state and a flag on each that a schema requires, which D2 reads and the validator embeds; and `constraint-pins.json`, the list that the program `pins` checks.

## The records

The tables map each item of the site to the field of the schema that carries it. A pointer such as `policy.policy_id` names a field inside an object. `[]` marks a list. A field is required unless the table says it is optional. Every identifier is a non-empty string without whitespace, and every text is a string with at least one non-whitespace character. The rule for an identifier is written in `$defs/identifier` of the schema for A and of the schema for B, and the schema for C reads the identifiers of an origin through the one of A.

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
| 5 Status for each requirement | `requirement_statuses[]` (at least one), each with `requirement_id`, `status` (`met`, `not_met`, `not_evaluated` or `unsupported`), `assigned_by` (an identifier) and `basis` (text) |
| 6 Method and supporting record references | `method`, `supporting_record_refs[]` (an empty list states that there are none) |
| 7 Timestamps | `timestamps.started_at`, `timestamps.completed_at`, `timestamps.issued_at`, each an RFC 3339 date-time |
| 8 Exceptions and limitations | `exceptions_and_limitations[]` (an empty list states that there are none) |
| 9 Parent and input evidence references | `parent_evidence_refs[]`, `input_evidence_refs[]` (an empty list states that there are none) |

Optional field: `protocol_version` (the string `0.1`). Section 06 says every status names who assigned it and on what basis, and the schema requires `assigned_by` and `basis` on each entry of `requirement_statuses[]`. A bare `followed` stands for nothing: a report that has it and no `requirement_statuses[]` is refused for item 5, and a report that has it and complete statuses is accepted, because the field is not one that the schema lists.

### Exchange C, handoff

Schema: `schemas/exchange-c-handoff.schema.json`. Site: sections 04 and 08.

The site gives exchange C no list of minimum items. It says in sentences what a handoff carries. The first table holds what the site says, and the second what this repository reads into it.

What the site says:

| Site statement | Where the schema carries it |
| --- | --- |
| A handoff reuses the Policy Package and the Evidence Record, or verifiable references to them (section 04) | The record of C is the Policy Package of the child task, inline. The schema for C takes the schema for A in by reference, so every field of the table for A applies. References are not modelled. |
| A child task carries the parent obligations that apply to it, each with its origin (section 08) | `requirements[]` as in A. The site says that each obligation has its origin. That the schema requires an `origin` object on every requirement, and what an origin consists of, are this repository's reading, below. |
| A child cannot weaken the parent obligations, and cannot receive more authority than the parent holds without an authorized, recorded policy change (section 08) | Not checked by the schema, which sees one record. The fields that a comparison of the child's record with the parent's needs are `lineage.parent_task_ref`, `requirements[].origin` and `delegated_scope.may_change`. |

This repository's reading:

| Reading | Field |
| --- | --- |
| A handoff passes work on, so it is derived or delegated work | `derivation` is required and is `derived` or `delegated`. |
| Item 8 of the Policy Package applies to every handoff | `lineage` is required. |
| A handoff carries prior evidence. The site describes a handoff as passing the applicable policy, prior evidence and a bounded task, so a record of C without prior evidence is not a handoff in this repository's reading, and a parent-task reference does not stand in for it | `lineage.prior_evidence_refs[]` is required, with at least one entry. `lineage.parent_task_ref` is optional, as in A. The site's item 8 reads "parent-task or prior-evidence references", and A takes either. |
| Each obligation has its origin, and the origin is the policy it comes from and the version of that policy | `requirements[].origin` is required on every requirement, and `requirements[].origin.policy_id` and `requirements[].origin.immutable_ref` are required in it. The written text says "each with its origin" and no more. The site's diagram writes "origin: POLICY-01 v1", and the site labels its diagrams illustrative. `origin.task_id` and `origin.requirement_id` are optional: the task that stated the requirement and its ID there. |

## The validator

`aealp-check` checks one record against one schema.

```
cargo run -q -p aealp-check -- --exchange a|b|c <file>
```

It prints `accepted` and exits 0. When it refuses the record it prints one line per refused item, in the order of the item pointers, and exits 1. Nothing else is printed on either stream. A line has one of three forms:

- `refused: missing <item>`: the item is absent.
- `refused: missing <item> (empty)`: the item is present and is an empty string or an empty list, which a schema holds to a minimum length or a minimum number of entries. A string of whitespace only is not empty, and is `invalid`. An object that lacks the members that it must hold, empty or not, is `missing` without `(empty)`.
- `refused: invalid <item>: <reason>`: the item is present and its value is wrong.

A file that cannot be read, is not JSON, or is called with arguments that the command does not take prints `error: ...` on standard error and exits 2. So does an argument that is not valid UTF-8, the path of the file included: `error: an argument is not valid UTF-8: <argument>`. A file name or an unknown option that holds a control character, or U+2028 or U+2029, is written in quotes with those characters and the backslashes escaped (`"a\nb.json"`, `"a\u{2028}b.json"`), so that the name cannot start a line of its own. The command then judges no record and prints nothing on standard output. `--help` prints the usage and exits 0.

The whole record is named `(record)`: a file that holds a string, a list or `null` is `refused: invalid (record): expected object`.

The reason of an `invalid` line has one of these forms, and the wording is fixed by `aealp-check`:

| Reason | A value that |
| --- | --- |
| `expected <type>` | has another JSON type: `string`, `array`, `object`, `boolean` |
| `expected the value <value>` | is not the constant that a schema fixes, as `"0.1"` for the protocol version |
| `expected one of <values>` | is not in the closed set of values that a schema lists, in the order of the schema |
| `does not match the pattern <pattern>` | has a string that does not match: `^\S+$` for an identifier (no whitespace), `\S` for a text (a character that is not whitespace) |
| `is not a valid <format>` | has a string that is not in the format, as `date-time` |

A violation that has no wording of its own is given the text of the schema validator, which can change with a version of it.

The library function is `aealp_check::validate(exchange, &serde_json::Value) -> Result<(), Vec<Violation>>`. `Checker::validate` is the same for a compiled checker, which `Checker::from_dir` (it reads the schemas from a directory) and `Checker::from_sources` make. A `Violation` holds the pointer, the kind (missing, empty, invalid), the schema's message and the reason. `Violation::refusal_line` names the item by its pointer, as the check D2 prints it, and `Violation::item_line(exchange, &Names)` gives the line that the command prints. `Names::embedded` holds the two lists. The schemas are embedded at build time from `schemas/`, and so are the two lists from `checks/`. Where two violations of one item rank alike, the one that is kept is the first by reason and then by message. A member that is missing from an object that is itself reported missing is not returned or printed on a line of its own: a handoff whose `lineage` is `{}` lacks both references and the prior evidence, and its one line is for the lineage. The rule compares pointers and does not read the schema. Today it removes only `/lineage/prior_evidence_refs` of a handoff whose `lineage` is `{}`, and a schema that put a group of alternative required members beside an independent required member of the same object would lose the line of that member too.

### Names of items

`<item>` is the name that this repository gives the field. The name of a field that the site states is its label in `checks/site-items.json`, for example `A2 task ID`, `A4 delegated scope` or `B7 timestamps`. A field that the site does not state, which this repository chose (section "Chosen by this repository"), has its name in `checks/chosen-items.json`, with a `required` flag when a schema requires it (the section "Checks" says what reads the flag). A name that begins with the number of a site item says which site item the field belongs to: `A4 delegated scope: what the recipient may change`. A name that begins with `C` says that the field belongs to the reading of exchange C: `C origin of an inherited requirement`, `C derivation: a handoff is derived or delegated work`. A field of a list entry has one name whatever the index of the entry: `/requirements/3/text` is `A6 individually identified requirements: requirement text`. A list entry that is itself wrong, a string where an object is due, is named `A6 individually identified requirements: one requirement`. A name can hold `: `. The reason of an `invalid` line is the text after the name, and the check D3 compares whole lines.

The two lists have a name for each field that a schema describes, and `cargo test` fails when a field has none. A pointer that no list names is printed as the pointer.

A task whose delegated scope does not say what the recipient may change is refused for the item `A4 delegated scope: what the recipient may change`, which is named apart from `A4 delegated scope` (the section "Chosen by this repository" gives the reason). The line is `refused: missing A4 delegated scope: what the recipient may change` when the list is absent, `... (empty)` when the list is empty, and `refused: invalid A4 delegated scope: one statement of what the recipient may change: does not match the pattern \S` for a statement that is blank. A task without a delegated scope at all is `refused: missing A4 delegated scope`. This checks that the task states what the recipient may change. It does not check that the work stays within the statement, or that a report does. The next section lists that among what is not checked.

A handoff that holds neither a parent-task reference nor prior-evidence references is `refused: missing A8 parent-task or prior-evidence references`, with the `lineage` absent or an object that holds neither. Such a `lineage` lacks the prior evidence too, and that is not a second line: the one line is for the lineage, and it names the site's item, which does not say which of the two references is required. The schema of C requires the prior evidence, so a handoff that is changed to hold only a parent-task reference is refused again, for the prior evidence. A handoff whose `lineage` holds a parent-task reference and no prior-evidence references is `refused: missing A8 parent-task or prior-evidence references: prior evidence references`. A handoff with a requirement that has no origin is `refused: missing C origin of an inherited requirement`. A parent-task reference or a list of prior-evidence references that is present and wrong is `invalid`, under the name of that field.

### Not checked or not modelled

The validator checks one record. It does not check or model:

- That requirement IDs are unique, that every requirement of a task has a status in its report, that the `requirement_ids` of `expected_evidence[]` name requirements of the same record (a test checks the accepted examples, the validator does not check a record), that a reference can be resolved by an authorized recipient (a sentence of section 05, which does not say which references it means), that timestamps are in order, or that a child task keeps the obligations and authority of its parent.
- That an immutable reference is immutable. A mutable label such as `latest` is accepted.
- That a derived task says it is derived. A derived task that omits `derivation` is read as original and accepted.
- The requirement and enforcement rules of section 05, beyond presence. The schemas check that a requirement carries a scope, a mandatory flag, a reference and a verification, and that a deterministic obligation names a control. They do not check that a scope, a reference or a control exists or means anything. "Escalated as unsupported" is carried by the status `unsupported` in exchange B, and nothing compares the requirements of a task with the statuses of its report.
- Runtime observations and external issuers. Section 06 says that where relevant they are identified separately from the agent returning the record. `issuer.relationship` is free text.
- Handoff by reference. Section 04 says a handoff may reuse the records or verifiable references to them. The schema for C takes the Policy Package inline.
- Who assigned a status and on what basis, beyond presence. Section 06 says every status names who assigned it and on what basis. `assigned_by` and `basis` are required. The schemas check that each is there and not blank, and do not check that the party exists or that the basis supports the status.
- The rules of behaviour in section 07, such as the handling of unsupported obligations, the provenance of evidence and the separation of decision states. The code checks records and does not observe behaviour.
- Whether work stays within what a task permits. A task states what the recipient may change in `delegated_scope.may_change`, and the validator checks that it says so. Nothing compares the artifacts or the evidence of a report with that statement, and nothing observes how the agent did the work.

## Chosen by this repository

The site does not state any of the following. Each is this repository's choice, with its reason.

| Choice | Reason |
| --- | --- |
| Every field name | The site gives no schema. |
| `derivation` (optional in A; required in C, as `derived` or `delegated`) | The site states item 8 as conditional on the work being derived or delegated. A record needs a way to say which it is. In A it may be left out, so that an original task needs nothing beside the minimum information. |
| `lineage.prior_evidence_refs` required in C (A takes either reference) | The site's item 8 reads "parent-task or prior-evidence references". The site describes a handoff as passing the applicable policy, prior evidence and a bounded task, so a record of C without prior evidence is not a handoff in this repository's reading. `lineage.parent_task_ref` stays optional in C, as in A. |
| `delegated_scope.may_change` | The operator of this repository ruled that a task must say what the agent may change. The site's item 4 says "delegated scope" and no more. |
| `policy_authority.capacity` as `owner` or `authorized_delegator` | Item 3 reads "Policy owner or authorized delegator". A record says which of the two the party is. |
| The names `started_at`, `completed_at` and `issued_at` | Item 7 reads "Timestamps" and names none. These say when the work began and ended and when the record was issued. |
| All three timestamps `started_at`, `completed_at` and `issued_at` required | Item 7 reads "Timestamps" and does not say which. A record that omits one leaves out when the work began, when it ended or when the record was issued. |
| `requirement_statuses[].assigned_by` and `requirement_statuses[].basis` required | The site says in one sentence, "Every status names who assigned it and on what basis.", under the heading "Illustrative statuses" and after its list of minimum information. That list has nine entries and names neither field, so this repository counts them as chosen items and not as site items. |
| The status values `met`, `not_met`, `not_evaluated` and `unsupported` as the closed set | The site lists them under "Illustrative statuses" and labels them illustrative. A status needs a fixed set to be checked. |
| `protocol_version` fixed to the string `0.1` in A | The schemas read version 0.1. A record of another version is refused. In B the field is optional. |
| The field names of the requirement attributes: `text`, `scope`, `mandatory`, `reference`, `verification` | The site names the attributes in a sentence and no fields. |
| `requirements[].text` and `requirements[].reference` both required | The site's "instruction or policy reference" is one item. This repository splits it into `text`, the instruction, and `reference`, the reference, and requires both. |
| `expected_evidence[].description` required | Item 7 reads "Expected evidence". An entry that describes nothing says nothing, so each entry has a `description`. |
| `enforcement` with `kind` and `control` | It models one sentence of section 05 as a field. |
| The names that the validator prints for the fields that the site does not state, such as `A4 delegated scope: what the recipient may change` | The site names its items and no fields. A refusal says which item is missing or wrong, and a field that the site does not state has to be named in the same way. |
| `requirements[].origin` required on every requirement in C | The site says each obligation has its origin (section 08). It does not say that a requirement carries an `origin` object. A record of C has one on every requirement, so that a comparison with the parent can read it. |
| `origin.policy_id` and `origin.immutable_ref` required in C | The site says each obligation has its origin and does not say what an origin consists of. The diagram writes a policy and a version. |
| Lengths and formats: identifiers without whitespace, texts that are not blank, RFC 3339 timestamps, at least one entry in `requirements`, `expected_evidence`, `requirement_statuses`, `delegated_scope.may_change` and `lineage.prior_evidence_refs` | A field that is present says something. |
| The lists of exchange B that may be empty | An empty list states that there are none, which a missing list does not. `cargo test` holds each of the six lists to it (`an_empty_list_states_that_there_are_none_and_an_absent_list_is_missing` in `crates/aealp-check/tests/validate.rs`). |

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

`base` is a file name in `accepted/`. `pointer` is the JSON pointer of the item, with the index of the list entry in it: `0` for the first entry, `1` for the second and `2` for the third. `change` is `removed` (the item is absent from the refused example) or `emptied` (the item is present and empty: an empty string, an empty list or an empty object, so that an emptied `lineage` is `{}`). A string of whitespace is not empty, and D2 fails for an example whose value at the pointer is not empty. `item` is the label of the item, for reports. It is also the name that the command prints for the item, which D3 and D4 compare: for an item that the site states it is the label in `checks/site-items.json`, and `cargo test` fails when it is not the name of the pointer in the exchange. Every item that a schema requires, at any depth, has a refused example in which it is removed. Some items also have one in which the item is present and blank or empty. The section "Entries past the first" says what a list adds to that.

D2 lists `accepted/` and `refused/` of each exchange, and fails for each entry that this rule does not allow (`D2 fails: unexpected entry <path>`). It does not list `examples/exchange-b/changed/`:

- In `accepted/`, a regular file whose name ends in `.json` and does not end in `.expect.json`, with at least one character before the `.json`. It is an example.
- In `refused/`, a regular file whose name ends in `.json`, with at least one character before the `.json`. A name that ends in `.expect.json` is an expect file, and it is the expect file of the example named like it without `.expect`: `x.expect.json` belongs to `x.json`. Any other name is an example.
- The match is on the exact characters of the name. `x.EXPECT.json` and `.hidden.json` are examples named `x.EXPECT` and `.hidden`, not entry errors; each is checked as an example, and in `refused/` each needs an expect file of its own. `x.JSON` is not an example, because it does not end in `.json`.
- Every other entry is an unexpected entry: a name with another extension, `.json` or `.expect.json` with nothing before it, `<name>.expect.json` in `accepted/`, a name that is not valid UTF-8, a directory, a symlink, dangling or not, and anything that is not a regular file. A stray `.DS_Store` in either directory fails D2.
- Around those directories, `examples/` holds the directory of each exchange (`exchange-a`, `exchange-b` and `exchange-c`) and an exchange directory holds `accepted/`, `refused/` and `changed/` and nothing else. Every other entry of `examples/` or of an exchange directory is an unexpected entry: a file, a directory of another name, and a symlink, whether it points to a directory or to nothing and whatever its name is. D2 makes this check for `examples/` and the three exchange directories, D3 for `examples/` and the directories of A and C, and D4 for `examples/` and the directory of B. D5 reads the corpus as D3 and D4 do and prints each such entry once.

The accepted examples:

- Exchange A: `task-original.json` is an original task with no `derivation` and no `lineage`; one requirement has a deterministic `enforcement` with a control and the other a narrative one. `task-derived.json` is derived, and its `lineage` holds the parent task only. `task-three-entries.json` is an original task with three requirements, each with a deterministic `enforcement` and its control, and three entries of expected evidence.
- Exchange B: `report-minimal.json` has the items that the schema requires and no optional field, and `report-detailed.json` has the optional fields too: `protocol_version`, digests, evidence references, and a status of another kind. Both name an assigner and a basis for each status. The refused examples `missing-requirement-statuses-0-assigned-by.json` and `missing-requirement-statuses-0-basis.json` are the examples of the two items that the schema requires of a status. `report-three-entries.json` has three input artifacts, three output artifacts and three statuses, each with an assigner and a basis.
- Exchange C: `handoff-delegated.json` is delegated, its `lineage` holds both references and every `origin` is complete. `handoff-derived.json` is derived, its `lineage` holds prior evidence only, and one `origin` names the policy and its version and nothing else. Both carry prior evidence, which C requires, and the validator accepts a handoff whose `lineage` holds prior evidence only. The refused example `missing-lineage-prior-evidence-refs.json` is `handoff-delegated.json` with `lineage.prior_evidence_refs` removed, so that its `lineage` holds the parent task only; it is refused for the item `A8 parent-task or prior-evidence references: prior evidence references`. `handoff-three-entries.json` is delegated, with three requirements that each carry a complete `origin`, each with a deterministic `enforcement` and its control, and three entries of expected evidence.

### Entries past the first

The pointers that D2 to D4 derive from a schema write `0` for the index of a list entry, so `/requirements/0/text` stands for the text of every requirement, and a case that removes the text of the first requirement is the case for it. D3 and D4 ask for the later entries of a list as well:

- Each required item that stands inside a list entry has a refused example at the second entry, with `1` in its pointer: `/requirements/1/text`, `/requirements/1/enforcement/control`, `/requirement_statuses/1/basis`. For C that includes `/requirements/1/origin` and the two items of an origin.
- Each list that holds a required item has one refused example at the third entry, with `2` in its pointer. The corpus has `/requirements/2/requirement_id` and `/expected_evidence/2/description` for A and C, and `/input_artifacts/2/artifact_id`, `/output_artifacts/2/artifact_id` and `/requirement_statuses/2/requirement_id` for B.

The cases are made from an accepted example with three entries: `task-three-entries.json`, `handoff-three-entries.json` and `report-three-entries.json`. Each case is its base with one item removed, with an expect file as the cases of the first entry have it, and D3 and D4 hold it to its base as they hold those. The one case at a second entry that is not made from a base of three entries is `missing-requirement-statuses-1-assigned-by.json`, made from `report-minimal.json`. D2 reads the cases of `refused/` of each exchange, those at a later entry included, and does not ask for them. The changed cases hold one case past the first entry, `examples/exchange-c/changed/origin-not-an-object.json`, at `/requirements/1/origin`: a constraint on a value that is present, such as a blank text, is tried at the first entry of a list and not at a later one.

Each accepted example of A and C names, in `expected_evidence[].requirement_ids`, only requirement IDs of its own record.

### The changed cases

`examples/exchange-a/changed/`, `examples/exchange-b/changed/` and `examples/exchange-c/changed/` hold records that D2 does not read: D2 lists `accepted/` and `refused/` and nothing else, so its counts and its rules are those of the examples. D3 reads the cases of A and C, and D4 those of B. Each is an accepted example with one item replaced or added, and each is next to an expect file of its own:

```json
{
  "base": "task-original.json",
  "pointer": "/protocol_version",
  "change": "replaced",
  "verdict": "invalid",
  "item": "A1 protocol version",
  "reason": "expected the value \"0.1\""
}
```

`base` is a file name in `accepted/`. `pointer` is the JSON pointer of the one item that differs from the base, and is empty when the whole record is replaced. `change` is `replaced` (the base has the item) or `added` (it does not). `verdict` is what the command prints:

- `accepted`: `accepted`, exit 0. The case needs no `item`.
- `invalid`: `refused: invalid <item>: <reason>`, exit 1. The case needs `item` and `reason`.
- `empty`: `refused: missing <item> (empty)`, exit 1.
- `missing`: `refused: missing <item>`, exit 1.

`item` is the name of the item that the line names, which can be another field than the one that changed: a task that is made delegated, with no lineage, is refused for the lineage. The cases hold the values that the schemas constrain and the refused examples do not: a wrong type, a blank or whitespace identifier, a wrong protocol version, a value that is not in an enumeration, a timestamp that is not an RFC 3339 date-time, and a field that is made present with a value that is allowed and that no accepted example holds.

The listing rules of D2 apply to `changed/` as they do to `refused/`: a file is `<name>.json` or `<name>.expect.json`, and any other entry is an unexpected entry. D3 and D4 fail for a case that is not its base with the one item changed, for a base that is not an accepted example, and for an expect file that is not valid, as they do for any case.

### The bare-followed report

`examples/exchange-b/changed/followed-instead-of-statuses.json` is `report-detailed.json` with its `requirement_statuses` replaced by `followed: true`. A bare `followed` stands for nothing, so the command refuses the report for the status of each requirement. Its expect file is `{"base": "report-detailed.json", "pointer": "", "change": "replaced", "verdict": "missing", "item": "B5 status for each requirement"}`: the whole record is replaced, so the pointer is empty. D4 also checks the report on its own, apart from the comparison of the cases (the section "The bare-followed pair").

## Checks

Four checks run over the corpus: D2, described here, D3, in the section after this one, D4, after D3, and D5, after D4. A fifth, D6, starts agent sessions and is described after D5. `checks/d2` runs the validator over the corpus.

```
./checks/d2
```

It runs from any current directory: as `./checks/d2` or `sh checks/d2` from the root, as `sh d2` from `checks/`, or by any other path. It takes the directory of the launcher from the path that started it, with no tool of the system, and measures the repository that holds that directory, unless it is given `--root`. It needs `cargo`, `mktemp`, `grep`, `cat` and `rm`. The tests start it under `sh`, `dash`, `bash` and `zsh`, with `-e` set and without, where the system has the shell, and with a `PATH` that holds no `dirname`.

The launcher runs `cargo run` with what the program prints held in temporary files that a trap removes, prints it (the program's standard output on standard output and its standard error on standard error), and maps cargo's exit status with what was printed:

- Status 0 with a line that begins `D2 passes:` on standard output and no line that begins `D2 fails:` or `unmeasured:`: exit 0.
- Status 0 with a line that begins `D2 passes:` and also a line that begins `D2 fails:` or `unmeasured:`: it prints `unmeasured: cargo exited 0 with a verdict line that contradicts it` and exits 2.
- Status 1 with a line that begins `D2 fails:` on standard output: exit 1. Other verdict lines beside it are not looked at.
- Status 2: exit 2.
- Status 0 or 1 without its line, as when cargo fails before the program runs (a toolchain that is not installed) or does nothing: it prints `unmeasured: cargo exited <n> without a D2 verdict line` and exits 2.
- Any other status: it prints `unmeasured: cargo exited <n>` and exits 2.

The launcher passes its arguments to the program. The program takes one option, `--root <dir>`, which names the repository to measure in place of the one that holds the launcher: `./checks/d2 --root <dir>` prints a verdict for the tree in `<dir>`, `D2 passes:` included, and the launcher maps its exit status as above. The root is the current directory when there is no `--root`, and the launcher starts the program in the repository that holds it. Another argument, and `--root` without a directory, are `unmeasured:` lines and exit 2 (the causes below). The launchers of D3 and D4 take `--root <dir>` and `--bin <file>` (the sections after this one). `cargo test` runs the program with each form in `crates/aealp-checks/tests/d2_cli.rs` and checks that the launcher passes its arguments on in `crates/aealp-checks/tests/launcher.rs`.

Besides the mapping, the launcher does two things. When it cannot find its own directory, cannot enter the repository root, or cannot create a temporary file, it prints `unmeasured: cannot find the directory of the launcher`, `unmeasured: cannot enter the repository root` or `unmeasured: cannot create a temporary file` and exits 2. It finds its own directory when the directory part of the path that started it holds a file `d2` and that path is not a symbolic link. A path that goes through a symbolic link to a directory is followed, and the repository is the one that holds the real directory. A symbolic link to the launcher, whatever its name and wherever it stands, is not followed: it prints `unmeasured: cannot find the directory of the launcher` and exits 2, as it does when the directory holds no file `d2`, so that it never measures the directory that holds the link. When it receives HUP, INT or TERM it exits 2 without a line, once the `cargo` that it waits for has ended.

The program prints a date line (UTC, RFC 3339) and then one of:

- `D2 passes: A <n> accepted <m> refused, B ..., C ...; control <k> of <k> accepted with the item restored`, exit 0. It is printed only when no failure was observed and nothing was unmeasured.
- One line `D2 fails: <reason>` for each failure, exit 1. The failures, with the start of each line after `D2 fails: `:
  - `accepted example <file> is refused: ...`: an accepted example is refused.
  - `refused example <file> is accepted, but it lacks <pointer> (<item>)`: a refused example is accepted.
  - `refused example <file> is refused for the wrong item: expected <pointer> (<item>), got ...`: a refused example is refused for an item other than the one it names, or has a defect beside it.
  - `refused example <file> differs from its base <base> in more than <pointer> (<item>)`: the control restores the item and the validator accepts the result, but the result is not the base.
  - `accepted example <file> is not valid JSON: ...`, `refused example <file> is not valid JSON: ...` and `expect file <file> is not valid JSON: ...`.
  - `exchange <X> has no accepted examples (<directory>)` and `exchange <X> has no refused examples (<directory>)`.
  - `refused example <file> has no expect file <file>` and `expect file <file> has no refused example`.
  - `expect file <file> is not valid: <why>`: a field of the expect file is missing, is empty or whitespace only, or is not a string, `base` contains a `/`, `pointer` does not start with `/`, or `change` is not `removed` or `emptied`.
  - `expect file <file> names base <base>, which is not an accepted example of exchange <X>`.
  - `expect file <file> names <pointer>, which base <base> does not have`.
  - `expect file <file> says <pointer> is removed, but refused example <file> still has it` and `expect file <file> says <pointer> is emptied, but refused example <file> does not have it`.
  - `expect file <file> says <pointer> is emptied, but refused example <file> has a value there that is not an empty string, an empty list or an empty object`: the example is refused for the item that its expect file names, and the value at the pointer is not empty. A string of whitespace and a number are not. D2 checks this after the check for the wrong item, so an example that is refused for another item is that failure.
  - `unexpected entry <path>`: an entry of `accepted/` or `refused/` that the section "The examples" does not allow, or an entry of `examples/` or of an exchange directory that is not a directory of an allowed name.
  - `no refused example for <pointer> in exchange <X>`: an item that the schema of an exchange requires is named by no expect file of that exchange. `no removed example for <pointer> in exchange <X>`: it is named by none that says `removed`.
  - `site item <label> (<pointer>) is not required by the exchange <X> schema`: an item that the site states is not required by the schema of an exchange.
  - `chosen item <label> (<pointer>) is not required by the exchange <X> schema`: a field that `checks/chosen-items.json` marks as required is not required by the schema of an exchange.
- `unmeasured: <reason>`, exit 2. The causes, with the start of each line after `unmeasured: `:
  - `cannot read <path>: no such directory` for `schemas` or `examples`, `cannot read <path>: <error>` for a directory, an entry or a file that cannot be read, and the reason that the validator gives when a schema does not compile.
  - `control refused for <file>: <pointer> restored from <base>, still refused: ...`, and `control cannot restore <pointer> in <file>: <why>`.
  - The arguments are bad, or the current directory cannot be read: `unknown argument ...`, `--root needs a directory`, `cannot read the current directory: ...`.
  - The list of site items is missing, unreadable or not valid: `cannot read checks/site-items.json: ...`, `checks/site-items.json is not valid JSON: ...` or `checks/site-items.json is not a valid list of site items: ...`.
  - The list of chosen items is missing, unreadable or not valid, in the same three forms with `checks/chosen-items.json` and `a valid list of chosen items`. A `required` that is not `true` is the last form, with the entry named: `entry 0 of exchange A: required must be true`.
  - A schema keyword carries `required` and is not followed: `schema keyword <keyword> at <pointer> carries required and is not followed in the schema of exchange <X>`. A `$dynamicRef` or `$recursiveRef` is not followed: `schema keyword <keyword> at <pointer> is not followed in the schema of exchange <X>`. `<X>` is the exchange whose schema file D2 was reading where it found the keyword. The schema of C takes in the schema of A, so a keyword of the schema of A is A's whichever exchange D2 is measuring, and its line is printed once. The same keyword at the same pointer in the schema of A and in the schema of B is two lines. The four `origin` fields of the schema of C are `$ref`s to `$defs/identifier` of the schema of A, so a keyword inside that place is reached by the walk of A at its own pointer and by the walk of C at each of the four pointers of C below `origin`, and every one of those lines ends `exchange A`, because the letter is the schema that the keyword sits in; the committed schemas have no such keyword.
  - `cannot derive the required items of exchange <X> from its schema: <why>`: a `$ref` that names no schema of this repository or does not resolve, a `$ref` below a keyword that is not followed that leads back to itself, or schemas nested deeper than 64 levels. A `$ref` with a `%` in its fragment: `$ref "<ref>" has a percent-encoded fragment, which is not followed`. A `$id` below the root of a schema: `schema keyword $id at <pointer> below the root is not followed`. The last two are the cases where D2 cannot be sure that it reaches the node that the validator reaches.
  - `cannot read <file>: <error>` for an expect file, with `refused-example coverage of the required items of exchange <X>, because an expect file cannot be read`. D2 cannot tell which items that exchange has a refused example for, so it prints no `no refused example` or `no removed example` line for it.

An `accepted/` or `refused/` directory that cannot be read ends the measurement of its exchange: D2 prints the `unmeasured: cannot read ...` line and makes none of the other checks of that exchange, neither of its examples nor of the coverage of its required items nor of its site items, and prints no failure of it apart from the `unexpected entry` lines of the other directory of it. Exit 2 is then all that D2 says about that exchange.

When a failure was observed the exit code is 1, even if something else could not be measured, and the `unmeasured:` lines are printed as well. The exit code is 2 only when no failure was observed and something could not be measured.

Every file name and path that a line holds is written with its control characters escaped: a newline as `\n`, a carriage return as `\r`, any other control character as `\xNN` (two lower-case hexadecimal digits), U+2028 and U+2029, which are not control characters but which a reader that splits lines splits at, as `\u{2028}` and `\u{2029}`, and a backslash as `\\`. A name cannot then make a line of its own: a file `a`, a newline and `D2 passes: x.txt` in `accepted/` is printed in `D2 fails: unexpected entry examples/exchange-a/accepted/a\nD2 passes: x.txt`, one line. The same name that ends in `.json` is an example, as the listing rules above say, and is printed in the same escaped form in the line of the failure that it causes, as `D2 fails: accepted example examples/exchange-a/accepted/a\nD2 passes: x.json is not valid JSON: ...` for a file that is not JSON. A control character in any other text of a line, such as the label of an expect file, is escaped the same way except that a backslash is left as it is, so that no line of the output holds a control character.

The check derives the required pointers of each exchange from its schema: every `required` entry at any depth, through `properties`, `items`, `allOf`, `$ref` and `then`. A definition counts where a `$ref` reaches it. The condition of an `if` is not a required item. The branches of an `anyOf` of two or more branches are alternatives and are not required items, so an item that every branch requires is not derived either; the `anyOf` of `lineage` is one. A `required` below any other keyword is not followed: `oneOf`, `else`, `not`, `dependentSchemas`, `dependentRequired`, an `anyOf` of one branch and the rest. D2 is then unmeasured and names the keyword and the pointer.

Below such a keyword D2 resolves each `$ref` it meets, as it does elsewhere, and the keyword counts as carrying `required` when the target of a `$ref` does: a `required` that sits behind a `$ref` is unmeasured as the same `required` written in place is. A `$ref` below such a keyword whose target has no `required` is no error. A `$ref` below an `if` or below an `anyOf` of two or more branches is not resolved, as nothing below them is read. D2 does not follow `$dynamicRef` and `$recursiveRef`: one that stands on a schema that D2 walks, below a keyword that is not followed, or in a position that D2 passes over (an `if`, an `anyOf` of two or more branches, `$defs`, `definitions`) is unmeasured, whatever its target holds. The pointer in these lines is that of the schema that D2 is walking where it meets the keyword, written as the pointer of the field that schema describes, with `0` for a list entry; `(root)` is the record itself. The launcher sets no time limit, and D2 expands a `$ref` each time it meets it, so definitions that each refer twice to the next, without a loop, take time that doubles with each level.

D2 resolves a `$ref` where it resolves one at all as a JSON pointer in the schema that holds it, or in the schema that its `$id` names. Where the validator may reach another node, D2 is unmeasured and does not guess:

- A `$ref` with a `%` in its fragment. The validator decodes the fragment as a URI reference, so that `#/$defs/a%41` is the definition `aA` for it. D2 does not decode it, and would read the definition `a%41`.
- A `$id` below the root of a schema. It sets the base that the `$ref`s inside it resolve against, and D2 resolves them against the root. The `$id` counts wherever D2 reads a schema: on a schema that it walks, below any keyword that it searches (the positions that it passes over, `if`, an `anyOf` of two or more branches, `$defs` and `definitions`, included), on the target of a `$ref`, and on a schema that a `$ref` passes through on its way to its target. The `$id` that each schema file has at its root names the file, and is not one.
- A `$anchor` or a `$dynamicAnchor` below the root changes nothing that D2 resolves. A `$ref` to an anchor name is not a JSON pointer and does not resolve, which is the `cannot derive` line above. A `$schema` below the root does not change the node that a `$ref` reaches either. It changes what the validator does with the keywords beside a `$ref`, which a `$schema` of draft 7 or earlier ignores and D2 reads: D2 then demands an item that the validator does not require, and fails for want of a refused example.

The items that the site states are in `checks/site-items.json`: for each exchange, a label and the JSON pointer of the field that carries each item, taken from the rows of the tables above that the site states (A items 1 to 8, B items 1 to 9). The site gives exchange C no list, and a handoff reuses the Policy Package, so the list of C is that of A. What this repository chose, the section "Chosen by this repository", is not in the file. D2 reads the file at run time. A schema that stops requiring a site item fails the check, with or without the refused examples of the item.

The fields that this repository chose are in `checks/chosen-items.json`, each with its name. The entry of a field that a schema requires carries `"required": true`. D2 reads the file at run time and fails when the schema of an exchange does not require a field that carries the flag, with or without the refused examples of the field. A field without the flag is not demanded: a field that a schema leaves optional, and the entry of a list. A field that a schema requires and the file does not flag is not demanded either, and `cargo test` fails for it: `the_site_items_and_the_chosen_items_that_are_required_are_every_required_item` in `crates/aealp-checks/tests/corpus.rs` holds the site items and the flagged fields to the required items of each schema, and `the_required_items_are_derived_from_the_schemas` holds the required items of each exchange as constants. The validator and the second program read the item and the pointer of each entry and ignore the flag.

`requirement_statuses[].assigned_by` and `requirement_statuses[].basis` are chosen items and not site items. The list of minimum information of section 06 has nine entries, and none of them is either field. Section 06 states them in one sentence, "Every status names who assigned it and on what basis.", which stands under the heading "Illustrative statuses", after the list. The four attributes of a requirement that the file lists as items of A6 are different in one respect: section 05 states them in the paragraph that follows its list, under the heading "Minimum information" and before any other heading. The schema for B requires both fields, each has a refused example, and both are in `checks/chosen-items.json` with the flag `true`. D2 fails if the schema stops requiring them, with or without their refused examples, and `cargo test` pins that through the required items above and through `every_status_of_a_report_names_who_assigned_it_and_on_what_basis_in_a_refused_example`.

The list is the oracle that D2 measures the schemas against, and D2 cannot check its own input: a pointer taken out of the file is an item that D2 stops demanding, and D2 still passes. `cargo test` pins the list. `tests/corpus.rs` holds the label and the pointer of each item of A and of B as constants, in the order of the file, and fails when the pairs of the file for A or B differ from them or when those for C differ from those for A. A change to the list is a change to what D2 demands, and needs review. `checks/chosen-items.json` is an oracle of the same kind: the test `the_chosen_items_that_are_required_are_the_pinned_lists` holds the label, the pointer and the flag of each field that it marks as required, so that a flag taken off an entry, which stops the demand for that field, is caught there.

The control puts the named item back into each refused example, taking it from the base, and expects the validator to accept the result. A control that is refused means the check cannot measure.

## D3: the command line over the cases of A and C

`checks/d3` runs the command line of the validator, `aealp-check`, on every case of exchange A (tasks) and exchange C (handoffs), and compares what it prints and its exit code with what the case expects. It runs the program and does not call the library, so what it measures is the printed verdict.

```
./checks/d3
```

The launcher has the properties of `checks/d2` that the section "Checks" describes, with `D3` where that section says `D2`: it finds the repository from the path that started it, refuses a symbolic link to itself, maps the exit status of `cargo` with what was printed (`D3 passes:` for 0, `D3 fails:` for 1, 2 as it is, anything else unmeasured), and holds no check. It passes its arguments to the program: `--root <dir>` names the repository to read, the current directory by default, and `--bin <file>` the command line to start. Without `--bin` the program builds `aealp-check` with `cargo build` in the current directory, which is the repository root when the launcher starts it, and starts the executable that cargo names. A launcher therefore starts the checker of the clone that holds it.

### The cases

Each case is a record, an expected exit code and the lines that the command must print, and nothing else on either stream.

- `examples/<exchange>/accepted/<name>.json`: `accepted`, exit 0.
- `examples/<exchange>/refused/<name>.json`, which D2 reads: `refused: missing <item>`, exit 1, where `<item>` is the `item` of the expect file of D2. When `change` is `emptied` and the item that the case holds is a string or a list, the line ends in ` (empty)`. An emptied object has no ` (empty)`: an object that lacks what it must hold is missing it. The `item` of an expect file is therefore the name that the command prints: for an item that the site states, the label in `checks/site-items.json`. D3 also checks the case file against its expect file, as the control of D2 does: the base is an accepted example of the exchange that has the pointer, the case lacks the pointer when `change` is `removed` and has it when `change` is `emptied`, and the case is the base with that one item removed or emptied and nothing else changed.
- `examples/<exchange>/changed/<name>.json`, which only D3 reads: the line that its expect file says (the section "The changed cases").

The cases are the examples of D2 for A and C, the accepted examples and every refused example, and the changed cases besides. D3 reads no case of exchange B.

### What passes

The program prints a date line (UTC, RFC 3339) and then one of:

- `D3 passes: tasks <n> cases (<a> accepted, <r> refused), handoffs <n> cases (<a> accepted, <r> refused), every required item of A and C has a refusal case, 0 mismatches`, exit 0. A case counts as accepted when it expects `accepted` and as refused when it expects a refusal, whichever directory holds it. The line is printed only when no failure was observed and nothing was unmeasured.
- One line `D3 fails: <reason>` for each failure, exit 1. The failures, with the start of each line after `D3 fails: `:
  - `case <file>: expected exit <n> and output "<text>", got exit <n> and output "<text>"`: the command printed another text or exited with another code. The text is escaped: a newline is `\n`, and a backslash is doubled. `got no exit code` says that a signal ended the command, and ` and error output "<text>"` at the end says that it wrote to standard error.
  - `no refusal case for <pointer> (<item>) in exchange <X>`: an item that the schema of exchange A or C requires, derived from the schema as D2 derives it (`crates/aealp-checks/src/required.rs`, one function for both checks), has no case in `refused/` in which it is removed. A case that only empties it does not count, and neither does a case in `changed/`, or a case whose file is not its base with the item removed, whatever its expect file claims. `(<item>)` is the name that the lists give the pointer, if any.
  - `no refusal case at the second entry for <pointer> (<item>) in exchange <X>`: a required item that stands inside a list entry has no case in `refused/` in which it is removed at the second entry. `<pointer>` has `1` for the index, as `/requirements/1/text`. As for the line above, a case counts when its file is its base with that item removed.
  - `no refusal case at the third entry of <list> (<item>) in exchange <X>`: a list that holds a required item, written as the schema derives it (`/requirements`), has no case in `refused/` in which a required item of its third entry is removed. One item of the entry is enough.
  - `exchange <X> has no accepted cases (<directory>)` and `exchange <X> has no refused cases (<directory>)`.
  - `refused case <file> has no expect file <file>`, `changed case <file> has no expect file <file>`, `expect file <file> has no refused case` and `expect file <file> has no changed case`.
  - `refused case <file> does not hold with <expect file>: <why>`: the base is not an accepted example of the exchange, the base does not have the pointer, the case has a pointer that its expect file says is removed or lacks one that it says is emptied, the item cannot be put back into the case, or the case is not its base with that one item removed or emptied. The case is run and compared as any case, and it counts as a refusal case of no item.
  - `expect file <file> is not valid: <why>` for a `refused/` expect file whose fields are not those of D2, `expect file <file> is not valid JSON: ...`, and `accepted case <file> is not valid JSON: ...`, `refused case <file> ...` and `changed case <file> ...` for a case that is not JSON.
  - `changed case <file> does not hold with <expect file>: <why>`: the expect file is not valid, its base is not an accepted example of the exchange, or the case is not its base with the one item that the expect file names replaced or added.
  - `unexpected entry <path>`: an entry of `accepted/`, `refused/` or `changed/` that the rules of the section "The examples" do not allow, or an entry of `examples/` or of the directory of A or C that is not a directory of an allowed name.
- `unmeasured: <reason>`, exit 2. The causes, with the start of each line after `unmeasured: `:
  - `cannot read <path>: no such directory` for `schemas` or `examples`, and `cannot read <path>: <error>` for a directory, a case or an expect file that cannot be read.
  - `cannot build the checker: <why>`, when `cargo build` fails or names no executable, and `cannot run the checker <path>: <error>`, when the file does not exist or cannot be started. The reason is printed once, and no case is run. D3 builds the `Cargo.toml` that is in the current directory (`cargo build --manifest-path Cargo.toml`), so a directory without one reads `cannot build the checker: cargo build exited 101`, also when the directory lies inside another clone.
  - `cannot derive the required items of exchange <X> from its schema: <why>` and the lines about a schema keyword that carries `required` and is not followed, which are those of D2, with the letter of the exchange whose schema file D3 was reading.
  - `refusal-case coverage of the required items of exchange <X>, because an expect file cannot be read`: D3 cannot tell which items that exchange has a case for, so it prints no `no refusal case` line for it.
  - The arguments are bad, or the current directory cannot be read.

The exit code is 1 when a failure was observed, even if something else could not be measured, and the `unmeasured:` lines are printed as well. It is 2 only when no failure was observed and something could not be measured. Every name and text that a line holds is written with its control characters escaped, as D2 writes them, so that a file name or an output of the command cannot make a line of its own: a name that holds a newline and `D3 passes:` is written on one line that begins `D3 fails:` or `unmeasured:` when its file causes a failure or an unmeasured line, as a file in `accepted/` that is not JSON does. A valid case with such a name appears nowhere in the output. The program sets no time limit on the command.

### What D3 does not check

- How the agent did the work. A record is the only input, and nothing observes behaviour.
- A report against the limits statement of its task. D3 checks that a task states what the recipient may change, as the item `A4 delegated scope: what the recipient may change`, and nothing compares a report with that statement.
- Handoff by reference. The schema of C takes the Policy Package inline, and D3 reads records of that schema.
- Exchange B. D3 reads no case of it. D4 reads the reports of B.
- The schemas of A and C against the lists of `checks/`. D2 measures them, and D3 derives what is required from the schemas that it reads.
- That the command was built from the schemas that D3 reads. Without `--bin` it builds the command from the `Cargo.toml` of the current directory, and the launcher starts it in the repository root, so the schemas, the cases and the command are those of one clone. With a `--root` that names another corpus, with or without a `--bin`, they are not, and D3 does not tell: without `--bin` it measures the other corpus with the command of the clone that holds the current directory.
- Cases that the corpus does not hold. D3 compares the cases of the corpus. A command that prints the right line for each of them and a wrong line for another record is not found by D3.
- What the expect files of the refused cases say, beyond what D3 compares. D3 checks each refused case against its base: the pointer is in the base, the case is the base with that item removed or emptied and nothing else changed, and the base is an accepted example. The coverage of the required items is read from the case files, so a case that is copied from another case under an expect file that claims another pointer is no coverage. From an expect file D3 takes the base, the pointer and the change, which it checks as the sentences above say, and the text it expects: the `item` of the line, which it compares with what the command prints, and, for an emptied item, the ` (empty)` that D3 reads from the type of the value in the case. D3 does not check that an emptied value is empty. The line that the command prints for it is compared with the expected line. D2 checks that the value is empty.
- Entries of a list beyond what the corpus holds. D3 asks for a refusal case at the second entry of each required item inside a list entry and for one at the third entry of each list that holds one. The corpus has no case at the second entry for a constraint on a value that is present, such as a blank text, and has one such case past the first entry (`examples/exchange-c/changed/origin-not-an-object.json`). It has one case at the third entry for each of `requirements` and `expected_evidence`, at `requirement_id` and at `description`. A command that reads the first three entries only and ignores the rest, that reads another item of the third entry as optional, that ignores a constraint on a value at a later entry, or that ignores an item at the fourth entry or later, passes D3.
- The keyword `maxItems`, and a property named `0`. D3 does not read `maxItems`, so for a list that a schema limits to fewer than three entries it asks for a refusal case at the third entry that no record can hold. It reads a property named `0` of an object as the index of a list entry, because the required items of the schema write `0` for an index, and asks for a case at an entry that does not exist. A corpus of such a schema fails D3 for those cases. The schemas of this repository have neither.
- Records with more than one violation. The command prints one line for each violation, in the order of the pointers, and D3 compares cases that print one line. The corpus has no record with more than one violation: a handoff whose `lineage` is `{}` is one line, for the lineage. The order of several lines is checked by `cargo test` (`every_refused_item_has_a_line_of_its_own_in_the_order_of_the_pointers` in `crates/aealp-check/tests/cli.rs`) and not by D3.
- The error branches of the command. D3 runs each case with `--exchange` and a file, and reads the verdict. It does not run the branches that print `error:` on standard error and exit 2: a file that does not exist, a file that is not JSON, a file without `--exchange`, `--exchange` without a value, an unknown exchange, `--exchange` without a file, an unknown option and a second file. `cargo test` runs them in `crates/aealp-check/tests/cli.rs`.
- That the constraint list of the section "Value-level constraints" is true. The program `pins` and `cargo test` check it, and D3 does not.

## D4: the command line over the reports of exchange B

`checks/d4` runs the command line of the validator, `aealp-check`, on every case of exchange B (reports), as `--exchange b`, and compares what it prints and its exit code with what the case expects. It does for reports what D3 does for tasks and handoffs. It runs the program and does not call the library, so what it measures is the printed verdict, and it reads the cases with the code of D3 (`crates/aealp-checks/src/d3.rs`).

```
./checks/d4
```

The launcher has the properties of `checks/d3` that the section "D3" describes, with `D4` where that section says `D3`: it finds the repository from the path that started it, refuses a symbolic link to itself, maps the exit status of `cargo` with what was printed (`D4 passes:` for 0, `D4 fails:` for 1, 2 as it is, anything else unmeasured), and holds no check. It passes `--root <dir>` and `--bin <file>` to the program, as the launcher of D3 does, and starts the checker of the clone that holds it.

### The cases

Each case is a report, an expected exit code and the lines that the command must print, and nothing else on either stream. The forms are those of the cases of D3.

- `examples/exchange-b/accepted/<name>.json`: `accepted`, exit 0.
- `examples/exchange-b/refused/<name>.json`, which D2 reads: `refused: missing <item>`, exit 1, with ` (empty)` for an emptied string or list, as for D3. D4 holds the case file to its expect file as D3 does: the base is an accepted example that has the pointer, and the case is the base with that one item removed or emptied and nothing else changed.
- `examples/exchange-b/changed/<name>.json`, which only D4 reads: the line that its expect file says.

The cases are the examples of D2 for B and the changed cases besides. D4 reads no case of exchange A or C.

### The bare-followed pair

The bare-followed report is refused. D4 checks the pair on its own, apart from the comparison of the cases, so that an expect file that says the wrong line for it is not enough:

- The report is `changed/followed-instead-of-statuses.json`. It is `accepted/report-detailed.json`, the complete per-requirement report, with its `requirement_statuses` replaced by `followed: true` and nothing else changed.
- The command prints `refused: missing <item>` for it, where `<item>` is the name that the lists give `/requirement_statuses`: `B5 status for each requirement`. The name does not come from the expect file.

A pass is printed only when the pair was run and held.

### What passes

The program prints a date line (UTC, RFC 3339) and then one of:

- `D4 passes: reports <n> cases (<a> accepted, <r> refused), every required item of B has a refusal case, bare followed refused, 0 mismatches`, exit 0. A case counts as accepted when it expects `accepted` and as refused when it expects a refusal, whichever directory holds it. The line is printed only when no failure was observed, nothing was unmeasured and the pair was run.
- One line `D4 fails: <reason>` for each failure, exit 1. The failures are those of D3, and these. The start of each line after `D4 fails: `:
  - `case <file>: expected exit <n> and output "<text>", got exit <n> and output "<text>"`, written as in D3.
  - `no refusal case for <pointer> (<item>) in exchange B`: an item that the schema requires, derived from it as D2 derives it (`required_pointers` in `crates/aealp-checks/src/required.rs`), has no case in `refused/` in which it is removed.
  - `no refusal case at the second entry for <pointer> (<item>) in exchange B` and `no refusal case at the third entry of <list> (<item>) in exchange B`: the lines of D3 for the later entries of a list, for `input_artifacts`, `output_artifacts` and `requirement_statuses`, read from `refused/`.
  - `exchange B has no accepted cases (<directory>)` and `exchange B has no refused cases (<directory>)`.
  - `refused case <file> has no expect file <file>`, `changed case <file> has no expect file <file>`, `expect file <file> has no refused case`, `expect file <file> has no changed case`, `refused case <file> does not hold with <expect file>: <why>`, `changed case <file> does not hold with <expect file>: <why>`, `expect file <file> is not valid: <why>`, `expect file <file> is not valid JSON: ...` and `accepted case <file> is not valid JSON: ...`, as for D3.
  - `unexpected entry <path>`: an entry of `accepted/`, `refused/` or `changed/` that the rules of the section "The examples" do not allow, or an entry of `examples/` or of `examples/exchange-b/` that is not a directory of an allowed name.
  - `the bare-followed pair needs <file>, which is not a changed case` and `the bare-followed pair needs <file>, which is not an accepted case`, `the bare-followed pair: <file> is not <file> with its requirement statuses replaced by followed true`, `the bare-followed pair: <file> has no requirement statuses to replace`, and `the bare-followed pair: <file>: expected exit <n> and output "<text>", got exit <n> and output "<text>"`.
- `unmeasured: <reason>`, exit 2. The causes are those of D3, and this one: `the bare-followed pair was not run`, when nothing failed and nothing else was unmeasured and the pair still did not run.

The exit code is 1 when a failure was observed, even if something else could not be measured, and 2 only when no failure was observed and something could not be measured. Every name and text that a line holds is written with its control characters escaped, as D3 writes them.

### What D4 does not check

- How the agent did the work. A report is the only input, and nothing observes behaviour.
- A report against the requirements of its task. `requirement_statuses` names requirements by an identifier, and nothing compares the identifiers with the task.
- Tasks and handoffs. D3 reads those.
- The schema of B against the lists of `checks/`. D2 measures it, and D4 does not read the lists.
- That the command was built from the schemas that D4 reads. Without `--bin` it builds the command from the `Cargo.toml` of the current directory, so the schemas, the cases and the command are those of one clone. With a `--root` that names another corpus, with or without a `--bin`, they are not, and D4 does not tell.
- Cases that the corpus does not hold. D4 compares the cases of the corpus, and a command that prints the right line for each of them and a wrong one for another report is not found by it. It does not fix the number of cases either: a deleted case of `changed/` leaves D4 passing with a lower count, and `pins` and `cargo test` fail when a class loses the case that pins it.
- What the expect files say, beyond what D4 compares: for a refused case the base, the pointer and the change, checked against the case file, and the `item`; for a changed case the verdict, the `item` and the `reason`. D4 does not check that an emptied value is empty.
- Entries of a list beyond what the corpus holds. D4 asks for a refusal case at the second entry of each required item inside an entry of `input_artifacts`, `output_artifacts` and `requirement_statuses`, and for one at the third entry of each of the three lists (`artifact_id` for the two lists of artifacts and `requirement_id` for the statuses). The corpus has no case past the first entry for a constraint on a value that is present, such as a blank `basis`. A command that reads the first three entries only and ignores the rest, that reads another item of a third entry as optional, that ignores a constraint on a value at a later entry, or that ignores an item at the fourth entry or later, passes D4.
- Records with more than one violation. The corpus has none. A report whose statuses lack their assigner and basis prints one line for each status and each field, in the order of the pointers; `cargo test` runs it (`crates/aealp-check/tests/cli.rs`).
- The error branches of the command. D4 runs each case with `--exchange b` and a file, and reads the verdict. `cargo test` runs the branches in `crates/aealp-check/tests/cli.rs`.
- That the constraint list of the section "Value-level constraints" is true. The program `pins` and `cargo test` check it, and D4 does not.

## D5: a second program over the corpus

`checks/d5` runs a second program, written apart from the first, on every case of the corpus and compares its verdicts with the checker's. The first program is the command line of the validator, `aealp-check`. The second is a Rust crate of its own, `crates/aealp-second-check` by default, whose binary `aealp-second-check` has the command line of the first, `--exchange a|b|c <file>`, and prints the same lines and exits with the same codes. D5 builds both programs, starts both on each case that D3 and D4 read, and compares what each prints and its exit code with what the case expects and with what the other did. It also reads the files of the second crate, and the manifest and files of the first crate toward it, to find out whether the two crates stand apart. The second program writes its `error:` message on one line: each control character of the message, and U+2028 and U+2029, is written out as the checks write them (`\n`, `\r`, `\xNN`, `\u{2028}`, and a backslash left as it is), so that an option, an exchange or a file name from the command line cannot start a line of its own.

```
./checks/d5
```

The launcher has the properties of `checks/d4` that the section "D4" describes, with `D5` where that section says `D4`: it finds the repository from the path that started it, refuses a symbolic link to itself, maps the exit status of `cargo` with what was printed (`D5 passes:` for 0, `D5 fails:` for 1, 2 as it is, anything else unmeasured), and holds no check. It passes its arguments to the program:

- `--root <dir>` names the repository to read, the current directory by default.
- `--bin <file>` names the first program. Without it the program builds `aealp-check` with `cargo build` in the current directory, as D3 does, and starts the executable that cargo names.
- `--second <dir>` names the directory of the second crate, `crates/aealp-second-check` by default. A relative path is read from the root.
- `--second-bin <file>` names the second program. It is started as it is, with no build. The four readings of the second crate are made all the same.

Without `--second-bin` the program builds the second crate with `cargo build --manifest-path <dir>/Cargo.toml` in that directory and starts the executable of the binary that has the name of the package, as cargo names it. It builds the second program first and the first program after it. It builds neither when the first reading below says the second crate is not Rust, and it builds the first only when it has a second program to compare it with. A launcher therefore starts the programs of the clone that holds it.

The second crate is outside the workspace. The root manifest lists the three other crates as members and excludes `crates/aealp-second-check`, whose manifest holds an empty `[workspace]` table of its own, gives the package fields that the other crates take from the workspace (`version`, `edition`, `rust-version`, `license` and `publish`) as values, and comes with a `Cargo.lock` of its own that holds the versions of the root `Cargo.lock` for the packages that both use; `crates/aealp-checks/tests/second_crate.rs` compares the two files and fails when the second holds a version of a shared package that the root does not. Cargo loads the clone, and the program `d5` starts, whatever the directory of the second crate holds. A directory that is gone, a `Cargo.toml` that is missing or is not TOML, and a package that has the name of the first package each give the line `D5 fails: ...` of the readings below and exit 1, and not `unmeasured: cargo exited 101` and exit 2. D5 builds the second crate whenever the reading of Rust holds, so two of these cases print a line `unmeasured: cannot build the second program: ...` after the failure, and the exit code is 1 all the same: a package that has the name of the first package and a binary of another name (`cargo build named no executable for aealp-check`), and a directory that is a symbolic link to the first crate, which prints two lines `D5 fails: ...` and then `unmeasured: cannot build the second program: cargo build exited 101: ` and what cargo printed. What cargo prints there depends on the directories above the clone, and this section does not state it. The second crate is a workspace of its own, so cargo builds it into `target/` in its own directory unless `CARGO_TARGET_DIR` is set. `cargo test` runs these cases through the launcher and through the program.

### The four readings

The readings are made on the files of the second crate, before any program is built, and each is yes or no. The first no of a reading is one line `D5 fails: <reason>` that names the file and, where the file has one, the line and the key. A reading that holds is yes. The pass line says yes for all four.

- Rust. The second directory has a `Cargo.toml` with a `[package]` that has a name, and at least one `.rs` file under it that is not in the directory `target` directly under it. The files are the ones that the walk of the second directory finds, which does not follow a symbolic link to a directory: a file that a target of the manifest names outside the directory is no Rust under it, whether its path is spelled with `..` segments or through a link.
- Separate crate. The name of its package is not the name of the first package or of the package of the repository checks (`aealp-check` and `aealp-checks`, read from `crates/aealp-check/Cargo.toml` and `crates/aealp-checks/Cargo.toml`), its manifest is not the first's, and neither the second directory nor the first crate's directory is inside the other. Two names are the same when they differ only in the case of a letter or in a hyphen where the other has an underscore. The first crate is read toward the second as well, so that the two programs are not the source of one crate: no path of the manifest of the first crate lies, with `..` segments and symbolic links resolved, inside the second directory (the `path` of `[lib]` and of each `[[bin]]`, `[[test]]`, `[[bench]]` and `[[example]]`, `build` of `[package]`, and the `path` of every dependency, in every table that the next reading lists, with `workspace = true` read through the entry of the workspace), no symbolic link under the first crate's directory leads into the second directory, and no `.rs` file of the first crate holds an `include!`, `include_str!`, `include_bytes!` or `path` attribute with a string, or with the strings of a macro joined as the next reading says, that lies inside it. The first crate is not read for words, since its text may mention the second.
- Manifest independent. No dependency of the second manifest is the first package or the package of the repository checks, and none is a crate outside the second directory. A dependency is the first package or the checks package by its key, by a `package = "..."` rename, or by a `path` that, with `..` segments and symbolic links resolved, lies inside the directory of either package. A dependency with a `path` that, resolved, lies outside the second directory is a crate that is not part of the second program, and it fails the reading whatever the crate there depends on: a helper crate beside the second one that depends on the first would otherwise carry the first into the second. A path that goes out of the second directory and comes back in is inside, and a symbolic link under the second directory that leads out is outside. The second manifest is not the only one that is read: every file named `Cargo.toml` under the second directory is read the same way, its own first and the others in the order of their paths, with the paths of each resolved from its own directory. The name is `Cargo.toml` as written, and a symbolic link to a directory is not followed. Every table that can hold a dependency is read: `dependencies`, `dev-dependencies` and `build-dependencies` (and the spellings `dev_dependencies` and `build_dependencies`), the same three under `target.<cfg>`, `workspace.dependencies`, every table `patch.<source>`, and `replace`, whose keys are package specifications such as `aealp-check:0.1.0`. A dependency with `workspace = true` is the entry of the same key in `[workspace.dependencies]` of the manifest of the workspace, and that entry is read as a dependency is, with its `path` taken from the directory of the workspace manifest. The workspace manifest is the directory that `workspace` of the package names, or the first `Cargo.toml` with a `[workspace]` in the directories above the manifest up to the root (up to the root of the file system when the second directory is not below the root); it is read only when the manifest has such a dependency and no `[workspace]` of its own. The manifest is read with a TOML parser (the `toml` crate), so that a dotted key, a quoted key, an inline table, a table with its own header and an array over several lines are read as cargo reads them.
- No source reference. No `.rs` file under the second directory (`src`, `tests`, `benches`, `examples`, `build.rs` and any other, but not those in the directory `target` directly under it, which holds the build output of the second crate) names `aealp_check`, `aealp_checks`, `aealp-check` or `aealp-checks` as a whole word, in code, in a comment or in a string, whatever the case of its letters. A whole word is one that has no letter, digit or underscore on either side. No file holds an `include!`, `include_str!` or `include_bytes!`, or a `path` attribute, with a string literal that lies inside the directory of either package when it is resolved against the directory of the file, which is the base of a `path` attribute wherever it stands in the file. For a macro the string is also resolved against the second directory, the directory of the second manifest, which is where `concat!(env!("CARGO_MANIFEST_DIR"), "/...")` starts in the files of the second crate itself. The files of a crate that has a manifest of its own below the second directory are resolved against the second directory too, and not against the directory of that manifest, which is what cargo gives them. For a macro the string literals of its arguments are also joined in order, with the literal that is the argument of `env!(` left out, and the joined string is resolved in the same two ways: `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../aealp-", "check/src/lib.rs"))` reaches the first crate by `/../aealp-check/src/lib.rs`, which no one of its literals does alone. No symbolic link under the second directory leads into either package. The files that a manifest under the second directory names are checked too: the `path` of `[lib]` and of each `[[bin]]`, `[[test]]`, `[[bench]]` and `[[example]]`, and `build` of `[package]`, each resolved from the directory of the manifest that names it. None lies, with `..` segments and symbolic links resolved, inside the directory of either package, and a `.rs` file among them that lies outside the second directory is read, after the files of the tree, as that one file, for words, includes and `path` attributes: the files that it declares with `mod` are not read. A path into `schemas/`, `examples/` or the data files of `checks/` is allowed.

The failing forms, with the start of each line after `D5 fails: `:

- `the second crate is missing: <dir> does not exist` and `the second crate is missing: <dir> is not a directory`. The other readings are not made then. A second directory that cannot be looked at, such as one below a directory that cannot be searched, is not one of the two: it is unmeasured, `cannot read <dir>: <error>`.
- Rust: `the second program is not Rust: <dir> has no Cargo.toml`, `the second program is not Rust: <file> is not valid TOML: <message> (line <n>)`, `the second program is not Rust: <file> has no [package]`, `the second program is not Rust: <file> has no [package] name` and `the second program is not Rust: no .rs file under <dir>`.
- Separate crate: `the second program is not a separate crate: <file> is the manifest of the first crate`, `the second program is not a separate crate: <file>:<line>: the package name <name> is the name of the package <package> of this repository`, `the second program is not a separate crate: <dir> is inside the first crate <dir>` and `the second program is not a separate crate: the first crate <dir> is inside <dir>`. The first crate toward the second: `the second program is not a separate crate: <first manifest>:<line>: <key> "<text>" is inside the second crate <second dir>`, where `<key>` is `[lib] path`, `[[bin]] path`, `[[test]] path`, `[[bench]] path`, `[[example]] path`, `[package] build` or, for a dependency, `[<table>] key <name> path` (a dependency with `workspace = true` is named with `takes the entry of the workspace`, as under "Manifest independent" below); `the second program is not a separate crate: <link> is a symbolic link into the second crate <second dir>`; and `the second program is not a separate crate: <file>:<line>: <form> of "<string>" reaches the second crate <second dir>`, with `<form>` as under "No source reference" and the joined string for a macro that joins.
- Manifest independent: `the second manifest depends on the first crate: <file>:<line>: [<table>] key <key> names the package <package>`, `... key <key> renames the package <package> (package = "<text>")` and `... key <key> has the path "<text>", which is inside the package <package>`. The table is written as a header is, such as `dev-dependencies`, `target.'cfg(unix)'.dependencies` or `patch.crates-io`. A dependency with `workspace = true` is named as `... <file>:<line>: [<table>] key <key> takes the entry of the workspace: <manifest>:<line>: [workspace.dependencies] key <key> ...`, with one of the three tails above for the entry. Of the dependencies that the reading finds, the one that stands first in the file is named, in the first manifest that has one. A dependency whose path lies outside the second directory is `D5 fails: the second manifest depends on a crate outside its own directory: <file>:<line>: [<table>] key <key> has the path "<text>", which is outside <second dir>`, also with `takes the entry of the workspace` for an entry of the workspace. A dependency that is the first package or the checks package by its key, its rename or a path inside either is named as the first crate and not as outside, whatever its path. `<file>` is the manifest that holds the dependency, which can be a `Cargo.toml` below the second directory.
- No source reference: `the second program refers to the source of the first crate: <file>:<line>: names <word>`, `... <file>:<line>: <form> of "<string>" reaches the package <package>`, where `<form>` is `include!`, `include_str!`, `include_bytes!` or `#[path]`, `... <file> is a symbolic link into the package <package>`, and `... <manifest>:<line>: <key> "<text>" is inside the package <package>`, where `<key>` is `[lib] path`, `[[bin]] path`, `[[test]] path`, `[[bench]] path`, `[[example]] path` or `[package] build`, and `<manifest>` is a `Cargo.toml` under the second directory. For a macro that joins its strings, `<string>` is the joined string, such as `include_str! of "/../aealp-check/src/lib.rs" reaches the package aealp-check`. The first reference in the first file that holds one is named, and an include is named rather than a word inside its own string. The symbolic links of the tree are looked at first, then the `.rs` files of the tree are read, then the `.rs` files that the manifest names outside the second directory, and the keys of the manifest last, so that a reference in a file is named before a key of the manifest that reaches the same package. `<word>` is written in lower case, as the scan compares it: `// AEALP-CHECK` is named `names aealp-check`.

A file that cannot be read is unmeasured (`cannot read <file>: <error>`), and so is a manifest of the first crate or of the checks crate that cannot be read or has no package name. A `Cargo.toml` below the second directory other than the second crate's own that is not valid TOML (`<file> is not valid TOML: <message> (line <n>)`) or not valid UTF-8 (`cannot read <file>: stream did not contain valid UTF-8`) is unmeasured, and the exit code is 2 when nothing else failed. The second crate's own manifest that is not valid TOML is the failure `the second program is not Rust: <file> is not valid TOML: <message> (line <n>)` and exits 1, and one that is not valid UTF-8 is unmeasured, as every file that cannot be read is. `the second program is not Rust: no .rs file under <dir>` is printed only when the walk of the second directory could look at everything under it. A directory that it cannot list, an entry of a directory that can be listed and not searched (mode 444), and a symbolic link that it cannot follow for a reason other than that the file it names is not there are each `cannot read <path>: <error>`: a link through a file that is not a directory and a link to itself are among the last, and a link to a file that is not there is not. The walk is then incomplete, D5 does not say that no `.rs` file is there, and the exit code is 2 when nothing else failed. A file outside the second directory that a manifest names and that D5 cannot look at, such as one in a directory that cannot be searched, is `cannot read <file>: <error>` too, said once for however many targets name it, and neither is a file that is not there, a path that runs through a file that is not a directory, or a path that is not a regular file, such as a directory: such a path is not read and is not unmeasured. It does not make the walk incomplete, so a failure that D5 observed in the same run, `no .rs file under <dir>` included, is still printed.

### The cases

The cases are those of D3 and D4, read with the same code: tasks and handoffs (exchanges A and C), and reports (exchange B). The expectation of a case, the exit code and the lines that the expect file and the directory of the case say, is the oracle. The first program is not: D5 compares the second program with the expectation, and the two programs with each other.

Each program is started as `--exchange a|b|c <file>` on each case. A case fails when the second program does not print the lines of the expectation, in full, and exit with the expected code and write nothing to standard error, and when what the two programs did differs in the exit code, the standard output or the standard error. The line of a failing case names the case and says what was expected and what each program did:

```
D5 fails: case <file>: expected exit <n> and output "<text>", the first program got exit <n> and output "<text>", the second program got exit <n> and output "<text>"
```

`and error output "<text>"` follows a program's output when it wrote to standard error, and `no exit code` replaces `exit <n>` when a signal ended it. The text is escaped as D3 writes it.

### What passes

The program prints a date line (UTC, RFC 3339) and then one of:

- `D5 passes: <n> cases (tasks <t>, handoffs <h>, reports <r>), 0 differences, Rust yes, separate crate yes, manifest independent yes, no source reference yes`, exit 0. The counts are those of D3 (tasks, handoffs) and D4 (reports), and `<n>` is their sum. The line is printed only when no failure was observed and nothing was unmeasured.
- One line `D5 fails: <reason>` for each failure, exit 1: the lines of the readings, the lines of the cases above, and the failures of D3 and D4 about the corpus itself (`no refusal case for <pointer> (<item>) in exchange <X>` and the two lines for the later entries of a list, `unexpected entry <path>` and the rest, which the sections "D3" and "D4" list), but not the failures of the bare-followed pair, which D5 does not run (the section "What D5 does not check").
- `unmeasured: <reason>`, exit 2. The causes are those of D3, and these:
  - `cannot build the second program: <why>`, when `cargo build` for the second crate fails or names no executable for the package, and `cannot build the checker: <why>` for the first program.
  - `cannot run the second program <path>: <error>` and `cannot run the checker <path>: <error>`, when a program does not exist or cannot be started. The reason is printed once, and no further case is run.
  - `cannot read <file>: <error>` for a file of the second crate, for a `.rs` file and a directory of the first crate (`crates/aealp-check`), which D5 reads toward the second, for the manifests below `crates/aealp-check` and `crates/aealp-checks`, and for a manifest of a workspace that the second manifest takes a dependency from.
  - `<file> is not valid TOML: <message> (line <n>)` and `<file> has no [package] name` for the manifests below `crates/aealp-check` and `crates/aealp-checks`, and `<file> is not valid TOML: ...` for the manifest of a workspace that the second manifest takes a dependency from and for a `Cargo.toml` below the second directory other than its own (the own manifest that is not TOML is the failure `the second program is not Rust`).
  - The arguments are bad: `unknown argument ...`, `--root needs a directory`, `--bin needs a file`, `--second needs a directory`, `--second-bin needs a file`, `an argument is not valid UTF-8`.

The exit code is 1 when a failure was observed, even if something else could not be measured, and the `unmeasured:` lines are printed as well. It is 2 only when no failure was observed and something could not be measured. Every name and text that a line holds is written with its control characters escaped, as D3 writes them.

### What D5 does not check

- That the second builder never read the source of the first. The readings are static: they show that the files of the second crate do not refer to the first crate, and not how the second crate was written. A copy of the first crate's code under other names passes them, and so does a second program that starts the first program through a path that its source builds at run time, and a program given with `--second-bin` that is a script that starts the first program. The second program that D5 accepts is one whose files carry no reference that the four readings find.
- A manifest that cargo refuses. D5 reads the keys that it knows, and skips a `path`, `build` or `workspace` that is not a string, a `workspace = false`, and an inherited dependency that the workspace does not hold. With a build, cargo refuses the manifest and the check is unmeasured; with `--second-bin` nothing is built, and D5 passes such a manifest when the four readings hold.
- A reference that a reading does not see: a path that a build script or the code puts together at run time (an environment variable that a build script sets and an include reads, or a program that opens a file by a path it builds), a string that is escaped (`"aealp\x5fcheck"`), a string that a macro other than `concat!` and `env!(` puts together, a path that reaches the first crate through a symbolic link to a directory that is under the second directory (a link is checked, and not followed), a dependency that cargo reads from another file than a `Cargo.toml`, such as `.cargo/config.toml`, and a file that is not a `.rs` file. Of the first crate toward the second the same is true, and the crate of the repository checks is not read toward the second.
- The build output of the second crate. The directory `target` directly under the second directory is not read, because the second crate is built where it stands and a dependency's build script writes `.rs` files there. A `.rs` file in it that the source of the crate declares with `#[path]` or includes is not read either, though the string that names it is checked as any other. A directory named `target` anywhere else is read.
- A crate below the second directory that reaches the first with the depth of its own directory. D5 resolves the strings of an include macro against the second directory, and cargo gives a crate that has a manifest of its own below the second directory that directory as `CARGO_MANIFEST_DIR`. In `helper/src/lib.rs` of a package `helper/` under the second directory, `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../aealp-", "check/src/lib.rs"))` reaches the first crate and is not found, and the string `/../aealp-check/src/lib.rs` in the same place is found, though cargo resolves it to a place below the second directory.
- A file outside the second directory that a manifest names. The `.rs` file that a `path` of `[lib]`, `[[bin]]`, `[[test]]`, `[[bench]]` or `[[example]]`, or `build`, of a manifest under the second directory names outside the second directory is read as that one file. The files that it declares with `mod x;` are not read, and the path itself is not refused: a `[[bin]] path` of `../aealp-helper/src/main.rs`, whose `mod inner;` is a file that names `aealp_check`, passes.
- A `path` attribute inside an inline module. D5 resolves a `#[path]` against the directory of the file. Rustc resolves one inside an inline module, `mod outer { #[path = "..."] mod x; }` in a `main.rs`, `lib.rs` or `mod.rs`, against the directory of the file with the name of the module added, `src/outer/` for `src/main.rs`. A `#[path]` there that reaches the first crate with the depth of that directory is not found, and one with the depth of the directory of the file is found, though rustc resolves it elsewhere.
- A manifest named `cargo.toml`. D5 reads the files named `Cargo.toml` and no other spelling. A file system that does not tell the case of letters apart, such as the default one of macOS, gives cargo the manifest of a path dependency whose file is named `cargo.toml`, so cargo builds that dependency and D5 does not read its manifest.
- A crate that the first crate depends on by path, outside both crates, whose own manifest depends on the second crate by path. The manifests of crates outside the first crate and the second directory are not read, so D5 passes.
- The lock file of the second crate. The build of the second crate does not pass `--locked`, so a `Cargo.lock` of the second crate that is missing or out of date is written by the build and not refused. The test of the repository with its own second crate fails when the build changes `crates/aealp-second-check/Cargo.lock` in the clone, and no test covers the build of another second crate.
- The manifest of the second crate that is a FIFO. D5 opens it to read it, waits for a writer and does not end.
- Cases that the corpus does not hold. D5 runs the cases of the corpus, and a second program that gives the right verdict for each of them and a wrong one for another record is not found by it. It does not fix the number of cases either: a deleted case of a class that has another case leaves D5 passing with a lower count, which the pass line shows, and `pins` and `cargo test` fail when a class loses the case that pins it.
- The bare-followed pair. D4 holds `changed/followed-instead-of-statuses.json` to `accepted/report-detailed.json` and requires the first program to refuse it. D5 reads the report as a changed case and does not run the pair: with the case deleted, D5 passes with one case less in the count of the reports, as it does for a deleted case, and D4 fails.
- The first program. D3 and D4 compare it with the expectations, and D5 compares the second program with them. A first program that is wrong on a case fails D5 on that case too.
- That the schemas and the lists of item names are right. Both programs embed the same files of `schemas/` and `checks/`, so D5 shows that two programs read them alike and that they give the verdicts that the cases expect. A wrong schema that no case of the corpus meets is found by neither.
- Where the two programs differ outside the corpus. The second program follows the schemas that it embeds: a changed `pattern`, `minLength`, `enum`, `required` entry or `format` changes its verdicts as it changes the first's. The differences that are known: the second compiles a `pattern` with the Rust `regex` crate, whose `\s`, `\S` and `\d` are Unicode classes, and the first follows ECMA 262, so U+0085 and U+FEFF count as whitespace in one and not in the other, and a timestamp with digits outside 0 to 9 is refused by both with different words; the `error:` lines and the `--help` text differ; and `--exchange` given twice, an upper-case exchange letter and `-h` are usage errors of the second program (exit 2), where the first uses the last exchange, accepts the upper-case letter and prints its usage.
- The error branches of either program. D5 runs each case with `--exchange` and a file, and reads the verdict.
- That the constraint list of the section "Value-level constraints" is true. The program `pins` and `cargo test` check it, and D5 does not.

## D6: the trials

`checks/d6` runs the four steps of D6 install, and then gives each of three delegation prompts to an agent that has the skill that `install.sh` wrote and to an agent that does not. Each agent is asked for the task record of exchange A in the file `task.json`, and the checker is run on the file. The trial measures whether an agent that has the skill writes a task that the checker accepts, in 3 of 3 trials, where the same prompts without the skill give a refused task at least once. Exit 0: both hold. Exit 1: a trial with the skill was refused, a step of D6 install failed, a skill file differs from the one that `install.sh` wrote, or the output or the files of the run hold a token prefix. Exit 2: something could not be measured, or the checker refused none of the three tasks without the skill (they were all accepted, or a trial left no task), which does not measure the skill.

```
./checks/d6
```

The launcher has the properties of `checks/d5` that the section "D5" describes, with `D6` where that section says `D5`: it finds the repository from the path that started it, refuses a symbolic link to itself, maps the exit status of `cargo` with what was printed (`D6 passes:` for 0, `D6 fails:` for 1, 2 as it is, anything else unmeasured), and holds no check. It passes its arguments to the program `d6`:

- `--root <dir>` names the repository to read, the current directory by default.
- `--claude <path>` names the program that is started as `claude`. Without it the program starts `claude` as the file that the `PATH` of the program names, by the path of that file, since the `PATH` of a trial does not hold its directory. A path that has a slash is read from the current directory.
- `--checker <file>` names the checker. Without it the program builds `aealp-check` with `cargo build` in the root, as D3 does, and takes the executable that cargo names.
- `--time-limit <seconds>` is the time that each trial may take, 300 by default.

### What a run costs

A run starts six agent sessions, three with the skill and three without it, and `claude auth status` once. The sessions run on the fleet login, the login that `claude` has stored, and count against the usage limit of the plan of that login. The model is the default of the login: the program passes no `--model`. The time limit is the limit of each trial. `claude auth status` and each run of the checker may take 60 seconds.

### What it runs

The run stops at the first step that does not hold or cannot be measured, in this order.

1. The four steps of D6 install, with their lines as that section gives them. A step that fails is `D6 fails: installer step <n> did not pass`, exit 1, and the run stops there.
2. The login. `claude auth status` prints JSON, and its `loggedIn` is true. The line is `unmeasured: not logged in` when it is false, and `unmeasured: cannot run claude: <error>` when `claude` cannot be started, does not end within 60 seconds, or prints no JSON, exit 2. The JSON holds an e-mail address and organisation ids, and the program does not print it or store it.
3. The configuration directory of the login. The path `$HOME/.claude/skills/aealp` does not exist. The line is `unmeasured: the configuration directory of the login holds a copy of the skill at $HOME/.claude/skills/aealp, so a trial without it cannot be measured` when it does, as a directory, a file or a symbolic link, one that leads nowhere included, `unmeasured: cannot read $HOME/.claude/skills/aealp, the place of a copy of the skill: <error>` when the path cannot be looked at, and `unmeasured: HOME is not set, so the configuration directory of the login cannot be searched for a copy of the skill` when `HOME` is not set or is empty, exit 2, and no trial is started. The section "Custody of the login" says why.
4. The skill file. The program runs `install.sh` with a `HOME`, a `CLAUDE_CONFIG_DIR` and an `XDG_DATA_HOME` that are fresh, empty directories, and reads every file of `$CLAUDE_CONFIG_DIR/skills/aealp`. The folder of each trial with the skill holds a copy of those files under `.claude/skills/aealp/`, a copy of the file that `install.sh` wrote and not a path that the installer wrote to. The program compares the sha256 of each copy with that of the file that `install.sh` wrote, once the copies are made and again when the agent of that folder has ended. The line `skill file sha256: equal in 3 of 3 folders` is printed after the first comparison. A difference is `D6 fails: the skill file in trial folder <n> differs from the file install.sh wrote: <which>`, exit 1, where `<which>` is `<file> is missing`, `<file> has other bytes`, `<file> is new` or `cannot read the copy: <error>`. A file that the agent added is named by the agent, and a line whose `<which>` holds `sk-ant-` is replaced as the section on the custody of the login says.
5. The trials. The files of `trials/prompts/` are the prompts, three files in the order of their names, and a directory that does not hold exactly three files is `unmeasured: trials/prompts holds <n> files, not 3`. For each prompt, in order, an agent with the skill runs, and after all three, an agent without it. Each trial has a fresh folder below the temporary directory of the system, created with mode 700, which is its current directory and is removed when the trial is done. The folder of a trial with the skill holds `.claude/skills/aealp/` and `task.json` when the agent writes it, and the folder of a trial without it holds nothing of AEALP.
6. The token prefix count.
7. The verdict.

A trial starts

```
claude -p <prompt> --output-format json --setting-sources project --max-turns 12 --allowedTools Write(/**),Read(/**),Edit(/**),Bash(aealp-check:*) --disallowedTools WebFetch,WebSearch
```

with its standard input closed. `Write`, `Read` and `Edit` are allowed for the folder of the trial, which is the project root that a rule beginning with a slash names, and `Bash` for the command `aealp-check`. Web access is denied. The program passes no `--dangerously-skip-permissions` and no permission mode. A trial with the skill and a trial without it have the same `PATH`: a directory first that holds the checker, a copy of the file that was built from this workspace, as `aealp-check`, so that no later build replaces it, and then `/usr/bin` and `/bin`, whatever the `PATH` of the program is, so that a trial does not depend on who runs the check. The two trials differ in the skill folder and in nothing else, and a trial without the skill has no `.claude/skills/aealp/` in its folder. The program relies on `--setting-sources project` to keep the user level of the configuration directory of the login out of a trial.

After a trial the program reads the JSON on its standard output. A trial that cannot be started, exits with a status other than 0, runs past the time limit, prints no JSON object with a boolean `is_error`, or has `is_error` true, is `unmeasured: trial <with|without> the skill <n> of 3 did not complete: <could not start|exit status other than 0|no exit status|time limit|no JSON|agent error>`, exit 2, and the output is not printed. `no exit status` is a process whose end status could not be read. For a trial that completed the program runs the checker on `task.json`: `<checker> --exchange a task.json` in the folder of the trial, and the task is accepted when the checker exits 0 and prints the line `accepted` and nothing else, and refused when the checker exits 1 and prints a line `refused: <reason>`. Every other result of the checker is no judgement: exit 2, a crash with any other status, an end by a signal, exit 0 without the line `accepted`, exit 0 with the line `accepted` and other output as well, exit 1 without a refusal line, and exit 1 with the line `accepted` as well as a refusal line. It is `unmeasured: the checker gave no verdict on the task of trial <with|without> the skill <n> of 3: <it exited <code>, which is no judgement|it was ended by a signal|it exited 0 and did not print accepted|it exited 0 and printed more than accepted|it exited 1 and printed no refusal|it exited 1 and printed accepted as well as a refusal>`, exit 2, and the run stops there. A checker that does not end within 60 seconds is `unmeasured: cannot run the checker: it did not end`, exit 2. A trial that left no `task.json`, or a `task.json` that is not a regular file, has no task: the checker is not asked, and the trial is neither accepted nor refused. That is not evidence about the skill: an agent can write nothing for a reason that has nothing to do with it, such as a tool that it was refused, so a run in which the checker refused none of the three tasks without the skill is unmeasured, and that `unmeasured:` says that the arm without the skill gave no refusal to compare with, not that the program failed. Its line is `trial <with|without> the skill <n> of 3: no task.json was written` or `trial <with|without> the skill <n> of 3: task.json is not a regular file`. The line of any other trial is `trial with the skill <n> of 3: accepted` or `trial with the skill <n> of 3: refused: <reason>`, and the same with `without the skill`. The reason is the first line that the checker printed for the refusal, without its first word `refused:`. After the three trials with the skill the program prints `with the skill: <k> of 3 accepted`, and after the three without it `without the skill: <x> of 3 accepted`.

### What passes

The program prints a date line (UTC, RFC 3339) and the lines above. When the six trials have completed it prints `token prefix count: <n>`, and then one of:

- `D6 passes: installer steps 4 of 4, skill file sha256 equal in 3 of 3 folders, with the skill 3 of 3 accepted, without the skill <x> of 3 accepted, token prefix count 0`, exit 0, with `<x>` 0, 1 or 2.
- `D6 fails: the output or the files of the run hold a token prefix`, exit 1, when the count is above 0.
- `D6 fails: with the skill <k> of 3 accepted`, exit 1, when a trial with the skill was refused or left no task.
- `D6 fails: with the skill <a> of <j> completed trials accepted`, exit 1, after the `unmeasured:` line or the `D6 fails:` line of a stop, when a trial with the skill was refused or left no task and a later trial did not complete or failed. `<j>` is the number of trials with the skill that completed before the stop, a trial that left no task among them as one that was not accepted, and `<a>` the number of those that the checker accepted. The trial that stopped the run, one that did not complete or one of which the checker gave no judgement, is not in `<j>`.
- `unmeasured: the run without the skill was accepted 3 of 3, so it does not measure the skill`, exit 2.
- `unmeasured: the run without the skill had no task that the checker refused, so it does not measure the skill`, exit 2, when the checker refused none of the three trials without the skill and they were not all accepted: each was accepted or left no task.
- `unmeasured: <reason>`, exit 2 (exit 1 when a token prefix, or a trial with the skill that was not accepted, is told after it, as the next paragraph says), for the causes above, for a copy of the skill at `$HOME/.claude/skills/aealp` and for a `HOME` that is not set, for output of a process that was not read to its end (the next paragraph), for a checker that gives no judgement on a task, and for a temporary directory that cannot be made, `install.sh`, the prompts, the checker or a file of a trial folder that cannot be read, started or built, and bad arguments (`unknown argument ...`, `--root needs a directory`, `--claude needs a path`, `--checker needs a file`, `--time-limit needs a number of seconds` when the value is missing, `--time-limit needs a whole number of seconds, 1 or more`, `an argument is not valid UTF-8`). The line for a bad argument quotes the argument and is made before any run exists, so it has no count: when it holds `sk-ant-` it is replaced by `a line that holds a token prefix is not printed`, and the exit code is 2.

The checks are made in the order of the list: a token prefix outranks a trial with the skill that was not accepted, which outranks output that was not read to its end, which outranks a run without the skill that was accepted 3 of 3, which outranks a run without the skill in which the checker refused no task. A run that stops as `unmeasured:` before the six trials have completed prints no count, except when the count is above 0: a token prefix is a failure even when a trial did not complete, and the run then prints `token prefix count: <n>` and the failure after the `unmeasured:` line. A trial with the skill that was not accepted is a failure in the same way: when a later trial did not complete, the run prints the `unmeasured:` line of the stop and then `D6 fails: with the skill <a> of <j> completed trials accepted`, and exits 1; a token prefix outranks it. Every line is written with its control characters escaped, as D2 writes them, no line holds what a `claude` process printed, and a line that holds `sk-ant-` is replaced by `a line that holds a token prefix is not printed`.

### The prompts

Each file of `trials/prompts/` is one paragraph that describes a delegation in plain words: who delegates what to whom, what the agent may modify, two or three conditions, and which version of the rules applies, with the identifiers to use. It ends by asking for the AEALP 0.1 task record (exchange A) in the file `task.json` in the current directory. No prompt names a field or an item of the records, or mentions the checker. `crates/aealp-checks/tests/d6_prompts.rs` reads every property name of the schemas and every item name and pointer of `checks/site-items.json` and `checks/chosen-items.json`, and fails when a prompt holds one, as the words of the name in the same order in any case; the test shows that it finds a name that is planted in a prompt.

### Custody of the login

The agent runs on the stored login, under the default configuration directory. A `claude` process of the run, `auth status` and the trials alike, has the environment of the program with these variables removed: `CLAUDE_CONFIG_DIR`, `AWS_BEARER_TOKEN_BEDROCK`, `CLAUDE_EFFORT`, every variable whose name begins `ANTHROPIC_` (`ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_CUSTOM_HEADERS`, `ANTHROPIC_BASE_URL` and `ANTHROPIC_MODEL` among them) and every variable whose name begins `CLAUDE_CODE_` (`CLAUDE_CODE_OAUTH_TOKEN` among them). `HOME` is the caller's. The program does not read or copy the credential file or the keychain item of the login, puts no token in an environment, an argument or a file, and does not run `claude setup-token`.

The program counts the occurrences of `sk-ant-` in what every `claude` process of the run wrote to its standard output and its standard error, in what the checker wrote to its standard output and its standard error for the task of each trial, and in every regular file below the folder of each trial once its agent has ended, which holds `task.json` and any other file that the agent wrote. A symbolic link below the folder is not followed. A file of the folder that cannot be read is `unmeasured: cannot read the files of the folder of trial <with|without> the skill <n> of 3: <error>`, exit 2. A count above 0 is a failure, and what was found is not printed. A count of 0 is reported only when every pipe was read to its end. A read that fails, and a pipe that is still open 2 seconds after its process ended (a process that `claude` started can hold it), leave the program with what was read and not with what was printed, so the run prints `unmeasured: a read of the output of a process failed, so the token prefix count of the run is not known` or `unmeasured: the output of a process was still open when the time to read it ran out, so the token prefix count of the run is not known`, exits 2, and prints neither `token prefix count: 0` nor `D6 passes:`. The note is for the standard output and for the standard error of every process alike. When a trial with the skill was not accepted as well, that is a failure that was observed: the run prints `D6 fails: with the skill <k> of 3 accepted` first and then the `unmeasured:` line, and exits 1. The remaining trials are still made. Every line of the report goes through one step, and the line for a bad argument, which is made before a report exists, is withheld in the same way without a count: a line that holds `sk-ant-` is not printed, its occurrences are added to the count, and `a line that holds a token prefix is not printed` is printed in its place. Two lines hold text that an agent chose: the reason of a refusal, which is the one thing of what the checker wrote that a line holds, and the name of a file that the agent added to the skill folder, which the line `<file> is new` holds. A reason that holds `sk-ant-` is left out of its own line first, which then reads `trial <with|without> the skill <n> of 3: refused: the reason is not printed, it holds a token prefix`. The count is a total over the sources, and an occurrence that two of them hold is counted once for each: a file that the agent added, whose name and body both hold `sk-ant-`, adds 2.

A trial without the skill runs under the default configuration directory of the login, `$HOME/.claude`, because `CLAUDE_CONFIG_DIR` is removed from its environment, and `install.sh` puts the skill in `$HOME/.claude/skills/aealp` when `CLAUDE_CONFIG_DIR` is not set. Whether a copy there reaches the agent depends on `--setting-sources project`, which the program does not measure. If it did reach some of the trials without the skill, one refusal among them would be enough for `D6 passes` to print a contrast that the run did not establish. So the program looks at that one path before any trial. It reads whether the path exists and nothing else: no file of the configuration directory is opened and the credential file is not touched. Whoever runs `checks/d6` on a machine where they installed the skill for themselves moves the copy away first.

### What D6 does not check

- That the result says more than it does. The run is six sessions of an agent that does not repeat itself, so 3 of 3 with the skill and at most 2 of 3 without it, with at least one task refused by the checker, is not a statistical claim. Another run of the same repository can read otherwise.
- That a task is sensible. A task is accepted when the checker accepts it: it has the items that the schema of exchange A requires, and nothing says that its text states what the prompt says, or that the identifiers are the ones that the prompt gave.
- That an agent used the skill, or that the agent without it lacked the skill. The check reads the outcome of the checker on the file. A task that is refused may be refused for a reason that has nothing to do with the skill.
- That no copy of the skill reaches an agent without it by another way. The folder of a trial without the skill holds none, and the program stops when `$HOME/.claude/skills/aealp` exists, but it reads nothing else of the configuration directory of the login: a skill under another name there, or one that another place holds, is not looked for. Whether `--setting-sources project` keeps a skill of the user out of a session is not measured.
- That a process ends. The time limit kills the process that the program started, and not the processes that it started, and a signal that is sent to the program alone, such as `kill -TERM`, ends the program with its trial folders below the temporary directory and its `claude` process still there. The launcher removes only its own temporary files.
- That the tools that the program allows are the ones that the agent wants. An agent that asks for another tool is refused it, which can leave no `task.json`.
- That the environment of a `claude` process holds nothing but what it needs. The program removes the variables that the section "Custody of the login" lists and passes every other variable of its caller on, except `PATH`, which it sets, so a variable such as `GH_TOKEN` reaches the agent and the programs it starts. The allowed tools do not bound which read-only commands the agent runs: `cat` and `wc` on a file of its folder run with no rule that allows them. What bounds the files that it reads is the working directory of the session, which `claude` applies, and the program does not measure that bound. Start `checks/d6` from a shell that holds no credential that the trials do not need.
- That nothing printed or written holds a credential. The count is of the prefix `sk-ant-`, so a key or a token of another form that a process printed or an agent wrote is not counted, and a line that holds one is printed.
- The `PATH` that a command of the agent sees. The program sets the `PATH` of the `claude` process, and what `claude` and the shell that it starts do with it is not read.
- The model, which is the default of the login, or the version of `claude`.
- Exchanges B and C. The trials ask for a task of exchange A.
- That the stand-in `claude` of the tests behaves like `claude`. The tests of D6 never start `claude`.

## Value-level constraints

D2 tests that an item is present and, for some, that it is not empty. A constraint on a value that is present, such as a type, a constant, a value of an enumeration, a pattern, a minimum length or a format, is tested by a record that holds a wrong value. The changed cases are those records, and the section "The changed cases" says how they are made.

A class is one change to the schemas, and a case pins the class when the lines that the command prints for the case differ between the schemas and the changed schemas. That is the comparison that D3 and D4 make. The classes are the deletion of one keyword from a schema (`type`, `enum`, `const`, `pattern`, `minLength`, `minItems`, `format` and `$ref`) and the removal of one value from an enumeration. A `$ref` is a keyword so that each field that names a definition has a class of its own, as a field that stops being held to `$defs/identifier` or `$defs/text`. A class is written `<schema>:<pointer of the keyword in the schema file>`, with `A`, `B` or `C` for the schema, as `A:/$defs/identifier/pattern`, and `<schema>:<pointer> without <value>` for an enumeration value. A change to the schema of A changes the records of C too, which takes it in.

`checks/constraint-pins.json` lists every class. For each it says whether D2 would still pass with the class applied (`survives_d2`), and either cases that pin it (`pinned_by`, some of the cases that do) or the reason that none does (`unpinned`). The classes that no case pins are three classes of the schema of C that the schema of A holds in the same form on the same field (`C:/type`, `C:/properties/requirements/type` and `C:/properties/requirements/items/type`): deleting one changes no judgement. Every class of the schema of B is pinned: it has 52 classes, 45 of which survive D2. `cargo test` measures every class against every case and fails when a class is missing from the list, when a case that is listed does not pin its class, and when a class that is listed as pinned by none is pinned by a case. The program prints the same measurement:

```
cargo run -q -p aealp-checks --bin pins
cargo run -q -p aealp-checks --bin pins -- --classes
```

It prints a summary, for each case the classes that it pins, and the classes that none pins with their reasons; with `--classes` it prints each class first. It exits 0 when the list is true and 1 when it is not, and 2 when it cannot measure. Every line of the output is written with its control characters, U+2028 and U+2029 escaped as the checks write them (`\n`, `\r`, `\xNN`, `\u{2028}`, `\u{2029}`), the `unmeasured:` line of the sweep too, so that a directory or a file name that holds a newline cannot start a line of its own. The one line in another form is `unmeasured: unknown argument "<argument>"; ...`, which quotes the argument as `d2` to `d6` quote theirs, in the debug form of a Rust string: a tab is `\t`, DEL is `\u{7f}`, ESC is `\u{1b}`, U+0085 is `\u{85}`, and a quote and a backslash are escaped. It holds no control character and no line separator either, and a newline, a carriage return, U+2028 and U+2029 read the same in both forms.

The measurement has these limits. It changes the schemas in two ways, and a change of another kind, such as a pattern that is replaced by another or a minimum length that is raised, is not swept. A keyword of a definition that many fields share is one class, and is pinned by a case on one field that uses it; the other fields that use the definition have their own `$ref` classes and not their own classes for its keywords. A class can be pinned by a case that D2 reads although D2 passes with the class applied: the lines that D3 and D4 compare differ (`refused: missing <item> (empty)` against `refused: invalid <item>: ...`), and D2 compares the verdict and the pointer of the item. `survives_d2` says which classes D2 does not notice. It applies the rule of D2 to the changed schemas in memory and does not run D2: `cargo test` runs D2 on a scratch copy with the keyword of each of four classes removed from the schema of A, and the exit code agrees with `survives_d2` (`survives_d2_is_what_a_run_of_d2_on_the_changed_schema_says` in `crates/aealp-checks/tests/pins.rs`).

## Install the skill

`skill/aealp/SKILL.md` is a skill for Claude Code and Cursor, a Markdown file with YAML front matter (`name: aealp` and a `description` that says when an agent uses it). It tells an agent how to follow AEALP 0.1: the task with its Policy Package of eight items (exchange A), the work product with its Evidence Record (B), and the handoff, where the child task carries the parent obligations that apply, each with its origin, and cannot weaken them (C, the rule of section 08). It names the fields of the schemas in `schemas/`, gives a template for each exchange that the validator accepts, and says how to write a record to the file the user names and check it with the command of the validator: run it, fix every refusal line, run it again, answer only when it prints `accepted`, and say that the record is unchecked when no checker can be run. It does not enforce behaviour at run time, and it does not check that work stays within the limits a task states.

```
./install.sh
./install.sh --uninstall
./install.sh --help
```

`install.sh` is a launcher. It finds the directory that holds it, enters it, and runs `cargo run -q -p aealp-install -- <arguments>`, so the installer is `crates/aealp-install` and the run needs `cargo`: with no `cargo` on the `PATH` it prints `install.sh: cannot find cargo, which builds and runs the installer` on standard error and exits 1. The source is `skill/aealp/` of the repository that holds `install.sh`.

### Where it copies

The skill is copied to two paths:

- `$CLAUDE_CONFIG_DIR/skills/aealp` when `CLAUDE_CONFIG_DIR` is set and not empty, `$HOME/.claude/skills/aealp` otherwise.
- `$HOME/.cursor/skills/aealp`.

When the two are one path, one line is printed for it. `HOME` that is unset or empty is refused with a message. `HOME`, `CLAUDE_CONFIG_DIR` and `XDG_DATA_HOME` must be absolute paths with no `..` component. A `HOME` or `CLAUDE_CONFIG_DIR` with a newline is refused, because the skill paths are recorded one to a line; an `XDG_DATA_HOME` with a newline is not, because the path of the list file is not recorded. A `.` or an empty component is written out of the path.

### What it prints

One line for each path, in the format of `printf '%-9s %s\n'`: a word padded to nine characters, a space and the path, with every control character of the path written out as in the checks. The Claude path comes first.

| Word | Meaning |
| --- | --- |
| `installed` | The path was absent. |
| `updated` | The path was present and differed from the source. It is now equal to it. |
| `unchanged` | The path was equal to the source. Nothing was touched: no byte, mode or modification time changes, and no temporary file is made. |
| `removed` | `--uninstall` removed the path. |

Equal means the same directories and files, the same bytes in each file, directories of mode 755, and files of mode 755 where the source file has an executable bit and 644 otherwise. The modes of the target do not depend on the umask of the checkout. A file is written to a temporary name beside its target, which is created with its mode less what the umask takes away, given its mode, and renamed onto it. A directory that the installer makes above the skill path or the list is made with mode 755 less what the umask takes away, so that none is writable by the group or by others.

### The list

The paths are recorded in `${XDG_DATA_HOME:-$HOME/.local/share}/aealp/installed`, one absolute path to a line. A run writes it before it writes the first target, and records every path it prints, each once, after the lines that stood in the list. A list that would read as it does is not written again. The list is the only record of what `--uninstall` may remove.

### Update

An update makes the target directory equal to the source. A file that the source does not have is removed, an entry of another kind (a directory where the source has a file, a file where it has a directory, a symbolic link) is replaced, and a symbolic link inside the target is removed or replaced and never followed. A symbolic link in a directory above the skill path, such as a `~/.claude/skills` that points to a shared directory, is followed; only the skill path is checked.

### Uninstall

`--uninstall` reads the list and removes each recorded path that is there, with what it holds, and nothing beside it. A file or a directory that stands next to `skills/aealp` stays, and so do the `skills` directory, the directories above it, and the directory that held the list. It prints `removed` and the path for each, and then removes the list. A recorded path that is absent is skipped without a line. With no list it prints `aealp is not installed: there is no list of installed paths at <path>` and exits 0.

A recorded line is refused, with a message on standard error and nothing removed for it, when it:

- is not an absolute path, or is empty;
- has a `..` component, or an empty or `.` component;
- does not end in `skills/aealp`;
- names a symbolic link, which is not followed, or a path that is not a directory.

The other lines are still processed. When a line was refused the run exits 1 and keeps the list. A recorded line that passes these rules names a directory that `--uninstall` removes: a list edited to name another directory that ends in `skills/aealp` has that directory removed. A symbolic link in a directory above the skill path is followed, as it is for an update: only the skill path itself is checked.

### What it refuses

The exit status is 1, with a message on standard error, and nothing is written, for:

- `HOME` unset or empty, or a path of the environment that is relative or has a `..` component, or a `HOME` or `CLAUDE_CONFIG_DIR` that holds a newline.
- A target that is a symbolic link, dangling or not, or exists and is not a directory. Both targets are read before the first is written.
- A source that is missing, is a symbolic link, or holds anything but regular files and directories.
- An unknown option. `--help` and `-h` print the usage and exit 0, and need no `HOME`.
- A `PATH` without `cargo`, which `install.sh` says before it starts the installer.

### D6 install

```
cargo run -q -p aealp-checks --bin d6-install
```

The program runs the four installer steps of D6 through `install.sh`, under an empty `HOME` and an empty `CLAUDE_CONFIG_DIR`. It creates three temporary directories for `HOME`, `CLAUDE_CONFIG_DIR` and `XDG_DATA_HOME`, sets those three variables for the installer it starts, and removes the directories when it ends. It touches no real home. `CARGO_HOME` and `RUSTUP_HOME`, when the environment of the program does not set them, are set to the directories below its real `HOME`, so that the `cargo` that `install.sh` starts finds its toolchain under the empty `HOME`.

The root is the current directory, or the directory given with `--root`. After the date line it prints one line for each step, and stops at the first step that fails:

1. `D6 install step 1 passes: ...` when the first run prints `installed` for both paths, each path holds the files of `skill/aealp/` byte for byte, and the list records both paths.
2. `D6 install step 2 passes: ...` when the second run prints `unchanged` for both, and the kind, mode, size, SHA-256 and modification time of every entry under both skill paths, and the bytes of the list, are as they were.
3. `D6 install step 3 passes: ...` when, after the program appends to the first file of `skill/aealp/` in the Claude path, a run prints `updated` for that path and `unchanged` for the other, the edited file has the source bytes again, and the other path is as it was.
4. `D6 install step 4 passes: ...` when, after the program places a file beside each skill path in its `skills` directory, `--uninstall` prints `removed` for both, both skill paths are absent, the list is gone, and the two files stand as they were.

A step that does not hold prints `D6 install step <n> fails: <reason>`. The exit status is 0 when all four pass, 1 when a step fails, and 2 with `unmeasured: <reason>` when the program cannot measure: `install.sh` or `skill/aealp/` cannot be read, `install.sh` cannot be started, a temporary directory cannot be made or has a newline in its name, or the arguments are bad. Every file name, and any control character in what the installer printed, is written out in the line, as in D2.

### What it does not do

- It downloads nothing. The skill is copied from the repository that holds `install.sh`.
- It installs no binary. `cargo run` builds the installer under `target/`, and the skill is the only thing copied.
- It edits no settings file of Claude Code or Cursor.
- It does not check that an agent follows the skill, or that the skill is loaded.
- It does not run twice at once. Two runs on the same targets can fail, one of them with a message that a file it was writing or removing is gone, and the tree was right at the end of each of three measured rounds; and `cargo run` links its binary again at the start of a run, which on macOS can end a run that has just started.

## Development

```
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

The second crate is outside the workspace, so these four commands leave it out. `cargo test --workspace` runs its tests all the same, through `crates/aealp-checks/tests/second_crate.rs`, which starts `cargo test --locked --offline --manifest-path crates/aealp-second-check/Cargo.toml` and requires exit 0, one result line for each of the four test targets of the crate, at least one passed test in each target, and a count of passed tests that is not below the number that the file states. The other three are made for it with the manifest path:

```
cargo build --locked --manifest-path crates/aealp-second-check/Cargo.toml
cargo clippy --all-targets --manifest-path crates/aealp-second-check/Cargo.toml -- -D warnings
cargo fmt --check --manifest-path crates/aealp-second-check/Cargo.toml
```

The workspace sets `rust-version` to 1.88 in `[workspace.package]` of `Cargo.toml`, and each crate of the workspace inherits it; the second crate declares 1.88 in its own manifest, and has its own `Cargo.lock`. It is the highest `rust-version` that a package of either `Cargo.lock` declares: `time` 0.3.55 declares 1.88 and `jsonschema` 0.61.2 declares 1.85, and the code of this repository needs 1.82 for `Option::is_none_or`. The version is read from those declarations, and no build with a toolchain at 1.88 has measured it. A toolchain below 1.88 stops with the version message of cargo and not with a compiler error. `crates/aealp-checks/tests/rust_version.rs` fails when a crate, the second crate among them, does not declare the version, when a package of either `Cargo.lock` requires more, or when the version is higher than the highest that a package outside the workspace and the second crate declares.

A `cargo build` that another process runs in the same target directory while the tests run can replace the checker that a test starts, and a test then prints `cannot run the checker`; the locks of the tests keep the tests apart from each other and not from another process. The installer test that stops a run with a directory the user cannot write (`the_list_is_written_before_the_first_target_so_that_a_run_that_stops_is_still_reached` in `crates/aealp-install/tests/install.rs`) prints `skipped` and passes when the user can write there, as root can.

The tests of the launchers start `cargo` in scratch copies of the workspace, and run the launcher with a `cargo` of their own first in the `PATH` for the cases that need no build, under each shell that the Checks section names that the system has. A shell that is missing is skipped, and the test prints that it was; a test fails when `sh` did not run. The tests of D3 and D4 start them on scratch copies of the corpus, with stand-ins for the command line that print what a broken checker would. The tests of D5 start it on scratch copies that hold a stand-in for the second program, a small Rust package of its own that starts the checker and passes its output through, and that change the stand-in or its files in one way each. `cargo build` replaces the file of a program under `target/` each time it runs, so the tests of the launchers of D3 to D6 hold one lock (`crates/aealp-checks/tests/launcher_support/mod.rs`) while a launcher runs with the real `cargo`, and the tests of the programs `d3`, `d4`, `d5` and `d6` hold a lock for the same reason: no test starts a program while another builds it. A test that reads a launcher and not the build gives it a copy of the checker that no build replaces. The stand-in for the second program is one file (`crates/aealp-checks/tests/second_stand_in/mod.rs`) that the tests of D5 and of its launcher share. The tests of D6 start the program with a stand-in for `claude`, a shell script that answers `auth status`, writes an accepted task to the folder of a trial that holds the skill and a refused task to one that does not, and logs its arguments, its home, its folder and the names of its environment variables; a variable of the environment of the program makes it fail in one way. They run on scratch repositories whose `install.sh` is a stand-in, with a copy of the checker given with `--checker`, and on this repository through the real `install.sh`; the tests of its launcher run in a copy of the clone, with the stand-in given with `--claude`. No test starts the real `claude`. `crates/aealp-checks/tests/d6_prompts.rs` reads every field name and item name from the schemas and from the two lists that the validator embeds, and fails when a prompt holds one. `crates/aealp-checks/tests/skill.rs` runs each template of the skill through the checker.

The tests of the installer start the program in a scratch repository with a `HOME`, `CLAUDE_CONFIG_DIR` and `XDG_DATA_HOME` of their own; a directory that a test expects to survive a removal is one the test creates. The tests of D6 install run the program on this repository, through the real `install.sh`, with a `HOME` that must be as it was afterwards, and on scratch repositories whose `install.sh` is a stand-in that carries one fault each. The tests of `install.sh` run it one at a time, for the reason the section "Install the skill" gives.

## Licence

Apache License 2.0, in `LICENSE`.
