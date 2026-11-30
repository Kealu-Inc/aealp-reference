//! The lint table of the workspace. It stands in the root `Cargo.toml`, under `[workspace.lints.rust]` and
//! `[workspace.lints.clippy]`, and each crate of the workspace inherits it with `[lints]` and
//! `workspace = true`, and nothing else under `[lints]`: a test here reads the manifest of each member
//! and fails when the two lines are missing or another lint stands beside them. The second crate of D5
//! is outside the workspace and cannot inherit it, so its manifest holds a copy under `[lints.rust]` and
//! `[lints.clippy]`: a test here holds the copy to the table, with the same tables, in `rust` and in
//! `clippy` the same entries in the same order, and as a whole the same value as the two files parse to,
//! so that a lint in a table of its own, and the entries of any other table, are held too. The order of
//! the entries of such another table is not held: cargo gives the same levels for both orders.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test, and the helpers in tests/common that it shares, report a failure by panicking at the failed unwrap, expect or assertion"
)]

use std::fs;

use toml::de::{DeTable, DeValue};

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

/// The lints of a manifest, with every table below them: `[workspace.lints]` of the root manifest when
/// `of_the_root` is true, and `[lints]` of the manifest of the second crate when it is false.
fn lints_of<'a>(doc: &'a DeTable<'a>, of_the_root: bool) -> Option<&'a DeValue<'a>> {
    let lints = if of_the_root {
        doc.get("workspace")
            .and_then(|workspace| workspace.get_ref().as_table())
            .and_then(|workspace| workspace.get("lints"))
    } else {
        doc.get("lints")
    };
    lints.map(toml::Spanned::get_ref)
}

