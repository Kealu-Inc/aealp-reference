//! What the test files of `aealp-checks` share: the repository, a copy of a directory tree, the
//! scratch copy that D2 reads, and JSON files. A test file takes them with `mod common;`, and uses
//! some of them. The tests of the launchers of D3, D4 and D5 add `launcher_support`.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The root of the repository.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Copies the directory `from` and everything below it to `to`, which is created. `fs::copy`
/// keeps the permission bits, so an executable file stays executable.
pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Copies `schemas/`, `examples/` and the two lists of `checks/` into the directory `root`, which
/// exists: what D2 reads.
pub fn fill_scratch(root: &Path) {
    for part in ["schemas", "examples"] {
        copy_tree(&repo().join(part), &root.join(part));
    }
    fs::create_dir(root.join("checks")).unwrap();
    for list in ["site-items.json", "chosen-items.json"] {
        fs::copy(
            repo().join("checks").join(list),
            root.join("checks").join(list),
        )
        .unwrap();
    }
}

/// The JSON document in `path`. A file that cannot be read or is not JSON panics with its path.
pub fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Writes `value` to `path` as indented JSON.
pub fn write_json(path: &Path, value: &Value) {
    let text = serde_json::to_string_pretty(value).unwrap();
    fs::write(path, text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}
