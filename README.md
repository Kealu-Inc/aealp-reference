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
checks/                       one shell launcher per check, and site-items.json, the data D2 reads
```

`<exchange>` is `exchange-a`, `exchange-b` or `exchange-c`.

All code in this repository is Rust. The files under `checks/` are shell launchers that start Rust programs and hold no check of their own, and `site-items.json`, the data that D2 reads.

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
| A child task carries the parent obligations that apply to it, each with its origin (section 08) | `requirements[]` as in A. The site says that each obligation has its origin. That the schema requires an `origin` object on every requirement, and what an origin consists of, are this repository's reading, below. |
| A child cannot weaken the parent obligations, and cannot receive more authority than the parent holds without an authorized, recorded policy change (section 08) | Not checked by the schema, which sees one record. The fields that a comparison of the child's record with the parent's needs are `lineage.parent_task_ref`, `requirements[].origin` and `delegated_scope.may_change`. |

This repository's reading:

| Reading | Field |
| --- | --- |
| A handoff passes work on, so it is derived or delegated work | `derivation` is required and is `derived` or `delegated`. |
| Item 8 of the Policy Package applies to every handoff | `lineage` is required, with `parent_task_ref`, `prior_evidence_refs[]` (at least one) or both. The site's item 8 reads "parent-task or prior-evidence references". |
| Each obligation has its origin, and the origin is the policy it comes from and the version of that policy | `requirements[].origin` is required on every requirement, and `requirements[].origin.policy_id` and `requirements[].origin.immutable_ref` are required in it. The written text says "each with its origin" and no more. The site's diagram writes "origin: POLICY-01 v1", and the site labels its diagrams illustrative. `origin.task_id` and `origin.requirement_id` are optional: the task that stated the requirement and its ID there. |

## The validator

`aealp-check` checks one record against one schema.

```
cargo run -q -p aealp-check -- --exchange a|b|c <file>
```

It prints `accepted` and exits 0. When it refuses the record it prints one line per refused item, such as `refused: missing /task_id`, `refused: missing /requirements (empty)` or `refused: invalid /requirement_statuses/0/status: ...`, and exits 1. The item is a JSON pointer. A file that cannot be read or is not JSON prints `error: ...` and exits 2.

The library function is `aealp_check::validate(exchange, &serde_json::Value) -> Result<(), Vec<Violation>>`. A `Violation` holds the pointer, the kind (missing, empty, invalid) and the schema's message. The schemas are embedded at build time from `schemas/`. `Checker::from_dir` reads them from a directory instead.

### Not checked or not modelled

The validator checks one record. It does not check or model:

- That requirement IDs are unique, that every requirement of a task has a status in its report, that the `requirement_ids` of `expected_evidence[]` name requirements of the same record (a test checks the accepted examples, the validator does not check a record), that a reference can be resolved by an authorized recipient (a sentence of section 05, which does not say which references it means), that timestamps are in order, or that a child task keeps the obligations and authority of its parent.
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
| All three timestamps `started_at`, `completed_at` and `issued_at` required | Item 7 reads "Timestamps" and does not say which. A record that omits one leaves out when the work began, when it ended or when the record was issued. |
| The status values `met`, `not_met`, `not_evaluated` and `unsupported` as the closed set | The site lists them under "Illustrative statuses" and labels them illustrative. A status needs a fixed set to be checked. |
| `protocol_version` fixed to the string `0.1` in A | The schemas read version 0.1. A record of another version is refused. In B the field is optional. |
| The field names of the requirement attributes: `text`, `scope`, `mandatory`, `reference`, `verification` | The site names the attributes in a sentence and no fields. |
| `requirements[].text` and `requirements[].reference` both required | The site's "instruction or policy reference" is one item. This repository splits it into `text`, the instruction, and `reference`, the reference, and requires both. |
| `expected_evidence[].description` required | Item 7 reads "Expected evidence". An entry that describes nothing says nothing, so each entry has a `description`. |
| `enforcement` with `kind` and `control` | It models one sentence of section 05 as a field. |
| `requirements[].origin` required on every requirement in C | The site says each obligation has its origin (section 08). It does not say that a requirement carries an `origin` object. A record of C has one on every requirement, so that a comparison with the parent can read it. |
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

`base` is a file name in `accepted/`. `pointer` is the JSON pointer of the item, with `0` for the index of a list entry. `change` is `removed` (the item is absent from the refused example) or `emptied` (the item is present and empty; an emptied `lineage` is `{}`). `item` is the label of the item, for reports. Every item that a schema requires, at any depth, has a refused example in which it is removed. Some items also have one in which the item is present and blank or empty.

D2 lists `accepted/` and `refused/` and fails for each entry that this rule does not allow (`D2 fails: unexpected entry <path>`):

- In `accepted/`, a regular file whose name ends in `.json` and does not end in `.expect.json`, with at least one character before the `.json`. It is an example.
- In `refused/`, a regular file whose name ends in `.json`, with at least one character before the `.json`. A name that ends in `.expect.json` is an expect file, and it is the expect file of the example named like it without `.expect`: `x.expect.json` belongs to `x.json`. Any other name is an example.
- The match is on the exact characters of the name. `x.EXPECT.json` and `.hidden.json` are examples named `x.EXPECT` and `.hidden`, not entry errors; each is checked as an example, and in `refused/` each needs an expect file of its own. `x.JSON` is not an example, because it does not end in `.json`.
- Every other entry is an unexpected entry: a name with another extension, `.json` or `.expect.json` with nothing before it, `<name>.expect.json` in `accepted/`, a name that is not valid UTF-8, a directory, a symlink, dangling or not, and anything that is not a regular file. A stray `.DS_Store` in either directory fails D2.

The accepted examples:

- Exchange A: `task-original.json` is an original task with no `derivation` and no `lineage`; one requirement has a deterministic `enforcement` with a control and the other a narrative one. `task-derived.json` is derived, and its `lineage` holds the parent task only.
- Exchange C: `handoff-delegated.json` is delegated, its `lineage` holds both references and every `origin` is complete. `handoff-derived.json` is derived, its `lineage` holds prior evidence only, and one `origin` names the policy and its version and nothing else.

Each accepted example of A and C names, in `expected_evidence[].requirement_ids`, only requirement IDs of its own record.

## Checks

`checks/d2` runs the validator over the corpus.

```
./checks/d2
```

It runs from any current directory: as `./checks/d2` or `sh checks/d2` from the root, as `sh d2` from `checks/`, or by any other path. It takes the directory of the launcher from the path that started it, with no tool of the system, and measures the repository that holds that directory. It needs `cargo`, `mktemp`, `grep`, `cat` and `rm`. The tests start it under `sh`, `dash`, `bash` and `zsh`, with `-e` set and without, where the system has the shell, and with a `PATH` that holds no `dirname`.

The launcher runs `cargo run` with what the program prints held in temporary files that a trap removes, prints it (the program's standard output on standard output and its standard error on standard error), and maps cargo's exit status with what was printed:

- Status 0 with a line that begins `D2 passes:` on standard output and no line that begins `D2 fails:` or `unmeasured:`: exit 0.
- Status 0 with a line that begins `D2 passes:` and also a line that begins `D2 fails:` or `unmeasured:`: it prints `unmeasured: cargo exited 0 with a verdict line that contradicts it` and exits 2.
- Status 1 with a line that begins `D2 fails:` on standard output: exit 1. Other verdict lines beside it are not looked at.
- Status 2: exit 2.
- Status 0 or 1 without its line, as when cargo fails before the program runs (a toolchain that is not installed) or does nothing: it prints `unmeasured: cargo exited <n> without a D2 verdict line` and exits 2.
- Any other status: it prints `unmeasured: cargo exited <n>` and exits 2.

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
  - `expect file <file> is not valid: <why>`: a field of the expect file is missing, empty or not a string, `base` contains a `/`, `pointer` does not start with `/`, or `change` is not `removed` or `emptied`.
  - `expect file <file> names base <base>, which is not an accepted example of exchange <X>`.
  - `expect file <file> names <pointer>, which base <base> does not have`.
  - `expect file <file> says <pointer> is removed, but refused example <file> still has it` and `expect file <file> says <pointer> is emptied, but refused example <file> does not have it`.
  - `unexpected entry <path>`: an entry of `accepted/` or `refused/` that the section "The examples" does not allow.
  - `no refused example for <pointer> in exchange <X>`: an item that the schema of an exchange requires is named by no expect file of that exchange. `no removed example for <pointer> in exchange <X>`: it is named by none that says `removed`.
  - `site item <label> (<pointer>) is not required by the exchange <X> schema`: an item that the site states is not required by the schema of an exchange.
- `unmeasured: <reason>`, exit 2. The causes, with the start of each line after `unmeasured: `:
  - `cannot read <path>: no such directory` for `schemas` or `examples`, `cannot read <path>: <error>` for a directory, an entry or a file that cannot be read, and the reason that the validator gives when a schema does not compile.
  - `control refused for <file>: <pointer> restored from <base>, still refused: ...`, and `control cannot restore <pointer> in <file>: <why>`.
  - The arguments are bad, or the current directory cannot be read: `unknown argument ...`, `--root needs a directory`, `cannot read the current directory: ...`.
  - The list of site items is missing, unreadable or not valid: `cannot read checks/site-items.json: ...`, `checks/site-items.json is not valid JSON: ...` or `checks/site-items.json is not a valid list of site items: ...`.
  - A schema keyword carries `required` and is not followed: `schema keyword <keyword> at <pointer> carries required and is not followed`. A `$dynamicRef` or `$recursiveRef` is not followed: `schema keyword <keyword> at <pointer> is not followed`.
  - `cannot derive the required items of exchange <X> from its schema: <why>`: a `$ref` that names no schema of this repository or does not resolve, a `$ref` below a keyword that is not followed that leads back to itself, or schemas nested deeper than 64 levels. A `$ref` with a `%` in its fragment: `$ref "<ref>" has a percent-encoded fragment, which is not followed`. A `$id` below the root of a schema: `schema keyword $id at <pointer> below the root is not followed`. The last two are the cases where D2 cannot be sure that it reaches the node that the validator reaches.
  - `cannot read <file>: <error>` for an expect file, with `refused-example coverage of the required items of exchange <X>, because an expect file cannot be read`. D2 cannot tell which items that exchange has a refused example for, so it prints no `no refused example` or `no removed example` line for it.

An `accepted/` or `refused/` directory that cannot be read ends the measurement of its exchange: D2 prints the `unmeasured: cannot read ...` line and makes none of the other checks of that exchange, neither of its examples nor of the coverage of its required items nor of its site items, and prints no failure of it apart from the `unexpected entry` lines of the other directory of it. Exit 2 is then all that D2 says about that exchange.

When a failure was observed the exit code is 1, even if something else could not be measured, and the `unmeasured:` lines are printed as well. The exit code is 2 only when no failure was observed and something could not be measured.

Every file name and path that a line holds is written with its control characters escaped: a newline as `\n`, a carriage return as `\r`, any other control character as `\xNN` (two lower-case hexadecimal digits) and a backslash as `\\`. A name cannot then make a line of its own: a file `a`, a newline and `D2 passes: x.json` in `accepted/` is printed in `D2 fails: unexpected entry examples/exchange-a/accepted/a\nD2 passes: x.json`, one line. A control character in any other text of a line, such as the label of an expect file, is escaped the same way except that a backslash is left as it is, so that no line of the output holds a control character.

The check derives the required pointers of each exchange from its schema: every `required` entry at any depth, through `properties`, `items`, `allOf`, `$ref` and `then`. A definition counts where a `$ref` reaches it. The condition of an `if` is not a required item. The branches of an `anyOf` of two or more branches are alternatives and are not required items, so an item that every branch requires is not derived either; the `anyOf` of `lineage` is one. A `required` below any other keyword is not followed: `oneOf`, `else`, `not`, `dependentSchemas`, `dependentRequired`, an `anyOf` of one branch and the rest. D2 is then unmeasured and names the keyword and the pointer.

Below such a keyword D2 resolves each `$ref` it meets, as it does elsewhere, and the keyword counts as carrying `required` when the target of a `$ref` does: a `required` that sits behind a `$ref` is unmeasured as the same `required` written in place is. A `$ref` below such a keyword whose target has no `required` is no error. A `$ref` below an `if` or below an `anyOf` of two or more branches is not resolved, as nothing below them is read. D2 does not follow `$dynamicRef` and `$recursiveRef`: one that stands on a schema that D2 walks, below a keyword that is not followed, or in a position that D2 passes over (an `if`, an `anyOf` of two or more branches, `$defs`, `definitions`) is unmeasured, whatever its target holds. The pointer in these lines is that of the schema that D2 is walking where it meets the keyword, written as the pointer of the field that schema describes, with `0` for a list entry; `(root)` is the record itself. The launcher sets no time limit, and D2 expands a `$ref` each time it meets it, so definitions that each refer twice to the next, without a loop, take time that doubles with each level.

D2 resolves a `$ref` where it resolves one at all as a JSON pointer in the schema that holds it, or in the schema that its `$id` names. Where the validator may reach another node, D2 is unmeasured and does not guess:

- A `$ref` with a `%` in its fragment. The validator decodes the fragment as a URI reference, so that `#/$defs/a%41` is the definition `aA` for it. D2 does not decode it, and would read the definition `a%41`.
- A `$id` below the root of a schema. It sets the base that the `$ref`s inside it resolve against, and D2 resolves them against the root. The `$id` counts wherever D2 reads a schema: on a schema that it walks, below any keyword that it searches (the positions that it passes over, `if`, an `anyOf` of two or more branches, `$defs` and `definitions`, included), on the target of a `$ref`, and on a schema that a `$ref` passes through on its way to its target. The `$id` that each schema file has at its root names the file, and is not one.
- A `$anchor` or a `$dynamicAnchor` below the root changes nothing that D2 resolves. A `$ref` to an anchor name is not a JSON pointer and does not resolve, which is the `cannot derive` line above. A `$schema` below the root does not change the node that a `$ref` reaches either. It changes what the validator does with the keywords beside a `$ref`, which a `$schema` of draft 7 or earlier ignores and D2 reads: D2 then demands an item that the validator does not require, and fails for want of a refused example.

