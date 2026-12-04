//! The skill `skill/aealp/SKILL.md`: the front matter that Claude Code and Cursor read, the template
//! of each exchange, the section that says how to write and check a record, and the statements that
//! it makes about the checker, which the checker of this repository must bear out. The installer
//! copies the bytes of the skill and loads nothing, so these tests are all that holds the shape of
//! the file and what it says of the checker.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use aealp_checks::d3::build_cli;
use serde_json::Value;

mod common;
use common::{read_json, repo};

// This file takes a lock (`launcher_support`) and the copy of the checker from the module and uses
// both: the tests start the checker as the copy that `first_program` makes. The first call of
// `first_program`, the test of the copy and the test of the module each hold the lock while they
// build the checker. Cargo orders two builds of one target directory itself; what the lock adds is
// the time after a build: the first call of `first_program` holds it while it copies the built
// file, and the test of the module holds it while it moves the built file aside and back, so that
// no build runs in those times. The lock belongs to this test file alone. This file uses `building`
// and `first_program` of the module, and not `target_dir` or `run_building`, which the launcher
// tests use.
#[allow(
    dead_code,
    reason = "this file uses `building` and `first_program` of the module and not `target_dir` or `run_building`, which the launcher tests use"
)]
mod launcher_support;
use launcher_support::{building, first_program};

fn skill() -> String {
    fs::read_to_string(repo().join("skill/aealp/SKILL.md")).unwrap()
}

/// The checker, built once from this workspace and copied to a file of its own. No `cargo build` of
/// another test binary replaces the copy while a test here starts it, which a lock held inside this
/// binary cannot order.
fn checker() -> PathBuf {
    first_program("skill")
}

#[test]
fn the_checker_that_the_tests_start_is_a_copy_and_not_the_built_file() {
    let copy = checker();
    let _building = building();
    let built = build_cli(&repo()).expect("the checker builds");
    assert_ne!(copy, built, "the copy is the built file itself");
    assert!(copy.is_file(), "{}", copy.display());
}

/// What the checker prints for `file` as a record of `exchange`, and its exit code.
fn check(exchange: &str, file: &str) -> (String, Option<i32>) {
    check_path(exchange, &repo().join(file))
}

fn check_path(exchange: &str, file: &std::path::Path) -> (String, Option<i32>) {
    let output = Command::new(checker())
        .args(["--exchange", exchange])
        .arg(file)
        .output()
        .unwrap();
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        output.status.code(),
    )
}

/// The text of each block of code that is marked `json`, in the order of the file.
fn json_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<Vec<&str>> = None;
    for line in text.lines() {
        match (&mut current, line) {
            (None, "```json") => current = Some(Vec::new()),
            (Some(block), "```") => {
                blocks.push(block.join("\n"));
                current = None;
            }
            (Some(block), line) => block.push(line),
            (None, _) => {}
        }
    }
    assert!(current.is_none(), "a block of code is not closed");
    blocks
}

