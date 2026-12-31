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

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use aealp_checks::d3::build_cli;
use serde_json::{json, Value};

mod common;
use common::{read_json, repo};

// This file takes a lock (`build_support`) and the copy of the checker from the module and uses
// both: the tests start the checker as the copy that `first_program` makes. The first call of
// `first_program`, the test of the copy and the test of the module each hold the lock while they
// build the checker. Cargo orders two builds of one target directory itself; what the lock adds is
// the time after a build: the first call of `first_program` holds it while it copies the built
// file, and the test of the module holds it while it moves the built file aside and back, so that
// no build runs in those times. The lock belongs to this test file alone. This file uses `building`
// and `first_program` of the module, and not `target_dir`, which the tests of the second crate use.
#[allow(
    dead_code,
    reason = "this file uses `building` and `first_program` of the module and not `target_dir`, which the tests of the second crate use"
)]
mod build_support;
use build_support::{building, first_program};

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
    // A task and a handoff print the codes of exchange A, and a report prints those of exchange B.
    assert!(
        text.contains(
            "when its value is wrong. These lines are the lines of a task and of a handoff. A report prints the lines of exchange B: `refused: missing B1 task ID` when its task ID is absent and `refused: invalid B protocol version: expected the value \"0.1\"` when the protocol version that it carries is wrong. A value that breaks a pattern"
        ),
        "the skill does not say which records print the A codes and which print the B codes, each with its condition"
    );
    for (exchange, file, line) in [
        (
            "a",
            "examples/exchange-a/refused/missing-task-id.json",
            "refused: missing A2 task ID",
        ),
        (
            "a",
            "examples/exchange-a/refused/empty-requirements.json",
            "refused: missing A6 individually identified requirements (empty)",
        ),
        (
            "a",
            "examples/exchange-a/changed/protocol-version-wrong.json",
            "refused: invalid A1 protocol version: expected the value \"0.1\"",
        ),
        (
            "c",
            "examples/exchange-c/refused/missing-task-id.json",
            "refused: missing A2 task ID",
        ),
        (
            "c",
            "examples/exchange-c/refused/empty-requirements.json",
            "refused: missing A6 individually identified requirements (empty)",
        ),
        (
            "c",
            "examples/exchange-c/refused/empty-intended-outcome.json",
            "refused: missing A2 intended outcome (empty)",
        ),
        (
            "c",
            "examples/exchange-c/changed/protocol-version-wrong.json",
            "refused: invalid A1 protocol version: expected the value \"0.1\"",
        ),
        (
            "b",
            "examples/exchange-b/refused/missing-task-id.json",
            "refused: missing B1 task ID",
        ),
        (
            "b",
            "examples/exchange-b/changed/protocol-version-wrong.json",
            "refused: invalid B protocol version: expected the value \"0.1\"",
        ),
    ] {
        assert_eq!(
            check(exchange, file),
            (format!("{line}\n"), Some(1)),
            "{file}"
        );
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
fn a_derived_task_without_an_origin_is_accepted_as_a_task_and_refused_as_a_handoff_as_the_skill_says(
) {
    let text = skill();
    // The sentence stands in the section on exchange A, where the rule about `derivation` is: a
    // reader who learns the exchange there is told which exchange checks a derived task.
    assert!(
        section(&text, "## Exchange A: a task with its Policy Package").contains(
            "\nA task whose `derivation` is `derived` or `delegated` is a handoff: give each of its requirements an `origin`, as the template under \"Exchange C\" shows, and check the record with `--exchange c`, because `--exchange a` accepts such a task when no requirement has an `origin`.\n"
        ),
        "the section on exchange A does not say that a derived or delegated task is checked as a handoff"
    );
    let file = "examples/exchange-a/accepted/task-derived.json";
    let record = read_json(&repo().join(file));
    assert_eq!(record["derivation"], json!("derived"), "{file}");
    assert!(
        record["requirements"]
            .as_array()
            .unwrap()
            .iter()
            .all(|requirement| requirement.get("origin").is_none()),
        "{file} holds a requirement with an origin"
    );
    assert_eq!(
        check("a", file),
        ("accepted\n".to_owned(), Some(0)),
        "{file} as a task"
    );
    let (printed, code) = check("c", file);
    assert_eq!(code, Some(1), "{file} as a handoff");
    assert!(
        printed.lines().count() >= 1
            && printed
                .lines()
                .all(|line| line == "refused: missing C origin of an inherited requirement"),
        "{file} as a handoff printed {printed:?}"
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
        "When it is not on the PATH and you are in a clone of the repository, run `cargo run -q -p aealp-check -- --exchange a|b|c <file>` instead.",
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
fn a_checker_that_is_neither_on_the_path_nor_in_a_clone_is_asked_for_and_not_searched_for() {
    // A file that an agent finds by its name is not one that the user has named as the checker, so
    // the skill asks the user for the path instead.
    let text = skill();
    let part = flat(section(&text, "## Write and check a record"));
    let prohibition = "Do not search for a file named `aealp-check`, with find, a glob, a recursive listing or a listing of any folder except the one you work in, and do not run what you find, because a file found by its name is not one that the user has named as the checker.";
    for statement in [
        "When it is neither on the PATH nor in a clone, ask the user for the path of the checker file, and run that file as `<checker> --exchange a|b|c <file>`, where `<checker>` is the path that the user gives.",
        prohibition,
        "If the user names no path, or the file at the path does not start, no checker can be run.",
    ] {
        assert!(part.contains(statement), "{statement:?} is not in the section");
    }
    // The words of the instruction that this turn replaced, as they stood on main, backticks
    // included.
    for old in [
        "look for a file named",
        "in the directories where your organization installs its tools",
        "a `bin` directory of the project",
    ] {
        assert!(!text.contains(old), "{old:?} is still in the skill");
    }
    // Step 2 holds no search instruction in other words: once the sentence that forbids the
    // search is taken out, no word of searching and no install directory is left in it.
    let from = part
        .find("2. Run `aealp-check")
        .expect("step 2 is in the section");
    let to = part
        .find("3. Fix every refusal line")
        .expect("step 3 is in the section");
    let step = part[from..to].replace(prohibition, "");
    assert_eq!(
        search_words_in(&step),
        Vec::<&str>::new(),
        "step 2 holds a word outside the sentence that forbids the search"
    );
    // The same list finds a step 2 that allows a listing of folders or a glob.
    let allowing = format!("{step} Take a listing of the folders, or expand a glob.");
    assert_eq!(search_words_in(&allowing), ["glob", "listing", "folders"]);
}

/// The words that step 2 of the skill may not hold outside the sentence that forbids the search.
const SEARCH_WORDS: &[&str] = &[
    "search",
    "look for",
    "locate",
    "scan",
    "find",
    "discover",
    "directories",
    "/usr/local/bin",
    "~/.local/bin",
    "PATH variable",
    "glob",
    "listing",
    "folders",
];

/// The words of `SEARCH_WORDS` that `step` holds, in the order of the list.
fn search_words_in(step: &str) -> Vec<&'static str> {
    SEARCH_WORDS
        .iter()
        .copied()
        .filter(|word| step.contains(*word))
        .collect()
}

#[test]
fn a_clone_with_the_checker_on_the_path_runs_the_path_form_and_not_the_cargo_form() {
    // A rule that allows the checker may allow only the form that the checker is installed as. An
    // agent in a clone where `aealp-check` is also on the PATH runs the PATH form first, and the cargo
    // form is for a clone where it is not on the PATH, so a rule that allows the PATH form alone
    // does not stop the agent twice at the cargo form with the PATH form untried.
    let text = skill();
    let part = flat(section(&text, "## Write and check a record"));
    assert!(
        part.contains(
            "When it is not on the PATH and you are in a clone of the repository, run `cargo run"
        ),
        "the cargo form is not given for a clone where the checker is not on the PATH"
    );
    assert!(
        !part.contains("When you are in a clone of the repository, run `cargo run"),
        "the cargo form is still given for every clone"
    );
}

#[test]
fn a_call_that_a_rule_stops_is_not_a_run_of_the_checker_and_the_plain_form_is_run_again() {
    // A rule that allows the checker may allow only the command typed as step 2 gives it. A call in
    // another form can be stopped by such a rule, and a stopped call has not run the checker, so
    // the skill says to run the plain form again, and that a second stop leaves no checker to run.
    let text = skill();
    let part = flat(section(&text, "## Write and check a record"));
    let plain = "Type each form as it is written above, as one plain command in a call of its own: write the record to its file in an earlier call, and then run the checker alone, with no `cd` or other command before it, no pipe or redirect after it, and no path added in front of `aealp-check` or `cargo`, because a rule that allows the checker may allow only that form.";
    let stopped = "A call that a permission rule stops is not a run of the checker: run the plain form again, and if a rule stops that too, no checker can be run.";
    for statement in [plain, stopped] {
        assert!(
            part.contains(statement),
            "{statement:?} is not in the section"
        );
    }
    // Both stand in step 2: after the three forms of the command and before the sentence that
    // forbids the search, in this order.
    let from = part
        .find("2. Run `aealp-check")
        .expect("step 2 is in the section");
    let to = part
        .find("3. Fix every refusal line")
        .expect("step 3 is in the section");
    let step = &part[from..to];
    let at = |needle: &str| {
        step.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} is not in step 2"))
    };
    assert!(at("is on the PATH.") < at("When it is not on the PATH and you are in a clone"));
    assert!(
        at("When it is not on the PATH and you are in a clone")
            < at("When it is neither on the PATH nor in a clone")
    );
    assert!(at("When it is neither on the PATH nor in a clone") < at(plain));
    assert!(at(plain) < at(stopped));
    assert!(at(stopped) < at("Do not search for a file named"));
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

// The statements of the skill about what the checker refuses and accepts. Each test below finds
// the statement in the skill, so that a change of its words fails the test; where the statement
// lists names, it compares the names on each side of the statement with the table of this file, so
// that a name added, taken out or moved to the other side fails the test too. It runs the checker
// on a copy of a template with one value changed, so that a statement that the checker no longer
// bears out fails as well.

/// The text with each run of white space turned into one space, so that a statement is found
/// wherever the file breaks its lines.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The names that stand in backticks in `part`.
fn names_in(part: &str) -> BTreeSet<&str> {
    part.split('`').skip(1).step_by(2).collect()
}

/// The names of `fields`.
fn names_of(fields: &[Field]) -> BTreeSet<&'static str> {
    fields.iter().map(|(name, _, _)| *name).collect()
}

/// The bullet of `part` whose text starts with `start`, as one line.
fn bullet<'a>(part: &'a str, start: &str) -> &'a str {
    let head = format!("- {start}");
    part.lines()
        .find(|line| line.starts_with(&head))
        .unwrap_or_else(|| panic!("no bullet starts with {start:?}"))
}

