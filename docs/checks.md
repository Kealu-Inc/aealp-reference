# The checks

This repository holds itself to its examples with six checks, numbered D2 to D7. The number opens the line that a check prints, `D2 passes: ...` or `D2 fails: ...`. This document says what D2 to D5 pass on, what the installer steps of D6 pass on, what D7 passes on, what they print, what their exit statuses mean and what they do not check. It also describes the examples the programs read. [trials.md](trials.md) describes the trials of D6, which start agent sessions.

The programs are in the crate `crates/aealp-checks`. Each check has a shell launcher under `checks/`, from `d2` to `d7`. The installer steps of D6 also run alone, as the program `d6-install`, which has no launcher. The lint gate, `checks/lint`, is not a numbered check: it reads no example, and [The lint gate](#the-lint-gate) describes it.

| Run | What it checks |
| --- | --- |
| `checks/d2` | The checker library, over the accepted and refused examples of the three exchanges and of the acknowledgement. |
| `checks/d3` | The command line of the checker, over the cases of exchanges A and C. |
| `checks/d4` | The command line of the checker, over the cases of exchange B. |
| `checks/d5` | A second program, over every case, those of the acknowledgement included. |
| `checks/d6` | The four installer steps, and then the trials. [trials.md](trials.md) describes it. |
| `checks/d7` | `checks/d3`, `checks/d4`, `checks/d5` and `checks/d6`, one after the other. [The demonstration](#the-demonstration) describes it. |
| `checks/lint` | The formatting check, clippy, the dependency audit and shellcheck. [The lint gate](#the-lint-gate) describes it. |
| `cargo run -q -p aealp-checks --bin d6-install` | `install.sh`, in four steps. |

The value constraints are checked by another program, `pins`. [checker.md](checker.md#value-constraints) describes it.

On the repository as it stands, the launchers of D2 to D5 print these pass lines:

```
D2 passes: A 3 accepted 46 refused, B 4 accepted 39 refused, C 4 accepted 53 refused, ACK 4 accepted 20 refused; control 158 of 158 accepted with the item restored
D3 passes: tasks 88 cases (4 accepted, 84 refused), handoffs 67 cases (4 accepted, 63 refused), every required item of A and C has a refusal case, 0 mismatches
D4 passes: reports 85 cases (7 accepted, 78 refused), every required item of B has a refusal case, bare followed refused, 0 mismatches
D5 passes: 299 cases (tasks 88, handoffs 67, reports 85, acknowledgements 59), 0 differences, Rust yes, separate crate yes, manifest independent yes, no source reference yes
```

The numbers change when the corpus changes. The corpus is 299 cases: 88 tasks, 67 handoffs, 85 reports and 59 acknowledgements.

## Running the checks

```
./checks/d2
./checks/d3
./checks/d4
./checks/d5
```

You can start a launcher from any current directory: as `./checks/d2` or `sh checks/d2` from the root, as `sh d2` from `checks/`, or by any other path. A launcher takes the directory it is in from the path that started it, with no tool of the system. It checks the repository that holds that directory, unless you give `--root`. It needs `cargo`, `mktemp`, `grep`, `cat` and `rm`.

A launcher holds no check of its own. It runs `cargo run -q -p aealp-checks --bin <name>` with the program's output held in temporary files, which a trap removes. It prints that output (the program's standard output on standard output, its standard error on standard error) and maps cargo's exit status with what was printed. It sets no time limit.

### Output and exit status

Each program prints a line with the current time (UTC, RFC 3339) and then its verdict:

- A pass line, which begins with the name of the check and `passes:`. A program prints it only when no failure was observed and nothing was unmeasured. Exit 0.
- One line `<name> fails: <reason>` for each failure. Exit 1.
- `unmeasured: <reason>` for each thing the program could not check. Exit 2.

`unmeasured:` means that the program could not make a check, so the check neither passed nor failed. The exit status is 1 when a failure was observed, even if something else could not be checked, and the `unmeasured:` lines are printed as well. It is 2 only when no failure was observed and something could not be checked.

The launcher of `checks/d2` maps cargo's exit status like this:

| Cargo status | What was printed | Launcher |
| --- | --- | --- |
| 0 | A line that begins `D2 passes:`, and no line that begins `D2 fails:` or `unmeasured:` | Exit 0. |
| 0 | A line that begins `D2 passes:`, and also a line that begins `D2 fails:` or `unmeasured:` | Prints `unmeasured: cargo exited 0 with a verdict line that contradicts it`. Exit 2. |
| 1 | A line that begins `D2 fails:` | Exit 1. Other verdict lines beside it are not looked at. |
| 2 | Anything | Exit 2. |
| 0 or 1 | No verdict line, as when cargo fails before the program runs (a toolchain that is not installed) or does nothing | Prints `unmeasured: cargo exited <n> without a D2 verdict line`. Exit 2. |
| Any other | Anything | Prints `unmeasured: cargo exited <n>`. Exit 2. |

The launchers of `checks/d3`, `checks/d4`, `checks/d5`, `checks/d6` and `checks/d7` apply the same rules to the lines that begin `D3 passes:`, `D4 passes:`, `D5 passes:`, `D6 passes:` and `D7 passes:` and to the matching `fails:` lines. The launcher of `checks/lint` applies them to the lines that begin `Lint passes:` and `Lint fails:`, and says `Lint verdict line` where the table says `D2 verdict line`.

A launcher also does these things:

- When it cannot find its own directory, cannot enter the repository root or cannot create a temporary file, it prints `unmeasured: cannot find the directory of the launcher`, `unmeasured: cannot enter the repository root` or `unmeasured: cannot create a temporary file` and exits 2.
- It finds its own directory when the directory part of the path that started it holds a file of the launcher's name, and that path is not a symbolic link. A path that goes through a symbolic link to a directory is followed, and the repository is the one that holds the real directory.
- A symbolic link to the launcher is not followed, whatever its name and wherever it stands. The launcher prints `unmeasured: cannot find the directory of the launcher` and exits 2, as it does when the directory holds no file of its name. It never checks the directory that holds the link.
- When it receives HUP, INT or TERM, it exits 2 without a line, once the `cargo` that it waits for has ended.

### Options

A launcher passes its arguments to its program.

| Launcher | Options |
| --- | --- |
| `checks/d2` | `--root <dir>`: the repository to check, in place of the one that holds the launcher. |
| `checks/d3`, `checks/d4` | `--root <dir>` and `--bin <file>`: the command line to start. |
| `checks/d5` | `--root <dir>`, `--bin <file>`, `--second <dir>` and `--second-bin <file>`. |
| `checks/d7` | `--root <dir>`, which the launcher reads from the repository that holds it when the path is relative (the program by itself reads it from its current directory), and `--time-limit <seconds>`: the time that each check may take. |
| `checks/lint` | `--root <dir>`: the repository to lint, in place of the one that holds the launcher. |

The root is the current directory when there is no `--root`. The launcher starts the program in the repository that holds it.

Any other argument, and an option without its value, gives an `unmeasured:` line and exit 2. `./checks/d2 --bogus` prints `unmeasured: unknown argument "--bogus"; the only option is --root <dir>`.

### Escaped text

Every file name and path that a line holds is written with its control characters escaped:

- a newline as `\n` and a carriage return as `\r`;
- any other control character as `\xNN`, with two lower-case hexadecimal digits;
- U+2028 and U+2029 as `\u{2028}` and `\u{2029}`. They are not control characters, but a reader that splits lines splits at them;
- a backslash as `\\`.

A name cannot then make a line of its own. A file named `a`, a newline and `D2 passes: x.txt` in `accepted/` is printed as one line:

```
D2 fails: unexpected entry examples/exchange-a/accepted/a\nD2 passes: x.txt
```

A control character in any other text of a line, such as the label of an expect file, is escaped the same way, except that a backslash is left as it is. No line of the output holds a control character.

## The demonstration

```
./checks/d7
```

`checks/d7` runs `checks/d3`, `checks/d4`, `checks/d5` and `checks/d6` of the repository, one after the other, and passes when all four exit 0. It is the one command that shows the repository at work: the checker over its cases, the second checker over the same cases, and the skill with and without an agent. It starts the four launchers as programs and reads their exit statuses and what they print on standard output, so it measures what a person gets who runs them by hand. Each check has the repository root as its current directory and a closed standard input.

D6 starts six agent sessions with the `claude` command, so `checks/d7` needs the login that [trials.md](trials.md) describes, and a run takes minutes, not seconds. `checks/d2` is not part of it, and neither are the tests of `cargo test`.

The program prints the time of the run (UTC, RFC 3339), and then, for each check, every line the check printed with the name of the check in front of it, and the exit status of the check, or `<name> no status` when the check ended without one:

```
2026-11-25T03:39:54Z
d3 | 2026-11-25T03:40:02Z
d3 | D3 passes: ...
d3 0
d4 | ...
d4 | D4 passes: ...
d4 0
d5 | ...
d5 | D5 passes: ...
d5 0
d6 | ...
d6 | D6 passes: ...
d6 0
D7 passes: d3 0, d4 0, d5 0, d6 0
```

A line that a check printed on standard error has `<name> stderr | ` in front of it, and the lines of standard output of a check come before those of its standard error, whatever the order in which the check printed them. Each line of a check is written with its control characters escaped, as [Escaped text](#escaped-text) says, so that a check cannot print a line that reads as a line of `checks/d7`. `checks/d7` fixes no date of its own: the date of a run is the one that its first line carries.

`checks/d7` reads the result of each check as the launchers of D3 to D6 read the result of their program:

- Exit 0 passes when the output holds a line that begins `D<n> passes:` and no line that begins `D<n> fails:` or `unmeasured:`.
- Exit 1 fails when the output holds a line that begins `D<n> fails:`.
- Every other result is unmeasured: exit 2, an exit status that is not 0, 1 or 2, an end by a signal, a check that does not end within the time limit, a launcher that cannot be started, a pipe of its output that cannot be read, exit 0 without its line or with a line of a failure, and exit 1 without its line.

It stops at the first check that does not pass. The checks after it are printed as `<name> not run`, and the last line is `D7 fails: checks/<name> exited 1` with exit 1, or `unmeasured: <reason>` with exit 2. A check that ended without an exit status that `checks/d7` can read (it did not end within the time limit, a signal ended it, it could not be started, or its output could not be read) has the lines that it printed before, then `<name> no status` in place of its exit status, then `<name> not run` for each check after it, and then the `unmeasured:` line.

Before it starts any check, `checks/d7` requires each of the four launchers to be an executable file. A missing launcher gives `unmeasured:` and exit 2 with no check run, because a demonstration that cannot pass should not start the agent sessions of D6.

A check may take 3600 seconds. `--time-limit <seconds>` sets another time, a whole number from 1 to 18446744073709551615 (a larger number is refused as not a whole number of seconds); a number of seconds that the clock cannot add to the time of the run means no limit.

A check that has not ended by then is read as unmeasured and is ended with the processes that `ps` shows below it at that moment, its children, their children and so on. `checks/d7` sends the signal TERM to the check and to them, which makes a launcher remove its temporary files, waits for up to 2 seconds until the check and they have ended, and then sends KILL to those that are still running. A process whose parent has ended before the listing, and a process that starts after it, is not one of them: it is not ended, it is not counted, and the `unmeasured:` line says nothing of it. A process number that the system gives to another process while D7 waits can get the KILL, and the wait is 2 seconds at most. When a process below the check is still running after the KILL, the `unmeasured:` line gives how many. A process that a check leaves behind after it has ended on its own is not ended: the output that it holds open is read for 2 seconds and no longer.

Two causes change that, and the `unmeasured:` line names the cause. When `ps` cannot list the processes, only the check itself is ended, and the line says that they could not be listed. When the shell that sends the signals cannot be started, no TERM is sent and the processes below the check are not ended; the check itself is ended with KILL after the 2 seconds, so a launcher does not remove its temporary files. In that case the line says that a signal could not be sent and names the error of the shell. It does not say that the check got the KILL, and it gives no number for the processes below the check that run on, because the look that counts them needs the same shell.

## The lint gate

```
./checks/lint
```

`checks/lint` runs the formatting check, clippy, the dependency audit and shellcheck over the repository, and exits 0 only when every one of them passed. It is not one of the numbered checks, and it reads no example. Its lines begin `Lint passes:` and `Lint fails:`, and its launcher is the one that [Running the checks](#running-the-checks) describes.

It needs `cargo` with the `rustfmt` and `clippy` components, `cargo-audit` and `shellcheck`. `cargo audit` fetches the advisory database, so a run needs a network connection.

### The seven steps

The program runs seven steps, in this order, each with the repository root as its current directory and its standard output and standard error held:

| Step | Name | Command |
| --- | --- | --- |
| 1 | `fmt` | `cargo fmt --all --check` |
| 2 | `fmt second crate` | `cargo fmt --check --manifest-path crates/aealp-second-check/Cargo.toml` |
| 3 | `clippy` | `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| 4 | `clippy second crate` | `cargo clippy --all-targets --locked --manifest-path crates/aealp-second-check/Cargo.toml -- -D warnings` |
| 5 | `audit` | `cargo audit` |
| 6 | `audit second crate` | `cargo audit --file crates/aealp-second-check/Cargo.lock` |
| 7 | `shellcheck` | `shellcheck -s sh` over the files below |

The second crate is outside the workspace, so the workspace commands leave it out, and steps 2, 4 and 6 are made for it. Step 4 keeps `--locked`: when the `Cargo.lock` of the second crate is out of date, cargo refuses and the step fails with the message of cargo.

Step 7 reads `install.sh` first, and then every regular file directly under `checks/` whose first line is exactly `#!/bin/sh`, in the order of their names. The data files of `checks/` are not read, because their first line is not that. A symbolic link, a folder and the files below a folder are not read either.

Every step runs, also after one that failed, so that one run shows every finding.

### Output and exit status

The program prints the time of the run (UTC, RFC 3339), then one line for each step, and then the verdict:

```
2026-12-03T10:00:00Z
lint 1 fmt: ok
lint 2 fmt second crate: ok
lint 3 clippy: ok
lint 4 clippy second crate: ok
lint 5 audit: ok
lint 6 audit second crate: ok
lint 7 shellcheck: ok
Lint passes: 7 steps, 0 findings
```

A step that exited with a code other than 0 has the line `lint <n> <name>: FAILED (rc <code>)`, and after it each line that the step printed. A line of standard output has `lint <n> | ` in front of it and a line of standard error has `lint <n> stderr | `, the lines of standard output first. Each line is written with its control characters escaped, as [Escaped text](#escaped-text) says, so that a tool cannot print a line that reads as a verdict of `checks/lint`.

The exit status is:

- 0 when all seven steps exited 0. The last line is `Lint passes: 7 steps, 0 findings`.
- 1 when at least one step exited with a code that is not 0. The last line is `Lint fails: <k> of 7 steps`, with the number of the steps that failed.
- 2 when a step could not be measured, or an argument or the bound variable is bad. The last line is `unmeasured: <reason>`.

A step that cannot be measured is not counted as a pass or as a failure, and it ends the run at once: the steps after it do not run. The lines of the steps before it are printed, then what the step printed until then, then the `unmeasured:` line. These cases are unmeasured:

- A step cannot be started, as when `cargo` or `shellcheck` is not installed.
- A signal ends a step.
- A step does not end within its bound, or its output cannot be read.
- `install.sh` or the folder `checks/` cannot be read, a file under `checks/` that step 7 would read cannot be read, or a name under `checks/` is not valid UTF-8. The run stops before step 1 in these cases.

A cargo subcommand that is not installed, such as `cargo audit` without `cargo-audit`, or `cargo fmt` and `cargo clippy` without their components, is not one of them. Cargo itself starts and exits with a code that is not 0, so the step fails and shows the message of cargo. The same holds when the advisory database cannot be fetched: `cargo audit` exits with a code that is not 0, steps 5 and 6 fail and the run exits 1, so a run without a network connection reads like a run that found a vulnerability, and the lines under each step say which. The advisory database is not pinned, as the version of `cargo-audit` is, so a new advisory for a crate in either `Cargo.lock` makes steps 5 and 6 fail on a day when no code changed. The audit runs in every pull request and has no list of advisories to ignore.

### Options

The launcher passes its arguments to its program, and the program takes `--root <dir>`: the repository to lint. The root is the current directory when there is no `--root`, and the launcher starts the program in the repository that holds it. Any other argument, and `--root` without its value, gives an `unmeasured:` line and exit 2.

A step of cargo may take 1200 seconds and shellcheck may take 120 seconds. A step that reaches its bound is unmeasured: it gets the signal KILL, and the processes that it started are left to end on their own. The variable `AEALP_LINT_BOUND_SECONDS` sets the bound of every step to the whole number of seconds that it holds, 1 or more; the tests of the gate use it. A value that is not such a number gives `unmeasured: AEALP_LINT_BOUND_SECONDS needs a whole number of seconds, 1 or more` and exit 2, and no step runs.

## The examples

`examples/` holds one directory for each exchange: `exchange-a`, `exchange-b` and `exchange-c`. It holds a fourth, `exchange-ack`, for the acknowledgement, which is a record of its own and not an exchange. Each holds three directories:

- `accepted/`: records the checker accepts.
- `refused/`: records the checker refuses, each with an expect file.
- `changed/`: accepted records with one item replaced or added, each with an expect file.

`checks/d2` reads `accepted/` and `refused/`. It does not read `changed/`. `checks/d3` reads all three for exchanges A and C, and `checks/d4` reads all three for exchange B. `checks/d5` reads all three for every exchange directory, the acknowledgement included. No other check reads the changed cases of the acknowledgement.

### Refused examples

Each refused example is the accepted example named in its `base`, with one item removed or emptied. Next to `<name>.json` in `refused/` stands `<name>.expect.json`:

```json
{
  "base": "task-original.json",
  "item": "A2 task ID",
  "pointer": "/task_id",
  "change": "removed"
}
```

| Field | Meaning |
| --- | --- |
| `base` | A file name in `accepted/`. |
| `pointer` | The JSON pointer of the item. A list entry has its index in it: `0` for the first entry, `1` for the second and `2` for the third. |
| `change` | `removed`: the item is absent from the refused example. `emptied`: the item is present and empty, that is an empty string, an empty list or an empty object. An emptied `lineage` is `{}`. |
| `item` | The label of the item, for reports. It is also the name that the command prints for the item, which `checks/d3` and `checks/d4` compare. For an item that the site states, it is the label in `checks/site-items.json`. `cargo test` fails when it is not the name of the pointer in the exchange. |

A string of whitespace is not empty. `checks/d2` fails for an example whose value at the pointer is not empty.

Every item that a schema requires, at any depth, has a refused example in which it is removed. Some items also have one in which the item is present and blank or empty. [Entries past the first](#entries-past-the-first) says what a list adds.

### What each directory may hold

`checks/d2` lists `accepted/` and `refused/` of each exchange. It fails for each entry that these rules do not allow, with `D2 fails: unexpected entry <path>`.

- In `accepted/`, an example is a regular file whose name ends in `.json` and does not end in `.expect.json`, with at least one character before the `.json`.
- In `refused/`, an example is a regular file whose name ends in `.json`, with at least one character before the `.json`. A name that ends in `.expect.json` is an expect file. It belongs to the example named like it without `.expect`: `x.expect.json` belongs to `x.json`. Any other name is an example.
- The match is on the exact characters of the name. `x.EXPECT.json` and `.hidden.json` are examples, named `x.EXPECT` and `.hidden`. They are not entry errors. Each is checked as an example, and in `refused/` each needs an expect file of its own. `x.JSON` is not an example, because it does not end in `.json`.
- Every other entry is an unexpected entry:
  - a name with another extension;
  - `.json` or `.expect.json` with nothing before it;
  - `<name>.expect.json` in `accepted/`;
  - a name that is not valid UTF-8;
  - a directory;
  - a symbolic link, dangling or not;
  - anything that is not a regular file.

  A stray `.DS_Store` in either directory fails `checks/d2`.

The same rules apply to `changed/`, for `checks/d3` and `checks/d4`, and for `checks/d5` where it reads the acknowledgement: a file is `<name>.json` or `<name>.expect.json`.

The rules also cover the directories that hold them. `examples/` holds the directory of each exchange and nothing else. An exchange directory holds `accepted/`, `refused/` and `changed/` and nothing else. Every other entry is an unexpected entry: a file, a directory of another name, and a symbolic link, whether it points to a directory or to nothing and whatever its name is. `checks/d2` makes this check for `examples/` and the four exchange directories. `checks/d3` makes it for `examples/` and the directories of A and C. `checks/d4` makes it for `examples/` and the directory of B. `checks/d5` reads the corpus as `checks/d3` and `checks/d4` do, the directory of the acknowledgement included, and prints each such entry once.

### The accepted examples

Exchange A:

- `task-original.json` is an original task, with no `derivation` and no `lineage`. One requirement has a deterministic `enforcement` with a control, and the other has a narrative one.
- `task-derived.json` is derived. Its `lineage` holds the parent task only.
- `task-three-entries.json` is an original task with three requirements and three entries of expected evidence. Each requirement has a deterministic `enforcement` and its control.

Exchange B:

- `report-minimal.json` has the items that the schema requires and no optional field.
- `report-detailed.json` has the optional `protocol_version`, evidence references and a status of `unsupported`.
- `report-three-entries.json` has three input artifacts, three output artifacts and three statuses.
- `report-basis-in-verdict.json` has a basis for each status that names a section of the verdict text, and names that text in `output_artifacts` with no digest.
- Every report names an assigner and a basis for each status. The refused examples `missing-requirement-statuses-0-assigned-by.json` and `missing-requirement-statuses-0-basis.json` are the examples of the two items that the schema requires of a status.

Exchange C:

- `handoff-delegated.json` is delegated. Its `lineage` holds both references, and every `origin` is complete.
- `handoff-derived.json` is derived. Its `lineage` holds prior evidence only, and one `origin` names the policy and its version and nothing else.
- `handoff-parent-task-only.json` is delegated. Its `lineage` holds the parent task only.
- `handoff-three-entries.json` is delegated, with three requirements and three entries of expected evidence. Each requirement has a complete `origin` and a deterministic `enforcement` with its control.
- The checker accepts all four, because the `lineage` of a handoff needs a parent-task reference, at least one prior-evidence reference, or both. The refused examples `missing-lineage.json` and `empty-lineage.json` have a `lineage` that holds neither. Each is refused for the item `A8 parent-task or prior-evidence references`.

Each accepted example of A and C names, in `expected_evidence[].requirement_ids`, only requirement IDs of its own record.

The acknowledgement:

- `acknowledgement-supported.json` answers one requirement with the status `supported`, and has no optional field.
- `acknowledgement-unsupported.json` answers one requirement with the status `unsupported`, and has the optional `protocol_version`.
- `acknowledgement-conflicting.json` answers one requirement with the status `conflicting`.
- `acknowledgement-all-statuses.json` answers three requirements, one with each status. It is the base of the refused examples at the second and third entry.
- Every entry names who assigned its status and the basis of it. None of the four has a member that reports execution.

### Entries past the first

The pointers that `checks/d2`, `checks/d3` and `checks/d4` derive from a schema write `0` for the index of a list entry. So `/requirements/0/text` stands for the text of every requirement, and a case that removes the text of the first requirement is the case for it. `checks/d3` and `checks/d4` ask for the later entries of a list as well:

- Each required item that stands inside a list entry has a refused example at the second entry, with `1` in its pointer: `/requirements/1/text`, `/requirements/1/enforcement/control` and `/requirement_statuses/1/basis`. For C that includes `/requirements/1/origin` and the two items of an origin.
- Each list that holds a required item has one refused example at the third entry, with `2` in its pointer. The corpus has `/requirements/2/requirement_id` and `/expected_evidence/2/description` for A and C. It has `/input_artifacts/2/artifact_id`, `/output_artifacts/2/artifact_id` and `/requirement_statuses/2/requirement_id` for B, and `/requirement_acknowledgements/2/requirement_id` for the acknowledgement.

These cases are made from an accepted example with three entries: `task-three-entries.json`, `handoff-three-entries.json`, `report-three-entries.json` and, for the acknowledgement, `acknowledgement-all-statuses.json`. Each case is its base with one item removed, and has an expect file like the cases of the first entry. `checks/d3` and `checks/d4` hold it to its base as they hold those, and `checks/d5` holds the cases of the acknowledgement to theirs.

One case at a second entry is not made from a base of three entries: `missing-requirement-statuses-1-assigned-by.json`, made from `report-minimal.json`.

`checks/d2` reads the cases of `refused/` of each exchange, those at a later entry included. It does not ask for them. `checks/d5` asks for them for the acknowledgement as `checks/d3` and `checks/d4` ask for those of their exchanges.

The changed cases hold one case past the first entry, `examples/exchange-c/changed/origin-not-an-object.json`, at `/requirements/1/origin`. A constraint on a value that is present, such as a blank text, is tried at the first entry of a list and not at a later one.

### The changed cases

`examples/exchange-a/changed/`, `examples/exchange-b/changed/`, `examples/exchange-c/changed/` and `examples/exchange-ack/changed/` hold records that `checks/d2` does not read. So its counts and its rules are those of the refused and accepted examples. `checks/d3` reads the changed cases of A and C, `checks/d4` those of B, and `checks/d5` those of the acknowledgement as well as all the others.

Each changed case is an accepted example with one item replaced or added, and has an expect file of its own:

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

| Field | Meaning |
| --- | --- |
| `base` | A file name in `accepted/`. |
| `pointer` | The JSON pointer of the one item that differs from the base. It is empty when the whole record is replaced. |
| `change` | `replaced`: the base has the item. `added`: it does not. |
| `verdict` | What the command prints. See below. |
| `item` | The name of the item that the line names. It can be another field than the one that changed: a task that is made delegated, with no lineage, is refused for the lineage. |
| `reason` | The reason of an `invalid` line. |

The verdicts:

| `verdict` | The command prints | Fields the case needs |
| --- | --- | --- |
| `accepted` | `accepted`, exit 0. | No `item`. |
| `invalid` | `refused: invalid <item>: <reason>`, exit 1. | `item` and `reason`. |
| `empty` | `refused: missing <item> (empty)`, exit 1. | `item`. |
| `missing` | `refused: missing <item>`, exit 1. | `item`. |

The changed cases hold the values that the schemas constrain and the refused examples do not:

- a wrong type;
- a blank or whitespace identifier;
- a wrong protocol version;
- a value that is not in an enumeration;
- a timestamp that is not an RFC 3339 date-time;
- a field that is made present with an allowed value that no accepted example holds;
- for the acknowledgement, a member that its schema forbids, added to an accepted example.

The changed cases of the acknowledgement include one for each way in which it is refused for saying that work was done. `requirement-acknowledgements-status-met.json`, `requirement-acknowledgements-status-not-met.json` and `requirement-acknowledgements-status-not-evaluated.json` give a requirement a status of a report. `run-id-present.json`, `attempt-id-present.json`, `output-artifacts-present.json` and `timestamps-present.json` add a member that reports execution, and `run-id-empty.json` and `output-artifacts-empty-list.json` add one with an empty value. Each expects the line `refused: invalid <item>: <reason>`. `note-added.json` adds a member that the schema does not list, and expects `accepted`.

`checks/d3` and `checks/d4` fail for a changed case that is not its base with the one item changed, for a base that is not an accepted example, and for an expect file that is not valid. `checks/d5` fails for the same in the cases of the acknowledgement, which `checks/d3` and `checks/d4` do not read.

### The bare-followed report

`examples/exchange-b/changed/followed-instead-of-statuses.json` is `report-detailed.json` with its `requirement_statuses` replaced by `followed: true`. A bare `followed` stands for nothing, so the command refuses the report for the status of each requirement.

Its expect file is:

```json
{"base": "report-detailed.json", "pointer": "", "change": "replaced", "verdict": "missing", "item": "B5 status for each requirement"}
```

The whole record is replaced, so the pointer is empty. `checks/d4` also checks this report on its own, apart from the comparison of the cases. [The bare-followed pair](#the-bare-followed-pair) says how.

## The checker over the examples

```
./checks/d2
```

`checks/d2` runs the checker library over the examples. The accepted examples must be accepted. Each refused example must be refused for the item its expect file names, and for no other item. It also checks that the schemas require every item the repository says they must.

### What passes

The pass line has this form, with `...` standing for the same counts for B, C and ACK:

```
D2 passes: A <n> accepted <m> refused, B ..., C ..., ACK ...; control <k> of <k> accepted with the item restored
```

The program prints it only when no failure was observed and nothing was unmeasured.

`checks/d2` passes when:

- every accepted example is accepted;
- every refused example is refused for the item its expect file names, and the control (below) is accepted;
- every item that a schema requires has a refused example in which it is removed;
- every site item is required by its schema, and so is every field that `checks/chosen-items.json` flags.

The control puts the named item back into each refused example, taking it from the base. It expects the checker to accept the result. A control that is refused means that `checks/d2` cannot make its check.

### Failures

Each failure is one line `D2 fails: <reason>`. The reasons:

| Reason | Meaning |
| --- | --- |
| `accepted example <file> is refused: ...` | An accepted example is refused. |
| `refused example <file> is accepted, but it lacks <pointer> (<item>)` | A refused example is accepted. |
| `refused example <file> is refused for the wrong item: expected <pointer> (<item>), got ...` | A refused example is refused for an item other than the one it names, or it has a defect beside it. |
| `refused example <file> differs from its base <base> in more than <pointer> (<item>)` | The control restores the item and the checker accepts the result, but the result is not the base. |
| `accepted example <file> is not valid JSON: ...`, `refused example <file> is not valid JSON: ...`, `expect file <file> is not valid JSON: ...` | A file is not JSON. |
| `exchange <X> has no accepted examples (<directory>)`, `exchange <X> has no refused examples (<directory>)` | A directory has no example. |
| `refused example <file> has no expect file <file>`, `expect file <file> has no refused example` | An example and its expect file do not pair. |
| `expect file <file> is not valid: <why>` | A field of the expect file is missing, is empty or whitespace only, or is not a string. Or `base` contains a `/`, `pointer` does not start with `/`, or `change` is not `removed` or `emptied`. |
| `expect file <file> names base <base>, which is not an accepted example of exchange <X>` | |
| `expect file <file> names <pointer>, which base <base> does not have` | |
| `expect file <file> says <pointer> is removed, but refused example <file> still has it` | |
| `expect file <file> says <pointer> is emptied, but refused example <file> does not have it` | |
| `expect file <file> says <pointer> is emptied, but refused example <file> has a value there that is not an empty string, an empty list or an empty object` | The example is refused for the item that its expect file names, and the value at the pointer is not empty. A string of whitespace and a number are not empty. `checks/d2` makes this check after the check for the wrong item, so an example that is refused for another item gives the earlier failure. |
| `unexpected entry <path>` | An entry of `accepted/` or `refused/` that the rules above do not allow, or an entry of `examples/` or of an exchange directory that is not a directory of an allowed name. |
| `no refused example for <pointer> in exchange <X>` | An item that the schema of an exchange requires is named by no expect file of that exchange. |
| `no removed example for <pointer> in exchange <X>` | It is named by no expect file that says `removed`. |
| `site item <label> (<pointer>) is not required by the exchange <X> schema` | An item that the site states is not required by the schema of an exchange. |
| `chosen item <label> (<pointer>) is not required by the exchange <X> schema` | A field that `checks/chosen-items.json` flags as required is not required by the schema of an exchange. |

### Unmeasured

The causes of `unmeasured: <reason>`. The list gives the start of each line after `unmeasured: `.

- `cannot read <path>: no such directory` for `schemas` or `examples`. `cannot read <path>: <error>` for a directory, an entry or a file that cannot be read. The reason that the checker gives when a schema does not compile.
- `control refused for <file>: <pointer> restored from <base>, still refused: ...` and `control cannot restore <pointer> in <file>: <why>`.
- Bad arguments, or a current directory that cannot be read: `unknown argument ...`, `--root needs a directory` and `cannot read the current directory: ...`.
- The list of site items is missing, unreadable or not valid: `cannot read checks/site-items.json: ...`, `checks/site-items.json is not valid JSON: ...` or `checks/site-items.json is not a valid list of site items: ...`.
- The list of chosen items is missing, unreadable or not valid, in the same three forms with `checks/chosen-items.json` and `a valid list of chosen items`. A `required` that is not `true` gives the last form, with the entry named: `entry 0 of exchange A: required must be true`.
- A schema keyword carries `required` and is not followed: `schema keyword <keyword> at <pointer> carries required and is not followed in the schema of exchange <X>`.
- A `$dynamicRef` or `$recursiveRef` is not followed: `schema keyword <keyword> at <pointer> is not followed in the schema of exchange <X>`.
- `cannot derive the required items of exchange <X> from its schema: <why>`. The cause is a `$ref` that names no schema of this repository or does not resolve, a `$ref` below a keyword that is not followed that leads back to itself, or schemas nested deeper than 64 levels. Two more causes have their own wording: `$ref "<ref>" has a percent-encoded fragment, which is not followed`, and `schema keyword $id at <pointer> below the root is not followed`. In those two cases `checks/d2` cannot be sure that it reaches the node that the checker reaches.
- `cannot read <file>: <error>` for an expect file, with `refused-example coverage of the required items of exchange <X>, because an expect file cannot be read`. `checks/d2` cannot tell which items that exchange has a refused example for, so it prints no `no refused example` or `no removed example` line for it.

In the schema keyword lines, `<X>` is the exchange whose schema file `checks/d2` was reading where it found the keyword. The schema of C takes in the schema of A. So a keyword of the schema of A is A's, whichever exchange `checks/d2` is checking, and its line is printed once. The same keyword at the same pointer in the schema of A and in the schema of B gives two lines. The four `origin` fields of the schema of C are `$ref`s to `$defs/identifier` of the schema of A. A keyword inside that definition is reached by the walk of A at its own pointer and by the walk of C at each of the four pointers of C below `origin`. Every one of those lines ends `exchange A`, because the letter names the schema that holds the keyword. The schemas in this repository have no such keyword.

An `accepted/` or `refused/` directory that cannot be read ends the check of its exchange. `checks/d2` prints the `unmeasured: cannot read ...` line and makes none of the other checks of that exchange: not of its examples, not of the coverage of its required items, not of its site items. It prints no failure of that exchange apart from the `unexpected entry` lines of the other directory. Exit 2 is then all that `checks/d2` says about that exchange.

### How the required items are found

`checks/d2` derives the required pointers of each exchange from its schema. It reads every `required` entry at any depth, through `properties`, `items`, `allOf`, `$ref` and `then`. A definition counts where a `$ref` reaches it.

- The condition of an `if` is not a required item.
- The branches of an `anyOf` of two or more branches are alternatives, so they are not required items. An item that every branch requires is not derived either. The `anyOf` of `lineage` is one.
- A `required` below any other keyword is not followed. Those keywords are `oneOf`, `else`, `not`, `dependentSchemas`, `dependentRequired`, an `anyOf` of one branch and the rest. `checks/d2` is then unmeasured, and the line names the keyword and the pointer.

Below such a keyword, `checks/d2` resolves each `$ref` it meets, as it does elsewhere. The keyword counts as carrying `required` when the target of a `$ref` does. A `required` that sits behind a `$ref` is unmeasured, as the same `required` written in place is. A `$ref` below such a keyword whose target has no `required` is no error. A `$ref` below an `if` or below an `anyOf` of two or more branches is not resolved, because nothing below them is read.

`checks/d2` does not follow `$dynamicRef` and `$recursiveRef`. One is unmeasured, whatever its target holds, when it stands on a schema that `checks/d2` walks, below a keyword that is not followed, or in a position that `checks/d2` passes over: an `if`, an `anyOf` of two or more branches, `$defs` or `definitions`.

The pointer in these lines is that of the schema that `checks/d2` is walking where it meets the keyword. It is written as the pointer of the field that schema describes, with `0` for a list entry. `(root)` is the record itself.

`checks/d2` expands a `$ref` each time it meets it. Definitions that each refer twice to the next, without a loop, take time that doubles with each level.

`checks/d2` resolves a `$ref`, where it resolves one at all, as a JSON pointer in the schema that holds it, or in the schema that its `$id` names. Where the checker may reach another node, `checks/d2` is unmeasured and does not guess:

- A `$ref` with a `%` in its fragment. The checker decodes the fragment as a URI reference, so `#/$defs/a%41` is the definition `aA` for it. `checks/d2` does not decode it and would read the definition `a%41`.
- A `$id` below the root of a schema. It sets the base that the `$ref`s inside it resolve against, and `checks/d2` resolves them against the root. The `$id` counts wherever `checks/d2` reads a schema: on a schema that it walks, below any keyword that it searches (including the positions that it passes over), on the target of a `$ref`, and on a schema that a `$ref` passes through on its way to its target. The `$id` that each schema file has at its root names the file, and is not one.
- A `$anchor` or a `$dynamicAnchor` below the root changes nothing that `checks/d2` resolves. A `$ref` to an anchor name is not a JSON pointer and does not resolve. That gives the `cannot derive` line above.
- A `$schema` below the root does not change the node that a `$ref` reaches. It changes what the checker does with the keywords beside a `$ref`: a `$schema` of draft 7 or earlier ignores them, and `checks/d2` reads them. `checks/d2` then demands an item that the checker does not require, and fails for want of a refused example.

### The lists of item names

`checks/site-items.json` holds the items that the site states. For each exchange it has a label and the JSON pointer of the field that carries each item. The pointers are taken from the rows of [the tables in the README](../README.md#the-records) that the site states: items 1 to 8 for A and items 1 to 9 for B. The site gives exchange C no list, and a handoff reuses the Policy Package, so the list of C is that of A. The site states no item for the acknowledgement, so the file has no list for it under the key `ACK`, and the programs read its list as empty. The fields that this repository chose are not in this file.

`checks/chosen-items.json` holds the fields that the site does not state, each with its name. The entry of a field that a schema requires carries `"required": true`. Its list for the acknowledgement names every field of it: the six members that its schema requires, numbered ACK1 to ACK6, the optional `protocol_version` and the four members that its schema forbids.

`checks/d2` reads both files at run time:

- A schema that stops requiring a site item fails the check, with or without the refused examples of the item.
- A schema that does not require a field that carries the flag fails the check, with or without the refused examples of the field.
- A field without the flag is not demanded. That covers a field that a schema leaves optional, and the entry of a list.
- The checker and the second program read the item and the pointer of each entry and ignore the flag.

`requirement_statuses[].assigned_by` and `requirement_statuses[].basis` are in `checks/chosen-items.json` with the flag `true`. They are not site items. The schema for B requires both, each has a refused example, and `checks/d2` fails if the schema stops requiring them.

`checks/d2` cannot check its own input. If you take a pointer out of one of the files, `checks/d2` stops demanding that item and still passes. `cargo test` holds the files in place:

- `crates/aealp-checks/tests/corpus.rs` holds the label and the pointer of each item of A and B as constants, in the order of the file. It fails when the pairs of the file for A or B differ from them, when those for C differ from those for A, or when the list for ACK is not empty.
- `the_chosen_items_that_are_required_are_the_pinned_lists`, in the same file, holds the label, the pointer and the flag of each field that `checks/chosen-items.json` marks as required, those of ACK included. A flag taken off an entry stops the demand for that field, and this test catches it.
- A field that a schema requires and `checks/chosen-items.json` does not flag is not demanded either. `the_site_items_and_the_chosen_items_that_are_required_are_every_required_item` fails for it. It holds the site items and the flagged fields to the required items of each schema. `the_required_items_are_derived_from_the_schemas` holds the required items of each exchange as constants.
- `every_status_of_a_report_names_who_assigned_it_and_on_what_basis_in_a_refused_example` holds the two fields of a status.

## The command line over tasks and handoffs

```
./checks/d3
```

`checks/d3` runs the command line of the checker, `aealp-check`, on every case of exchange A (tasks) and exchange C (handoffs). It compares what the command prints and its exit status with what the case expects. It runs the program and does not call the library, so it checks the printed verdict.

Without `--bin`, the program builds `aealp-check` with `cargo build` in the current directory and starts the executable that cargo names. The current directory is the repository root when the launcher starts the program. So a launcher starts the checker of the clone that holds it. `--root <dir>` names the repository to read, and `--bin <file>` names the command line to start.

### The cases

Each case is a record, an expected exit status and the lines that the command must print, and nothing else on either stream.

- `examples/<exchange>/accepted/<name>.json` expects `accepted` and exit 0.
- `examples/<exchange>/refused/<name>.json` expects `refused: missing <item>` and exit 1. `checks/d2` reads these cases too. `<item>` is the `item` of the expect file. When `change` is `emptied` and the item that the case holds is a string or a list, the line ends in ` (empty)`. An emptied object has no ` (empty)`, because an object that lacks what it must hold is missing it. So the `item` of an expect file is the name that the command prints: for an item that the site states, the label in `checks/site-items.json`.
- `examples/<exchange>/changed/<name>.json` is read by `checks/d3` and `checks/d4`, and by `checks/d5`, which counts it. It expects the line that its expect file says. [The changed cases](#the-changed-cases) describes them.

`checks/d3` also checks the case file against its expect file, as the control of `checks/d2` does:

- The base is an accepted example of the exchange, and it has the pointer.
- The case lacks the pointer when `change` is `removed`, and has it when `change` is `emptied`.
- The case is the base with that one item removed or emptied, and nothing else changed.

The cases are the examples of `checks/d2` for A and C (the accepted examples and every refused example) and the changed cases besides. `checks/d3` reads no case of exchange B.

### What passes

```
D3 passes: tasks <n> cases (<a> accepted, <r> refused), handoffs <n> cases (<a> accepted, <r> refused), every required item of A and C has a refusal case, 0 mismatches
```

A case counts as accepted when it expects `accepted` and as refused when it expects a refusal, whichever directory holds it. The program prints the line only when no failure was observed and nothing was unmeasured.

### Failures

Each failure is one line `D3 fails: <reason>`. The reasons:

| Reason | Meaning |
| --- | --- |
| `case <file>: expected exit <n> and output "<text>", got exit <n> and output "<text>"` | The command printed another text or exited with another status. The text is escaped: a newline is `\n`, and a backslash is doubled. `got no exit code` says that a signal ended the command. ` and error output "<text>"` at the end says that it wrote to standard error. |
| `no refusal case for <pointer> (<item>) in exchange <X>` | An item that the schema of exchange A or C requires has no case in `refused/` in which it is removed. The item is derived from the schema as `checks/d2` derives it (`crates/aealp-checks/src/required.rs`, one function for both checks). A case that only empties the item does not count. Neither does a case in `changed/`, or a case whose file is not its base with the item removed, whatever its expect file claims. `(<item>)` is the name that the lists give the pointer, if any. |
| `no refusal case at the second entry for <pointer> (<item>) in exchange <X>` | A required item that stands inside a list entry has no case in `refused/` in which it is removed at the second entry. `<pointer>` has `1` for the index, as in `/requirements/1/text`. As for the line above, a case counts when its file is its base with that item removed. |
| `no refusal case at the third entry of <list> (<item>) in exchange <X>` | A list that holds a required item, written as the schema derives it (`/requirements`), has no case in `refused/` in which a required item of its third entry is removed. One item of the entry is enough. |
| `exchange <X> has no accepted cases (<directory>)`, `exchange <X> has no refused cases (<directory>)` | A directory has no case. |
| `refused case <file> has no expect file <file>`, `changed case <file> has no expect file <file>`, `expect file <file> has no refused case`, `expect file <file> has no changed case` | A case and its expect file do not pair. |
| `refused case <file> does not hold with <expect file>: <why>` | The base is not an accepted example of the exchange, the base does not have the pointer, the case has a pointer that its expect file says is removed or lacks one that it says is emptied, the item cannot be put back into the case, or the case is not its base with that one item removed or emptied. The case is run and compared as any case, and it counts as a refusal case of no item. |
| `changed case <file> does not hold with <expect file>: <why>` | The expect file is not valid, its base is not an accepted example of the exchange, or the case is not its base with the one item that the expect file names replaced or added. |
| `expect file <file> is not valid: <why>` | A `refused/` expect file has fields other than those described in [Refused examples](#refused-examples). |
| `expect file <file> is not valid JSON: ...`, `accepted case <file> is not valid JSON: ...`, `refused case <file> ...`, `changed case <file> ...` | A file is not JSON. |
| `unexpected entry <path>` | An entry of `accepted/`, `refused/` or `changed/` that [the rules above](#what-each-directory-may-hold) do not allow, or an entry of `examples/` or of the directory of A or C that is not a directory of an allowed name. |

### Unmeasured

- `cannot read <path>: no such directory` for `schemas` or `examples`, and `cannot read <path>: <error>` for a directory, a case or an expect file that cannot be read.
- `cannot build the checker: <why>`, when `cargo build` fails or names no executable. `cannot run the checker <path>: <error>`, when the file does not exist or cannot be started. The reason is printed once, and no case is run. The program builds the `Cargo.toml` that is in the current directory (`cargo build --manifest-path Cargo.toml`). A directory without one gives `cannot build the checker: cargo build exited 101`, also when the directory lies inside another clone.
- `cannot derive the required items of exchange <X> from its schema: <why>`, and the lines about a schema keyword that carries `required` and is not followed. These are the lines of `checks/d2`, with the letter of the exchange whose schema file `checks/d3` was reading.
- `refusal-case coverage of the required items of exchange <X>, because an expect file cannot be read`. `checks/d3` cannot tell which items that exchange has a case for, so it prints no `no refusal case` line for it.
- Bad arguments, or a current directory that cannot be read.

Every name and text that a line holds is escaped as [Escaped text](#escaped-text) says. A name that holds a newline and `D3 passes:` is written on one line that begins `D3 fails:` or `unmeasured:`, when its file causes a failure or an unmeasured line, as a file in `accepted/` that is not JSON does. A valid case with such a name appears nowhere in the output. The program sets no time limit on the command.

### What it does not check

- **How the agent did the work.** A record is the only input, and nothing observes behaviour.
- **A report against the limits statement of its task.** `checks/d3` checks that a task states what the recipient may change, as the item `A4 delegated scope: what the recipient may change`. Nothing compares a report with that statement.
- **Handoff by reference.** The schema of C takes the Policy Package inline, and `checks/d3` reads records of that schema.
- **Exchange B and the acknowledgement.** `checks/d3` reads no case of either. `checks/d4` reads the reports, `checks/d2` reads the accepted and refused examples of the acknowledgement, and `checks/d5` reads all its cases.
- **The schemas of A and C against the lists in `checks/`.** `checks/d2` makes that check. `checks/d3` derives what is required from the schemas that it reads.
- **That the command was built from the schemas that it reads.** Without `--bin`, the program builds the command from the `Cargo.toml` of the current directory, and the launcher starts it in the repository root. So the schemas, the cases and the command are those of one clone. With a `--root` that names another corpus, with or without `--bin`, they are not, and `checks/d3` does not tell. Without `--bin` it checks the other corpus with the command of the clone that holds the current directory.
- **Cases that the corpus does not hold.** `checks/d3` compares the cases of the corpus. A command that prints the right line for each of them and a wrong line for another record is not found.
- **What the expect files of the refused cases say, beyond what `checks/d3` compares.** `checks/d3` checks each refused case against its base: the base is an accepted example, the pointer is in the base, and the case is the base with that one item removed or emptied and nothing else changed. It reads the coverage of the required items from the case files. So a case copied from another case under an expect file that claims another pointer is no coverage. From an expect file it takes the base, the pointer, the change and the `item`. It compares the `item` with what the command prints. For an emptied item it takes the ` (empty)` from the type of the value in the case. It does not check that an emptied value is empty: it compares the line that the command prints with the expected line. `checks/d2` checks that the value is empty.
- **Entries of a list beyond what the corpus holds.** `checks/d3` asks for a refusal case at the second entry of each required item inside a list entry, and for one at the third entry of each list that holds one. The corpus has no case at the second entry for a constraint on a value that is present, such as a blank text. It has one such case past the first entry: `examples/exchange-c/changed/origin-not-an-object.json`. It has one case at the third entry for each of `requirements` and `expected_evidence`, at `requirement_id` and at `description`. A command passes `checks/d3` if it reads the first three entries only and ignores the rest, reads another item of the third entry as optional, ignores a constraint on a value at a later entry, or ignores an item at the fourth entry or later.
- **The keyword `maxItems`, and a property named `0`.** `checks/d3` does not read `maxItems`. For a list that a schema limits to fewer than three entries, it asks for a refusal case at the third entry that no record can hold. It reads a property named `0` of an object as the index of a list entry, because the required items of the schema write `0` for an index. It then asks for a case at an entry that does not exist. A corpus of such a schema fails `checks/d3` for those cases. The schemas of this repository have neither.
- **Records with more than one violation.** The command prints one line for each violation, in the order of the pointers, and `checks/d3` compares cases that print one line. The corpus has no record with more than one violation: a handoff whose `lineage` is `{}` is one line, for the lineage. `cargo test` checks the order of several lines: `every_refused_item_has_a_line_of_its_own_in_the_order_of_the_pointers` in `crates/aealp-check/tests/cli.rs`.
- **The error branches of the command.** `checks/d3` runs each case with `--exchange` and a file, and reads the verdict. It does not run the branches that print `error:` on standard error and exit 2: a file that does not exist, a file that is not JSON, a file without `--exchange`, `--exchange` without a value, an unknown exchange, `--exchange` without a file, an unknown option and a second file. `cargo test` runs them in `crates/aealp-check/tests/cli.rs`.
- **That the constraint list is true.** The program `pins` and `cargo test` check it. [checker.md](checker.md#value-constraints) describes it.

## The command line over reports

```
./checks/d4
```

`checks/d4` runs the command line of the checker, `aealp-check`, on every case of exchange B (reports), as `--exchange b`. It compares what the command prints and its exit status with what the case expects. It does for reports what `checks/d3` does for tasks and handoffs. It runs the program and does not call the library, so it checks the printed verdict. It reads the cases with the code of `checks/d3` (`crates/aealp-checks/src/d3.rs`).

It takes `--root <dir>` and `--bin <file>`, as `checks/d3` does, and starts the checker of the clone that holds it.

### The cases

Each case is a report, an expected exit status and the lines that the command must print, and nothing else on either stream. The forms are those of `checks/d3`.

- `examples/exchange-b/accepted/<name>.json` expects `accepted` and exit 0.
- `examples/exchange-b/refused/<name>.json` expects `refused: missing <item>` and exit 1, with ` (empty)` for an emptied string or list, as for `checks/d3`. `checks/d2` reads these cases too. `checks/d4` holds the case file to its expect file as `checks/d3` does: the base is an accepted example that has the pointer, and the case is the base with that one item removed or emptied and nothing else changed.
- `examples/exchange-b/changed/<name>.json` is read by `checks/d4` and by `checks/d5`, which counts it. It expects the line that its expect file says.

The cases are the examples of `checks/d2` for B and the changed cases besides. `checks/d4` reads no case of exchange A or C.

### The bare-followed pair

The bare-followed report is refused. `checks/d4` checks the pair on its own, apart from the comparison of the cases, so that an expect file that says the wrong line for it is not enough.

- The report is `changed/followed-instead-of-statuses.json`. It is `accepted/report-detailed.json`, the complete per-requirement report, with its `requirement_statuses` replaced by `followed: true` and nothing else changed.
- The command must print `refused: missing <item>` for it, where `<item>` is the name that the lists give `/requirement_statuses`: `B5 status for each requirement`. The name does not come from the expect file.

A pass is printed only when the pair was run and held.

### What passes

```
D4 passes: reports <n> cases (<a> accepted, <r> refused), every required item of B has a refusal case, bare followed refused, 0 mismatches
```

A case counts as accepted when it expects `accepted` and as refused when it expects a refusal, whichever directory holds it. The program prints the line only when no failure was observed, nothing was unmeasured and the pair was run.

### Failures

Each failure is one line `D4 fails: <reason>`. The reasons are those of `checks/d3`, with exchange B, and these:

| Reason | Meaning |
| --- | --- |
| `case <file>: expected exit <n> and output "<text>", got exit <n> and output "<text>"` | As for `checks/d3`. |
| `no refusal case for <pointer> (<item>) in exchange B` | An item that the schema requires has no case in `refused/` in which it is removed. The item is derived from the schema as `checks/d2` derives it (`required_pointers` in `crates/aealp-checks/src/required.rs`). |
| `no refusal case at the second entry for <pointer> (<item>) in exchange B`, `no refusal case at the third entry of <list> (<item>) in exchange B` | The lines of `checks/d3` for the later entries of a list, here for `input_artifacts`, `output_artifacts` and `requirement_statuses`, read from `refused/`. |
| `exchange B has no accepted cases (<directory>)`, `exchange B has no refused cases (<directory>)` | A directory has no case. |
| `refused case <file> has no expect file <file>`, `changed case <file> has no expect file <file>`, `expect file <file> has no refused case`, `expect file <file> has no changed case`, `refused case <file> does not hold with <expect file>: <why>`, `changed case <file> does not hold with <expect file>: <why>`, `expect file <file> is not valid: <why>`, `expect file <file> is not valid JSON: ...`, `accepted case <file> is not valid JSON: ...` | As for `checks/d3`. |
| `unexpected entry <path>` | An entry of `accepted/`, `refused/` or `changed/` that the rules above do not allow, or an entry of `examples/` or of `examples/exchange-b/` that is not a directory of an allowed name. |
| `the bare-followed pair needs <file>, which is not a changed case`, `the bare-followed pair needs <file>, which is not an accepted case` | A file of the pair is in the wrong directory. |
| `the bare-followed pair: <file> is not <file> with its requirement statuses replaced by followed true` | The changed report differs from `report-detailed.json` in more than that. |
| `the bare-followed pair: <file> has no requirement statuses to replace` | |
| `the bare-followed pair: <file>: expected exit <n> and output "<text>", got exit <n> and output "<text>"` | The command did not refuse the report as it must. |

### Unmeasured

The causes are those of `checks/d3`, and one more: `the bare-followed pair was not run`. The program prints it when nothing failed, nothing else was unmeasured, and the pair still did not run.

Every name and text that a line holds is escaped as `checks/d3` escapes it.

### What it does not check

- **How the agent did the work.** A report is the only input, and nothing observes behaviour.
- **A report against the requirements of its task.** `requirement_statuses` names requirements by an identifier, and nothing compares the identifiers with the task.
- **Tasks, handoffs and acknowledgements.** `checks/d3` reads the tasks and the handoffs, and `checks/d5` reads the acknowledgements.
- **The schema of B against the lists in `checks/`.** `checks/d2` makes that check. `checks/d4` does not read the lists.
- **That the command was built from the schemas that it reads.** Without `--bin`, the program builds the command from the `Cargo.toml` of the current directory, so the schemas, the cases and the command are those of one clone. With a `--root` that names another corpus, with or without `--bin`, they are not, and `checks/d4` does not tell.
- **Cases that the corpus does not hold.** `checks/d4` compares the cases of the corpus. A command that prints the right line for each of them and a wrong one for another report is not found. It does not fix the number of cases either: a deleted case of `changed/` leaves `checks/d4` passing with a lower count. `pins` and `cargo test` fail when a class loses the case that pins it.
- **What the expect files say, beyond what `checks/d4` compares.** For a refused case it compares the base, the pointer and the change, checked against the case file, and the `item`. For a changed case it compares the verdict, the `item` and the `reason`. It does not check that an emptied value is empty.
- **Entries of a list beyond what the corpus holds.** `checks/d4` asks for a refusal case at the second entry of each required item inside an entry of `input_artifacts`, `output_artifacts` and `requirement_statuses`. It asks for one at the third entry of each of the three lists: `artifact_id` for the two lists of artifacts and `requirement_id` for the statuses. The corpus has no case past the first entry for a constraint on a value that is present, such as a blank `basis`. A command passes `checks/d4` if it reads the first three entries only and ignores the rest, reads another item of a third entry as optional, ignores a constraint on a value at a later entry, or ignores an item at the fourth entry or later.
- **Records with more than one violation.** The corpus has none. A report whose statuses lack their assigner and basis prints one line for each status and each field, in the order of the pointers. `cargo test` runs it (`crates/aealp-check/tests/cli.rs`).
- **The error branches of the command.** `checks/d4` runs each case with `--exchange b` and a file, and reads the verdict. `cargo test` runs the branches in `crates/aealp-check/tests/cli.rs`.
- **That the constraint list is true.** The program `pins` and `cargo test` check it.

## The second program over every case

```
./checks/d5
```

`checks/d5` runs a second program on every case of the corpus and compares its verdicts with the checker's. The crate of the second program is `crates/aealp-second-check` by default. Its binary `aealp-second-check` has the command line of the first, `--exchange a|b|c|ack <file>`, and prints the same lines and exits with the same statuses.

`checks/d5` builds both programs and starts both on each case that `checks/d3` and `checks/d4` read, and on each case of the acknowledgement. It compares what each prints and its exit status with what the case expects and with what the other did. It also reads the files of the second crate, and the manifest and files of the first crate toward it, to find out whether the two crates stand apart.

The second program writes its `error:` message on one line. Each control character of the message, and U+2028 and U+2029, is written out as [Escaped text](#escaped-text) says (`\n`, `\r`, `\xNN`, `\u{2028}` and `\u{2029}`), with a backslash left as it is. So an option, an exchange or a file name from the command line cannot start a line of its own.

### Options

- `--root <dir>` names the repository to read. The default is the current directory.
- `--bin <file>` names the first program. Without it, the program builds `aealp-check` with `cargo build` in the current directory, as `checks/d3` does, and starts the executable that cargo names.
- `--second <dir>` names the directory of the second crate. The default is `crates/aealp-second-check`. A relative path is read from the root.
- `--second-bin <file>` names the second program. The program starts it as it is, with no build. The four static checks below are made all the same.

Without `--second-bin`, the program builds the second crate with `cargo build --manifest-path <dir>/Cargo.toml` in that directory. It starts the executable of the binary that has the name of the package, as cargo names it. It builds the second program first and the first program after it. It builds neither when the Rust check below says the second crate is not Rust. It builds the first only when it has a second program to compare it with. So a launcher starts the programs of the clone that holds it.

The second crate is outside the workspace:

- The root manifest lists the three other crates as members and excludes `crates/aealp-second-check`.
- The manifest of the second crate holds an empty `[workspace]` table of its own. It gives the package fields that the other crates take from the workspace (`version`, `edition`, `rust-version`, `license` and `publish`) as values.
- The second crate has a `Cargo.lock` of its own. It holds the versions of the root `Cargo.lock` for the packages that both use. `crates/aealp-checks/tests/second_crate.rs` compares the two files. It fails when the second holds a version of a shared package that the root does not.

Cargo loads the clone, and the program `d5` starts, whatever the directory of the second crate holds. Each of these gives the line `D5 fails: ...` of the static checks below and exit status 1. None gives `unmeasured: cargo exited 101` and exit status 2:

- the directory is gone;
- the `Cargo.toml` is missing or is not TOML;
- the package has the name of the first package.

`checks/d5` builds the second crate whenever the Rust check holds. So two of these cases print a line `unmeasured: cannot build the second program: ...` after the failure, and the exit status is 1 all the same:

- A package that has the name of the first package and a binary of another name (`cargo build named no executable for aealp-check`).
- A directory that is a symbolic link to the first crate. It prints two lines `D5 fails: ...` and then `unmeasured: cannot build the second program: cargo build exited 101: ` and what cargo printed. What cargo prints there depends on the directories above the clone, and this section does not state it.

The second crate is a workspace of its own. So cargo builds it into `target/` in its own directory unless `CARGO_TARGET_DIR` is set. `cargo test` runs these cases through the launcher and through the program.

### The four static checks

`checks/d5` makes four checks on the files of the second crate, before it builds any program. The check Separate crate reads the first crate toward the second as well. Each is yes or no. The first no of a check is one line `D5 fails: <reason>` that names the file and, where the file has one, the line and the key. A check that holds is yes. The pass line says yes for all four.

**Rust.** The second directory has a `Cargo.toml` with a `[package]` that has a name, and at least one `.rs` file under it that is not in the directory `target` directly under it.

The files are the ones that the walk of the second directory finds. The walk does not follow a symbolic link to a directory. So a file that a target of the manifest names outside the directory is no Rust under it, whether its path is spelled with `..` segments or through a link.

**Separate crate.** All of these hold:

- The name of its package is not the name of the first package or of the package of the repository checks (`aealp-check` and `aealp-checks`, read from `crates/aealp-check/Cargo.toml` and `crates/aealp-checks/Cargo.toml`).
- Its manifest is not the first's.
- Neither the second directory nor the first crate's directory is inside the other.

Two names are the same when they differ only in the case of a letter or in a hyphen where the other has an underscore.

The first crate is read toward the second as well, so that the two programs are not the source of one crate. All of these hold for the first crate:

- No path of its manifest lies inside the second directory, with `..` segments and symbolic links resolved. The paths are the `path` of `[lib]` and of each `[[bin]]`, `[[test]]`, `[[bench]]` and `[[example]]`, `build` of `[package]`, and the `path` of every dependency, in every table that Manifest independent lists. A dependency with `workspace = true` is read through the entry of the workspace.
- No symbolic link under the first crate's directory leads into the second directory.
- No `.rs` file of the first crate holds an `include!`, `include_str!`, `include_bytes!` or `path` attribute with a string that lies inside the second directory. The strings of a macro are joined as No source reference says, and the joined string is read the same way.

The first crate is not read for words, since its text may mention the second.

**Manifest independent.** No dependency of the second manifest is the first package or the package of the repository checks, and none is a crate outside the second directory.

A dependency is the first package or the checks package by its key, by a `package = "..."` rename, or by a `path` that lies inside the directory of either package, with `..` segments and symbolic links resolved.

A dependency with a `path` that, resolved, lies outside the second directory is a crate that is not part of the second program. It fails the check whatever the crate there depends on. A helper crate beside the second one that depends on the first would otherwise carry the first into the second. A path that goes out of the second directory and comes back in is inside. A symbolic link under the second directory that leads out is outside.

The second manifest is not the only one that is read. Every file named `Cargo.toml` under the second directory is read the same way: its own first, and the others in the order of their paths. The paths of each are resolved from its own directory. The name is `Cargo.toml` as written, and a symbolic link to a directory is not followed.

Every table that can hold a dependency is read:

- `dependencies`, `dev-dependencies` and `build-dependencies`, and the spellings `dev_dependencies` and `build_dependencies`;
- the same three under `target.<cfg>`;
- `workspace.dependencies`;
- every table `patch.<source>`;
- `replace`, whose keys are package specifications such as `aealp-check:0.1.0`.

A dependency with `workspace = true` is the entry of the same key in `[workspace.dependencies]` of the manifest of the workspace. That entry is read as a dependency is, with its `path` taken from the directory of the workspace manifest. The workspace manifest is the directory that `workspace` of the package names, or the first `Cargo.toml` with a `[workspace]` in the directories above the manifest, up to the root. When the second directory is not below the root, the search goes up to the root of the file system. The workspace manifest is read only when the manifest has such a dependency and no `[workspace]` of its own.

The manifest is read with a TOML parser (the `toml` crate). A dotted key, a quoted key, an inline table, a table with its own header and an array over several lines are read as cargo reads them.

**No source reference.** All of these hold:

- No `.rs` file under the second directory names `aealp_check`, `aealp_checks`, `aealp-check` or `aealp-checks` as a whole word, whatever the case of its letters. The files are `src`, `tests`, `benches`, `examples`, `build.rs` and any other. The files in the directory `target` directly under the second directory are not read, because it holds the build output of the second crate. The name counts in code, in a comment or in a string. A whole word is one that has no letter, digit or underscore on either side.
- No file holds an `include!`, `include_str!` or `include_bytes!`, or a `path` attribute, with a string literal that lies inside the directory of either package when it is resolved against the directory of the file. The directory of the file is the base of a `path` attribute wherever it stands in the file.
- For a macro the string is also resolved against the second directory, which is the directory of the second manifest. That is where `concat!(env!("CARGO_MANIFEST_DIR"), "/...")` starts in the files of the second crate itself. The files of a crate that has a manifest of its own below the second directory are resolved against the second directory too, and not against the directory of that manifest, which is what cargo gives them.
- For a macro the string literals of its arguments are also joined in order, with the literal that is the argument of `env!(` left out. The joined string is resolved in the same two ways. `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../aealp-", "check/src/lib.rs"))` reaches the first crate by `/../aealp-check/src/lib.rs`, which none of its literals does alone.
- No symbolic link under the second directory leads into either package.
- The files that a manifest under the second directory names are checked too: the `path` of `[lib]` and of each `[[bin]]`, `[[test]]`, `[[bench]]` and `[[example]]`, and `build` of `[package]`, each resolved from the directory of the manifest that names it. None lies inside the directory of either package, with `..` segments and symbolic links resolved. A `.rs` file among them that lies outside the second directory is read, after the files of the tree, as that one file, for words, includes and `path` attributes. The files that it declares with `mod` are not read.

A path into `schemas/`, `examples/` or the data files of `checks/` is allowed.

### Failing forms of the static checks

The start of each line after `D5 fails: `:

- `the second crate is missing: <dir> does not exist` and `the second crate is missing: <dir> is not a directory`. The other checks are not made then. A second directory that cannot be looked at, such as one below a directory that cannot be searched, is neither of the two. It is unmeasured: `cannot read <dir>: <error>`.
- Rust: `the second program is not Rust: <dir> has no Cargo.toml`, `the second program is not Rust: <file> is not valid TOML: <message> (line <n>)`, `the second program is not Rust: <file> has no [package]`, `the second program is not Rust: <file> has no [package] name` and `the second program is not Rust: no .rs file under <dir>`.
- Separate crate:
  - `the second program is not a separate crate: <file> is the manifest of the first crate`
  - `the second program is not a separate crate: <file>:<line>: the package name <name> is the name of the package <package> of this repository`
  - `the second program is not a separate crate: <dir> is inside the first crate <dir>`
  - `the second program is not a separate crate: the first crate <dir> is inside <dir>`

  The first crate toward the second:
  - `the second program is not a separate crate: <first manifest>:<line>: <key> "<text>" is inside the second crate <second dir>`, where `<key>` is `[lib] path`, `[[bin]] path`, `[[test]] path`, `[[bench]] path`, `[[example]] path`, `[package] build` or, for a dependency, `[<table>] key <name> path`. A dependency with `workspace = true` is named with `takes the entry of the workspace`, as under Manifest independent below.
  - `the second program is not a separate crate: <link> is a symbolic link into the second crate <second dir>`
  - `the second program is not a separate crate: <file>:<line>: <form> of "<string>" reaches the second crate <second dir>`, with `<form>` as under No source reference, and the joined string for a macro that joins.
- Manifest independent:
  - `the second manifest depends on the first crate: <file>:<line>: [<table>] key <key> names the package <package>`
  - `... key <key> renames the package <package> (package = "<text>")`
  - `... key <key> has the path "<text>", which is inside the package <package>`
  - `the second manifest depends on a crate outside its own directory: <file>:<line>: [<table>] key <key> has the path "<text>", which is outside <second dir>`

  The table is written as a header is, such as `dev-dependencies`, `target.'cfg(unix)'.dependencies` or `patch.crates-io`. A dependency with `workspace = true` is named as `... <file>:<line>: [<table>] key <key> takes the entry of the workspace: <manifest>:<line>: [workspace.dependencies] key <key> ...`, with one of the first three tails above for the entry. Of the dependencies that the check finds, the one that stands first in the file is named, in the first manifest that has one. `<file>` is the manifest that holds the dependency, which can be a `Cargo.toml` below the second directory.

  A dependency whose path lies outside the second directory is named with the line about a crate outside its own directory. For an entry of the workspace that line is written with `takes the entry of the workspace` too. A dependency that is the first package or the checks package by its key, its rename or a path inside either is named as the first crate and not as outside, whatever its path.
- No source reference:
  - `the second program refers to the source of the first crate: <file>:<line>: names <word>`
  - `... <file>:<line>: <form> of "<string>" reaches the package <package>`, where `<form>` is `include!`, `include_str!`, `include_bytes!` or `#[path]`
  - `... <file> is a symbolic link into the package <package>`
  - `... <manifest>:<line>: <key> "<text>" is inside the package <package>`, where `<key>` is `[lib] path`, `[[bin]] path`, `[[test]] path`, `[[bench]] path`, `[[example]] path` or `[package] build`, and `<manifest>` is a `Cargo.toml` under the second directory

  For a macro that joins its strings, `<string>` is the joined string, such as `include_str! of "/../aealp-check/src/lib.rs" reaches the package aealp-check`. The check names the first reference in the first file that holds one, and it names an include rather than a word inside its own string. It looks at the symbolic links of the tree first, then reads the `.rs` files of the tree, then the `.rs` files that the manifest names outside the second directory, and the keys of the manifest last. So a reference in a file is named before a key of the manifest that reaches the same package. `<word>` is written in lower case, as the scan compares it: `// AEALP-CHECK` is named `names aealp-check`.

A file that cannot be read is unmeasured (`cannot read <file>: <error>`). So is a manifest of the first crate or of the checks crate that cannot be read or has no package name. More cases:

- A `Cargo.toml` below the second directory, other than the second crate's own, that is not valid TOML (`<file> is not valid TOML: <message> (line <n>)`) or not valid UTF-8 (`cannot read <file>: stream did not contain valid UTF-8`) is unmeasured. The exit status is 2 when nothing else failed.
- The second crate's own manifest that is not valid TOML is the failure `the second program is not Rust: <file> is not valid TOML: <message> (line <n>)`, and the exit status is 1. One that is not valid UTF-8 is unmeasured, as every file that cannot be read is.
- `the second program is not Rust: no .rs file under <dir>` is printed only when the walk of the second directory could look at everything under it.
- Each of these is `cannot read <path>: <error>`: a directory that the walk cannot list, an entry of a directory that can be listed and not searched (mode 444), and a symbolic link that the walk cannot follow for a reason other than that the file it names is not there. A link through a file that is not a directory and a link to itself are links of that kind. A link to a file that is not there is not one. The walk is then incomplete, `checks/d5` does not say that no `.rs` file is there, and the exit status is 2 when nothing else failed.
- A file outside the second directory that a manifest names, and that `checks/d5` cannot look at, is `cannot read <file>: <error>` too. An example is a file in a directory that cannot be searched. It is said once for however many targets name it. It does not make the walk incomplete, so a failure that `checks/d5` observed in the same run, `no .rs file under <dir>` included, is still printed.
- A path of a manifest that names a file that is not there, that runs through a file that is not a directory, or that is not a regular file, such as a directory, is not read and is not unmeasured.

### The cases

The cases are those of `checks/d3` and `checks/d4`, read with the same code: tasks and handoffs (exchanges A and C), and reports (exchange B). They are also the cases of the acknowledgement, which `examples/exchange-ack/` holds and which no other launcher starts the command line on. They are read with the same code as the others: the accepted examples, the refused examples with their expect files and the changed cases. The expectation of a case, that is the exit status and the lines that the expect file and the directory of the case say, is the oracle. The first program is not. `checks/d5` compares the second program with the expectation, and the two programs with each other.

Each program is started as `--exchange a|b|c|ack <file>` on each case. A case fails when:

- the second program does not print the lines of the expectation, in full, and exit with the expected status and write nothing to standard error; or
- what the two programs did differs in the exit status, the standard output or the standard error.

The line of a failing case names the case and says what was expected and what each program did:

```
D5 fails: case <file>: expected exit <n> and output "<text>", the first program got exit <n> and output "<text>", the second program got exit <n> and output "<text>"
```

`and error output "<text>"` follows a program's output when it wrote to standard error. `no exit code` replaces `exit <n>` when a signal ended it. The text is escaped as `checks/d3` writes it.

### What passes

```
D5 passes: <n> cases (tasks <t>, handoffs <h>, reports <r>, acknowledgements <k>), 0 differences, Rust yes, separate crate yes, manifest independent yes, no source reference yes
```

The counts are those of `checks/d3` (tasks, handoffs) and `checks/d4` (reports), and the cases of the acknowledgement counted in the same way. `<n>` is their sum. The program prints the line only when no failure was observed and nothing was unmeasured.

### Failures

Each failure is one line `D5 fails: <reason>`. They are:

- the lines of the static checks;
- the lines of the cases above;
- the failures of `checks/d3` and `checks/d4` about the corpus itself: `no refusal case for <pointer> (<item>) in exchange <X>`, the two lines for the later entries of a list, `unexpected entry <path>` and the rest. They are printed for the acknowledgement as well, with `ACK` for `<X>`.

`checks/d5` does not print the failures of the bare-followed pair, because it does not run the pair.

### Unmeasured

The causes are those of `checks/d3`, and these:

- `cannot build the second program: <why>`, when `cargo build` for the second crate fails or names no executable for the package. `cannot build the checker: <why>` for the first program.
- `cannot run the second program <path>: <error>` and `cannot run the checker <path>: <error>`, when a program does not exist or cannot be started. The reason is printed once, and no further case is run.
- `cannot read <file>: <error>` for a file of the second crate, for a `.rs` file and a directory of the first crate (`crates/aealp-check`), which `checks/d5` reads toward the second, for the manifests below `crates/aealp-check` and `crates/aealp-checks`, and for a manifest of a workspace that the second manifest takes a dependency from.
- `<file> is not valid TOML: <message> (line <n>)` and `<file> has no [package] name` for the manifests below `crates/aealp-check` and `crates/aealp-checks`. `<file> is not valid TOML: ...` for the manifest of a workspace that the second manifest takes a dependency from, and for a `Cargo.toml` below the second directory other than its own. The own manifest that is not TOML is the failure `the second program is not Rust`.
- Bad arguments: `unknown argument ...`, `--root needs a directory`, `--bin needs a file`, `--second needs a directory`, `--second-bin needs a file` and `an argument is not valid UTF-8`.

Every name and text that a line holds is escaped as `checks/d3` escapes it.

### What it does not check

- **That the second builder never read the source of the first.** The static checks show that the files of the second crate do not refer to the first crate. They do not show how the second crate was written. A copy of the first crate's code under other names passes them. So does a second program that starts the first program through a path that its source builds at run time, and a program given with `--second-bin` that is a script that starts the first program. The second program that `checks/d5` accepts is one whose files carry no reference that the four checks find.
- **A manifest that cargo refuses.** `checks/d5` reads the keys that it knows, and skips a `path`, `build` or `workspace` that is not a string, a `workspace = false`, and an inherited dependency that the workspace does not hold. With a build, cargo refuses the manifest and the check is unmeasured. With `--second-bin` nothing is built, and `checks/d5` passes such a manifest when the four checks hold.
- **A reference that a check does not see.** This includes:
  - a path that a build script or the code puts together at run time, such as an environment variable that a build script sets and an include reads, or a program that opens a file by a path it builds;
  - a string that is escaped (`"aealp\x5fcheck"`);
  - a string that a macro other than `concat!` and `env!(` puts together;
  - a path that reaches the first crate through a symbolic link to a directory that is under the second directory (a link is checked, and not followed);
  - a dependency that cargo reads from another file than a `Cargo.toml`, such as `.cargo/config.toml`;
  - a file that is not a `.rs` file.

  Of the first crate toward the second the same is true. The crate of the repository checks is not read toward the second.
- **The build output of the second crate.** The directory `target` directly under the second directory is not read, because the second crate is built where it stands and a dependency's build script writes `.rs` files there. A `.rs` file in it that the source of the crate declares with `#[path]` or includes is not read either, though the string that names it is checked as any other. A directory named `target` anywhere else is read.
- **A crate below the second directory that reaches the first with the depth of its own directory.** `checks/d5` resolves the strings of an include macro against the second directory. Cargo gives a crate that has a manifest of its own below the second directory that directory as `CARGO_MANIFEST_DIR`. In `helper/src/lib.rs` of a package `helper/` under the second directory, `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../aealp-", "check/src/lib.rs"))` reaches the first crate and is not found. The string `/../aealp-check/src/lib.rs` in the same place is found, though cargo resolves it to a place below the second directory.
- **A file outside the second directory that a manifest names.** The `.rs` file that a `path` of `[lib]`, `[[bin]]`, `[[test]]`, `[[bench]]` or `[[example]]`, or `build`, of a manifest under the second directory names outside the second directory is read as that one file. The files that it declares with `mod x;` are not read, and the path itself is not refused. A `[[bin]] path` of `../aealp-helper/src/main.rs`, whose `mod inner;` is a file that names `aealp_check`, passes.
- **A `path` attribute inside an inline module.** `checks/d5` resolves a `#[path]` against the directory of the file. Rustc resolves one inside an inline module, `mod outer { #[path = "..."] mod x; }` in a `main.rs`, `lib.rs` or `mod.rs`, against the directory of the file with the name of the module added, `src/outer/` for `src/main.rs`. A `#[path]` there that reaches the first crate with the depth of that directory is not found. One with the depth of the directory of the file is found, though rustc resolves it elsewhere.
- **A manifest named `cargo.toml`.** `checks/d5` reads the files named `Cargo.toml` and no other spelling. A file system that does not tell the case of letters apart, such as the default one of macOS, gives cargo the manifest of a path dependency whose file is named `cargo.toml`. So cargo builds that dependency and `checks/d5` does not read its manifest.
- **A crate that the first crate depends on by path, outside both crates, whose own manifest depends on the second crate by path.** The manifests of crates outside the first crate and the second directory are not read, so `checks/d5` passes.
- **The lock file of the second crate.** The build of the second crate does not pass `--locked`. A `Cargo.lock` of the second crate that is missing or out of date is written by the build and not refused. The test of the repository with its own second crate fails when the build changes `crates/aealp-second-check/Cargo.lock` in the clone. No test covers the build of another second crate.
- **The manifest of the second crate that is a FIFO.** `checks/d5` opens it to read it, waits for a writer and does not end.
- **Cases that the corpus does not hold.** `checks/d5` runs the cases of the corpus. A second program that gives the right verdict for each of them and a wrong one for another record is not found. It does not fix the number of cases either: a deleted case of a class that has another case leaves `checks/d5` passing with a lower count, which the pass line shows. `pins` and `cargo test` fail when a class loses the case that pins it.
- **The bare-followed pair.** `checks/d4` holds `changed/followed-instead-of-statuses.json` to `accepted/report-detailed.json` and requires the first program to refuse it. `checks/d5` reads the report as a changed case and does not run the pair. With the case deleted, `checks/d5` passes with one case less in the count of the reports, as it does for any deleted case, and `checks/d4` fails.
- **The first program.** `checks/d3` and `checks/d4` compare it with the expectations, and `checks/d5` compares the second program with them. A first program that is wrong on a case fails `checks/d5` on that case too.
- **That the schemas and the lists of item names are right.** Both programs embed the same files of `schemas/` and `checks/`. So `checks/d5` shows that two programs read them alike and that they give the verdicts that the cases expect. A wrong schema that no case of the corpus meets is found by neither.
- **Where the two programs differ outside the corpus.** The second program follows the schemas that it embeds: a changed `pattern`, `minLength`, `enum`, `required` entry or `format` changes its verdicts as it changes the first's. The differences that are known:
  - The second compiles a `pattern` with the Rust `regex` crate, whose `\s`, `\S` and `\d` are Unicode classes. The first follows ECMA 262. So U+0085 and U+FEFF count as whitespace in one and not in the other, and a timestamp with digits outside 0 to 9 is refused by both with different words.
  - The `error:` lines and the `--help` text differ.
  - `--exchange` given twice, an upper-case exchange letter and `-h` are usage errors of the second program (exit 2). The first program uses the last exchange, accepts the upper-case letter, which for the acknowledgement is `ACK`, and prints its usage.
- **The error branches of either program.** `checks/d5` runs each case with `--exchange` and a file, and reads the verdict.
- **That the constraint list is true.** The program `pins` and `cargo test` check it.

## The installer

```
cargo run -q -p aealp-checks --bin d6-install
```

This program has no launcher. It runs four installer steps through `install.sh`, under an empty `HOME` and an empty `CLAUDE_CONFIG_DIR`. [installer.md](installer.md) describes the installer.

The program creates three temporary directories, for `HOME`, `CLAUDE_CONFIG_DIR` and `XDG_DATA_HOME`. It sets those three variables for the installer it starts, and removes the directories when it ends. It touches no real home. When the environment of the program does not set `CARGO_HOME` and `RUSTUP_HOME`, it sets them to directories below its real `HOME`. The `cargo` that `install.sh` starts then finds its toolchain under the empty `HOME`.

The root is the current directory, or the directory given with `--root`. After the line with the current time, the program prints one line for each step, and stops at the first step that fails. On the repository as it stands, it prints:

```
D6 install step 1 passes: the first run printed installed for both skill paths, each holds the 1 file of skill/aealp, and the list records both paths
D6 install step 2 passes: the second run printed unchanged for both skill paths, and the kind, mode, size, SHA-256 and modification time of every entry under both are as they were
D6 install step 3 passes: after an edit of SKILL.md in the Claude skill path the run printed updated for it and unchanged for the Cursor skill path, and the edited file has the source bytes again
D6 install step 4 passes: --uninstall printed removed for both skill paths, both are absent and the list file is gone, and the file placed beside each in its skills directory is still there
```

The steps pass when:

1. The first run prints `installed` for both paths, each path holds the files of `skill/aealp/` byte for byte, and the list records both paths.
2. The second run prints `unchanged` for both. The kind, mode, size, SHA-256 and modification time of every entry under both skill paths, and the bytes of the list, are as they were.
3. After the program appends to the first file of `skill/aealp/` in the Claude path, a run prints `updated` for that path and `unchanged` for the other. The edited file has the source bytes again, and the other path is as it was.
4. After the program places a file beside each skill path in its `skills` directory, `--uninstall` prints `removed` for both. Both skill paths are absent, the list is gone, and the two files stand as they were.

A step that does not hold prints `D6 install step <n> fails: <reason>`.

| Exit status | Meaning |
| --- | --- |
| 0 | All four steps pass. |
| 1 | A step fails. |
| 2 | The program prints `unmeasured: <reason>` because it cannot make the check. The causes are that `install.sh` or `skill/aealp/` cannot be read, `install.sh` cannot be started, a temporary directory cannot be made or has a newline in its name, or the arguments are bad. |

Every file name, and any control character in what the installer printed, is written out in the line as [Escaped text](#escaped-text) says.