/// The part of the skill from the line `heading` to the next heading of the same level.
fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let start = text
        .find(&format!("\n{heading}\n"))
        .unwrap_or_else(|| panic!("no heading {heading:?}"))
        .saturating_add(1);
    let body = start.saturating_add(heading.len());
    let rest = &text[body..];
    let end = rest
        .find("\n## ")
        .map_or(text.len(), |at| body.saturating_add(at));
    &text[start..end]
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
fn the_description_says_when_an_agent_uses_the_skill_and_names_the_checker() {
    let text = skill();
    let description = text.lines().nth(2).unwrap();
    for words in [
        "asked to write an AEALP 0.1 record",
        "Policy Package",
        "Evidence Record",
        "aealp-check",
    ] {
        assert!(description.contains(words), "{words}: {description}");
    }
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
fn a_handoff_whose_lineage_holds_either_reference_is_accepted_as_the_skill_says() {
    let text = skill();
    // The sentence also stands in the section on exchange A, so the bullet is read in the section
    // on exchange C: deleting it there, or writing the old rule there, fails this test.
    assert!(
        section(&text, "## Exchange C: a handoff").contains(
            "\n- `lineage` is required, with `parent_task_ref`, `prior_evidence_refs[]` or both.\n"
        ),
        "the bullet of exchange C does not say that the lineage takes either reference or both"
    );
    for file in [
        "examples/exchange-c/accepted/handoff-parent-task-only.json",
        "examples/exchange-c/accepted/handoff-derived.json",
    ] {
        assert_eq!(
            check("c", file),
            ("accepted\n".to_owned(), Some(0)),
            "{file}"
        );
    }
    assert_eq!(
        check("c", "examples/exchange-c/refused/empty-lineage.json"),
        (
            "refused: missing A8 parent-task or prior-evidence references\n".to_owned(),
            Some(1)
        )
    );
}

#[test]
fn the_item_tables_and_the_limits_are_kept() {
    let text = skill();
    for heading in [
        "## What this skill does not do",
        "## Exchange A: a task with its Policy Package",
        "## Exchange B: the work product with an Evidence Record",
        "## Exchange C: a handoff",
        "## Write and check a record",
        "## Further limits of the checker",
    ] {
        assert!(text.contains(&format!("\n{heading}\n")), "{heading}");
    }
    assert_eq!(text.matches("| Site item | Field |").count(), 2);
    for row in [
        "| 2 Task ID and intended outcome | `task_id`, `intended_outcome` |",
        "| 4 Recipient and delegated scope | `recipient.party_id`, `delegated_scope.may_change`, optional `delegated_scope.description` |",
        "| 5 Status for each requirement | `requirement_statuses[]`, each with `requirement_id`, `status`, `assigned_by` and `basis` |",
    ] {
        assert!(text.contains(row), "{row}");
    }
    for limit in [
        "It does not enforce behaviour at run time.",
        "It does not check that work stays within the stated limits.",
        "It does not check that requirement IDs are unique,",
        "It does not check that an immutable reference is immutable.",
    ] {
        assert!(text.contains(limit), "{limit}");
    }
}

/// The exchange of each template, the heading that the template stands under and the example of
/// the repository that it is.
const TEMPLATES: [(&str, &str, &str); 3] = [
    (
        "a",
        "## Exchange A: a task with its Policy Package",
        "examples/exchange-a/accepted/task-original.json",
    ),
    (
        "b",
        "## Exchange B: the work product with an Evidence Record",
        "examples/exchange-b/accepted/report-detailed.json",
    ),
    (
        "c",
        "## Exchange C: a handoff",
        "examples/exchange-c/accepted/handoff-delegated.json",
    ),
];

/// `a`, `b` and `c`, each in backticks: how the skill writes a list of names.
fn listed(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    match quoted.split_last() {
        Some((last, first)) if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

/// The strings of the array at `value`, which must be an array of strings.
fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("not an array: {value}"))
        .iter()
        .map(|item| {
            item.as_str()
                .unwrap_or_else(|| panic!("not a string: {item}"))
        })
        .collect()
}

#[test]
fn row_5_of_exchange_b_and_the_sentence_under_it_name_what_the_schema_requires() {
    let schema = read_json(&repo().join("schemas/exchange-b-report.schema.json"));
    let entry = &schema["properties"]["requirement_statuses"]["items"];
    let members = listed(&strings(&entry["required"]));
    let statuses = listed(&strings(&entry["properties"]["status"]["enum"]));
    let text = skill();
    let section = section(
        &text,
        "## Exchange B: the work product with an Evidence Record",
    );
    let row = format!(
        "| 5 Status for each requirement | `requirement_statuses[]`, each with {members} |"
    );
    assert!(section.contains(&row), "{row}");
    let statuses = format!("`status` is one of {statuses}.");
    assert!(section.contains(&statuses), "{statuses}");
    let carried = "Each entry of `requirement_statuses[]` carries `assigned_by` and `basis`.";
    assert!(section.contains(carried), "{carried}");
    // The two members that the site does not list among its nine items are required by the schema.
    assert!(members.contains("`assigned_by`") && members.contains("`basis`"));
}

#[test]
fn the_skill_has_one_template_for_each_exchange_under_its_section() {
    let text = skill();
    let blocks = json_blocks(&text);
    assert_eq!(blocks.len(), 3);
    for (exchange, heading, _) in TEMPLATES {
        let found = json_blocks(section(&text, heading));
        assert_eq!(found.len(), 1, "exchange {exchange}: {found:?}");
    }
}

#[test]
fn the_template_of_each_exchange_is_accepted_by_the_checker() {
    let text = skill();
    let dir = tempfile::tempdir().unwrap();
    for (exchange, heading, _) in TEMPLATES {
        let block = json_blocks(section(&text, heading)).remove(0);
        let file = dir.path().join(format!("template-{exchange}.json"));
        fs::write(&file, format!("{block}\n")).unwrap();
        assert_eq!(
            check_path(exchange, &file),
            ("accepted\n".to_owned(), Some(0)),
            "the template of exchange {exchange}"
        );
    }
}

#[test]
fn the_template_of_each_exchange_is_an_accepted_example_of_the_repository() {
    let text = skill();
    for (exchange, heading, example) in TEMPLATES {
        let block = json_blocks(section(&text, heading)).remove(0);
        let template: Value = serde_json::from_str(&block).unwrap();
        assert_eq!(
            template,
            read_json(&repo().join(example)),
            "the template of exchange {exchange}"
        );
        assert_eq!(check(exchange, example), ("accepted\n".to_owned(), Some(0)));
    }
}

#[test]
fn a_template_without_a_required_item_is_refused_so_that_the_test_above_measures() {
    let text = skill();
    let block = json_blocks(section(&text, TEMPLATES[0].1)).remove(0);
    let mut template: Value = serde_json::from_str(&block).unwrap();
    template.as_object_mut().unwrap().remove("task_id");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("task.json");
    fs::write(&file, template.to_string()).unwrap();
    assert_eq!(
        check_path("a", &file),
        ("refused: missing A2 task ID\n".to_owned(), Some(1))
    );
}

#[test]
fn the_section_on_writing_and_checking_a_record_says_what_to_do_in_order() {
    let text = skill();
    let part = section(&text, "## Write and check a record");
    let in_order = [
        "Write the record to the file the user names.",
        "Run `aealp-check --exchange a|b|c <file>` when `aealp-check` is on the PATH.",
        "When you are in a clone of the repository, run `cargo run -q -p aealp-check -- --exchange a|b|c <file>` instead.",
        "Fix every refusal line, and run the command again.",
        "Answer only when the command prints `accepted`.",
        "When no checker can be run, write the record all the same, and say in your answer that the record is unchecked.",
    ];
    let mut from = 0;
    for step in in_order {
        let at = part[from..]
            .find(step)
            .unwrap_or_else(|| panic!("{step:?} is not in the section, or is out of order"));
        from += at + step.len();
    }
    // The old heading is not left beside the new one.
    assert!(!text.contains("\n## Check a record\n"));
}

#[test]
fn the_command_that_the_skill_names_takes_the_exchange_letters_it_lists() {
    // `--exchange a|b|c`: each letter is a value that the command takes.
    for (exchange, _, example) in TEMPLATES {
        assert_eq!(check(exchange, example).1, Some(0), "{exchange}");
    }
    let (_, code) = check("d", "examples/exchange-a/accepted/task-original.json");
    assert_eq!(code, Some(2));
}
