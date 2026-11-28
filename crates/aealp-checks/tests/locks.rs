//! The locks of the test files that start `cargo`. `cargo build` replaces the file of a program
//! under `target/` each time it runs, so a test that starts a program while another test of its
//! file builds it can print `cannot run the checker`. Each test file is a binary of its own and
//! orders only its own tests, so each file that builds needs a lock, and a file that has none fails
//! only when two of its tests meet.
//!
//! This test reads the sources of the test files, the files directly under `tests/`, and finds a
//! file that starts `cargo` by the words in `STARTS_CARGO`. It asks three things:
//!
//! - A file that starts `cargo` is in `LOCKED` or in `OTHER`. A new file that starts `cargo` and is
//!   in neither list fails, whether or not it takes `launcher_support`.
//! - A file in `LOCKED` takes `launcher_support`, and each of its functions that starts a command
//!   or the build holds the lock, gives the command a `PATH` of its own that holds a stand-in
//!   `cargo` or none, names a toolchain that is not installed so that `cargo` stops before it
//!   builds, or is in `EXEMPT` with the reason it needs none.
//! - A file in `OTHER` starts `cargo` and names the reason it needs no part in that lock, and where
//!   the file has a lock of its own, a word of that lock is still in its source.
//!
//! The test reads words and not meaning. It does not find a file that starts `cargo` through a
//! function of the library that no word of `STARTS_CARGO` names, and it does not check that each
//! test of a file in `OTHER` takes the lock of its own file. A function that holds the lock for one
//! command and starts another without it is found only when that command is one of the words in
//! `STARTS_COMMAND`, and a function that holds the lock is not read for what it starts. The tests
//! at the end take the sources, change one in memory in the way a fault would, and check that the
//! change is found.

use std::collections::BTreeMap;
use std::fs;

mod common;
use common::repo;

/// The test files that take `launcher_support` and hold its lock whenever they start the real
/// `cargo`, itself or through a launcher.
const LOCKED: [&str; 8] = [
    "launcher.rs",
    "launcher_d3.rs",
    "launcher_d4.rs",
    "launcher_d5.rs",
    "launcher_d6.rs",
    "launcher_d7.rs",
    "second_crate.rs",
    "skill.rs",
];

/// The test files that start `cargo`, or a program that does, and take no part in that lock: the
/// file, a word of its own lock that must stay in its source (or nothing), and why it needs no
/// part.
const OTHER: [(&str, &str, &str); 9] = [
    (
        "d3.rs",
        "checker_being_built(",
        "a read-write lock of its own: each test that starts the checker holds the read lock, and the test that builds it holds the write lock",
    ),
    (
        "d4.rs",
        "checker_being_built(",
        "a read-write lock of its own: each test that starts the checker holds the read lock, and the test that builds it holds the write lock",
    ),
    (
        "d5.rs",
        "checker_being_built(",
        "a read-write lock of its own: each test that starts the checker holds the read lock, and the test that builds it holds the write lock; the stand-in of the second program builds in a target directory of its own",
    ),
    (
        "d6_install.rs",
        "",
        "one test starts the real install.sh, so no two tests of the file build at the same time; the others give the program a stand-in install.sh",
    ),
    (
        "d6_trials.rs",
        "fn building(",
        "a lock of its own, held while the program builds the checker or runs the real installer",
    ),
    (
        "d7.rs",
        "",
        "its checks/d3 to checks/d6 are stand-in scripts in scratch repositories, so no test starts cargo",
    ),
    (
        "install_launcher.rs",
        "ONE_AT_A_TIME.lock(",
        "a lock of its own, held for each run of the real install.sh, which starts cargo run",
    ),
    (
        "locks.rs",
        "",
        "this file only reads the sources of the test files, and its words of cargo are text",
    ),
    (
        "rust_version.rs",
        "",
        "it runs cargo metadata with --locked and --offline, which builds nothing and replaces no file under target/",
    ),
];

/// The functions of a file in `LOCKED` that start a command or the build with no lock, no `PATH`
/// of their own and no unknown toolchain: the file, the function and why none is needed.
const EXEMPT: [(&str, &str, &str); 2] = [
    (
        "launcher_d7.rs",
        "the_launcher_refuses_a_symbolic_link_to_itself",
        "the launcher stops at the link, before it starts cargo",
    ),
    (
        "skill.rs",
        "check_path",
        "it starts the copy of the checker, which no build replaces, and not cargo",
    ),
];

/// The words that show a test file starts `cargo`, outside its comment lines: the program, the
/// variable `CARGO`, the library function that builds the checker, a launcher and the installer.
const STARTS_CARGO: [&str; 5] = [
    "\"cargo\"",
    "\"CARGO\"",
    "build_cli(",
    "checks/d",
    "\"install.sh\"",
];

/// The words that show a function runs a command or builds the checker.
const STARTS_COMMAND: [&str; 4] = [".output()", ".status()", ".spawn()", "build_cli("];

/// The word that shows a function holds the lock for its whole body, as a guard.
const GUARD: &str = "building()";

