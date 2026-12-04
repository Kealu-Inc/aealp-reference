//! What the test files of `aealp-checks` share: the repository, a copy of a directory tree, the
//! copy of `schemas/` and `examples/` that D3 and D4 read, the scratch copy that D2 reads (that
//! one and the two lists of `checks/`), and JSON files. A test file takes them with `mod common;`,
//! and uses some of them. The tests of the launchers of D2 to D7, of the second crate and of the
//! skill (`launcher` and `launcher_d3` to `launcher_d7`, `second_crate` and `skill`) add
//! `launcher_support`.
#![allow(
    dead_code,
    reason = "each test file takes this module and uses some of its helpers, so the rest read as unused in that file"
)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a helper shared by the test files reports a failure by panicking"
)]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The root of the repository.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Copies the directory `from` and everything below it to `to`, which is created, except the
/// directories named `target`: a crate that is built where it stands, as the second crate of D5 is,
/// holds its build output in one, and a scratch copy has no use for it. `fs::copy` keeps the
/// permission bits, so an executable file stays executable.
pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if entry.file_name() != "target" {
                copy_tree(&entry.path(), &target);
            }
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Copies `schemas/` and `examples/` into the directory `root`, which exists: what D3 and D4
/// read, and no `checks/`.
pub fn fill_schemas_and_examples(root: &Path) {
    for part in ["schemas", "examples"] {
        copy_tree(&repo().join(part), &root.join(part));
    }
}

/// Copies `schemas/`, `examples/` and the two lists of `checks/` into the directory `root`, which
/// exists: what D2 reads.
pub fn fill_scratch(root: &Path) {
    fill_schemas_and_examples(root);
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

// The places that hold directories of allowed names and nothing else: `examples/` and the
// directory of each exchange, the directory of the acknowledgement last. Each is named here, for a
// test that reads some of them and not all, and `STRAY_PLACES` below lists all five.
pub const STRAY_EXAMPLES: &str = "examples";
pub const STRAY_EXCHANGE_A: &str = "examples/exchange-a";
pub const STRAY_EXCHANGE_B: &str = "examples/exchange-b";
pub const STRAY_EXCHANGE_C: &str = "examples/exchange-c";
pub const STRAY_EXCHANGE_ACK: &str = "examples/exchange-ack";

/// All the places of [`STRAY_EXAMPLES`] to [`STRAY_EXCHANGE_ACK`]. D3 reads the places of A and C,
/// D4 that of B, and D2 and D5 read all of them.
pub const STRAY_PLACES: [&str; 5] = [
    STRAY_EXAMPLES,
    STRAY_EXCHANGE_A,
    STRAY_EXCHANGE_B,
    STRAY_EXCHANGE_C,
    STRAY_EXCHANGE_ACK,
];

/// Whether a line that a check prints may not hold `c`: a control character, or U+2028 or U+2029,
/// which `char::is_control` does not name and which a reader that splits lines on them takes for an
/// end of a line. A test that asserts that a line holds none of them asserts it with this.
pub fn is_control_or_separator(c: char) -> bool {
    c.is_control() || c == '\u{2028}' || c == '\u{2029}'
}

/// Puts one entry of each kind that no check allows into `place` below `root`: a file, a
/// directory, a symbolic link to a directory and a symbolic link to nothing. Returns the path of
/// each below `root`, in the order in which a check lists them.
pub fn plant_strays(root: &Path, place: &str) -> Vec<String> {
    let dir = root.join(place);
    fs::write(dir.join("stray-file"), "").unwrap();
    fs::create_dir(dir.join("stray-dir")).unwrap();
    std::os::unix::fs::symlink(root.join("schemas"), dir.join("stray-link")).unwrap();
    std::os::unix::fs::symlink("nowhere", dir.join("stray-dangling")).unwrap();
    ["stray-dangling", "stray-dir", "stray-file", "stray-link"]
        .iter()
        .map(|name| format!("{place}/{name}"))
        .collect()
}

/// The directory that a toolchain variable names in the environment of the test: `CARGO_HOME` or
/// `RUSTUP_HOME` as it is set, or the directory below the `HOME` of the test that it defaults to. A
/// test that starts a program under a `HOME` of its own passes both on, because `cargo` takes both
/// from `HOME` when they are not set.
pub fn toolchain(variable: &str, default: &str) -> PathBuf {
    match std::env::var_os(variable).filter(|v| !v.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => PathBuf::from(std::env::var_os("HOME").expect("HOME is not set")).join(default),
    }
}
