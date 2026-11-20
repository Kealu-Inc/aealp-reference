//! The skill `skill/aealp/SKILL.md`: the front matter that Claude Code and Cursor read, and the
//! statements that it makes about the checker, which the checker of this repository must bear out.
//! The installer copies the bytes of the skill and loads nothing, so these tests are all that holds
//! the shape of the file and what it says of the checker.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use aealp_checks::d3::build_cli;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn skill() -> String {
    fs::read_to_string(repo().join("skill/aealp/SKILL.md")).unwrap()
}

/// The binary of the checker, built once from this workspace.
fn checker() -> PathBuf {
    static CLI: OnceLock<PathBuf> = OnceLock::new();
    CLI.get_or_init(|| build_cli(&repo()).expect("the checker builds"))
        .clone()
}

/// What the checker prints for `file` as a record of `exchange`, and its exit code.
fn check(exchange: &str, file: &str) -> (String, Option<i32>) {
    let output = Command::new(checker())
        .args(["--exchange", exchange])
        .arg(repo().join(file))
        .output()
        .unwrap();
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        output.status.code(),
    )
}

#[test]
fn the_front_matter_is_the_name_and_the_description_between_two_lines_of_dashes() {
    let text = skill();
    let lines: Vec<&str> = text.lines().take(5).collect();
    assert_eq!(lines[0], "---");
    assert_eq!(lines[1], "name: aealp");
    assert!(
        lines[2]
            .strip_prefix("description: ")
            .is_some_and(|description| description.len() > 40),
        "{}",
        lines[2]
    );
    assert_eq!(lines[3], "---");
    // The name is the name of the directory that the installer makes, and the body begins after a
    // blank line.
    assert_eq!(lines[4], "");
}

#[test]
fn the_refusal_lines_that_the_skill_quotes_are_the_lines_that_the_checker_prints() {
    let text = skill();
    for (file, line) in [
        (
            "examples/exchange-a/refused/missing-task-id.json",
            "refused: missing A2 task ID",
        ),
        (
            "examples/exchange-a/refused/empty-requirements.json",
            "refused: missing A6 individually identified requirements (empty)",
        ),
        (
            "examples/exchange-a/changed/protocol-version-wrong.json",
            "refused: invalid A1 protocol version: expected the value \"0.1\"",
        ),
    ] {
        assert_eq!(check("a", file), (format!("{line}\n"), Some(1)), "{file}");
        assert!(text.contains(&format!("`{line}`")), "{line}");
    }
}

#[test]
fn a_handoff_whose_lineage_lacks_the_prior_evidence_is_refused_as_the_skill_says() {
    assert!(skill().contains("`lineage` is required, with `prior_evidence_refs[]`."));
    assert_eq!(
        check(
            "c",
            "examples/exchange-c/refused/missing-lineage-prior-evidence-refs.json"
        ),
        (
            "refused: missing A8 parent-task or prior-evidence references: prior evidence references\n"
                .to_owned(),
            Some(1)
        )
    );
}
