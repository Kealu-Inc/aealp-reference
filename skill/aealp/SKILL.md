---
name: aealp
description: Use when a task arrives with a Policy Package, when you return a work product with an Evidence Record, or when you hand work to another agent and pass the parent task's obligations on, under AEALP 0.1 (https://aealp.org, status Proposed). It names the three records, their fields and the command that checks a record.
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

When you write a task:

- State in `delegated_scope.may_change` what the recipient may change. Each entry is one statement. A task that permits no change says so in one entry.
- Give each requirement its own `requirement_id`, and say in `mandatory` whether it is mandatory.
- Give the policy version in `policy.immutable_ref` as a version reference or a digest. The checker accepts a label such as `latest` and does not check that a reference is immutable, so use one that does not move.

When you receive a task:

- Read `delegated_scope.may_change` and the `requirements[]` before you start. Change what `may_change` names and nothing else.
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

`status` is one of `met`, `not_met`, `not_evaluated` and `unsupported`. Each entry of `requirement_statuses[]` carries `assigned_by` and `basis`. The site says every status names who assigned it and on what basis. `protocol_version` is optional in B.

When you write a report:

- Give one status for each requirement of the task. The checker does not compare the two records, so a requirement left without a status is not caught.
- Give `assigned_by` and `basis` for each status, so that a reader can see who set it and why.
- An empty list states that there are none. Write `[]` for `input_artifacts`, `output_artifacts`, `supporting_record_refs`, `exceptions_and_limitations`, `parent_evidence_refs` or `input_evidence_refs` when there are none, and do not leave the field out.
- Name each limit of the work in `exceptions_and_limitations`.

## Exchange C: a handoff

The schema is `schemas/exchange-c-handoff.schema.json`. The site gives exchange C no list of items of its own. It says that a handoff reuses the Policy Package and the Evidence Record, and that a child task carries the parent obligations that apply to it, each with its origin (section 08).

The record of C is the Policy Package of the child task, inline, so every field of exchange A applies. It adds three things to A:

- `derivation` is required and is `derived` or `delegated`.
- `lineage` is required, with `prior_evidence_refs[]`. `parent_task_ref` is optional.
- Each entry of `requirements[]` has an `origin`, with `policy_id` and `immutable_ref` required, and `task_id` and `requirement_id` optional. They name the policy the obligation comes from, its version, and the task and requirement that stated it.

The CARRY rule, from section 08 of the site:

- The child carries the parent obligations that apply to it, each with its origin.
- The child cannot weaken a parent obligation.
- The child cannot receive more authority than the parent holds, without an authorized, recorded policy change.

When you hand work on:

- Copy each parent requirement that applies to the child task into the child's `requirements[]`, and set its `origin` to the policy and version it came from. Set `origin.task_id` and `origin.requirement_id` to the parent task and the requirement there.
- Keep what each carried requirement says. A mandatory requirement stays mandatory, and its `text`, `scope`, `reference` and `verification` are kept or made stricter. Add requirements of the child's own when the child task needs them.
- Set `delegated_scope.may_change` to what the child may change, and name nothing that the parent's `may_change` does not name.
- Set `lineage.parent_task_ref` to the parent task, and `lineage.prior_evidence_refs[]` to the evidence you pass on.

The checker sees one record. It does not compare the child's record with the parent's, so that the child keeps the parent obligations and holds no more authority than the parent is for the agent and its reviewer to establish.

## Check a record

The checker is in the repository Kealu-Inc/aealp-reference, which this skill was installed from. The installed skill holds no copy of it and records no path to a clone. In a clone of the repository:

```
cargo run -q -p aealp-check -- --exchange a|b|c <file>
```

For an accepted record it prints `accepted` and exits 0. For a refused record it prints one line for each refused item and exits 1: `refused: missing A2 task ID` when the item is absent, `refused: missing A6 individually identified requirements (empty)` when it is present and empty, and `refused: invalid A1 protocol version: expected the value "0.1"` when its value is wrong. A file that cannot be read, or is not JSON, prints `error: ...` and exits 2.

Check a task with `--exchange a`, a report with `--exchange b` and a handoff with `--exchange c`. The directories `examples/exchange-a/accepted/`, `examples/exchange-b/accepted/` and `examples/exchange-c/accepted/` hold records the checker accepts, and `examples/<exchange>/refused/` holds records with one required item removed or emptied.

## Further limits of the checker

- It does not check that requirement IDs are unique, that `requirement_ids` of `expected_evidence[]` name requirements of the same record, that a reference can be resolved, or that timestamps are in order.
- It does not check that an immutable reference is immutable.
- It does not check that a derived task says it is derived: a task that omits `derivation` is read as original.
- It does not observe behaviour, and it does not model the rules of behaviour in section 07 of the site.
