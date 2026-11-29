//! The tests of the second crate of D5, which is outside the workspace: `cargo test --workspace`
//! does not run them, so this test starts `cargo test` for the manifest of the second crate and
//! reads what it printed. The second crate has a `Cargo.lock` of its own, and builds into the
//! target directory that the launcher tests use. A test compares that file with the `Cargo.lock`
//! of the workspace. Two tests of this binary hold a lock (`launcher_support`) while they build:
//! the test that runs `cargo test` for the second crate, and the test of the module, which builds
//! the checker. The lock orders those two tests, and it belongs to this test file alone.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::process::Command;

mod common;
mod launcher_support;
use common::repo;
use launcher_support::{run_building, target_dir};

/// The tests of the second crate: 146 in its binary and 26, 5 and 9 in `tests/command_line.rs`,
/// `tests/corpus.rs` and `tests/records.rs`. A smaller number of tests that passed means a test or a
/// target is no longer run. The sum alone does not show that a target is empty, which
/// `first_target_without_tests` does.
const TESTS: u64 = 186;

/// The result lines of `cargo test` for the second crate: its binary and its three integration
/// targets. The crate has no library, so there is no line for a library and none for documentation
/// tests; a library would add two.
const RESULT_LINES: usize = 4;

/// The numbers `N` of the lines `test result: ok. N passed;` of the output of `cargo test`.
fn passed_counts(output: &str) -> Vec<u64> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix("test result: ok. "))
        .filter_map(|rest| rest.split(" passed;").next()?.parse().ok())
        .collect()
}

/// The place in `counts`, from 0, of the first target that passed no test. A target that was
/// emptied still prints a result line, with 0 passed, and the sum of the counts still reaches
/// `TESTS` when the tests that it lost are written in another target.
fn first_target_without_tests(counts: &[u64]) -> Option<usize> {
    counts.iter().position(|&passed| passed == 0)
}

#[test]
fn a_target_that_passed_no_test_is_found_whatever_the_sum_is() {
    // The four targets with the 9 tests of the last one written in the first: the sum is 186.
    assert_eq!(first_target_without_tests(&[155, 26, 5, 0]), Some(3));
    assert_eq!(first_target_without_tests(&[146, 0, 5, 9]), Some(1));
    assert_eq!(first_target_without_tests(&[146, 26, 5, 9]), None);
    assert_eq!(first_target_without_tests(&[]), None);
}

#[test]
fn the_counts_of_a_test_run_are_read_from_its_result_lines() {
    let output = "running 2 tests\ntest result: ok. 2 passed; 0 failed; 0 ignored\n\
                  test result: FAILED. 1 passed; 1 failed; 0 ignored\n\
                  test result: ok. 0 passed; 0 failed; 0 ignored\n";
    assert_eq!(passed_counts(output), [2, 0]);
    assert!(passed_counts("").is_empty());
}

