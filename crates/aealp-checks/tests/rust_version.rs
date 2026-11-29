//! The Rust version that the workspace declares. `rust-version` stands in `[workspace.package]` of
//! `Cargo.toml` and each crate of the workspace inherits it, so that a toolchain that is too old
//! stops at the version message of cargo and not at a compiler error. The second crate of D5 is
//! outside the workspace, with a `Cargo.lock` of its own, and declares the same version in its own
//! manifest: this test holds it to the version of the workspace. The version is the highest
//! `rust-version` that a package of either lock declares, read from the declarations: this test does
//! not build with an older toolchain. The code needs `Option::is_none_or`, which is 1.82.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::process::Command;

use serde_json::Value;

mod common;
use common::repo;

/// The numbers of a Rust version such as `1.88`, `1.88.0` or `1.71.1`, with a missing patch as 0.
fn version(text: &str) -> (u64, u64, u64) {
    let mut numbers = text.split('.').map(|part| part.parse::<u64>().expect(text));
    let mut next = || numbers.next().unwrap_or(0);
    (next(), next(), next())
}

/// The manifest of the second crate, which is outside the workspace.
const SECOND: &str = "crates/aealp-second-check/Cargo.toml";

/// `cargo metadata` of the workspace that the manifest `manifest` below the root belongs to: the
/// packages of its lock, without a build and without the network.
fn metadata(manifest: &str) -> Value {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--locked", "--offline", "--format-version", "1"])
        .args(["--manifest-path", manifest])
        .current_dir(repo())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn the_version_parser_reads_the_forms_of_cargo() {
    assert_eq!(version("1.88"), (1, 88, 0));
    assert_eq!(version("1.88.0"), (1, 88, 0));
    assert_eq!(version("1.71.1"), (1, 71, 1));
    assert!(version("1.9") < version("1.82"));
    assert!(version("1.82") < version("1.88.0"));
}

#[test]
fn every_crate_declares_the_rust_version_and_the_locks_need_no_more() {
    // The workspace, and the second crate with the lock of its own: each document names its own
    // members, and the packages that are not members are the ones from the registry.
    let documents = [metadata("Cargo.toml"), metadata(SECOND)];
    let mut members: Vec<&Value> = Vec::new();
    let mut others: Vec<&Value> = Vec::new();
    for document in &documents {
        let member_ids: Vec<&str> = document["workspace_members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap())
            .collect();
        for package in document["packages"].as_array().unwrap() {
            if member_ids.contains(&package["id"].as_str().unwrap()) {
                members.push(package);
            } else {
                others.push(package);
            }
        }
    }
    let names: Vec<&str> = members
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    // The package that holds this test is one of them, and so is the second crate.
    for expected in ["aealp-checks", "aealp-second-check"] {
        assert!(
            names.contains(&expected),
            "the members are {names:?}, and {expected} is not among them"
        );
    }

    let declared = members[0]["rust_version"]
        .as_str()
        .unwrap_or_else(|| panic!("{} has no rust-version", names[0]));
    for (member, name) in members.iter().zip(&names) {
        assert_eq!(member["rust_version"].as_str(), Some(declared), "{name}");
    }
    let declared = version(declared);
    // The code uses `Option::is_none_or`, which is 1.82.
    assert!(declared >= (1, 82, 0), "{declared:?}");

    // No package that cargo builds for the workspace or for the second crate requires more than they
    // declare, and they declare no more than the highest of them: a version above the lock's own
    // maximum would stop a toolchain that builds them.
    let mut highest = (0, 0, 0);
    for package in members.iter().chain(&others) {
        if let Some(needed) = package["rust_version"].as_str() {
            assert!(
                version(needed) <= declared,
                "{} {} requires rustc {needed}, and the workspace declares {declared:?}",
                package["name"],
                package["version"]
            );
        }
    }
    // The members declare the version themselves, so the maximum is over the others.
    for package in &others {
        if let Some(needed) = package["rust_version"].as_str() {
            highest = highest.max(version(needed));
        }
    }
    assert_eq!(
        declared, highest,
        "the workspace declares a version other than the highest rust-version of the packages of the locks"
    );
}
