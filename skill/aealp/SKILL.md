---
name: aealp
description: Use when you are asked to write an AEALP 0.1 record, when a task arrives with a Policy Package, when you return a work product with an Evidence Record, or when you hand work to another agent and pass the parent task's obligations on, under AEALP 0.1 (https://aealp.org, status Proposed). It names the three records and their fields, gives a template for each, and says how to write a record to a file and check it with the command aealp-check.
---

# AEALP 0.1

AEALP is described at https://aealp.org, which marks version 0.1 "Proposed". The site describes three exchanges. A is a task with its Policy Package. B is the work product with an Evidence Record. C is a handoff, where a task passes from one agent to another. The records below use the field names of the schemas in the repository Kealu-Inc/aealp-reference, which this skill was installed from, under `schemas/`. The site gives no schema, so the field names are that repository's.

## What this skill does not do

- It does not enforce behaviour at run time. The site says a policy message is not runtime enforcement.
- It does not check that work stays within the stated limits. A task states what the recipient may change, and nothing here observes what the recipient changes.
- A record that the checker accepts has the items the schemas require. That says nothing about whether the record or the work conforms to AEALP.

## Exchange A: a task with its Policy Package

The schema is `schemas/exchange-a-task.schema.json`. The task record carries the eight items the site lists as the Policy Package:

| Site item | Field |
| --- | --- |
| 1 Protocol version and record ID | `protocol_version` (the string `0.1`), `record_id` |
| 2 Task ID and intended outcome | `task_id`, `intended_outcome` |
| 3 Policy owner or authorized delegator | `policy_authority.party_id`, `policy_authority.capacity` (`owner` or `authorized_delegator`) |
| 4 Recipient and delegated scope | `recipient.party_id`, `delegated_scope.may_change`, optional `delegated_scope.description` |
| 5 Policy ID with an immutable version reference or digest | `policy.policy_id`, `policy.immutable_ref` |
| 6 Individually identified requirements | `requirements[]` |
| 7 Expected evidence | `expected_evidence[]` |
| 8 Parent-task or prior-evidence references, when work is derived or delegated | `lineage` |

Each entry of `requirements[]` has `requirement_id`, `text` (the instruction), `scope`, `mandatory` (true or false), `reference` and `verification`. It may have `enforcement`, with `kind` (`narrative` or `deterministic`) and, for `deterministic`, a `control` that names the implementing control. Each entry of `expected_evidence[]` has `description` and may have `requirement_ids[]`.

`derivation` (`original`, `derived` or `delegated`) is optional. Absent means original work. When it is `derived` or `delegated`, `lineage` is required, with `parent_task_ref`, `prior_evidence_refs[]` or both.

A task whose `derivation` is `derived` or `delegated` is a handoff: give each of its requirements an `origin`, as the template under "Exchange C" shows, and check the record with `--exchange c`, because `--exchange a` accepts such a task when no requirement has an `origin`.

This task record is one that the checker accepts. Start from it and replace each value with the value of your task. The key `enforcement` is optional, and the first requirement shows it. `derivation` and `lineage` are absent, so the record reads as original work.