#[test]
fn the_tests_of_the_second_crate_pass() {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = run_building(
        Command::new(cargo)
            .args(["test", "--locked", "--offline", "--manifest-path"])
            .arg(repo().join("crates/aealp-second-check/Cargo.toml"))
            .env("CARGO_TARGET_DIR", target_dir()),
    );
    let (out, err) = (
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert_eq!(output.status.code(), Some(0), "{out}{err}");
    let counts = passed_counts(&out);
    assert_eq!(
        counts.len(),
        RESULT_LINES,
        "the targets that passed, one number each: {counts:?}: {out}{err}"
    );
    assert_eq!(
        first_target_without_tests(&counts),
        None,
        "a target passed no test, so it verifies nothing; one number each, in the order of the targets: {counts:?}: {out}{err}"
    );
    let passed: u64 = counts.iter().sum();
    assert!(
        passed >= TESTS,
        "{passed} tests passed, where {TESTS} are expected: {out}{err}"
    );
}

/// The versions that each package has in the text of a `Cargo.lock`, by name. The file is written
/// by cargo, one `[[package]]` table after another with the name before the version, and a table
/// of another name, such as `[[patch.unused]]`, ends the package before it.
fn locked_versions(lock: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut name: Option<&str> = None;
    let mut inside = false;
    for line in lock.lines() {
        if line.starts_with('[') {
            inside = line == "[[package]]";
            name = None;
        } else if inside {
            if let Some(value) = line.strip_prefix("name = ") {
                name = Some(value.trim_matches('"'));
            } else if let (Some(value), Some(name)) = (line.strip_prefix("version = "), name) {
                found
                    .entry(name.to_owned())
                    .or_default()
                    .insert(value.trim_matches('"').to_owned());
            }
        }
    }
    found
}

/// The packages that both locks hold, and for each the versions of `second` that `root` does not
/// hold. A package with two versions in `root` may have either of them, or both, in `second`.
fn shared_and_differing(root: &str, second: &str) -> (usize, Vec<String>) {
    let (root, second) = (locked_versions(root), locked_versions(second));
    let mut shared = 0_usize;
    let mut differ = Vec::new();
    for (name, versions) in &second {
        let Some(held) = root.get(name) else {
            continue;
        };
        shared = shared.saturating_add(1);
        let other: Vec<&String> = versions.difference(held).collect();
        if !other.is_empty() {
            differ.push(format!(
                "{name}: the root has {held:?}, the second crate {other:?}"
            ));
        }
    }
    (shared, differ)
}

#[test]
fn shared_and_differing_counts_the_packages_that_both_locks_hold_and_lists_the_versions_that_differ(
) {
    let lock = |packages: &[(&str, &str)]| {
        packages
            .iter()
            .fold(String::new(), |mut out, (name, version)| {
                write!(
                    out,
                    "[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n\n"
                )
                .unwrap();
                out
            })
    };
    let root = lock(&[
        ("a", "1.0.0"),
        ("b", "2.0.0"),
        ("b", "3.0.0"),
        ("c", "1.0.0"),
    ]);
    // The same versions, a version of two that the root holds, and a package only the second has.
    let same = lock(&[("a", "1.0.0"), ("b", "3.0.0"), ("own", "0.1.0")]);
    assert_eq!(shared_and_differing(&root, &same), (2, Vec::new()));
    // A version that the root does not hold, for one package of two.
    let newer = lock(&[("a", "1.0.1"), ("b", "3.0.0")]);
    let (shared, differ) = shared_and_differing(&root, &newer);
    assert_eq!(shared, 2);
    assert_eq!(
        differ,
        [r#"a: the root has {"1.0.0"}, the second crate ["1.0.1"]"#]
    );
    // A version of a package that the root holds twice, and neither is held.
    let (_, differ) = shared_and_differing(&root, &lock(&[("b", "2.5.0")]));
    assert_eq!(
        differ,
        [r#"b: the root has {"2.0.0", "3.0.0"}, the second crate ["2.5.0"]"#]
    );
    // A table of another name ends the package, so its name and version are no package.
    let patched = format!("{same}[[patch.unused]]\nname = \"a\"\nversion = \"9.9.9\"\n");
    assert_eq!(shared_and_differing(&root, &patched), (2, Vec::new()));
    // Nothing shared is nothing compared.
    assert_eq!(shared_and_differing(&root, &lock(&[("own", "0.1.0")])).0, 0);
}

#[test]
fn the_lock_of_the_second_crate_holds_the_versions_that_the_lock_of_the_workspace_holds() {
    let read = |path: &str| {
        fs::read_to_string(repo().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
    };
    let (shared, differ) = shared_and_differing(
        &read("Cargo.lock"),
        &read("crates/aealp-second-check/Cargo.lock"),
    );
    assert!(differ.is_empty(), "{differ:#?}");
    // The two crates share serde_json, regex and what they need, so a count of 0 is a lock that
    // was not read, and not a lock of other packages.
    assert!(shared >= 10, "{shared} packages are held by both locks");
}
