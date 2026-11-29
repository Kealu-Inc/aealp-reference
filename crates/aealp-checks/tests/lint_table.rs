//! The lint table of the workspace. It stands in the root `Cargo.toml`, under `[workspace.lints.rust]` and
//! `[workspace.lints.clippy]`, and each crate of the workspace inherits it with `[lints]` and
//! `workspace = true`, and nothing else under `[lints]`: a test here reads the manifest of each member
//! and fails when the two lines are missing or another lint stands beside them. The second crate of D5
//! is outside the workspace and cannot inherit it, so its manifest holds a copy under `[lints.rust]` and
//! `[lints.clippy]`: a test here holds the copy to the table, with the same tables, and in each of them
//! the same entries in the same order.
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

/// Whether a manifest takes the lint table of the workspace: it has `[lints]` with `workspace = true` and
/// no other key. A manifest with a table of its own under `[lints.clippy]` does not, with or without
/// `workspace = true` beside it (cargo refuses a manifest that has both).
fn inherits_the_table(manifest: &str) -> bool {
    DeTable::parse(manifest).is_ok_and(|doc| {
        doc.get_ref()
            .get("lints")
            .and_then(|lints| lints.get_ref().as_table())
            .is_some_and(|lints| {
                lints.len() == 1
                    && lints
                        .get("workspace")
                        .and_then(|flag| flag.get_ref().as_bool())
                        == Some(true)
            })
    })
}

/// The names of the tables that hold the lints, sorted: the keys of `[workspace.lints]` of the root
/// manifest when `of_the_root` is true, and the keys of `[lints]` of the manifest of the second crate
/// when it is false.
fn lint_tables(manifest: &str, of_the_root: bool) -> Vec<String> {
    let doc = DeTable::parse(manifest)
        .expect("a manifest is TOML")
        .into_inner();
    let lints = if of_the_root {
        doc.get("workspace")
            .and_then(|workspace| workspace.get_ref().get("lints"))
    } else {
        doc.get("lints")
    };
    let mut names: Vec<String> = lints
        .and_then(|lints| lints.get_ref().as_table())
        .map(|tables| {
            tables
                .keys()
                .map(|name| name.get_ref().to_string())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// What is wrong with the copy of the table in the manifest `second`, against the root manifest `root`,
/// one line for each fault; nothing when the copy holds the same tables and, in each, the same entries
/// in the same order, and each table of the root has at least the entries that it is known to have.
fn faults_of_the_copy(root: &str, second: &str) -> Vec<String> {
    let mut faults = Vec::new();
    let (in_root, in_copy) = (lint_tables(root, true), lint_tables(second, false));
    if in_root != in_copy {
        faults.push(format!(
            "the root manifest has the lint tables {in_root:?} and the copy has {in_copy:?}"
        ));
    }
    for (table, copy, at_least) in [
        ("[workspace.lints.rust]", "[lints.rust]", 1),
        ("[workspace.lints.clippy]", "[lints.clippy]", 6),
    ] {
        let wanted = entries(root, table);
        if wanted.len() < at_least {
            faults.push(format!(
                "{table} of the root manifest has {} entries, and it has at least {at_least}",
                wanted.len()
            ));
        }
        if entries(second, copy) != wanted {
            faults.push(format!(
                "{copy} of the second crate is not the same as {table} of the root manifest"
            ));
        }
    }
    faults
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
    // The words `workspace = true` stand in a manifest that has no `[lints]` that says so: in a key of the
    // package, in a comment under `[lints]`, and as a line under another table.
    assert!(!inherits_the_table(
        "[package]\nname = \"a\"\nversion.workspace = true\n"
    ));
    assert!(!inherits_the_table(
        "[lints]\n# workspace = true\nrust.unsafe_code = \"forbid\"\n"
    ));
    assert!(!inherits_the_table(
        "[dependencies.serde]\nworkspace = true\n\n[lints]\nrust.unsafe_code = \"forbid\"\n"
    ));
    // A lint of its own beside `workspace = true`, in a table or as a dotted key.
    assert!(!inherits_the_table(
        "[lints]\nworkspace = true\n\n[lints.clippy]\ncast_possible_truncation = \"allow\"\n"
    ));
    assert!(!inherits_the_table(
        "[lints]\nworkspace = true\nrust.unsafe_code = \"allow\"\n"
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
    // The members come back in the order of the root manifest, which here is not their sorted order.
    let unsorted = "[workspace]\nmembers = [\"b\", \"a\", \"c\"]\n";
    let all = members_without_the_table(unsorted, |_| "[package]\nname = \"x\"\n".to_owned());
    assert_eq!(all, ["b", "a", "c"]);
}

#[test]
fn the_entries_of_a_table_stop_at_the_next_header() {
    // The entries of `[a]` come in the order of the file, which here is not their sorted order.
    let manifest = "[a]\nz = 1\n\n# a comment\ny = { level = \"warn\" }\n[b]\nz = 2\n";
    assert_eq!(
        entries(manifest, "[a]"),
        ["z = 1", "y = { level = \"warn\" }"]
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
    assert_eq!(faults_of_the_copy(&root, &second), Vec::<String>::new());
}

#[test]
fn a_level_changed_in_the_copy_or_in_the_root_is_a_fault() {
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    let level = ("unwrap_used = \"warn\"", "unwrap_used = \"allow\"");
    let in_the_copy = second.replacen(level.0, level.1, 1);
    assert_ne!(
        in_the_copy, second,
        "the entry unwrap_used = \"warn\" is not in the manifest of the second crate"
    );
    assert_eq!(
        faults_of_the_copy(&root, &in_the_copy),
        ["[lints.clippy] of the second crate is not the same as [workspace.lints.clippy] of the root manifest"]
    );
    let in_the_root = root.replacen(level.0, level.1, 1);
    assert_ne!(
        in_the_root, root,
        "the entry unwrap_used = \"warn\" is not in the root manifest"
    );
    assert_eq!(
        faults_of_the_copy(&in_the_root, &second),
        ["[lints.clippy] of the second crate is not the same as [workspace.lints.clippy] of the root manifest"]
    );
}

#[test]
fn a_table_of_the_root_that_the_copy_lacks_is_a_fault() {
    // A third table of lints in the root manifest, which the copy has no header for, and a table of the
    // copy that the root has none of. The entries of the two tables that both hold are equal in each case.
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    let third = "\n[workspace.lints.rustdoc]\nbroken_intra_doc_links = \"warn\"\n";
    let more_in_the_root = format!("{root}{third}");
    assert_eq!(
        faults_of_the_copy(&more_in_the_root, &second),
        ["the root manifest has the lint tables [\"clippy\", \"rust\", \"rustdoc\"] and the copy has [\"clippy\", \"rust\"]"]
    );
    let more_in_the_copy =
        format!("{second}\n[lints.rustdoc]\nbroken_intra_doc_links = \"warn\"\n");
    assert_eq!(
        faults_of_the_copy(&root, &more_in_the_copy),
        ["the root manifest has the lint tables [\"clippy\", \"rust\"] and the copy has [\"clippy\", \"rust\", \"rustdoc\"]"]
    );
}