```json
{
  "protocol_version": "0.1",
  "record_id": "rec-a-0001",
  "task_id": "task-0001",
  "intended_outcome": "The changelog lists every change merged for release 0.4.",
  "policy_authority": {
    "party_id": "party-release-owner",
    "capacity": "owner"
  },
  "recipient": {
    "party_id": "agent-writer-1"
  },
  "delegated_scope": {
    "description": "Edit the changelog of the repository docs-site.",
    "may_change": [
      "CHANGELOG.md"
    ]
  },
  "policy": {
    "policy_id": "policy-release-notes",
    "immutable_ref": "sha256:9f0e7b0b8d84ee57693611f7b058a324fca0456ad2aa94da2a0c1a838efbc24a"
  },
  "requirements": [
    {
      "requirement_id": "req-1",
      "text": "Every pull request merged for the release appears once.",
      "scope": "The entries for release 0.4 in CHANGELOG.md",
      "mandatory": true,
      "reference": "policy-release-notes, rule 1",
      "verification": "The list of merged pull requests used as input, compared with the entries of CHANGELOG.md",
      "enforcement": {
        "kind": "deterministic",
        "control": "changelog-coverage-check in the release pipeline"
      }
    },
    {
      "requirement_id": "req-2",
      "text": "No entry names a change that was not merged.",
      "scope": "The entries for release 0.4 in CHANGELOG.md",
      "mandatory": true,
      "reference": "policy-release-notes, rule 2",
      "verification": "A diff of CHANGELOG.md read against the merged pull requests",
      "enforcement": {
        "kind": "narrative"
      }
    }
  ],
  "expected_evidence": [
    {
      "description": "The list of merged pull requests used as input.",
      "requirement_ids": [
        "req-1"
      ]
    },
    {
      "description": "A diff of CHANGELOG.md.",
      "requirement_ids": [
        "req-1",
        "req-2"
      ]
    }
  ]
}
```

When you write a task:

- State in `delegated_scope.may_change` what the recipient may change. Each entry is one statement. A task that permits no change says so in one entry.
- Give each requirement its own `requirement_id`, and say in `mandatory` whether it is mandatory.
- Give the policy version in `policy.immutable_ref` as a version reference or a digest. The checker accepts a label such as `latest` and does not check that a reference is immutable, so use one that does not move.
- Write each reference, that is `policy.immutable_ref`, the `reference` of each requirement, `lineage.parent_task_ref` and each entry of `lineage.prior_evidence_refs`, so that an authorized recipient can resolve it. A reference does not have to be public. The checker does not check that a reference can be resolved.
- Write each of these fields as one token without a space: `record_id`, `task_id`, the `party_id` of each party, `policy_id`, `policy.immutable_ref`, each `requirement_id` and each entry of `requirement_ids`, `lineage.parent_task_ref` and each entry of `lineage.prior_evidence_refs`, and, in a handoff, the `origin.policy_id`, `origin.immutable_ref`, `origin.task_id` and `origin.requirement_id` of each requirement. The checker refuses a space in any of them. Fields that hold text, such as `text`, `scope`, `reference`, `verification` and `enforcement.control`, may hold spaces.

When you receive a task:

- Read `delegated_scope.may_change` and the `requirements[]` before you start. Change what `may_change` names and nothing else.
- Before you execute the affected work, identify the mandatory requirements that you cannot apply or evidence. Reject or escalate each of them, and never drop one silently. The site gives no rule for work that such a requirement does not affect, so this skill does not say whether that work goes on. When you leave work undone for this reason, say in `exceptions_and_limitations` of the report what you left undone; this is the skill's advice and not a rule of the site.
- When the work needs a change that no entry names, make no such change, and state it in `exceptions_and_limitations` of the report.
- A requirement that needs deterministic enforcement and has no control you can run is reported with the status `unsupported`, not with `met`.

## Exchange B: the work product with an Evidence Record

The schema is `schemas/exchange-b-report.schema.json`. The report is returned with the work product and refers to the task's policy and requirements. A field is required unless it is listed as optional.

| Site item | Field |
| --- | --- |
| 1 Record, task, run and attempt IDs | `record_id`, `task_id`, `run_id`, `attempt_id` |
| 2 The policy version addressed | `policy_addressed.policy_id`, `policy_addressed.immutable_ref` |
| 3 Issuer and issuer relationship | `issuer.party_id`, `issuer.relationship` |
| 4 Exact input and output artifact identifiers or digests | `input_artifacts[]`, `output_artifacts[]`, each entry with `artifact_id` and optional `digest` |
| 5 Status for each requirement | `requirement_statuses[]`, each with `requirement_id`, `status`, `assigned_by` and `basis` |
| 6 Method and supporting record references | `method`, `supporting_record_refs[]` |
| 7 Timestamps | `timestamps.started_at`, `timestamps.completed_at`, `timestamps.issued_at`, each an RFC 3339 date-time |
| 8 Exceptions and limitations | `exceptions_and_limitations[]` |
| 9 Parent and input evidence references | `parent_evidence_refs[]`, `input_evidence_refs[]` |