/// The words of a function that gives the command a `PATH` of its own, or a toolchain that is not
/// installed: the `cargo` that the command finds is a stand-in, none, or one that stops at once.
const NO_BUILD: [&str; 2] = ["\"PATH\"", "\"RUSTUP_TOOLCHAIN\""];

/// The test files directly under `tests/`, by name, without their comment lines.
fn sources() -> BTreeMap<String, String> {
    let dir = repo().join("crates/aealp-checks/tests");
    let mut sources = BTreeMap::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            sources.insert(name, without_comments(&fs::read_to_string(&path).unwrap()));
        }
    }
    sources
}

fn without_comments(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The parts of a file, each from a line that opens at the first column with a letter or `#` up to
/// the next such line: a function, an attribute, a constant, a type and the `impl` of a type.
fn parts(code: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for line in code.lines() {
        if parts.is_empty() || line.starts_with(|c: char| c.is_alphabetic() || c == '#') {
            parts.push(String::new());
        }
        let part = parts.last_mut().unwrap();
        part.push_str(line);
        part.push('\n');
    }
    parts
}

/// The name of the function that a part declares, if it declares one.
fn function_name(part: &str) -> Option<&str> {
    part.lines()
        .find_map(|line| {
            line.strip_prefix("pub fn ")
                .or_else(|| line.strip_prefix("fn "))
        })
        .map(|rest| {
            &rest[..rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len())]
        })
}

fn starts_command(part: &str) -> bool {
    STARTS_COMMAND.iter().any(|word| part.contains(word))
}

/// Whether a part starts a command or the build and holds no lock and keeps no cargo of the system
/// from the command.
fn starts_without_a_lock(part: &str) -> bool {
    starts_command(part)
        && !part.contains(GUARD)
        && !NO_BUILD.iter().any(|word| part.contains(word))
}

/// What is wrong with `sources`, one line for each fault; nothing when each file that starts
/// `cargo` holds the lock or says why it needs none.
fn faults(sources: &BTreeMap<String, String>) -> Vec<String> {
    let mut faults = Vec::new();
    for (name, code) in sources {
        let listed = LOCKED.contains(&name.as_str())
            || OTHER.iter().any(|(file, _, _)| *file == name.as_str());
        if !listed && STARTS_CARGO.iter().any(|word| code.contains(word)) {
            faults.push(format!(
                "{name} starts cargo and is in neither LOCKED nor OTHER: take launcher_support and hold its lock, or list it in OTHER with the reason it needs none"
            ));
        }
    }
    for file in LOCKED {
        let Some(code) = sources.get(file) else {
            faults.push(format!("{file} is in LOCKED and is not a test file"));
            continue;
        };
        if !code.contains("mod launcher_support;") {
            faults.push(format!("{file} is in LOCKED and takes no launcher_support"));
        }
        for part in parts(code) {
            let Some(function) = function_name(&part) else {
                continue;
            };
            let exempt = EXEMPT
                .iter()
                .any(|(f, name, _)| *f == file && *name == function);
            if starts_without_a_lock(&part) && !exempt {
                faults.push(format!(
                    "{file}: {function} starts a command or the build and does not hold the lock of launcher_support"
                ));
            }
        }
    }
    for (file, own_lock, _) in OTHER {
        let Some(code) = sources.get(file) else {
            faults.push(format!("{file} is in OTHER and is not a test file"));
            continue;
        };
        if !STARTS_CARGO.iter().any(|word| code.contains(word)) {
            faults.push(format!("{file} is in OTHER and starts no cargo"));
        }
        if !own_lock.is_empty() && !code.contains(own_lock) {
            faults.push(format!(
                "{file} is in OTHER for its own lock, and `{own_lock}` is not in it"
            ));
        }
        if LOCKED.contains(&file) {
            faults.push(format!("{file} is in both LOCKED and OTHER"));
        }
    }
    for (file, function, _) in EXEMPT {
        let needed = sources.get(file).is_some_and(|code| {
            parts(code)
                .iter()
                .any(|part| function_name(part) == Some(function) && starts_without_a_lock(part))
        });
        if !needed {
            faults.push(format!(
                "{file}: {function} is in EXEMPT and is not a function that starts a command with no lock"
            ));
        }
    }
    faults
}

/// `sources` with `old` in `file` replaced by `new`, the text being there once.
fn changed(
    sources: &BTreeMap<String, String>,
    file: &str,
    old: &str,
    new: &str,
) -> BTreeMap<String, String> {
    let mut changed = sources.clone();
    let code = changed.get_mut(file).unwrap();
    assert_eq!(
        code.matches(old).count(),
        1,
        "{file} does not hold {old:?} once, and this test changes that text"
    );
    *code = code.replace(old, new);
    changed
}

#[test]
fn each_test_file_that_starts_cargo_holds_the_lock_or_says_why_it_needs_none() {
    assert_eq!(faults(&sources()), Vec::<String>::new());
}

