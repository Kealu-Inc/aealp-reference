//! The lint table of the workspace. It stands in `[workspace.lints]` of the root `Cargo.toml`, and each
//! crate of the workspace inherits it with `[lints] workspace = true`. The second crate of D5 is outside
//! the workspace and cannot inherit it, so its manifest holds a copy under `[lints]`: this test holds the
//! copy equal to the table, entry by entry and in the same order.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test, and the helpers in tests/common that it shares, report a failure by panicking at the failed unwrap, expect or assertion"
)]

use std::fs;

mod common;
use common::repo;

/// The manifest of the second crate, which is outside the workspace.
const SECOND: &str = "crates/aealp-second-check/Cargo.toml";

/// The entries under the table `header` of a manifest, in file order, without blank lines and comments.
/// The table ends at the next header.
fn entries(manifest: &str, header: &str) -> Vec<String> {
    manifest
        .lines()
        .skip_while(|line| line.trim() != header)
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_entries_of_a_table_stop_at_the_next_header() {
    let manifest = "[a]\nx = 1\n\n# a comment\ny = { level = \"warn\" }\n[b]\nz = 2\n";
    assert_eq!(
        entries(manifest, "[a]"),
        ["x = 1", "y = { level = \"warn\" }"]
    );
    assert_eq!(entries(manifest, "[b]"), ["z = 2"]);
    assert!(entries(manifest, "[c]").is_empty());
}

#[test]
fn the_second_crate_holds_a_copy_of_the_lint_table_of_the_workspace() {
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    for (table, copy, at_least) in [
        ("[workspace.lints.rust]", "[lints.rust]", 1),
        ("[workspace.lints.clippy]", "[lints.clippy]", 6),
    ] {
        let wanted = entries(&root, table);
        assert!(
            wanted.len() >= at_least,
            "{table} of the root manifest has {} entries, and it has at least {at_least}",
            wanted.len()
        );
        assert_eq!(
            entries(&second, copy),
            wanted,
            "{copy} of the second crate is not the same as {table} of the root manifest"
        );
    }
}

#[test]
fn a_copy_with_one_level_changed_is_not_the_table() {
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let wanted = entries(&root, "[workspace.lints.clippy]");
    let changed = root.replacen("unwrap_used = \"warn\"", "unwrap_used = \"allow\"", 1);
    assert_ne!(
        changed, root,
        "the entry unwrap_used = \"warn\" is not in the root manifest"
    );
    assert_ne!(entries(&changed, "[workspace.lints.clippy]"), wanted);
}
