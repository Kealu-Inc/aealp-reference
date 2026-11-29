//! What the test files of `aealp-check` share: the repository and its JSON files. A test file takes
//! them with `mod common;`.
#![warn(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "this module is shared by three test files that allow different lints, and it reports a failure with the path and does not unwrap, so a planted unwrap or expect gives the same result through each of them"
)]
#![allow(
    clippy::panic,
    reason = "a file of the repository that cannot be read or parsed stops the test with its path"
)]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The root of the repository.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The JSON document in `path`. A file that cannot be read or is not JSON panics with its path.
pub fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
