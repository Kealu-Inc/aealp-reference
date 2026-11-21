//! The tests of the second crate of D5, which is outside the workspace: `cargo test --workspace`
//! does not run them, so this test starts `cargo test` for the manifest of the second crate and
//! reads what it printed. The second crate has a `Cargo.lock` of its own, and builds into the
//! target directory that the launcher tests use, under the same lock.

use std::process::Command;

mod common;
mod launcher_support;
use common::repo;
use launcher_support::{run_building, target_dir};

/// The tests of the second crate: 142 in its binary and 23, 5 and 7 in `tests/command_line.rs`,
/// `tests/corpus.rs` and `tests/records.rs`. A smaller number of tests that passed means a test or a
/// target is no longer run.
const TESTS: u64 = 177;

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
    let passed: u64 = counts.iter().sum();
    assert!(
        passed >= TESTS,
        "{passed} tests passed, where {TESTS} are expected: {out}{err}"
    );
}