/// The template of `exchange`, as the skill gives it, with the value at the JSON pointer `pointer`
/// replaced by `value`.
fn template_with(exchange: &str, pointer: &str, value: Value) -> Value {
    let text = skill();
    let heading = TEMPLATES
        .iter()
        .find(|(letter, _, _)| *letter == exchange)
        .unwrap_or_else(|| panic!("no template for exchange {exchange}"))
        .1;
    let mut record: Value =
        serde_json::from_str(&json_blocks(section(&text, heading)).remove(0)).unwrap();
    *record.pointer_mut(pointer).unwrap_or_else(|| {
        panic!("no value at {pointer} in the template of exchange {exchange}")
    }) = value;
    record
}

/// What the checker prints for `record` as a record of `exchange`, and its exit code.
fn verdict(exchange: &str, record: &Value) -> (String, Option<i32>) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("record.json");
    fs::write(&file, record.to_string()).unwrap();
    check_path(exchange, &file)
}

/// What the checker prints for an accepted record, and its exit code.
fn accepted() -> (String, Option<i32>) {
    ("accepted\n".to_owned(), Some(0))
}

/// What the checker prints for a value that breaks the pattern of an id.
const SPACE_REFUSED: &str = "does not match the pattern ^\\S+$";

/// A field that the skill lists, with the name that the skill gives it, the exchange of the
/// template that holds it and the JSON pointer of the field in that template.
type Field = (&'static str, &'static str, &'static str);

/// The fields that the skill says a task or a handoff takes as one token without a space.
const ONE_TOKEN_OF_A_TASK: &[Field] = &[
    ("record_id", "a", "/record_id"),
    ("task_id", "a", "/task_id"),
    ("party_id", "a", "/policy_authority/party_id"),
    ("party_id", "a", "/recipient/party_id"),
    ("policy_id", "a", "/policy/policy_id"),
    ("policy.immutable_ref", "a", "/policy/immutable_ref"),
    ("requirement_id", "a", "/requirements/0/requirement_id"),
    (
        "requirement_ids",
        "a",
        "/expected_evidence/0/requirement_ids/0",
    ),
    ("lineage.parent_task_ref", "c", "/lineage/parent_task_ref"),
    (
        "lineage.prior_evidence_refs",
        "c",
        "/lineage/prior_evidence_refs/0",
    ),
    ("origin.policy_id", "c", "/requirements/0/origin/policy_id"),
    (
        "origin.immutable_ref",
        "c",
        "/requirements/0/origin/immutable_ref",
    ),
    ("origin.task_id", "c", "/requirements/0/origin/task_id"),
    (
        "origin.requirement_id",
        "c",
        "/requirements/0/origin/requirement_id",
    ),
];

/// The fields that the skill says a task or a handoff may hold with spaces.
const TEXT_OF_A_TASK: &[Field] = &[
    ("text", "a", "/requirements/0/text"),
    ("scope", "a", "/requirements/0/scope"),
    ("reference", "a", "/requirements/0/reference"),
    ("verification", "a", "/requirements/0/verification"),
    (
        "enforcement.control",
        "a",
        "/requirements/0/enforcement/control",
    ),
];

/// The fields that the skill says a report takes as one token without a space.
const ONE_TOKEN_OF_A_REPORT: &[Field] = &[
    ("record_id", "b", "/record_id"),
    ("task_id", "b", "/task_id"),
    ("run_id", "b", "/run_id"),
    ("attempt_id", "b", "/attempt_id"),
    ("policy_id", "b", "/policy_addressed/policy_id"),
    ("immutable_ref", "b", "/policy_addressed/immutable_ref"),
    ("party_id", "b", "/issuer/party_id"),
    (
        "requirement_id",
        "b",
        "/requirement_statuses/0/requirement_id",
    ),
    ("assigned_by", "b", "/requirement_statuses/0/assigned_by"),
    ("artifact_id", "b", "/input_artifacts/0/artifact_id"),
    ("digest", "b", "/input_artifacts/0/digest"),
    ("supporting_record_refs", "b", "/supporting_record_refs/0"),
    ("parent_evidence_refs", "b", "/parent_evidence_refs/0"),
    ("input_evidence_refs", "b", "/input_evidence_refs/0"),
];

/// The fields that the skill says a report may hold with spaces.
const TEXT_OF_A_REPORT: &[Field] = &[
    ("issuer.relationship", "b", "/issuer/relationship"),
    ("method", "b", "/method"),
    ("basis", "b", "/requirement_statuses/0/basis"),
    (
        "exceptions_and_limitations",
        "b",
        "/exceptions_and_limitations/0",
    ),
];

/// The six lists of a report that the skill says may be empty.
const SIX_LISTS: [&str; 6] = [
    "input_artifacts",
    "output_artifacts",
    "supporting_record_refs",
    "exceptions_and_limitations",
    "parent_evidence_refs",
    "input_evidence_refs",
];

/// The names that `statement` lists before its refusal sentence are the names of `ones` and no
/// others, the names that it lists after it are the names of `texts` and no others, and the
/// checker refuses a space in each field of `ones` and accepts spaces in each field of `texts`.
fn spaces_are_refused_and_accepted_as_stated(statement: &str, ones: &[Field], texts: &[Field]) {
    let (before, after) = statement
        .split_once("The checker refuses a space in any of them.")
        .unwrap_or_else(|| panic!("the statement has no refusal sentence: {statement}"));
    assert!(after.contains("may hold spaces."), "{statement}");
    assert_eq!(
        names_in(before),
        names_of(ones),
        "the names before the refusal sentence: {statement}"
    );
    assert_eq!(
        names_in(after),
        names_of(texts),
        "the names after the refusal sentence: {statement}"
    );
    for (name, exchange, pointer) in ones {
        let (out, code) = verdict(exchange, &template_with(exchange, pointer, json!("x y")));
        assert!(
            code == Some(1) && out.starts_with("refused: invalid ") && out.contains(SPACE_REFUSED),
            "{name} at {pointer}: {out:?} {code:?}"
        );
    }
    for (name, exchange, pointer) in texts {
        let record = template_with(exchange, pointer, json!("a b c"));
        assert_eq!(
            verdict(exchange, &record),
            accepted(),
            "{name} at {pointer}"
        );
    }
}

#[test]
fn a_task_takes_each_listed_id_as_one_token_and_holds_spaces_in_its_text_fields() {
    let text = skill();
    let statement = bullet(
        section(&text, TEMPLATES[0].1),
        "Write each of these fields as one token without a space:",
    );
    spaces_are_refused_and_accepted_as_stated(statement, ONE_TOKEN_OF_A_TASK, TEXT_OF_A_TASK);
}

#[test]
fn a_report_takes_each_listed_id_as_one_token_and_holds_spaces_in_its_text_fields() {
    let text = skill();
    let statement = bullet(
        section(&text, TEMPLATES[1].1),
        "Write each of these fields of a report as one token without a space:",
    );
    spaces_are_refused_and_accepted_as_stated(statement, ONE_TOKEN_OF_A_REPORT, TEXT_OF_A_REPORT);
}

#[test]
fn six_lists_of_a_report_may_be_empty_and_its_statuses_may_not() {
    let text = skill();
    let statement = bullet(section(&text, TEMPLATES[1].1), "Six lists may be empty:");
    // The names of the first sentence are the six lists and no others.
    let (lists, _) = statement
        .split_once('.')
        .unwrap_or_else(|| panic!("the statement has no sentence: {statement}"));
    assert_eq!(
        names_in(lists),
        BTreeSet::from(SIX_LISTS),
        "the lists that the statement names: {statement}"
    );
    for name in SIX_LISTS {
        let record = template_with("b", &format!("/{name}"), json!([]));
        assert_eq!(verdict("b", &record), accepted(), "{name}");
    }
    assert!(
        statement.contains(
            "`requirement_statuses` may not be empty: the checker refuses a report that has no status."
        ),
        "{statement}"
    );
    let record = template_with("b", "/requirement_statuses", json!([]));
    assert_eq!(
        verdict("b", &record),
        (
            "refused: missing B5 status for each requirement (empty)\n".to_owned(),
            Some(1)
        )
    );
}

#[test]
fn a_basis_may_name_the_section_of_the_verdict_text_and_the_example_report_shows_it() {
    let text = skill();
    let statement = flat(bullet(
        section(&text, TEMPLATES[1].1),
        "Give `assigned_by` and `basis` for each status",
    ));
    for stated in [
        "this skill advises that the `basis` may name the section of that text that states it",
        "for example `Verdict text, section Findings, item 2.`",
        "and need not repeat the text; the site does not require this.",
        "When a basis names a section, this skill advises that the report names that text among its `output_artifacts`, as the example does; the site does not require this.",
        "The checker does not check that the named section exists, and it does not check that `output_artifacts` names that text: it accepts a report whose `output_artifacts` is empty.",
        "`examples/exchange-b/accepted/report-basis-in-verdict.json` is a report whose bases do this.",
    ] {
        assert!(statement.contains(stated), "{stated}");
    }
    let example = "examples/exchange-b/accepted/report-basis-in-verdict.json";
    assert_eq!(check("b", example), accepted());
    // Each basis of the example starts with the name of the verdict text and a section; the test
    // reads that prefix and does not compare the basis with any verdict text.
    let report = read_json(&repo().join(example));
    let statuses = report["requirement_statuses"].as_array().unwrap();
    assert!(statuses.len() >= 2, "{statuses:?}");
    for status in statuses {
        let basis = status["basis"].as_str().unwrap();
        assert!(basis.starts_with("Verdict text, section "), "{basis}");
    }
    // The text that the bases name is an output of the report.
    let outputs = report["output_artifacts"].as_array().unwrap();
    assert!(
        outputs.iter().any(|o| o["artifact_id"]
            .as_str()
            .unwrap()
            .ends_with("review-verdict")),
        "{outputs:?}"
    );
    // A copy with one basis cut is refused, so that the check above measures.
    let mut cut = report.clone();
    cut["requirement_statuses"][1]
        .as_object_mut()
        .unwrap()
        .remove("basis");
    assert_eq!(
        verdict("b", &cut),
        (
            "refused: missing B5 status for each requirement: basis\n".to_owned(),
            Some(1)
        )
    );
    // The text that the bases name is not looked up in `output_artifacts` either: a copy of the example
    // whose list is empty is accepted, which is what the skill says.
    let mut unlisted = report.clone();
    unlisted["output_artifacts"] = json!([]);
    assert_eq!(verdict("b", &unlisted), accepted());
    // A list that is not empty and names other outputs only is accepted as well, so the checker asks
    // neither that the list names that text nor that the list is empty.
    let mut other = report.clone();
    other["output_artifacts"] = json!([{ "artifact_id": "artifact-other-output" }]);
    assert_eq!(verdict("b", &other), accepted());
    // The section that a basis names is not looked up: one that does not exist is accepted.
    let mut absent = report;
    absent["requirement_statuses"][0]["basis"] =
        json!("Verdict text, section That does not exist.");
    assert_eq!(verdict("b", &absent), accepted());
}

#[test]
fn an_output_that_does_not_exist_yet_is_named_by_its_place_with_no_digest() {
    let text = skill();
    let statement = flat(bullet(
        section(&text, TEMPLATES[1].1),
        "When an output does not exist yet at the time you check the report",
    ));
    for stated in [
        "give it an `artifact_id` that names the place where it will exist, as one token, give no `digest`",
        "The checker does not check that `exceptions_and_limitations` names the output: it accepts a report whose list is empty.",
    ] {
        assert!(statement.contains(stated), "{stated}");
    }
    let named = json!([{ "artifact_id": "Kealu-Inc/example-repo#7357/the-review-object-that-holds-this-report" }]);
    assert_eq!(
        verdict("b", &template_with("b", "/output_artifacts", named)),
        accepted()
    );
    // The place is one token: a name with spaces is refused.
    let spaced = json!([{ "artifact_id": "the review that will hold it" }]);
    let (out, code) = verdict("b", &template_with("b", "/output_artifacts", spaced));
    assert!(code == Some(1) && out.contains(SPACE_REFUSED), "{out:?}");
}

#[test]
fn a_placeholder_and_a_time_in_the_future_are_accepted_as_the_skill_says() {
    let text = skill();
    let limits = section(&text, "## Further limits of the checker");
    let stated = "- It does not check that a value is real: a placeholder such as `TODO` in `basis`, or a timestamp later than the present time, is accepted.";
    assert!(limits.contains(stated), "{limits}");
    let mut record = template_with("b", "/requirement_statuses/0/basis", json!("TODO"));
    record["timestamps"]["completed_at"] = json!("2099-01-01T00:00:00Z");
    record["timestamps"]["issued_at"] = json!("2099-01-02T00:00:00Z");
    assert_eq!(verdict("b", &record), accepted());
    // A time that is not a date and a time is still refused.
    let (out, code) = verdict(
        "b",
        &template_with("b", "/timestamps/issued_at", json!("tomorrow")),
    );
    assert!(
        code == Some(1) && out.starts_with("refused: invalid B7 timestamps"),
        "{out:?}"
    );
}

#[test]
fn a_control_is_any_text_with_a_character_other_than_white_space_and_a_blank_one_is_refused() {
    let text = skill();
    let limits = section(&text, "## Further limits of the checker");
    let stated = "- It does not check that the control named in `enforcement.control` exists or runs: any text that holds a character other than white space is accepted.";
    assert!(limits.contains(stated), "{limits}");
    let pointer = "/requirements/0/enforcement/control";
    let record = template_with("a", pointer, json!("no such control anywhere"));
    assert_eq!(verdict("a", &record), accepted());
    for blank in ["", "  ", "\t", "\n", " \t\n "] {
        let (out, code) = verdict("a", &template_with("a", pointer, json!(blank)));
        assert!(
            code == Some(1)
                && out.starts_with("refused:")
                && out.contains("implementing control of a deterministic obligation"),
            "{blank:?}: {out:?} {code:?}"
        );
    }
}

#[test]
fn the_refusal_lines_for_an_empty_string_and_an_empty_list_are_the_lines_the_skill_quotes() {
    let text = flat(&skill());
    for (pointer, value, line) in [
        (
            "/requirements",
            json!(""),
            "refused: invalid A6 individually identified requirements: expected array",
        ),
        (
            "/requirements",
            Value::Null,
            "refused: invalid A6 individually identified requirements: expected array",
        ),
        (
            "/requirements",
            json!([]),
            "refused: missing A6 individually identified requirements (empty)",
        ),
        (
            "/intended_outcome",
            json!(""),
            "refused: missing A2 intended outcome (empty)",
        ),
    ] {
        assert_eq!(
            verdict("a", &template_with("a", pointer, value)),
            (format!("{line}\n"), Some(1)),
            "{pointer}"
        );
        assert!(text.contains(&format!("`{line}`")), "{line}");
    }
    for stated in [
        "when it is present and is an empty list,",
        "when `requirements` is not a list, such as an empty string,",
        "when `intended_outcome` is an empty string,",
    ] {
        assert!(text.contains(stated), "{stated}");
    }
}

#[test]
fn an_id_with_a_space_prints_the_pattern_and_an_empty_lineage_prints_the_missing_form() {
    let text = flat(&skill());
    let stated = "A value that breaks a pattern prints the pattern, such as `does not match the pattern ^\\S+$` for an id with a space, and a `lineage` that is an empty object prints the missing form without `(empty)`.";
    assert!(text.contains(stated), "{stated}");
    let (out, code) = verdict("a", &template_with("a", "/record_id", json!("rec a 1")));
    assert!(code == Some(1) && out.contains(SPACE_REFUSED), "{out:?}");
    assert_eq!(
        verdict("c", &template_with("c", "/lineage", json!({}))),
        (
            "refused: missing A8 parent-task or prior-evidence references\n".to_owned(),
            Some(1)
        )
    );
}

#[test]
fn the_checks_that_the_skill_says_the_checker_does_not_make_are_not_made() {
    let text = skill();
    let limits = section(&text, "## Further limits of the checker");
    for stated in [
        "- It does not check that requirement IDs are unique, that `requirement_ids` of `expected_evidence[]` name requirements of the same record, that a reference can be resolved, or that timestamps are in order.",
        "- It does not check that an immutable reference is immutable.",
    ] {
        assert!(limits.contains(stated), "{stated}");
    }
    assert!(
        flat(&text).contains("The checker accepts a label such as `latest` and does not check that a reference is immutable"),
        "the statement on a label as a reference is not in the skill"
    );
    // A requirement id that stands twice.
    let mut task = template_with("a", "/task_id", json!("task-0001"));
    let first = task["requirements"][0].clone();
    task["requirements"].as_array_mut().unwrap().push(first);
    assert_eq!(verdict("a", &task), accepted(), "a requirement id twice");
    // An expected evidence that names a requirement that the task does not have.
    let unknown = template_with(
        "a",
        "/expected_evidence/0/requirement_ids/0",
        json!("req-not-in-the-task"),
    );
    assert_eq!(verdict("a", &unknown), accepted(), "an unknown requirement");
    // A label as the immutable reference, and a reference that nothing can resolve.
    let label = template_with("a", "/policy/immutable_ref", json!("latest"));
    assert_eq!(verdict("a", &label), accepted(), "a label");
    let unresolved = template_with(
        "a",
        "/requirements/0/reference",
        json!("no such document, no such rule"),
    );
    assert_eq!(verdict("a", &unresolved), accepted(), "a reference");
    // Timestamps that are not in order.
    let mut report = template_with("b", "/timestamps/started_at", json!("2026-11-19T10:09:00Z"));
    report["timestamps"]["completed_at"] = json!("2026-11-19T10:05:00Z");
    assert_eq!(verdict("b", &report), accepted(), "timestamps out of order");
}
