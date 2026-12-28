# AEALP reference

A reference implementation of the Agentic Engineering Assurance Layer Protocol (AEALP) 0.1: a checker that reads the records agents exchange and refuses the ones that leave out what the protocol requires. It is for people who build or run agents and tools that pass tasks, reports and handoffs to each other.

[AEALP](https://aealp.org) is "a proposed open protocol for carrying engineering policies and execution evidence across AI agents, tools and vendors." Its first version concerns information exchange: what a task must say, what a report must show, and what travels when one agent hands work to another. This repository turns that information into schemas, a command you can run and a skill, a package of instructions that an agent such as Claude Code loads, which teaches the agent to write the records.

A report that says only that the policy was followed gives the next agent nothing to check. This checker refuses that report and names the item it lacks.

The checker looks at what a record says. It takes no position on how the work was done.

## What is in the repository

- **Record formats.** One JSON Schema for each of the three exchanges (A, a task; B, a report; C, a handoff), and one for the acknowledgement that a receiving agent can return about a Policy Package, in `schemas/`.
- **A checker.** `aealp-check` reads one record. It prints `accepted`, or one line for each item the protocol requires that the record leaves out.
- **A second checker.** It shares no code with the first and reads the same schemas, has its own `Cargo.lock`, and gives the same verdict as the first on all 299 records in `examples/`.
- **A skill for agents** such as Claude Code and Cursor, with an installer. It names the fields of a task, a report and a handoff and the command that checks one.
- **Examples.** Records that are accepted, records that are refused, and, for each item the protocol requires, a record that lacks exactly that item.

## Try it

You need a Rust toolchain, which [rustup.rs](https://rustup.rs) installs; the workspace declares 1.88 as its minimum. Clone the repository, and run these from its root. The first run builds the checker, so it takes longer than the later ones.

```
git clone https://github.com/Kealu-Inc/aealp-reference.git
cd aealp-reference
```

Then check three records:

```
$ cargo run -q -p aealp-check -- --exchange a examples/exchange-a/accepted/task-original.json
accepted

$ cargo run -q -p aealp-check -- --exchange a examples/exchange-a/refused/missing-task-id.json
refused: missing A2 task ID

$ cargo run -q -p aealp-check -- --exchange b examples/exchange-b/changed/followed-instead-of-statuses.json
refused: missing B5 status for each requirement
```

The names in the refusals come from aealp.org. `A2` is item 2 of exchange A, the task ID. `B5` is item 5 of exchange B, the status for each requirement. The last record is a report that says only that the policy was followed, in place of its statuses. The checker refuses it: a report lists its statuses, each with who assigned it and on what basis.

## The three exchanges

AEALP describes three exchanges. The reference checks one record of each. The section numbers below are those of aealp.org.

- **A, a task with its Policy Package** (section 05 of aealp.org). The Policy Package is what the task says: which policy applies and in which version, which requirements are individually identified, what the recipient may change and what evidence is expected back.
- **B, the work product with its Evidence Record** (section 06). The Evidence Record is what the report says: what was done against each requirement, who assigned each status and on what basis, how the work was performed, and which exceptions and limitations apply. aealp.org says the executing agent "records limitations, failed checks and unsupported requirements rather than reducing the result to a generic success message".
- **C, a handoff** (sections 04 and 08). When work moves to another agent, the relevant policy and evidence travel with it. The task that passes work on is the parent task, and the task it creates for the next agent is the child task. Each requirement that the child inherits from the parent carries its origin: the policy it comes from and the version of that policy.

Section 04 also describes a minimal acknowledgement. The reference checks it as a fourth kind of record, apart from the three exchanges: [The acknowledgement](#the-acknowledgement) describes it. An exchange does not need one.

## What the checker refuses

The checker refuses a record that leaves out an item the protocol requires, and it names the missing item. It does not ask how the agent did the work.

- A task names its policy with a version reference, states each requirement on its own, says what the recipient may change and says what evidence it expects.
- A report lists its statuses, each `met`, `not_met`, `not_evaluated` or `unsupported`, with who assigned it and on what basis. It names the artifacts it read and wrote, the method, the timestamps and the exceptions and limitations. "Followed" alone is refused.
- A handoff carries the policy of the child task, a reference to the parent task or to prior evidence, and the origin of each requirement it passes on.
- An acknowledgement lists, for each requirement that the receiving agent answers, a status that is `supported`, `unsupported` or `conflicting`, with who assigned it and on what basis. It says nothing about work done: a record that names a run, an attempt, outputs or the times of a run is refused.

## The records

The tables map each item of aealp.org to the field of the schema that carries it. A pointer such as `policy.policy_id` names a field inside an object. `[]` marks a list. A field is required unless the table says it is optional. Every identifier is a non-empty string without whitespace, and every text is a string with at least one non-whitespace character. Fields that the tables do not list are accepted and not checked.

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

`enforcement` is optional on a requirement: `{"kind": "narrative" | "deterministic", "control": text}`. A `narrative` enforcement says the requirement is met in words rather than by a control, and the record carries no further field for it. A `deterministic` one says that a control enforces it, and `control` is required and names that control. Section 05 says an obligation that needs deterministic enforcement must identify the implementing control, or be escalated as unsupported. The schema models the first half: it checks that a control is named, not that it exists. "Escalated as unsupported" is carried by the status `unsupported` in exchange B and is not checked across records.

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

Optional field: `protocol_version` (the string `0.1`). Section 06 says that every status names who assigned it and on what basis, so the schema requires `assigned_by` and `basis` on each entry of `requirement_statuses[]`. A report that says only `followed` and lists no statuses is refused for item 5.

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
| Item 8 of the Policy Package applies to every handoff | `lineage` is required, with `parent_task_ref`, `prior_evidence_refs[]` (at least one entry) or both, as in A. The site's item 8 reads "parent-task or prior-evidence references". |
| Each obligation has its origin, and the origin is the policy it comes from and the version of that policy | `requirements[].origin` is required on every requirement, and `requirements[].origin.policy_id` and `requirements[].origin.immutable_ref` are required in it. The written text says "each with its origin" and no more. The site's diagram writes "origin: POLICY-01 v1", and the site labels its diagrams illustrative. `origin.task_id` and `origin.requirement_id` are optional: the task that stated the requirement and its ID there. |

### The acknowledgement

Schema: `schemas/exchange-ack-acknowledgement.schema.json`. Site: section 04.

Section 04 says: "A minimal acknowledgement can report supported, unsupported or conflicting requirements without asserting that execution has succeeded." The site gives no fields. This repository reads the sentence as a record of its own, which a receiving agent returns about a Policy Package before it does the work. For each requirement of the Policy Package that it answers, the agent says whether it supports the requirement, does not support it, or finds it in conflict. The record is optional. A task, a report and a handoff are checked as they are with or without an acknowledgement, and none of their fields changes.

An acknowledgement says nothing about whether work was done. The statuses of a report (`met`, `not_met` and `not_evaluated`) are refused in it, and so is a record that carries a `run_id`, an `attempt_id`, `output_artifacts` or `timestamps`, because each of them says that execution took place.

The site states no numbered item for it. ACK1 to ACK6 number the members that this repository requires.

| Item | Field |
| --- | --- |
| ACK1 Record ID | `record_id` |
| ACK2 Task ID | `task_id`, the task whose Policy Package the record answers |
| ACK3 The policy version addressed | `policy_addressed.policy_id`, `policy_addressed.immutable_ref` |
| ACK4 Issuer and issuer relationship | `issuer.party_id`, `issuer.relationship` (text; the issuer is the receiving agent) |
| ACK5 Acknowledgement of each requirement | `requirement_acknowledgements[]` (at least one), each with `requirement_id`, `status` (`supported`, `unsupported` or `conflicting`), `assigned_by` (an identifier) and `basis` (text) |
| ACK6 Time of issue | `issued_at`, an RFC 3339 date-time |

Optional field: `protocol_version` (the string `0.1`). Fields that the table does not list are accepted and not checked, except the four that report execution.

You check one with `--exchange ack`. This record gives a requirement the status `met`, which is the status of a report:

```
$ cargo run -q -p aealp-check -- --exchange ack examples/exchange-ack/changed/requirement-acknowledgements-status-met.json
refused: invalid ACK5 requirement acknowledgements: status: expected one of "supported", "unsupported", "conflicting"
```

An acknowledgement that the checker accepts prints `accepted`, as the other records do. The checker does not compare it with the Policy Package that it answers: [What the checker does not do](#what-the-checker-does-not-do) says what that leaves open.

## Check a record

```
cargo run -q -p aealp-check -- --exchange a|b|c|ack <file>
```

Exchange `a` is a task, `b` a report, `c` a handoff and `ack` an acknowledgement. For an accepted record the command prints `accepted` and exits 0. For a refused record it prints one line for each refused item and exits 1:

- `refused: missing <item>`: the item is absent.
- `refused: missing <item> (empty)`: the item is present and empty.
- `refused: invalid <item>: <reason>`: the item is present and its value is wrong.

A file that cannot be read, is not JSON, or an option the command does not know prints `error: ...` on standard error and exits 2: no verdict was made. [docs/checker.md](docs/checker.md) has the full list of messages, the names of the items and the library interface.

## Use it with an agent

`skill/aealp/SKILL.md` teaches an agent to follow AEALP 0.1: to write a task with its Policy Package, to return a report with its Evidence Record, to hand work on with the parent obligations intact, and to follow the rules of behaviour of section 07 of the site. It names the fields of the schemas and the command that checks a record.

```
cargo run -q -p aealp-install --              # install the skill for Claude Code and Cursor
cargo run -q -p aealp-install -- --uninstall  # remove it
```

Run them from the repository root. The installer copies the skill to `~/.claude/skills/aealp` (or `$CLAUDE_CONFIG_DIR/skills/aealp`) and to `~/.cursor/skills/aealp`, prints `installed`, `updated` or `unchanged` for each path, changes nothing when you run it twice, and removes only its own paths with `--uninstall`. [docs/installer.md](docs/installer.md) has the details.

## What the checker does not do

The checker reads one record. It does not enforce behaviour at run time: aealp.org says that a policy message is not runtime enforcement. A record that the checker accepts has the items the schemas require, and that says nothing about whether the record or the work conforms to AEALP. aealp.org says that "Conformance will not be advertised before its requirements and tests exist", and this repository makes no claim of conformance.

It does not check:

- that requirement IDs are unique, that every requirement of a task has a status in its report, that a reference can be resolved, that timestamps are in order, or that a child task keeps the obligations and authority of its parent;
- that an immutable reference is immutable: a label such as `latest` is accepted;
- that a derived task says it is derived: a task that omits `derivation` is read as original work;
- that the party named as having assigned a status exists, or that the stated basis supports the status, in a report and in an acknowledgement;
- that an acknowledgement matches the Policy Package that it answers: its `requirement_id` values are not compared with the requirements of the task, and its statuses are not compared with the report that follows;
- the rules of behaviour in section 07 of aealp.org, such as the handling of unsupported obligations and the provenance of evidence;
- whether work stays within what a task permits: the task says what the recipient may change, and nothing compares a report with that statement;
- handoff by reference, which section 04 allows: the schema for C takes the Policy Package inline;
- whether an acknowledgement is true: a status of `supported` is not checked against what the agent can do.

## Where the protocol is silent

aealp.org lists the minimum information of each exchange and gives no schema. Where the reference needs something the written text does not state, it makes a choice. The table lists each choice with its reason, so you can see where the reference follows the text of the site and where it reads something into it.

| Choice | Reason |
| --- | --- |
| Every field name | The site gives no schema. |
| `derivation` (optional in A; required in C, as `derived` or `delegated`) | The site states item 8 as conditional on the work being derived or delegated. A record needs a way to say which it is. In A it may be left out, so that an original task needs nothing beside the minimum information. |
| `delegated_scope.may_change` | A task says what the agent may change, so that the recipient has a limit to stay within. The site's item 4 says "delegated scope" and no more. |
| `policy_authority.capacity` as `owner` or `authorized_delegator` | Item 3 reads "Policy owner or authorized delegator". A record says which of the two the party is. |
| The names `started_at`, `completed_at` and `issued_at` | Item 7 reads "Timestamps" and names none. These say when the work began and ended and when the record was issued. |
| All three timestamps `started_at`, `completed_at` and `issued_at` required | Item 7 reads "Timestamps" and does not say which. A record that omits one leaves out when the work began, when it ended or when the record was issued. |
| `requirement_statuses[].assigned_by` and `requirement_statuses[].basis` required | The site says in one sentence, "Every status names who assigned it and on what basis.", under the heading "Illustrative statuses" and after its list of minimum information. That list has nine entries and names neither field, so this table lists the two fields as choices of the reference. |
| The status values `met`, `not_met`, `not_evaluated` and `unsupported` as the closed set | The site lists them under "Illustrative statuses" and labels them illustrative. A status needs a fixed set to be checked. |
| `protocol_version` fixed to the string `0.1` in A | The schemas read version 0.1. A record of another version is refused. In B and in the acknowledgement the field is optional. |
| The field names of the requirement attributes: `text`, `scope`, `mandatory`, `reference`, `verification` | The site names the attributes in a sentence and no fields. |
| `requirements[].text` and `requirements[].reference` both required | The site's "instruction or policy reference" is one item. This repository splits it into `text`, the instruction, and `reference`, the reference, and requires both. |
| `expected_evidence[].description` required | Item 7 reads "Expected evidence". An entry that describes nothing says nothing, so each entry has a `description`. |
| `enforcement` with `kind` and `control` | It models one sentence of section 05 as a field. |
| The names that the checker prints for the fields that the site does not state, such as `A4 delegated scope: what the recipient may change` | The site names its items and no fields. A refusal says which item is missing or wrong, and a field that the site does not state has to be named in the same way. |
| `requirements[].origin` required on every requirement in C | The site says each obligation has its origin (section 08). It does not say that a requirement carries an `origin` object. A record of C has one on every requirement, so that a comparison with the parent can read it. |
| `origin.policy_id` and `origin.immutable_ref` required in C | The site says each obligation has its origin and does not say what an origin consists of. The diagram writes a policy and a version. |
| Lengths and formats: identifiers without whitespace, texts that are not blank, RFC 3339 timestamps, at least one entry in `requirements`, `expected_evidence`, `requirement_statuses`, `requirement_acknowledgements`, `delegated_scope.may_change` and `lineage.prior_evidence_refs` | A field that is present says something. |
| The lists of exchange B that may be empty | An empty list states that there are none, which a missing list does not. `cargo test` holds each of the six lists to it (`an_empty_list_states_that_there_are_none_and_an_absent_list_is_missing` in `crates/aealp-check/tests/validate.rs`). |
| The acknowledgement as a record of its own, with a schema, an example directory and the `--exchange` value `ack` | Section 04 says what a minimal acknowledgement can report and gives no fields. A record of its own leaves the records of A, B and C as they are, and an exchange without an acknowledgement is accepted as before. |
| The members of the acknowledgement: `record_id`, `task_id`, `policy_addressed`, `issuer`, `requirement_acknowledgements[]` and `issued_at` required, and `protocol_version` optional | The site gives no fields for it. The members are those that a report has in a form of its own: who issued it, which policy version and which task it is about, a status for each requirement and when it was issued. A report holds the time of issue inside `timestamps` and its statuses in `requirement_statuses`. |
| The status values `supported`, `unsupported` and `conflicting` as the closed set of an acknowledgement | Section 04 names these three kinds of requirement and gives no values. A status needs a fixed set to be checked. |
| `requirement_acknowledgements[].assigned_by` and `requirement_acknowledgements[].basis` required | A status of an acknowledgement is held to the rule that section 06 states for a status of a report: it names who assigned it and on what basis. |
| `run_id`, `attempt_id`, `output_artifacts` and `timestamps` refused in an acknowledgement, and the statuses `met`, `not_met` and `not_evaluated` refused | Section 04 says that an acknowledgement reports "without asserting that execution has succeeded". A record that names a run, an attempt, outputs or the times of a run asserts that execution took place, and a status of a report says what was done. |
| The names ACK1 to ACK6 | The site states no numbered item for the acknowledgement. A refusal says which member is missing, and a member that the site does not state has to be named. |

## Repository layout

```
schemas/                      JSON Schema 2020-12, one file per exchange and one for the acknowledgement
examples/<exchange>/accepted/ records the checker accepts
examples/<exchange>/refused/  records the checker refuses, one for each required item
examples/<exchange>/changed/  accepted records with one item replaced or added
crates/aealp-check/           the checker: a library and a command
crates/aealp-second-check/    the second checker, which shares no code with the first; outside the workspace, with its own Cargo.lock
crates/aealp-install/         the installer of the skill
crates/aealp-checks/          the programs that check this repository against its examples
checks/                       the data files that the checks read
trials/prompts/               the three prompts that the agent trials (`d6`) give an agent
trials/sessions/              the six scenarios of the agent sessions (`d6-sessions`): a prompt and the files for each
skill/aealp/                  the agent skill
docs/                         reference documentation
```

`<exchange>` is `exchange-a`, `exchange-b`, `exchange-c` or `exchange-ack`, the last for the acknowledgement. All code is Rust, and the repository holds no shell script.

The repository holds itself to its examples with six checks. Each is a program of `crates/aealp-checks`, named `d2` to `d7` after the number that opens its pass line, as in `D2 passes: ...`, and run from the repository root with `cargo run -q -p aealp-checks --bin d2` and so on. The numbers are names, and there is no `d1`. A program exits 0 when its condition holds, 1 when it does not, and 2 when it cannot measure. A program cannot report its own failed build, so read any exit code other than 0 and 1 as 2: a failed build exits 101, and a `cargo` that the shell cannot find exits 127. `d2` runs the checker library over the accepted and refused examples of the three exchanges and the acknowledgement. `d3` and `d4` run the command of the checker over the cases of exchanges A and C, and of exchange B. `d5` runs the second checker over every case, the cases of the acknowledgement included, and compares the verdicts. `d6` installs the skill and starts agent sessions, with the skill and without it, to see whether the records they write pass the checker. `d7` runs `d3`, `d4`, `d5` and `d6` in that order and passes when all four pass, so one command, `cargo run -q -p aealp-checks --bin d7`, shows the whole repository at work. It needs the `claude` command, logged in, because it runs `d6`.

The program `d6-sessions` is not one of the six checks either. It runs agent sessions with the skill, as `d6` does, and keeps the text of each session for a reader. It gives no verdict, and it is started with `cargo run -q -p aealp-checks --bin d6-sessions -- --out <dir>`.

The program `lint` is not one of the six checks. It runs the formatting check, clippy and the dependency audit, and exits 0 only when all of them pass. It is started the same way, with `cargo run -q -p aealp-checks --bin lint`.

## Build and test

```
cargo build --workspace
cargo test --workspace
cargo run -q -p aealp-checks --bin lint
```

`lint` needs `cargo-audit` installed, and a network connection for the advisory database. It exits 1 when a step fails, as when `cargo-audit` is not installed or the advisory database cannot be fetched, and 2 when a step cannot be measured, as when a step does not end within its time bound. [docs/checks.md](docs/checks.md#the-lint-gate) lists its steps.

[docs/checks.md](docs/checks.md) describes the programs that hold the repository to its examples, including `d7`, [docs/trials.md](docs/trials.md) describes D6, the check that starts agent sessions, [docs/sessions.md](docs/sessions.md) describes `d6-sessions`, which keeps the text of agent sessions, and [docs/development.md](docs/development.md) describes the build and the tests.

## Licence

Apache-2.0. See `LICENSE`.