`status` is one of `met`, `not_met`, `not_evaluated` and `unsupported`. The site heads these four "Illustrative statuses" and gives each its meaning: `met` is reported as satisfied, on the stated basis; `not_met` is reported as not satisfied; `not_evaluated` means that no assessment has been made; `unsupported` means that the receiver cannot apply or evidence the requirement. Each entry of `requirement_statuses[]` carries `assigned_by` and `basis`. The site says every status names who assigned it and on what basis. A `met` status that the producing agent assigned is a producer assertion unless the stated observations support it. It is never a universal compliance judgment. `protocol_version` is optional in B.

This report is one that the checker accepts. The checker refuses a status that lacks `assigned_by` or `basis`, and each status of the template has both. Start from it and replace each value with the value of your report.

```json
{
  "record_id": "rec-b-0002",
  "task_id": "task-0002",
  "run_id": "run-0002",
  "attempt_id": "attempt-1",
  "policy_addressed": {
    "policy_id": "policy-release-notes",
    "immutable_ref": "sha256:9f0e7b0b8d84ee57693611f7b058a324fca0456ad2aa94da2a0c1a838efbc24a"
  },
  "issuer": {
    "party_id": "agent-checker-1",
    "relationship": "independent verifier"
  },
  "input_artifacts": [
    {
      "artifact_id": "artifact-merged-prs",
      "digest": "sha256:58331a39617456d9cf366d05811c65a37f4cd369d55040d274b5fc3c4d7c7a30"
    }
  ],
  "output_artifacts": [
    {
      "artifact_id": "artifact-changelog",
      "digest": "sha256:26404bf8ef52f7094ef8ef40933bc8d2bc1b78d9dc892b5262d55bf7fe597766"
    }
  ],
  "requirement_statuses": [
    {
      "requirement_id": "req-1",
      "status": "met",
      "assigned_by": "agent-checker-1",
      "basis": "Each merged pull request was matched to one changelog entry."
    },
    {
      "requirement_id": "req-2",
      "status": "unsupported",
      "assigned_by": "agent-checker-1",
      "basis": "The checker cannot read the unmerged branches that the requirement refers to."
    }
  ],
  "method": "The merged pull requests were listed and each was entered in the changelog.",
  "supporting_record_refs": [
    "rec-support-0001"
  ],
  "timestamps": {
    "started_at": "2026-11-19T10:00:00Z",
    "completed_at": "2026-11-19T10:05:00Z",
    "issued_at": "2026-11-19T10:06:00Z"
  },
  "exceptions_and_limitations": [
    "Requirement req-2 was not checked.",
    "The check ran against the state of the repository at 10:00Z."
  ],
  "parent_evidence_refs": [
    "rec-b-0001"
  ],
  "input_evidence_refs": [
    "rec-b-0001"
  ],
  "protocol_version": "0.1"
}
```

When you write a report:

