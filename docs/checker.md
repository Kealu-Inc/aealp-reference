# The checker

`aealp-check` reads one record and says whether it carries the items its exchange requires. The record is a task, a report or a handoff, or an acknowledgement, which is a record of its own and not part of an exchange. This document covers the command line, every output form and exit status, how the checker names items, the library behind it, the constraints on values, and what the checker does not check.

The record formats are in [README.md](../README.md#the-records). The programs that hold the checker to its examples are in [checks.md](checks.md).

## Run it

```
cargo run -q -p aealp-check -- --exchange a|b|c|ack <file>
```

Exchange `a` is a task, `b` a report, `c` a handoff and `ack` an acknowledgement. The value can also be upper case: `A`, `B`, `C` and `ACK`. If you give `--exchange` twice, the last one counts.

The command takes one file. It checks that file against the schema of the exchange. The schemas are `schemas/exchange-a-task.schema.json`, `schemas/exchange-b-report.schema.json`, `schemas/exchange-c-handoff.schema.json` and `schemas/exchange-ack-acknowledgement.schema.json`.

`--help` and `-h` print `usage: aealp-check --exchange a|b|c|ack <file>` and exit 0.

## Output and exit status

| Status | Meaning | What is printed |
| --- | --- | --- |
| 0 | The record is accepted. | `accepted` on standard output. |
| 1 | The record is refused. | One line for each refused item on standard output, in the order of the item pointers. |
| 2 | The command made no verdict. | `error: ...` on standard error. Nothing on standard output. |

Nothing else is printed on either stream.

A refusal line has one of three forms:

- `refused: missing <item>`: the item is absent.
- `refused: missing <item> (empty)`: the item is present and is an empty string or an empty list. A schema holds a string to a minimum length and a list to a minimum number of entries.
- `refused: invalid <item>: <reason>`: the item is present and its value is wrong.

Two cases are easy to confuse with the first two:

- A string of whitespace only is not empty. It is `invalid`.
- An object that lacks the members it must hold is `missing`, without `(empty)`, whether or not it is empty.

Examples of lines:

```
refused: missing A2 task ID
refused: missing A2 task ID (empty)
refused: invalid A1 protocol version: expected the value "0.1"
refused: invalid (record): expected object
```

The whole record is named `(record)`. A file that holds a string, a list or `null` gives the last line above.

### Reasons of `invalid` lines

The wording of the reason is fixed by `aealp-check`. It has one of these forms:

| Reason | A value that |
| --- | --- |
| `expected <type>` | has another JSON type: `string`, `array`, `object` or `boolean`. |
| `expected the value <value>` | is not the constant that a schema fixes, such as `"0.1"` for the protocol version. |
| `expected one of <values>` | is not in the closed set of values that a schema lists. The values come in the order of the schema. |
| `does not match the pattern <pattern>` | is a string that does not match. The pattern is `^\S+$` for an identifier (no whitespace) and `\S` for a text (at least one character that is not whitespace). |
| `is not a valid <format>` | is a string that is not in the format, such as `date-time`. |
| `is a value that the schema forbids` | is present where a schema forbids the member, whatever its value. The schema of the acknowledgement forbids `run_id`, `attempt_id`, `output_artifacts` and `timestamps`. |

A wrong value that has no wording of its own gets the text of the schema validator. That text can change with a version of the validator.

### Errors

A command that cannot make a verdict prints one `error:` line on standard error and exits 2. The causes:

| Cause | Message |
| --- | --- |
| A file that cannot be read | `error: cannot read <file>: <reason>` |
| A file that is not JSON | `error: <file> is not valid JSON: <reason>` |
| No `--exchange` | `error: --exchange is required. usage: aealp-check --exchange a\|b\|c\|ack <file>` |
| `--exchange` without a value | `error: --exchange needs a value. usage: ...` |
| An exchange other than `a`, `b`, `c` or `ack` | `error: unknown exchange "<value>", use a, b, c or ack` |
| No file | `error: a file is required. usage: ...` |
| A second file | `error: one file only. usage: ...` |
| An option the command does not know | `error: unknown option <option>. usage: ...` |
| An argument that is not valid UTF-8, the path of the file included | `error: an argument is not valid UTF-8: <argument>` |

A file name or an unknown option that holds a control character, U+2028 or U+2029 is written in quotes, with those characters and the backslashes escaped: `"a\nb.json"` or `"a\u{2028}b.json"`. The name then cannot start a line of its own.

## Names of items

`<item>` in a refusal line is the name that this repository gives the field. Two files hold the names, and the command embeds both when it is built:

- `checks/site-items.json` names the fields that carry an item that aealp.org states. The name is the item's label, for example `A2 task ID`, `A4 delegated scope` or `B7 timestamps`.
- `checks/chosen-items.json` names the fields that aealp.org does not state. [Where the protocol is silent](../README.md#where-the-protocol-is-silent) says why each exists. An entry has a `required` flag when a schema requires the field. [checks.md](checks.md#the-lists-of-item-names) says what reads the flag.

`checks/site-items.json` holds a list for each of `A`, `B` and `C`, and `checks/chosen-items.json` one for each of `A`, `B`, `C` and `ACK`. The site states no item for the acknowledgement, so `checks/site-items.json` names none for it, and `checks/chosen-items.json` names every field of it.

An exchange names a pointer in one of the two files, never in both. A pointer writes `0` for the index of a list entry.

The first characters of a name tell you where the field belongs:

- A name that begins with the number of a site item names that item: `A4 delegated scope: what the recipient may change`.
- A name that begins with `C` belongs to this repository's reading of exchange C: `C origin of an inherited requirement` and `C derivation: a handoff is derived or delegated work`.
- A name that begins with `ACK` belongs to the acknowledgement: `ACK1 record ID` to `ACK6 issued at` name the members that its schema requires, and `ACK protocol version` and `ACK execution: run ID` name fields that carry no number.

A field of a list entry has one name whatever the index of the entry. `/requirements/3/text` is `A6 individually identified requirements: requirement text`. A list entry that is itself wrong, such as a string where an object is due, is `A6 individually identified requirements: one requirement`.

A name can hold `: `. The reason of an `invalid` line is the text after the name. `checks/d3` and `checks/d4` compare whole lines.

Both files name every field that a schema describes. `cargo test` fails when a field has no name. A pointer that neither file names is printed as the pointer.

### Delegated scope

A task whose delegated scope does not say what the recipient may change is refused for `A4 delegated scope: what the recipient may change`. That item has its own name, apart from `A4 delegated scope`. The lines are:

- `refused: missing A4 delegated scope: what the recipient may change` when the list is absent.
- `refused: missing A4 delegated scope: what the recipient may change (empty)` when the list is empty.
- `refused: invalid A4 delegated scope: one statement of what the recipient may change: does not match the pattern \S` for a statement that is blank.
- `refused: missing A4 delegated scope` for a task without a delegated scope at all.

These lines check that the task states what the recipient may change. They do not check that the work, or a report of it, stays within the statement.

### Lineage of a handoff

The `lineage` of a handoff carries a parent-task reference, at least one prior-evidence reference, or both, as the `lineage` of a task does. A handoff whose `lineage` holds one of the two is accepted.

A handoff that holds neither is `refused: missing A8 parent-task or prior-evidence references`. Its `lineage` is absent, or it is an object that holds neither reference. The one line is for the lineage. It names the site's item, and the site's item does not say which of the two references is required.

More lines for handoffs:

- A requirement without an origin is `refused: missing C origin of an inherited requirement`.
- A parent-task reference or a prior-evidence reference that is present and not a string is `invalid`, under the name of that field: `refused: invalid A8 parent-task or prior-evidence references: parent task reference: expected string`.
- A list of prior-evidence references that is empty is `refused: missing A8 parent-task or prior-evidence references: prior evidence references (empty)`, and an empty entry in it is `refused: missing A8 parent-task or prior-evidence references: one prior evidence reference (empty)`. Both hold when the `lineage` also has a parent-task reference.

### The acknowledgement

An acknowledgement is refused for a member that it lacks as any record is. Two more cases have lines of their own:

- A status that is not `supported`, `unsupported` or `conflicting` is `invalid`, and the statuses of a report are among them: `refused: invalid ACK5 requirement acknowledgements: status: expected one of "supported", "unsupported", "conflicting"`.
- A member that reports execution is `invalid`, whatever its value, an empty string, an empty list or `null` included: `refused: invalid ACK execution: run ID: is a value that the schema forbids`. The four members are `run_id`, `attempt_id`, `output_artifacts` and `timestamps`, named `ACK execution: run ID`, `ACK execution: attempt ID`, `ACK execution: output artifacts` and `ACK execution: timestamps`. A record that carries several has a line for each. Every other member of a report, such as `method`, is accepted in an acknowledgement and not checked.

An exchange that has no acknowledgement is checked as it was, and the fields of the schemas of A, B and C do not change.

## The library

The command is a thin layer over the `aealp_check` library.

```rust
aealp_check::validate(exchange, &serde_json::Value) -> Result<(), Vec<Violation>>
```

`exchange` is an `Exchange`: `A`, `B`, `C` or `Ack`. `Exchange::ALL` lists the four, and `Exchange::letter` gives `A`, `B`, `C` or `ACK`. `validate` uses the schemas embedded at build time from `schemas/`.

| Item | What it is |
| --- | --- |
| `Checker::validate` | The same as `validate`, for a compiled checker. |
| `Checker::from_dir` | Reads the four schemas from a directory and compiles them. |
| `Checker::from_sources` | Compiles the four schemas from their JSON text, in the order A, B, C, acknowledgement. |
| `Checker::embedded` | The checker for the embedded schemas. |
| `Names::embedded` | The two lists of names, embedded from `checks/` at build time. |
| `Violation` | One refused item. It holds `pointer` (a JSON pointer, empty for the whole record), `kind`, `message` (the text of the schema validator) and `reason` (the wording of this crate for an `invalid` item, else the `message`). |
| `Violation::refusal_line` | The line that names the item by its pointer. `checks/d2` prints this form. |
| `Violation::item_line(exchange, &Names)` | The line that the command prints. |

The kind of a violation is `Missing`, `Empty` or `Invalid`. A fourth kind, `Schema`, means that the schemas themselves do not compile. Its line is `refused: <message>`.

How the list of violations is built:

- Violations come in the order of their pointers.
- Where two violations of one item rank alike, the one that is kept is the first by reason and then by message. The result does not depend on the order in which the schema validator finds them.
- A member that is missing from an object that is itself reported missing is not returned and is not printed on a line of its own.
- The rule compares pointers and does not read the schema. No record under `examples/` meets it with the schemas of this repository. `a_member_of_an_object_that_is_missing_as_a_whole_is_not_a_line_of_its_own` in `crates/aealp-check/tests/validate.rs` measures it with a schema of C that requires the prior evidence in the lineage. A schema that put a group of alternative required members beside an independent required member of the same object would lose the line of that member too.

## Value constraints

`checks/d2` tests that an item is present and, for some items, that it is not empty. A constraint on a value that is present is tested by a record that holds a wrong value. Such a constraint is a type, a constant, a value of an enumeration, a pattern, a minimum length or a format. The changed cases are those records. [checks.md](checks.md#the-changed-cases) says how they are made. A member that the schema of the acknowledgement forbids is not such a constraint: it is refused whatever its value, and no class holds it. The `-present` changed cases and the tests of both programs hold it.

A class is one change to the schemas. A case pins a class when the lines that the command prints for the case differ between the schemas and the changed schemas. `checks/d3` and `checks/d4` make that comparison.

There are two kinds of class:

- The deletion of one keyword from a schema: `type`, `enum`, `const`, `pattern`, `minLength`, `minItems`, `format` or `$ref`.
- The removal of one value from an enumeration.

`$ref` counts as a keyword. So each field that names a definition has a class of its own, such as a field that stops being held to `$defs/identifier` or `$defs/text`. The `not` keyword of a member that the schema of the acknowledgement forbids is not among these keywords, so it has no class.

A class is written `<schema>:<pointer of the keyword in the schema file>`. The schema is `A`, `B`, `C` or `ACK`, as in `A:/$defs/identifier/pattern`. A removed enumeration value is written `<schema>:<pointer> without <value>`. A change to the schema of A also changes the records of C, because C takes A in. The schema of the acknowledgement stands alone.

### The list of classes

`checks/constraint-pins.json` lists every class. For each class it says:

- `survives_d2`: whether `checks/d2` would still pass with the class applied.
- `pinned_by`: cases that pin the class. It lists some of the cases that do, not all.
- `unpinned`: the reason that no case pins it. A class has `pinned_by` or `unpinned`, not both.

Three classes are pinned by no case: `C:/type`, `C:/properties/requirements/type` and `C:/properties/requirements/items/type`. The schema of A holds the same keyword on the same field, so deleting one of them changes no judgement.

Every class of the schema of B is pinned. It has 52 classes, and 45 of them survive `checks/d2`. Every class of the schema of the acknowledgement is pinned too. It has 30 classes, and 26 of them survive `checks/d2`. The cases of the acknowledgement that pin them are compared by `checks/d5`.

`cargo test` checks every class against every case. It fails when:

- a class is missing from the list;
- a case that is listed does not pin its class;
- a class that is listed as pinned by none is pinned by a case.

`survives_d2` applies the rule of `checks/d2` to the changed schemas in memory. It does not run `checks/d2`. `survives_d2_is_what_a_run_of_d2_on_the_changed_schema_says` in `crates/aealp-checks/tests/pins.rs` runs the program of `checks/d2` on a scratch copy with the keyword of each of four classes removed from the schema of A. The exit status must agree with `survives_d2`.

### The `pins` program

```
cargo run -q -p aealp-checks --bin pins
cargo run -q -p aealp-checks --bin pins -- --classes
```

`pins` prints the same measurement that `cargo test` checks. Its options are `--classes` and `--root <dir>`. The root is the current directory unless you give `--root`.

It prints a line with the current time, then:

1. A summary line, such as `pins: 153 classes, 150 of them pinned by a case and 3 by none; 123 survive D2, and 120 of those are pinned by a case`.
2. With `--classes`, one line for each class.
3. One line for each case, with the classes that it pins.
4. One line for each class that no case pins, with its reason from the list.
5. One line `pins differ: <difference>` for each way in which the list is not true.

The exit status is 0 when the list is true, 1 when it is not, and 2 when `pins` cannot make the check.

Every line is written with its control characters escaped, as the checks write them: `\n`, `\r`, `\xNN`, `\u{2028}` and `\u{2029}`. A directory or a file name that holds a newline cannot start a line of its own. This holds for the `unmeasured:` line of the sweep too. In that line a backslash of a directory or file name is written doubled (`\\`), as the checks write it, so that a directory named `a`, a backslash, `n` and `b` is written `a\\nb` and one named `a`, a newline and `b` is written `a\nb`. The lines of the report, such as the line for a case, leave a backslash as it is.

The one line in another form is `unmeasured: unknown argument "<argument>"; the options are --root <dir> and --classes`. It quotes the argument as a Rust string in debug form: a tab is `\t`, DEL is `\u{7f}`, ESC is `\u{1b}`, U+0085 is `\u{85}`, and a quote and a backslash are escaped. It holds no control character and no line separator. A newline, a carriage return, U+2028 and U+2029 read the same in both forms.

### Limits of the sweep

- It changes the schemas in the two ways above. A change of another kind, such as a pattern replaced by another or a minimum length that is raised, is not swept.
- A keyword of a definition that many fields share is one class. A case on one field that uses the definition pins it. The other fields that use the definition have their own `$ref` classes and not their own classes for its keywords.
- A case can pin a class although `checks/d2` passes with the class applied. The lines that `checks/d3` and `checks/d4` compare differ (`refused: missing <item> (empty)` against `refused: invalid <item>: ...`), while `checks/d2` compares the verdict and the pointer of the item. `survives_d2` says which classes `checks/d2` does not notice.

## What the checker does not check

The checker reads one record. It does not check or model:

- **Relations between items or records.** It does not check that requirement IDs are unique, that every requirement of a task has a status in its report, that a reference can be resolved by an authorized recipient, that timestamps are in order, or that a child task keeps the obligations and authority of its parent. The sentence about resolving references is in section 05 of aealp.org, which does not say which references it means.
- **That `expected_evidence[].requirement_ids` name requirements of the same record.** The checker does not check this for a record. A test checks it for the accepted examples of A and C: `accepted_examples_name_only_requirements_of_their_own_record` in `crates/aealp-checks/tests/corpus.rs`.
- **That an immutable reference is immutable.** A label such as `latest` is accepted.
- **That a derived task says it is derived.** A derived task that omits `derivation` is read as original and accepted.
- **The requirement and enforcement rules of section 05, beyond presence.** The schemas check that a requirement carries a scope, a mandatory flag, a reference and a verification, and that a deterministic obligation names a control. They do not check that a scope, a reference or a control exists or means anything. "Escalated as unsupported" is carried by the status `unsupported` in exchange B, and nothing compares the requirements of a task with the statuses of its report.
- **Runtime observations and external issuers.** Section 06 says that where relevant they are identified separately from the agent returning the record. `issuer.relationship` is free text.
- **Handoff by reference.** Section 04 says a handoff may reuse the records or verifiable references to them. The schema for C takes the Policy Package inline.
- **Who assigned a status and on what basis, beyond presence.** Section 06 says every status names who assigned it and on what basis. `assigned_by` and `basis` are required. The schemas check that each is there and not blank. They do not check that the party exists or that the basis supports the status.
- An acknowledgement is not compared with the Policy Package that it answers, and it is not checked for truth. It names requirements by an identifier, and nothing compares the identifiers with the requirements of the task. A status of `supported`, `unsupported` or `conflicting` is not checked against what the agent can do, and nothing compares an acknowledgement with the report that follows it. The schema refuses the four members named above and accepts every other member without checking it, and nothing observes whether the agent did the work.
- **The rules of behaviour in section 07.** These include the handling of unsupported obligations, the provenance of evidence and the separation of decision states. The code checks records and does not observe behaviour.
- **Whether work stays within what a task permits.** A task states what the recipient may change in `delegated_scope.may_change`, and the checker checks that it says so. Nothing compares the artifacts or the evidence of a report with that statement, and nothing observes how the agent did the work.
