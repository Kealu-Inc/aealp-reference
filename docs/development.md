# Development

This document covers how to build and test the workspace, the lint table, which Rust version it needs and what the tests do.

For what the check programs of `crates/aealp-checks` do, including D7 and the lint gate, see [checks.md](checks.md), and for D6 see [trials.md](trials.md). For the checker, see [checker.md](checker.md). For the installer, see [installer.md](installer.md). The overview is in [README.md](../README.md).

## The workspace

All code is Rust, and the repository holds no shell script. The installer and the checks are programs that `cargo run` builds and starts from the repository root: `cargo run -q -p aealp-install --` for the installer, and `cargo run -q -p aealp-checks --bin d<n>` for a check. A program exits 0 when its condition holds, 1 when it does not, and 2 when it cannot measure. A program cannot report its own failed build, so a reader of a run reads any exit code other than 0 and 1 as 2: a failed build exits 101, and a `cargo` that the shell cannot find exits 127.

| Crate | Kind | What it is |
| --- | --- | --- |
| `crates/aealp-check` | Library and binary | The checker. |
| `crates/aealp-second-check` | Binary | A second checker that shares no code with the first and reads the same schemas. It is outside the workspace and has its own `Cargo.lock`. |
| `crates/aealp-install` | Library and binary | The installer of the skill. |
| `crates/aealp-checks` | Library and binaries | The code that the checks share, and one binary for each check (`d2`, `d3`, `d4`, `d5`, `d6`, `d6-install` and `d7`), one for `pins`, one for the lint gate (`lint`) and one for the agent sessions that keep their text (`d6-sessions`). |