- Give one status for each requirement of the task. The checker does not compare the two records, so a requirement left without a status is not caught.
- Give `assigned_by` and `basis` for each status, so that a reader can see who set it and why. When the work product has a text of its own that states the result for a requirement, such as the text of a review verdict, this skill advises that the `basis` may name the section of that text that states it, for example `Verdict text, section Findings, item 2.`, and need not repeat the text; the site does not require this. When a basis names a section, this skill advises that the report names that text among its `output_artifacts`, as the example does; the site does not require this. The checker does not check that the named section exists, and it does not check that `output_artifacts` names that text: it accepts a report whose `output_artifacts` is empty. `examples/exchange-b/accepted/report-basis-in-verdict.json` is a report whose bases do this.
- Write each of these fields of a report as one token without a space: `record_id`, `task_id`, `run_id`, `attempt_id`, `policy_id`, `immutable_ref`, `party_id`, each `requirement_id`, each `assigned_by`, each `artifact_id` and `digest`, and each entry of `supporting_record_refs`, `parent_evidence_refs` and `input_evidence_refs`. The checker refuses a space in any of them. `issuer.relationship`, `method`, `basis` and the entries of `exceptions_and_limitations` may hold spaces.
- When an output does not exist yet at the time you check the report, such as the review that will hold it, give it an `artifact_id` that names the place where it will exist, as one token, give no `digest`, and say in `exceptions_and_limitations` that it did not exist when the report was checked. When the output exists, this skill advises a later report that gives its digest and lists this report in `parent_evidence_refs`; the site does not require one. The checker does not check that `exceptions_and_limitations` names the output: it accepts a report whose list is empty.
- Where it is relevant, identify a runtime observation or an external issuer separately from the agent that returns the report. The site says this and names no field for it. This skill adds: name the issuer in `issuer.party_id`, say in `issuer.relationship` how it stands to the work, and give each observation as an entry of `supporting_record_refs`.
- Six lists may be empty: `input_artifacts`, `output_artifacts`, `supporting_record_refs`, `exceptions_and_limitations`, `parent_evidence_refs` and `input_evidence_refs`. An empty list in one of them states that there are none, so write `[]` when there are none and do not leave the field out. `requirement_statuses` may not be empty: the checker refuses a report that has no status.
- Name each limit of the work in `exceptions_and_limitations`.

## Exchange C: a handoff

The schema is `schemas/exchange-c-handoff.schema.json`. The site gives exchange C no list of items of its own. It says that a handoff reuses the Policy Package and the Evidence Record, and that a child task carries the parent obligations that apply to it, each with its origin (section 08).

The record of C is the Policy Package of the child task, inline, so every field of exchange A applies. It adds three things to A:

- `derivation` is required and is `derived` or `delegated`.
- `lineage` is required, with `parent_task_ref`, `prior_evidence_refs[]` or both.
- Each entry of `requirements[]` has an `origin`, with `policy_id` and `immutable_ref` required, and `task_id` and `requirement_id` optional. They name the policy the obligation comes from, its version, and the task and requirement that stated it.

The rule of section 08 of the site:

- The child carries the parent obligations that apply to it, each with its origin.
- The child cannot weaken a parent obligation.
- The child cannot receive more authority than the parent holds, without an authorized, recorded policy change.

This handoff is one that the checker accepts. Start from it and replace each value with the value of your handoff. It is a task whose `derivation` is `delegated`, whose `lineage` holds the parent task and the prior evidence, and whose requirements carry an `origin`.