The items that the site states are in `checks/site-items.json`: for each exchange, a label and the JSON pointer of the field that carries each item, taken from the rows of the tables above that the site states (A items 1 to 8, B items 1 to 9). The site gives exchange C no list, and a handoff reuses the Policy Package, so the list of C is that of A. What this repository chose, the section "Chosen by this repository", is not in the file. D2 reads the file at run time. A schema that stops requiring a site item fails the check, with or without the refused examples of the item. An item that the repository chose can still leave its schema together with its refused examples without a failure.

The list is the oracle that D2 measures the schemas against, and D2 cannot check its own input: a pointer taken out of the file is an item that D2 stops demanding, and D2 still passes. `cargo test` pins the list. `tests/corpus.rs` holds the label and the pointer of each item of A and of B as constants, in the order of the file, and fails when the pairs of the file for A or B differ from them or when those for C differ from those for A. A change to the list is a change to what D2 demands, and needs review.

The control puts the named item back into each refused example, taking it from the base, and expects the validator to accept the result. A control that is refused means the check cannot measure.

## Development

```
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

The tests of the launcher start `cargo` in scratch copies of the workspace, and run the launcher with a `cargo` of their own first in the `PATH` for the cases that need no build, under each shell that the Checks section names that the system has. A shell that is missing is skipped, and the test prints that it was.

## Licence

Apache License 2.0, in `LICENSE`.
