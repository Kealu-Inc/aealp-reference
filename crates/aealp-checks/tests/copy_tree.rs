//! The scratch copies that the tests of the launchers and of the checks build with `copy_tree`
//! leave out the directories named `target`: the second crate of D5 is built where it stands, and
//! its build output must not be copied with its sources.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::fs;
use std::path::Path;

mod common;
use common::copy_tree;

/// The files under `root` as paths relative to it, in order.
fn files_under(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                out.push(path.strip_prefix(root).unwrap().display().to_string());
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// A tree that holds each of the `files`, each with its text in it.
fn tree_of(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in files {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, file).unwrap();
    }
    dir
}

#[test]
fn a_directory_named_target_is_not_copied_at_any_depth() {
    let from = tree_of(&[
        "keep.rs",
        "a/keep.rs",
        "a/b/keep.rs",
        "target/out.rs",
        "a/target/out.rs",
        "a/b/target/c/out.rs",
    ]);
    let to = tempfile::tempdir().unwrap();
    copy_tree(from.path(), &to.path().join("copy"));
    assert_eq!(
        files_under(&to.path().join("copy")),
        ["a/b/keep.rs", "a/keep.rs", "keep.rs"]
    );
}

#[test]
fn a_file_named_target_and_a_directory_that_only_contains_the_word_are_copied() {
    let names = [
        "target",
        "a/target",
        "targets/x.rs",
        "a/target.rs",
        "a/my-target/x.rs",
    ];
    let from = tree_of(&names);
    let to = tempfile::tempdir().unwrap();
    copy_tree(from.path(), &to.path().join("copy"));
    let mut expected: Vec<&str> = names.to_vec();
    expected.sort_unstable();
    assert_eq!(files_under(&to.path().join("copy")), expected);
}

#[test]
fn the_files_that_are_copied_keep_their_text() {
    let from = tree_of(&["a/b.rs"]);
    let to = tempfile::tempdir().unwrap();
    copy_tree(from.path(), &to.path().join("copy"));
    assert_eq!(
        fs::read_to_string(to.path().join("copy/a/b.rs")).unwrap(),
        "a/b.rs"
    );
}