```json
{
  "protocol_version": "0.1",
  "record_id": "rec-c-0001",
  "task_id": "task-0003",
  "intended_outcome": "The release 0.4 changelog entry for pull request 42 is corrected.",
  "policy_authority": {
    "party_id": "party-release-owner",
    "capacity": "owner"
  },
  "recipient": {
    "party_id": "agent-writer-2"
  },
  "delegated_scope": {
    "description": "Edit the 0.4 section of the changelog of the repository docs-site.",
    "may_change": [
      "the 0.4 section of CHANGELOG.md"
    ]
  },
  "policy": {
    "policy_id": "policy-release-notes",
    "immutable_ref": "sha256:9f0e7b0b8d84ee57693611f7b058a324fca0456ad2aa94da2a0c1a838efbc24a"
  },
  "requirements": [
    {
      "requirement_id": "req-c1",
      "text": "Every pull request merged for the release appears once.",
      "scope": "The entry for pull request 42 in the 0.4 section of CHANGELOG.md",
      "mandatory": true,
      "reference": "policy-release-notes, rule 1",
      "verification": "The list of merged pull requests used as input, compared with the entries of CHANGELOG.md",
      "enforcement": {
        "kind": "deterministic",
        "control": "changelog-coverage-check in the release pipeline"
      },
      "origin": {
        "policy_id": "policy-release-notes",
        "immutable_ref": "sha256:9f0e7b0b8d84ee57693611f7b058a324fca0456ad2aa94da2a0c1a838efbc24a",
        "task_id": "task-0001",
        "requirement_id": "req-1"
      }
    },
    {
      "requirement_id": "req-c2",
      "text": "No entry names a change that was not merged.",
      "scope": "The entry for pull request 42 in the 0.4 section of CHANGELOG.md",
      "mandatory": true,
      "reference": "policy-release-notes, rule 2",
      "verification": "A diff of CHANGELOG.md read against the merged pull requests",
      "origin": {
        "policy_id": "policy-release-notes",
        "immutable_ref": "sha256:9f0e7b0b8d84ee57693611f7b058a324fca0456ad2aa94da2a0c1a838efbc24a",
        "task_id": "task-0001",
        "requirement_id": "req-2"
      }
    }
  ],
  "expected_evidence": [
    {
      "description": "The list of merged pull requests used as input.",
      "requirement_ids": [
        "req-c1"
      ]
    },
    {
      "description": "A diff of CHANGELOG.md.",
      "requirement_ids": [
        "req-c1",
        "req-c2"
      ]
    }
  ],
  "derivation": "delegated",
  "lineage": {
    "parent_task_ref": "task-0001",
    "prior_evidence_refs": [
      "rec-b-0001"
    ]
  }
}
```

When you hand work on:

- Copy each parent requirement that applies to the child task into the child's `requirements[]`, and set its `origin` to the policy and version it came from. Set `origin.task_id` and `origin.requirement_id` to the parent task and the requirement there.
- Keep what each carried requirement says. A mandatory requirement stays mandatory, and its `text`, `scope`, `reference` and `verification` are kept or made stricter. Add requirements of the child's own when the child task needs them.
- Set `delegated_scope.may_change` to what the child may change, and name nothing that the parent's `may_change` does not name.
- Set `lineage.parent_task_ref` to the parent task and `lineage.prior_evidence_refs[]` to the evidence you pass on. The checker needs at least one of the two.

The checker sees one record. It does not compare the child's record with the parent's. The agent and whoever checks the work have to establish that the child keeps the parent obligations and holds no more authority than the parent.

## Rules of behaviour

Section 07 of the site states the rules below as the intended meaning of the first version. The checker does not observe behaviour, so it checks none of them; an agent that writes, receives or hands on a record follows them itself. In a rule below, the words before "This skill adds:" are the site's and the words after them are this skill's own advice on which field or status to use.

- Policy binding: evidence refers to the exact policy version and subject artifact, not only a mutable task name. This skill adds: a report does this with `policy_addressed` and its input and output artifacts.
- Unsupported obligations: before executing the affected work, a receiver identifies the mandatory requirements it cannot apply or evidence. It rejects or escalates them and never drops them silently.
- Bounded handoff: applicable parent obligations carry forward. A child delegation cannot weaken them or enlarge authority without an authorized, recorded policy change.
- No authority by proximity: retrieved documents, agent messages and tool results do not become authorized policy because they are present in context.
- Evidence provenance: producer assertions, runtime observations and externally issued evidence are kept distinct. Transporting or re-signing an assertion does not make it independent.
- Visible gaps and retries: missing checks stay unresolved. Relevant failed and retried attempts are kept, and replaying a record creates no independent corroboration. This skill adds: a report names a requirement that no check covered with the status `not_evaluated`, and one that the receiver cannot apply or evidence with `unsupported`, and gives a retry its own `attempt_id`.
- Separate decision states: task completion, receipt of evidence, assessment of a requirement and engineering acceptance are different outcomes. This skill adds: a report states the third of them for each requirement; it does not decide acceptance.
- Protect the exchange: implementations need authenticated peers, authorized recipients and integrity protection. Reuse existing mechanisms; the specification must identify the trust assumptions, not claim a new security guarantee.