#[test]
fn the_lists_name_each_file_once_and_each_exemption_a_reason() {
    let sources = sources();
    let mut names: Vec<&str> = LOCKED.to_vec();
    names.extend(OTHER.iter().map(|(file, _, _)| *file));
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count, "a file is listed twice");
    for name in &names {
        assert!(sources.contains_key(*name), "{name} is not a test file");
    }
    let reasons = OTHER
        .iter()
        .map(|(_, _, reason)| reason)
        .chain(EXEMPT.iter().map(|(_, _, reason)| reason));
    for reason in reasons {
        assert!(
            reason.split_whitespace().count() >= 6,
            "a reason of fewer than six words: {reason:?}"
        );
    }
}

#[test]
fn a_hold_taken_out_of_a_helper_is_found() {
    // The helper of `checks/d3` runs the launcher through the lock; the same helper that runs it
    // itself starts the real cargo with no lock.
    let sources = changed(
        &sources(),
        "launcher_d3.rs",
        "run_building(&mut command)",
        "command.output().unwrap()",
    );
    assert_eq!(
        faults(&sources),
        vec![
            "launcher_d3.rs: run_launcher starts a command or the build and does not hold the lock of launcher_support"
        ]
    );
}

#[test]
fn a_hold_taken_out_of_a_test_is_found() {
    let sources = changed(
        &sources(),
        "launcher_d3.rs",
        "run_building(launcher_with_the_copy(&repo()).current_dir(std::env::temp_dir()))",
        "launcher_with_the_copy(&repo()).current_dir(std::env::temp_dir()).output().unwrap()",
    );
    assert_eq!(
        faults(&sources),
        vec![
            "launcher_d3.rs: the_launcher_runs_from_any_current_directory starts a command or the build and does not hold the lock of launcher_support"
        ]
    );
}

#[test]
fn a_guard_taken_out_of_a_test_is_found() {
    let sources = changed(
        &sources(),
        "skill.rs",
        "    let _building = building();\n    let built = build_cli(&repo())",
        "    let built = build_cli(&repo())",
    );
    assert_eq!(
        faults(&sources),
        vec![
            "skill.rs: the_checker_that_the_tests_start_is_a_copy_and_not_the_built_file starts a command or the build and does not hold the lock of launcher_support"
        ]
    );
}

#[test]
fn a_test_file_that_takes_no_launcher_support_is_found() {
    let sources = changed(
        &sources(),
        "launcher_d4.rs",
        "mod launcher_support;",
        "mod something_else;",
    );
    assert_eq!(
        faults(&sources),
        vec!["launcher_d4.rs is in LOCKED and takes no launcher_support"]
    );
}

#[test]
fn a_new_test_file_that_starts_cargo_with_no_lock_is_found() {
    // A file that takes no `launcher_support`, whose helper runs the real launcher in the target
    // directory of the workspace.
    let mut sources = sources();
    sources.insert(
        "launcher_d8.rs".to_owned(),
        "mod common;\nuse common::repo;\n\nfn run_launcher() -> std::process::Output {\n    let mut command = Command::new(repo().join(\"checks/d8\"));\n    command.env(\"CARGO_TARGET_DIR\", repo().join(\"target\"));\n    command.output().unwrap()\n}\n".to_owned(),
    );
    assert_eq!(
        faults(&sources),
        vec![
            "launcher_d8.rs starts cargo and is in neither LOCKED nor OTHER: take launcher_support and hold its lock, or list it in OTHER with the reason it needs none"
        ]
    );
}

#[test]
fn a_file_in_other_that_loses_its_own_lock_is_found() {
    let sources = changed(
        &sources(),
        "d6_trials.rs",
        "fn building() -> MutexGuard<'static, ()> {",
        "fn something_else() -> MutexGuard<'static, ()> {",
    );
    assert_eq!(
        faults(&sources),
        vec!["d6_trials.rs is in OTHER for its own lock, and `fn building(` is not in it"]
    );
}

#[test]
fn a_file_in_other_that_starts_no_cargo_is_found() {
    let mut sources = sources();
    let code = sources.get_mut("d7.rs").unwrap();
    assert!(
        code.contains("checks/d"),
        "d7.rs is in OTHER for these words"
    );
    *code = code.replace("checks/d", "checks/x");
    assert_eq!(
        faults(&sources),
        vec!["d7.rs is in OTHER and starts no cargo"]
    );
}

#[test]
fn an_exemption_for_a_function_that_holds_the_lock_is_found() {
    // The function of `skill.rs` that is exempt takes a `PATH` of its own: it is no longer one
    // that starts a command with no lock, and the exemption is out of date.
    let sources = changed(
        &sources(),
        "skill.rs",
        "    let output = Command::new(checker())\n        .args([\"--exchange\", exchange])",
        "    let output = Command::new(checker())\n        .env(\"PATH\", \"\")\n        .args([\"--exchange\", exchange])",
    );
    assert_eq!(
        faults(&sources),
        vec!["skill.rs: check_path is in EXEMPT and is not a function that starts a command with no lock"]
    );
}