The root manifest lists `crates/aealp-check`, `crates/aealp-checks` and `crates/aealp-install` as the members of the workspace, and excludes `crates/aealp-second-check`. The manifest of the second crate holds an empty `[workspace]` table of its own, and gives the package fields that the other crates take from the workspace (`version`, `edition`, `rust-version`, `license` and `publish`) as values. [checks.md](checks.md#the-second-program-over-every-case) says what `d5` does when the directory of the second crate is gone or broken.

## Build and test

```
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
cargo run -q -p aealp-checks --bin lint
```

The first command builds every crate of the workspace. The second runs every test. The third runs clippy and treats a warning as an error. The fourth checks the formatting and changes nothing. The fifth is the lint gate: it runs the formatting check, clippy and `cargo audit`, for the workspace and for the second crate, and exits 0 only when all six of its steps pass. It exits 1 when a step fails and 2 when a step cannot be measured, as when a step does not end within its bound. A `cargo-audit` that is not installed makes cargo exit with a code that is not 0, so that step fails and the run exits 1. [checks.md](checks.md#the-lint-gate) lists the steps and says what each exit status means. It needs `cargo-audit` on the `PATH`, and a network connection for the advisory database.

The second crate is outside the workspace, so the first four commands leave it out; the fifth reads it. `cargo test --workspace` runs its tests all the same, through `crates/aealp-checks/tests/second_crate.rs`. That test starts `cargo test --locked --offline --manifest-path crates/aealp-second-check/Cargo.toml` and requires:

- exit status 0;
- one result line for each of the four test targets of the crate, which are its binary and the three files under its `tests/`;
- at least one passed test in each target;
- a count of passed tests that is not below the number that the file states.

The other three commands are made for the second crate with the manifest path:

```
cargo build --locked --manifest-path crates/aealp-second-check/Cargo.toml
cargo clippy --all-targets --manifest-path crates/aealp-second-check/Cargo.toml -- -D warnings
cargo fmt --check --manifest-path crates/aealp-second-check/Cargo.toml
```

The lint gate runs the second and third of these for the second crate as well, and its clippy step adds `--locked`.

## Checks on pull requests

`.github/workflows/checks.yml` runs on each pull request, on an `ubuntu-24.04` runner, which is x86_64. It installs the toolchain that its `RUST_TOOLCHAIN` variable names, fetches the packages of both `Cargo.lock` files, installs `cargo-audit` at version 0.22.2 with `cargo install cargo-audit --locked --version 0.22.2`, runs the lint gate with `cargo run -q -p aealp-checks --bin lint`, and runs `cargo test --workspace --locked --no-fail-fast`. The lint gate fails the job on any step that fails or cannot be measured, and its output shows every finding of one run. The tests run with `--no-fail-fast`, so that one run shows every test file that fails and not only the first, because a job took between 38 and 54 minutes in the five green jobs that ran without the lint gate, of which `tests/d5.rs` took between 24 and 36 minutes. The gate adds the install of `cargo-audit` and the audit to that time: the first green job with it took 56 minutes 58 seconds, of which the tests took 49 minutes 16 seconds, the install of `cargo-audit` 5 minutes 53 seconds and the lint gate 92 seconds. The audit runs in every pull request. The version of `cargo-audit` is pinned and the advisory database is not, so a new advisory for a crate in either `Cargo.lock` fails the job on a day when no code changed, and the audit has no list of advisories to ignore. The job is cut at 90 minutes (`timeout-minutes`). A new push to the same pull request cancels the run that is still going (the `concurrency` group of the file).

Before those commands it prints the architecture and whether the CPU of the runner reports the `sha_ni` flag, so the log shows whether the tests of `crates/aealp-checks/src/sha256.rs` ran on a CPU with the SHA extensions. The packages of the second crate are fetched first because its tests run with `--offline`. The toolchain version is pinned, and a change of it is a pull request of its own. The second crate's own `cargo clippy` and `cargo fmt` (the second and third commands of the block for `crates/aealp-second-check` above) run in the lint gate, as its steps 2 and 4, and its tests run through `crates/aealp-checks`.

## The lint table

The lint levels of the workspace are one table in the root `Cargo.toml`, under `[workspace.lints.rust]` and `[workspace.lints.clippy]`. It forbids `unsafe_code`, turns on the `pedantic` group of clippy as warnings, and warns on `unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `arithmetic_side_effects` and `allow_attributes_without_reason`, which makes an `allow` or `expect` attribute without a `reason` a warning. The command `cargo clippy --workspace --all-targets -- -D warnings` in the section above makes each of those warnings an error, and so do the clippy steps of the lint gate (`cargo run -q -p aealp-checks --bin lint`), which also run over the second crate.

`crates/aealp-check`, `crates/aealp-checks` and `crates/aealp-install` take the table with `[lints]` and `workspace = true` in their manifests, and a new crate of the workspace adds the same two lines. The second crate is outside the workspace and cannot take the table, so its manifest holds a copy under `[lints.rust]` and `[lints.clippy]`. `crates/aealp-checks/tests/lint_table.rs` fails when a crate of the workspace lacks the two lines or holds another lint beside them, and when the copy of the second crate differs from the table in the tables that it holds, in an entry, in the order of the entries of `[lints.rust]` and `[lints.clippy]`, or in a lint that stands in a table of its own, such as `[lints.clippy.todo]`.

`clippy.toml` in the root lets a test function use `unwrap`, `expect`, `panic!` and indexing: it sets `allow-unwrap-in-tests`, `allow-expect-in-tests`, `allow-panic-in-tests` and `allow-indexing-slicing-in-tests` to `true`. The settings cover a test function and the helpers in a module under `#[cfg(test)]`, which is where the unit tests under `src/` keep theirs. A helper in a file under `tests/` stands under neither and is not covered. A test file whose own helpers use one of these lints carries an inner `#![expect(...)]` with a `reason`, and it lists the lints that its own code uses and no others. Each module of helpers in `crates/aealp-checks/tests/` (`common`, `build_support` and `second_stand_in`) carries an inner `#![expect(...)]` of its own for what it uses, so a test file that takes one of them lists nothing for it. The attribute is `expect` and not `allow`: clippy reports a list that names a lint which the file no longer triggers, so `cargo clippy --workspace --all-targets -- -D warnings` fails on a list that is too wide as well as on one that is too short, with one exception. The expectation of a file reaches the modules that it declares, so the list of a module is checked on the short side only for a lint that some file declaring the module does not list. `second_stand_in` is declared by `d5.rs`, which lists `clippy::unwrap_used`, so its list is checked on the wide side only.

The tests of `crates/aealp-checks` answer each of these warnings one way:

- A sum, a difference or a product of counts uses the saturating form (`saturating_add`, `saturating_sub`, `saturating_mul`). Where the type has none, as an `Instant` plus a `Duration` has none, the test uses `checked_add` with `unwrap`. The one function with `#[expect(clippy::arithmetic_side_effects)]` is `epoch_seconds` in `tests/d2_cli.rs`, whose result the tests compare with literal values. Clippy does not report a `.sum()` over an iterator, and it stays.
- A text built from lines or parts uses `flat_map` and `collect`, and not `fold` with `write!`.
- The extension of a file is read with `Path::extension`. A suffix that names a kind of file, as `.expect.json` does, is tested with `ends_with`.
- A poisoned lock is read with `std::sync::PoisonError::into_inner`, written with its path.

## Rust version

The workspace sets `rust-version` to 1.88 in `[workspace.package]` of `Cargo.toml`, and each crate of the workspace inherits it. The second crate declares 1.88 in its own manifest, and has its own `Cargo.lock`.

- 1.88 is the highest `rust-version` that a package of either `Cargo.lock` declares: `time` 0.3.55 declares 1.88, and `jsonschema` 0.61.2 declares 1.85. The code of this repository itself needs 1.82, for `Option::is_none_or`.
- A toolchain below 1.88 stops with the version message of cargo, and not with a compiler error.

The tests read the versions that the packages declare. None builds the workspace with a 1.88 toolchain.

`crates/aealp-checks/tests/rust_version.rs` fails when a crate, the second crate among them, does not declare the version, when a package of either `Cargo.lock` requires more, or when the version is higher than the highest that a package outside the workspace and the second crate declares.

## What the tests do

### The checker

`crates/aealp-check/tests` holds three files:

- `cli.rs` runs the command on tasks, handoffs and reports. It checks what the command prints on each stream and its exit status, including the branches that print `error:`.
- `validate.rs` tests the library on the examples under `examples/` and on records that it changes in memory.
- `lines.rs` checks exact lines and statuses where the other two read a prefix. These are the reason of a timestamp that fails the pattern and of one that fails the format, and the lines that no text of a record can forge.

### The second checker

`crates/aealp-second-check` has unit tests beside its source files and three files under `tests/`:

- `command_line.rs` tests the usage errors, `--help` and the files that cannot be judged. Every error must exit 2, print `error:` on standard error and print nothing on standard output.
- `corpus.rs` runs the built program over every case of the examples and compares what it prints and its exit status with what the case expects. Each exchange is one test, and a test lists every case that differs by name before it fails.
- `records.rs` tests records that are not what an exchange expects: values that are not objects, and objects with many faults at once.

`cargo test --workspace` does not run these tests itself, because the crate is outside the workspace. `crates/aealp-checks/tests/second_crate.rs` starts them, as the section "Build and test" says. It also compares the `Cargo.lock` of the second crate with the root `Cargo.lock`. The second holds the versions of the root for the packages that both use, and the test fails when it holds a version of a shared package that the root does not.

### The installer

`crates/aealp-install/tests/install.rs` starts the installer as a program in a scratch repository. Each test has a `HOME`, a `CLAUDE_CONFIG_DIR` and an `XDG_DATA_HOME` of its own, and no test touches a real home. A directory that a test expects to survive a removal is one the test creates.

The test that stops a run with a directory that the user cannot write is `the_list_is_written_before_the_first_target_so_that_a_run_that_stops_is_still_reached`. It prints `skipped` and passes when the user can write there, as root can.

### The checks

`crates/aealp-checks/tests` holds the tests of the check programs, of the lint gate and of the data files.

**Programs.** `d2.rs`, `d3.rs`, `d4.rs` and `d5.rs` run each program on the real repository and on scratch copies of it that are broken in one way each.

- The tests of `d3` and `d4` use stand-ins for the command line that print what a broken checker would.
- The tests of `d5` use scratch copies that hold a stand-in for the second program. The stand-in is a small Rust package of its own. It starts the checker and passes the output through. Each test changes the stand-in or its files in one way. All tests of `d5` use one stand-in: `crates/aealp-checks/tests/second_stand_in/mod.rs`.
- `d2_cli.rs` runs the program `d2` with each form of its arguments. `arguments.rs` checks that `d2`, `d3`, `d4`, `d5`, `d7`, `lint`, `pins` and `d6-install` print `unmeasured:` and exit 2 for an argument that is not valid UTF-8, and do not panic, and `lint.rs` checks the same for `lint` with a stand-in for `cargo` on the `PATH`, so that it also shows that no step runs. `arguments.rs` also fails when a program of `crates/aealp-checks/Cargo.toml` is in neither its list of programs nor its list of the programs it leaves out, which holds `d6` and `d6-sessions`, each with its reason. It reads the main files under `crates/aealp-checks/src/bin/` too, because the manifest has no `autobins = false` and cargo builds a file there that no `[[bin]]` table names, and fails when a file has no table or a table has no file, and when the crate has a `src/main.rs`, which cargo builds as one more program that no table names.
- `d6_trials.rs` runs the program `d6` with a stand-in for `claude`, a shell script that answers `auth status`, answers the prompt of the probe with a list of skills, and writes a task or none, so the tests of D6 never start `claude`. `d6_prompts.rs` checks that no prompt in `trials/prompts/` and none in `trials/sessions/` holds the name of a field or an item of the records.
- `d6_sessions.rs` runs the program `d6-sessions` with a stand-in for `claude`, a shell script that answers `auth status` and the probe, and then is the next of the 18 sessions: it writes a file, prints three lines of JSON and ends in the way that the test asks for, so the tests of the sessions never start `claude`. The tests cover the arguments and the `PATH` of each scenario, the files and modes that are kept, the manifests, each way in which a session does not complete, a hit of the scan in the stream, in a file and in a name, each pattern of the scan, the scan control, the names of `$HOME/.env`, the refusal of an `--out` that is inside the root or a git work tree, and that the records of the scenarios are accepted by the checker.
- `d6_install.rs` runs the installer check on this repository, through the real installer (`cargo run -q -p aealp-install --`), with a `HOME` that must be as it was afterwards. It also runs it on scratch repositories with a `PATH` that finds a stand-in for `cargo` first, a shell script that answers `run -q -p aealp-install --` and carries one fault each.
- `d7.rs` runs the program `d7` on scratch repositories whose `cargo` is a stand-in that starts stand-ins for `d3` to `d6`, shell scripts that print a line and exit with a status, so no test of D7 starts the real `cargo`, a real check or an agent session.
- `lint.rs` runs the program `lint` on scratch repositories, with a directory first in the `PATH` that holds a stand-in for `cargo`: a shell script that logs what it was started with and exits with the status a case needs. No test runs the real formatting check, clippy or audit, and none uses the network. The cases are a pass, a failed step with its output shown, every step running after a failure, a lock file that is out of date, a missing tool, a step ended by a signal, a step that outlasts its bound (set with `AEALP_LINT_BOUND_SECONDS`), and a bound or an argument that is not valid. The tests of the file run one at a time.

**Locks.** A test that runs the real `cargo` holds a lock.

- `crates/aealp-checks/tests/build_support/mod.rs` declares a lock. `cargo build` replaces the file of a program under `target/` each time it runs, so a test that starts a program while another test builds it can print `cannot run the checker`. Two test files take the module, and each is a binary that gets a lock of its own, which a test holds while it runs `cargo`: the test of the second crate (`second_crate.rs`, which runs `cargo test` for it) and the test of the skill (`skill.rs`, which builds the checker). The tests of the module, one that runs commands under the lock and one that builds the checker, run in both. The test that builds the checker holds the lock of its own binary, and holds it past its build, while it moves the built file aside, starts the copy of the checker and moves the file back.
- The tests of the programs `d3`, `d4` and `d5`, the test of the trials of `d6` (`d6_trials.rs`) and the test of its sessions (`d6_sessions.rs`) declare a lock of their own, one in each of those five files, so that no test of a file starts the checker while another test of the file builds it. A lock orders the tests of one file and not those of two files.
- A test that needs the checker as a file that a program is given takes a copy of it that no build replaces.
- The test of `d6_install.rs` that runs the real installer is the one test of its file that builds, and `d6_trials.rs` holds its lock while it runs the real installer. Two runs of the installer at once can end each other, because `cargo run` links its binary again at the start of a run.
- `locks.rs` reads the sources of the test files of `aealp-checks`, each `.rs` file directly under `crates/aealp-checks/tests/` and the `main.rs` of each folder there, and checks the locks above. It also reads every `.rs` file under the `tests/` folder of each other crate of `crates/`, module files such as `common/mod.rs` too, only for the words that start `cargo` other than the prefix `CARGO_BIN_EXE_`, which in another crate begins the path of a program of that crate, and fails `the_test_files_of_the_other_crates_start_no_cargo` when one holds such a word, or when the `tests/` folder of a crate holds no `.rs` file: a test of another crate that needs `cargo` moves to `crates/aealp-checks/tests/`, where the lists cover it. Both reads leave out a name that begins with a dot, as cargo takes no such file as a test, and a path that cannot be looked up stops the test with its path. A file of `aealp-checks` that starts `cargo`, or a program that does, is in its list of the two files that take the module or in its list of the files that need no part in the lock, each of those with its reason, and a new file that is in neither list fails, whether or not it takes the module. A start of a program of `aealp-checks` is read by the prefix `CARGO_BIN_EXE_` of its path, whether or not the program starts `cargo`, so `arguments.rs`, which starts each program but `d6` and `d6-sessions` with an argument that is not valid UTF-8, and `d2_cli.rs` and `pins.rs`, which start programs that start no process, are in the second list with their reasons. `lint.rs` holds a lock of its own, and the test reads each of its test functions and fails one that lacks the word of that lock. In `d5.rs`, the test reads each part, a function or a type with its methods, that starts a command or the checker and fails one that holds neither `checker_in_use()` nor `checker_being_built()` and is not on a list with its reason. In each of the two files, a function or a type with its methods that starts a command or the build holds the lock, gives the command a `PATH` of its own or a toolchain that is not installed, or is on a list with its reason. The test reads words and not meaning, and the head of the file says what it does not find.

The locks keep the tests apart from each other, and not from another process. A run of `cargo test` starts the test files one after another, so the lock of a file is enough to keep the tests of the run apart; a runner that starts test files at the same time is not covered. A `cargo build` that another process runs in the same target directory while the tests run can replace the checker that a test starts. A test then prints `cannot run the checker`.

**Data files.**

- `corpus.rs` checks that every item that a schema requires has a refused example in which it is removed, and that `checks/site-items.json` and `checks/chosen-items.json` agree with the required items of the schemas. [checks.md](checks.md#the-lists-of-item-names) lists these tests.
- `names.rs` checks that every field of the schemas has a name, that the names the site lists are the labels of `checks/site-items.json`, and that the expect files of the refused examples carry the names that the checker prints.
- `pins.rs` checks that `checks/constraint-pins.json` is true, and that it stops being true when a case is removed, a class is added or a class is listed wrongly. [checker.md](checker.md#value-constraints) describes the list.
- `skill.rs` checks the front matter of `skill/aealp/SKILL.md` and the statements it makes about the checker, such as the refusal lines it quotes.
