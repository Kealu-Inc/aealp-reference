//! The lint table of the workspace. It stands in `[workspace.lints]` of the root `Cargo.toml`, and each
//! crate of the workspace inherits it with `[lints] workspace = true`: a test here reads the manifest of
//! each member and fails when the two lines are missing. The second crate of D5 is outside the workspace
//! and cannot inherit it, so its manifest holds a copy under `[lints]`: a test here holds the copy equal
//! to the table, entry by entry and in the same order.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test, and the helpers in tests/common that it shares, report a failure by panicking at the failed unwrap, expect or assertion"
)]

use std::fs;

use toml::de::DeTable;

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

/// Whether a manifest takes the lint table of the workspace: it has `[lints]` with `workspace = true`.
/// A manifest with a table of its own under `[lints.clippy]` does not.
fn inherits_the_table(manifest: &str) -> bool {
    DeTable::parse(manifest).is_ok_and(|doc| {
        doc.get_ref()
            .get("lints")
            .and_then(|lints| lints.get_ref().get("workspace"))
            .and_then(|flag| flag.get_ref().as_bool())
            == Some(true)
    })
}

/// The members that the root manifest lists, in the order it lists them.
fn members_of(root: &str) -> Vec<String> {
    let doc = DeTable::parse(root)
        .expect("the root manifest is TOML")
        .into_inner();
    doc.get("workspace")
        .and_then(|workspace| workspace.get_ref().get("members"))
        .and_then(|members| members.get_ref().as_array())
        .expect("the root manifest lists the members of the workspace")
        .iter()
        .map(|member| {
            member
                .get_ref()
                .as_str()
                .expect("a member is a path")
                .to_owned()
        })
        .collect()
}

/// The members of the root manifest whose manifest does not take the lint table, in the order the root
/// manifest lists them. `manifest_of` gives the text of the manifest of a member from its path.
fn members_without_the_table(root: &str, manifest_of: impl Fn(&str) -> String) -> Vec<String> {
    members_of(root)
        .into_iter()
        .filter(|member| !inherits_the_table(&manifest_of(member)))
        .collect()
}

#[test]
fn a_manifest_inherits_the_table_only_with_the_two_lines() {
    assert!(inherits_the_table("[lints]\nworkspace = true\n"));
    assert!(!inherits_the_table("[package]\nname = \"a\"\n"));
    assert!(!inherits_the_table("[lints]\nworkspace = false\n"));
    assert!(!inherits_the_table(
        "[lints.clippy]\nunwrap_used = \"warn\"\n"
    ));
    assert!(!inherits_the_table("not toml ["));
    // The words `workspace = true` stand in a manifest that has no [lints]: in a key of the package and in a comment.
    assert!(!inherits_the_table(
        "[package]\nname = \"a\"\nversion.workspace = true\n"
    ));
    assert!(!inherits_the_table(
        "[lints]\n# workspace = true\nrust.unsafe_code = \"forbid\"\n"
    ));
}

#[test]
fn each_member_of_the_workspace_inherits_the_lint_table() {
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let members = members_of(&root);
    assert!(
        members.iter().any(|member| member == "crates/aealp-checks"),
        "the members of the workspace are {members:?}, and this crate is one of them"
    );
    let without = members_without_the_table(&root, |member| {
        fs::read_to_string(repo().join(member).join("Cargo.toml"))
            .expect("the manifest of a member can be read")
    });
    assert!(
        without.is_empty(),
        "the manifests of {without:?} have no [lints] with workspace = true, so no lint table holds them"
    );
}

#[test]
fn every_member_that_the_root_manifest_lists_is_read() {
    let root = "[workspace]\nmembers = [\"a\", \"b\", \"c\"]\n";
    let without = |lacking: &[&str]| {
        members_without_the_table(root, |member| {
            let manifest = if lacking.contains(&member) {
                "[package]\nname = \"x\"\n"
            } else {
                "[lints]\nworkspace = true\n"
            };
            manifest.to_owned()
        })
    };
    assert!(without(&[]).is_empty());
    assert_eq!(without(&["a"]), ["a"]);
    assert_eq!(without(&["b"]), ["b"]);
    assert_eq!(without(&["c"]), ["c"]);
    assert_eq!(without(&["a", "c"]), ["a", "c"]);
    assert_eq!(without(&["a", "b", "c"]), ["a", "b", "c"]);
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
