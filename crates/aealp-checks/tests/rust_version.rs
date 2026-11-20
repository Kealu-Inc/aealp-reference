//! The Rust version that the workspace declares. `rust-version` stands in `[workspace.package]` of
//! `Cargo.toml` and each crate inherits it, so that a toolchain that is too old stops at the
//! version message of cargo and not at a compiler error. The version is the highest `rust-version`
//! that a package of `Cargo.lock` declares, read from the declarations: this test does not build
//! with an older toolchain. The code needs `Option::is_none_or`, which is 1.82.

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

/// `cargo metadata` of the workspace: the packages of the lock, without a build and without the
/// network.
fn metadata() -> Value {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--locked", "--offline", "--format-version", "1"])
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
fn every_crate_declares_the_rust_version_and_the_lock_needs_no_more() {
    let metadata = metadata();
    let packages = metadata["packages"].as_array().unwrap();
    let member_ids: Vec<&str> = metadata["workspace_members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    let is_member = |package: &Value| member_ids.contains(&package["id"].as_str().unwrap());
    let members: Vec<&Value> = packages.iter().filter(|p| is_member(p)).collect();
    let names: Vec<&str> = members
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    // The package that holds this test is one of them.
    assert!(
        names.contains(&"aealp-checks"),
        "the members of the workspace are {names:?}"
    );

    let declared = members[0]["rust_version"]
        .as_str()
        .unwrap_or_else(|| panic!("{} has no rust-version", names[0]));
    for (member, name) in members.iter().zip(&names) {
        assert_eq!(member["rust_version"].as_str(), Some(declared), "{name}");
    }
    let declared = version(declared);
    // The code uses `Option::is_none_or`, which is 1.82.
    assert!(declared >= (1, 82, 0), "{declared:?}");

    // No package that cargo builds for the workspace requires more than the workspace declares,
    // and the workspace declares no more than the highest of them: a version above the lock's own
    // maximum would stop a toolchain that builds the workspace.
    let mut highest = (0, 0, 0);
    for package in packages {
        if let Some(needed) = package["rust_version"].as_str() {
            assert!(
                version(needed) <= declared,
                "{} {} requires rustc {needed}, and the workspace declares {declared:?}",
                package["name"],
                package["version"]
            );
            // The members declare the workspace's own version, so the maximum is over the others.
            if !is_member(package) {
                highest = highest.max(version(needed));
            }
        }
    }
    assert_eq!(
        declared, highest,
        "the workspace declares a version other than the highest rust-version of the packages of the lock"
    );
}