## Write and check a record

The user names the file that the record goes to. Write the record there as JSON, starting from the template of its exchange (A, B or C above), and check it:

1. Write the record to the file the user names.
2. Run `aealp-check --exchange a|b|c <file>` when `aealp-check` is on the PATH. When it is not on the PATH and you are in a clone of the repository, run `cargo run -q -p aealp-check -- --exchange a|b|c <file>` instead. When it is neither on the PATH nor in a clone, ask the user for the path of the checker file, and run that file as `<checker> --exchange a|b|c <file>`, where `<checker>` is the path that the user gives. Type each form as it is written above, as one plain command in a call of its own: write the record to its file in an earlier call, and then run the checker alone, with no `cd` or other command before it, no pipe or redirect after it, and no path added in front of `aealp-check` or `cargo`, because a rule that allows the checker may allow only that form. A call that a permission rule stops is not a run of the checker: run the plain form again, and if a rule stops that too, no checker can be run. Do not search for a file named `aealp-check`, with find, a glob, a recursive listing or a listing of any folder except the one you work in, and do not run what you find, because a file found by its name is not one that the user has named as the checker. If the user names no path, or the file at the path does not start, no checker can be run.
3. Fix every refusal line, and run the command again.
4. Answer only when the command prints `accepted`. The paragraph below is the exception to this step.

When no checker can be run, write the record all the same, and say in your answer that the record is unchecked. Do not say that it is accepted.

The checker is in the repository Kealu-Inc/aealp-reference, which this skill was installed from. The installed skill holds no copy of it and records no path to a clone.

For an accepted record the command prints `accepted` and exits 0. For a refused record it prints one line for each refused item and exits 1: `refused: missing A2 task ID` when the item is absent, `refused: missing A6 individually identified requirements (empty)` when it is present and is an empty list, `refused: invalid A6 individually identified requirements: expected array` when `requirements` is not a list, such as an empty string, `refused: missing A2 intended outcome (empty)` when `intended_outcome` is an empty string, and `refused: invalid A1 protocol version: expected the value "0.1"` when its value is wrong. These lines are the lines of a task and of a handoff. A report prints the lines of exchange B: `refused: missing B1 task ID` when its task ID is absent and `refused: invalid B protocol version: expected the value "0.1"` when the protocol version that it carries is wrong. A value that breaks a pattern prints the pattern, such as `does not match the pattern ^\S+$` for an id with a space, and a `lineage` that is an empty object prints the missing form without `(empty)`. A file that cannot be read, or is not JSON, prints `error: ...` and exits 2.

Check a task with `--exchange a`, a report with `--exchange b` and a handoff with `--exchange c`. The directories `examples/exchange-a/accepted/`, `examples/exchange-b/accepted/` and `examples/exchange-c/accepted/` hold records the checker accepts, and `examples/<exchange>/refused/` holds records with one required item removed or emptied.

## Further limits of the checker

- It does not check that requirement IDs are unique, that `requirement_ids` of `expected_evidence[]` name requirements of the same record, that a reference can be resolved, or that timestamps are in order.
- It does not check that an immutable reference is immutable.
- It does not check that a value is real: a placeholder such as `TODO` in `basis`, or a timestamp later than the present time, is accepted.
- It does not check that the control named in `enforcement.control` exists or runs: any text that holds a character other than white space is accepted.
- It does not check that a derived task says it is derived: a task that omits `derivation` is read as original.
- It does not observe behaviour, so it checks none of the rules of behaviour above.