/// The names of the tables that hold the lints, sorted: the keys of `[workspace.lints]` of the root
/// manifest when `of_the_root` is true, and the keys of `[lints]` of the manifest of the second crate
/// when it is false.
fn lint_tables(manifest: &str, of_the_root: bool) -> Vec<String> {
    let doc = DeTable::parse(manifest)
        .expect("a manifest is TOML")
        .into_inner();
    let mut names: Vec<String> = lints_of(&doc, of_the_root)
        .and_then(DeValue::as_table)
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

/// Whether two parsed values are the same value wherever they stand in the file. The keys of a table
/// may come in any order, the items of an array in the same order, and a number is compared by its
/// text, an integer by its radix too: `0x10` is not `10`. Two spellings of one number, such as `0x10`
/// and `16`, are not the same value here, which is the safe side.
fn same_value(one: &DeValue<'_>, other: &DeValue<'_>) -> bool {
    match (one, other) {
        (DeValue::String(one), DeValue::String(other)) => one == other,
        (DeValue::Integer(one), DeValue::Integer(other)) => {
            one.radix() == other.radix() && one.as_str() == other.as_str()
        }
        (DeValue::Float(one), DeValue::Float(other)) => one.as_str() == other.as_str(),
        (DeValue::Boolean(one), DeValue::Boolean(other)) => one == other,
        (DeValue::Datetime(one), DeValue::Datetime(other)) => one.to_string() == other.to_string(),
        (DeValue::Array(one), DeValue::Array(other)) => {
            one.len() == other.len()
                && one
                    .iter()
                    .zip(other.iter())
                    .all(|(one, other)| same_value(one.get_ref(), other.get_ref()))
        }
        (DeValue::Table(one), DeValue::Table(other)) => {
            one.len() == other.len()
                && one.iter().all(|(name, value)| {
                    let name: &str = name.get_ref();
                    other
                        .get(name)
                        .is_some_and(|found| same_value(value.get_ref(), found.get_ref()))
                })
        }
        _ => false,
    }
}

/// Whether the lints of the root manifest and the lints of the copy are the same value as parsed, with
/// every table below them: a lint in a table of its own, such as `[lints.clippy.todo]`, is read here.
fn same_lints(root: &str, second: &str) -> bool {
    let root = DeTable::parse(root)
        .expect("the root manifest is TOML")
        .into_inner();
    let second = DeTable::parse(second)
        .expect("a manifest is TOML")
        .into_inner();
    match (lints_of(&root, true), lints_of(&second, false)) {
        (Some(in_root), Some(in_copy)) => same_value(in_root, in_copy),
        (in_root, in_copy) => in_root.is_none() && in_copy.is_none(),
    }
}

/// What is wrong with the copy of the table in the manifest `second`, against the root manifest `root`,
/// one line for each fault; nothing when the copy holds the same tables and, in `rust` and in `clippy`,
/// the same entries in the same order, each of those two tables of the root has at least the entries
/// that it is known to have, and the two are the same value as parsed. The last is read when the lines read the same, because after a
/// fault of the lines it would name the same fault again; it finds what the lines do not read: a lint
/// in a table of its own (`[lints.clippy.todo]`), and the entries of a table that is not `rust` or
/// `clippy`.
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
    if faults.is_empty() && !same_lints(root, second) {
        faults.push(
            "the lints of the second crate are not the same value as the lints of the root manifest, as parsed: a lint in a table of its own, or an entry of a table that is not rust or clippy"
                .to_owned(),
        );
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

/// What the parsed reading says of a copy that the lines read as equal.
const NOT_THE_SAME_AS_PARSED: &str = "the lints of the second crate are not the same value as the lints of the root manifest, as parsed: a lint in a table of its own, or an entry of a table that is not rust or clippy";

#[test]
fn a_lint_in_a_table_of_its_own_is_a_fault() {
    // `[lints.clippy.dbg_macro]` is a header of its own, so the entries of
    // `[lints.clippy]` stop before it and the lines read the copy as equal; the same for the root.
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    let in_the_copy = format!("{second}\n[lints.clippy.dbg_macro]\nlevel = \"allow\"\n");
    assert_eq!(
        faults_of_the_copy(&root, &in_the_copy),
        [NOT_THE_SAME_AS_PARSED]
    );
    let in_the_root = format!("{root}\n[workspace.lints.clippy.unimplemented]\nlevel = \"warn\"\n");
    assert_eq!(
        faults_of_the_copy(&in_the_root, &second),
        [NOT_THE_SAME_AS_PARSED]
    );
    // A table of one lint under `rust` is read as a table under `clippy` is.
    let under_rust = "\n[lints.rust.unused_variables]\nlevel = \"allow\"\n";
    assert_eq!(
        faults_of_the_copy(&root, &format!("{second}{under_rust}")),
        [NOT_THE_SAME_AS_PARSED]
    );
    assert_eq!(
        faults_of_the_copy(
            &format!(
                "{root}{}",
                under_rust.replace("[lints.", "[workspace.lints.")
            ),
            &second
        ),
        [NOT_THE_SAME_AS_PARSED]
    );
    // The same table in both is no fault.
    let in_both = (
        format!("{root}\n[workspace.lints.clippy.print_stdout]\nlevel = \"warn\"\n"),
        format!("{second}\n[lints.clippy.print_stdout]\nlevel = \"warn\"\n"),
    );
    assert_eq!(
        faults_of_the_copy(&in_both.0, &in_both.1),
        Vec::<String>::new()
    );
    // A priority that is written in two radixes is not the same value: `0x10` is 16, and it is not 10.
    // Clippy reads the first as 16, so the two manifests give a lint two levels when a lint stands
    // between the two numbers.
    let with_priority = |manifest: &str, header: &str, priority: &str| {
        format!("{manifest}\n{header}\nlevel = \"warn\"\npriority = {priority}\n")
    };
    let in_the_root = with_priority(&root, "[workspace.lints.clippy.print_stderr]", "0x10");
    for (priority, wanted) in [
        ("0x10", Vec::new()),
        ("10", vec![NOT_THE_SAME_AS_PARSED.to_owned()]),
        ("11", vec![NOT_THE_SAME_AS_PARSED.to_owned()]),
    ] {
        assert_eq!(
            faults_of_the_copy(
                &in_the_root,
                &with_priority(&second, "[lints.clippy.print_stderr]", priority)
            ),
            wanted,
            "{priority}"
        );
    }
}

#[test]
fn a_third_table_that_both_hold_is_read_by_its_entries() {
    // `rustdoc` is in both manifests, so the names of the tables agree and the lines read only `rust` and
    // `clippy`: the level that differs is found by the parsed reading alone.
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    let with_level = |manifest: &str, header: &str, level: &str| {
        format!("{manifest}\n{header}\nbroken_intra_doc_links = \"{level}\"\n")
    };
    let in_the_root = with_level(&root, "[workspace.lints.rustdoc]", "warn");
    assert_eq!(
        faults_of_the_copy(
            &in_the_root,
            &with_level(&second, "[lints.rustdoc]", "warn")
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        faults_of_the_copy(
            &in_the_root,
            &with_level(&second, "[lints.rustdoc]", "allow")
        ),
        [NOT_THE_SAME_AS_PARSED]
    );
}

#[test]
fn the_values_of_two_tables_are_the_same_whatever_the_order_of_their_keys() {
    let same = |one: &str, other: &str| {
        let one = DeTable::parse(one).expect("TOML").into_inner();
        let other = DeTable::parse(other).expect("TOML").into_inner();
        let (one, other) = (one.get("v").expect("v"), other.get("v").expect("v"));
        same_value(one.get_ref(), other.get_ref())
    };
    // With the features of `toml` that this crate asks for (`parse` and `std`) a table is a map sorted
    // by key, so the two tables below reach `same_value` with their keys in one order, and this
    // assertion cannot tell a lookup by key from a comparison in order. The lookup stays right if
    // `preserve_order` is ever turned on.
    assert!(same(
        "v = { a = \"x\", b = [1, 2] }",
        "v = { b = [1, 2], a = \"x\" }"
    ));
    // A key more, a key less, a changed key, a changed value, a changed order of an array, and a
    // changed kind.
    assert!(!same("v = { a = 1 }", "v = { a = 1, b = 2 }"));
    assert!(!same("v = { a = 1, b = 2 }", "v = { a = 1 }"));
    assert!(!same("v = { a = 1 }", "v = { b = 1 }"));
    assert!(!same("v = { a = 1 }", "v = { a = 2 }"));
    assert!(!same("v = [1, 2]", "v = [2, 1]"));
    assert!(!same("v = [1, 2]", "v = [1, 2, 3]"));
    assert!(!same("v = \"1\"", "v = 1"));
    assert!(!same("v = true", "v = false"));
    assert!(same("v = true", "v = true"));
    assert!(same("v = \"a\"", "v = \"a\""));
    assert!(!same("v = \"a\"", "v = \"b\""));
    assert!(!same("v = \"a\"", "v = \"A\""));
    // A float and a date are compared too, and a number by its text, an integer by its radix too.
    assert!(same("v = 1.5", "v = 1.5"));
    assert!(!same("v = 1.5", "v = 2.5"));
    assert!(!same("v = 1.50", "v = 1.5"));
    assert!(same("v = 0x10", "v = 0x10"));
    assert!(!same("v = 0x10", "v = 10"));
    assert!(!same("v = 0o10", "v = 10"));
    assert!(!same("v = 0b10", "v = 10"));
    assert!(!same("v = 0x10", "v = 0o10"));
    assert!(!same("v = 0x10", "v = 16"));
    assert!(same("v = 2026-11-29", "v = 2026-11-29"));
    assert!(!same("v = 2026-11-29", "v = 2026-11-30"));
}

#[test]
fn the_lints_of_two_manifests_are_the_same_when_both_hold_the_same_or_neither_holds_any() {
    // `same_lints` is read when the lines gave no fault, so a root with its two tables and a copy with
    // tables of the same names reach its first arm; the second arm is called here with the manifests
    // that the repository does not have.
    let root = "[workspace.lints.rust]\nunsafe_code = \"forbid\"\n";
    let copy = "[lints.rust]\nunsafe_code = \"forbid\"\n";
    let none = "[package]\nname = \"made-up\"\n";
    assert!(same_lints(root, copy));
    assert!(!same_lints(root, none));
    assert!(!same_lints(none, copy));
    assert!(same_lints(none, none));
}

#[test]
fn a_table_of_the_root_below_its_floor_is_a_fault_for_each_table() {
    // A lint taken out of both manifests leaves them equal, and the fault is the count: `rust` has
    // one entry and `clippy` six. Both taken out give two faults, in the order of the two tables.
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    let without = |manifest: &str, line: &str| {
        let text = manifest.replacen(line, "", 1);
        assert_ne!(text, manifest, "the line {line:?} is not in the manifest");
        text
    };
    let clippy = "arithmetic_side_effects = \"warn\"\n";
    let rust = "unsafe_code = \"forbid\"\n";
    assert_eq!(
        faults_of_the_copy(&without(&root, clippy), &without(&second, clippy)),
        ["[workspace.lints.clippy] of the root manifest has 5 entries, and it has at least 6"]
    );
    assert_eq!(
        faults_of_the_copy(&without(&root, rust), &without(&second, rust)),
        ["[workspace.lints.rust] of the root manifest has 0 entries, and it has at least 1"]
    );
    let (no_root, no_second) = (
        without(&without(&root, rust), clippy),
        without(&without(&second, rust), clippy),
    );
    assert_eq!(
        faults_of_the_copy(&no_root, &no_second),
        [
            "[workspace.lints.rust] of the root manifest has 0 entries, and it has at least 1",
            "[workspace.lints.clippy] of the root manifest has 5 entries, and it has at least 6"
        ]
    );
}

#[test]
fn each_fault_of_a_copy_is_one_line_in_the_order_of_the_checks() {
    // A third table in the root that the copy lacks, and a level changed in the copy: two lines, the
    // tables first and then the entries. The parsed reading adds no third line.
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    let in_the_root =
        format!("{root}\n[workspace.lints.rustdoc]\nbroken_intra_doc_links = \"warn\"\n");
    let level = ("unwrap_used = \"warn\"", "unwrap_used = \"allow\"");
    let in_the_copy = second.replacen(level.0, level.1, 1);
    assert_ne!(in_the_copy, second);
    assert_eq!(
        faults_of_the_copy(&in_the_root, &in_the_copy),
        [
            "the root manifest has the lint tables [\"clippy\", \"rust\", \"rustdoc\"] and the copy has [\"clippy\", \"rust\"]",
            "[lints.clippy] of the second crate is not the same as [workspace.lints.clippy] of the root manifest"
        ]
    );
}

#[test]
fn a_root_without_its_rust_table_gives_the_three_faults_of_that_table() {
    // The tables differ, the floor of `rust` is not met, and the copy has an entry that the root has not.
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    let table = "[workspace.lints.rust]\nunsafe_code = \"forbid\"\n\n";
    let without_rust = root.replacen(table, "", 1);
    assert_ne!(without_rust, root, "the table is not in the root manifest");
    assert_eq!(
        faults_of_the_copy(&without_rust, &second),
        [
            "the root manifest has the lint tables [\"clippy\"] and the copy has [\"clippy\", \"rust\"]",
            "[workspace.lints.rust] of the root manifest has 0 entries, and it has at least 1",
            "[lints.rust] of the second crate is not the same as [workspace.lints.rust] of the root manifest"
        ]
    );
}

#[test]
fn two_entries_of_the_copy_in_the_other_order_are_a_fault() {
    // The two files parse to the same value, so only the lines see the order.
    let root =
        fs::read_to_string(repo().join("Cargo.toml")).expect("the root manifest can be read");
    let second = fs::read_to_string(repo().join(SECOND))
        .expect("the manifest of the second crate can be read");
    let pair = "unwrap_used = \"warn\"\nexpect_used = \"warn\"\n";
    let swapped = second.replacen(pair, "expect_used = \"warn\"\nunwrap_used = \"warn\"\n", 1);
    assert_ne!(
        swapped, second,
        "the two entries are not in this order in the copy"
    );
    assert_eq!(
        faults_of_the_copy(&root, &swapped),
        ["[lints.clippy] of the second crate is not the same as [workspace.lints.clippy] of the root manifest"]
    );
}
