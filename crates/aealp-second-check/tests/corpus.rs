//! Runs the built program over every case of the corpus of examples and compares what it prints and its exit
//! code with what the specification says for that case.
//!
//! Each exchange and level is one test, and a test lists every case that differs, by name, before it fails.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use common::{repository_root, run, stderr_of, stdout_of};

/// The three kinds of directory of the corpus, which differ in where the expectation comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    /// The record is accepted and has no expect file.
    Accepted,
    /// The expect file names the item that was removed or emptied.
    Refused,
    /// The expect file gives the verdict, and the item and reason that it needs.
    Changed,
}

struct Case {
    /// The path of the record from the corpus, which names the case in a failure.
    name: String,
    directory: &'static str,
    arguments: Vec<&'static str>,
    file: PathBuf,
    lines: Vec<String>,
    exit_code: i32,
}

fn examples_root() -> PathBuf {
    repository_root().join("examples")
}

/// The records of a directory: every file that ends in `.json` and not in `.expect.json`, in name order.
fn records_in(directory: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|problem| panic!("{} cannot be listed: {problem}", directory.display()));
    let mut records: Vec<PathBuf> = entries
        .map(|entry| entry.expect("a directory entry can be read").path())
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            name.ends_with(".json") && !name.ends_with(".expect.json")
        })
        .collect();
    records.sort();
    records
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|problem| panic!("{} cannot be read: {problem}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|problem| panic!("{} is not JSON: {problem}", path.display()))
}

fn expect_path(record: &Path) -> PathBuf {
    record.with_extension("expect.json")
}

fn text_of<'a>(expect: &'a Value, key: &str, record: &Path) -> &'a str {
    expect[key]
        .as_str()
        .unwrap_or_else(|| panic!("{} has no text under {key}", expect_path(record).display()))
}

fn name_of(record: &Path) -> String {
    let relative = record.strip_prefix(examples_root()).unwrap_or(record);
    relative.display().to_string()
}

fn missing_line(item: &str) -> String {
    format!("refused: missing {item}")
}

/// The lines for a case of `changed/`, and for the expect file beside a lighter report that is read at the
/// detailed level.
fn lines_for_verdict(expect: &Value, record: &Path) -> Vec<String> {
    let item = || text_of(expect, "item", record).to_string();
    match text_of(expect, "verdict", record) {
        "accepted" => vec!["accepted".to_string()],
        "invalid" => vec![format!(
            "refused: invalid {}: {}",
            item(),
            text_of(expect, "reason", record)
        )],
        "empty" => vec![format!("{} (empty)", missing_line(&item()))],
        "missing" => vec![missing_line(&item())],
        other => panic!(
            "{} has the unknown verdict {other}",
            expect_path(record).display()
        ),
    }
}

/// The lines for a case of `refused/`. An item that is emptied and is an object has lost its members, which the
/// specification prints as missing without the word empty.
fn lines_for_refusal(expect: &Value, record: &Path) -> Vec<String> {
    let item = text_of(expect, "item", record);
    match text_of(expect, "change", record) {
        "removed" => vec![missing_line(item)],
        "emptied" => {
            let pointer = text_of(expect, "pointer", record);
            let emptied = read_json(record);
            match emptied.pointer(pointer) {
                Some(Value::Object(_)) => vec![missing_line(item)],
                Some(_) => vec![format!("{} (empty)", missing_line(item))],
                None => panic!(
                    "{} does not hold the emptied item {pointer}",
                    record.display()
                ),
            }
        }
        other => panic!(
            "{} has the unknown change {other}",
            expect_path(record).display()
        ),
    }
}

fn case(
    record: &Path,
    directory: &'static str,
    arguments: &[&'static str],
    lines: Vec<String>,
) -> Case {
    let exit_code = if lines == ["accepted"] { 0 } else { 1 };
    Case {
        name: name_of(record),
        directory,
        arguments: arguments.to_vec(),
        file: record.to_path_buf(),
        lines,
        exit_code,
    }
}

/// The cases of one directory, read at the exchange and level that the arguments name.
fn cases_in(directory: &'static str, role: Role, arguments: &[&'static str]) -> Vec<Case> {
    records_in(&examples_root().join(directory))
        .iter()
        .map(|record| {
            let lines = match role {
                Role::Accepted => vec!["accepted".to_string()],
                Role::Refused => lines_for_refusal(&read_json(&expect_path(record)), record),
                Role::Changed => lines_for_verdict(&read_json(&expect_path(record)), record),
            };
            case(record, directory, arguments, lines)
        })
        .collect()
}

/// The reports of the lighter level that are also read at the detailed level: those with an expect file.
fn light_reports_read_in_detail() -> Vec<Case> {
    let directory = "exchange-b/light/accepted";
    records_in(&examples_root().join(directory))
        .iter()
        .filter(|record| expect_path(record).exists())
        .map(|record| {
            let lines = lines_for_verdict(&read_json(&expect_path(record)), record);
            case(
                record,
                "exchange-b/light/accepted at the detailed level",
                &["--exchange", "b"],
                lines,
            )
        })
        .collect()
}

fn run_case(case: &Case) -> Option<String> {
    let mut arguments: Vec<&std::ffi::OsStr> =
        case.arguments.iter().map(std::ffi::OsStr::new).collect();
    arguments.push(case.file.as_os_str());
    let output = run(&arguments);
    let expected_stdout: String = case.lines.iter().map(|line| format!("{line}\n")).collect();
    let stdout = stdout_of(&output);
    let stderr = stderr_of(&output);
    let right = stdout == expected_stdout
        && output.status.code() == Some(case.exit_code)
        && stderr.is_empty();
    (!right).then(|| {
        format!(
            "{}\n  expected exit {} and stdout {:?}\n  got exit {:?}, stdout {:?} and stderr {:?}",
            case.name,
            case.exit_code,
            expected_stdout,
            output.status.code(),
            stdout,
            stderr
        )
    })
}

/// Runs the cases, prints how many matched in each directory and fails with the name of each case that differs.
/// It also fails when a directory gave no case, because a run that reads nothing proves nothing.
fn check_group(label: &str, directories: &[&str], cases: &[Case]) {
    let mut failures = Vec::new();
    for case in cases {
        if let Some(failure) = run_case(case) {
            failures.push(failure);
        }
    }
    for directory in directories {
        let count = cases
            .iter()
            .filter(|case| case.directory == *directory)
            .count();
        println!("{label}: {count} cases read from {directory}");
        assert!(count > 0, "{label} read no case from {directory}");
    }
    println!(
        "{label}: {} cases, {} matched, {} differ",
        cases.len(),
        cases.len() - failures.len(),
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{label}: {} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn exchange_a_matches_every_case() {
    let mut cases = cases_in("exchange-a/accepted", Role::Accepted, &["--exchange", "a"]);
    cases.extend(cases_in(
        "exchange-a/refused",
        Role::Refused,
        &["--exchange", "a"],
    ));
    cases.extend(cases_in(
        "exchange-a/changed",
        Role::Changed,
        &["--exchange", "a"],
    ));
    check_group(
        "exchange a",
        &[
            "exchange-a/accepted",
            "exchange-a/refused",
            "exchange-a/changed",
        ],
        &cases,
    );
}

#[test]
fn exchange_c_matches_every_case() {
    let mut cases = cases_in("exchange-c/accepted", Role::Accepted, &["--exchange", "c"]);
    cases.extend(cases_in(
        "exchange-c/refused",
        Role::Refused,
        &["--exchange", "c"],
    ));
    cases.extend(cases_in(
        "exchange-c/changed",
        Role::Changed,
        &["--exchange", "c"],
    ));
    check_group(
        "exchange c",
        &[
            "exchange-c/accepted",
            "exchange-c/refused",
            "exchange-c/changed",
        ],
        &cases,
    );
}

#[test]
fn exchange_b_at_the_detailed_level_matches_every_case() {
    let arguments = ["--exchange", "b"];
    let mut cases = cases_in("exchange-b/accepted", Role::Accepted, &arguments);
    cases.extend(cases_in("exchange-b/refused", Role::Refused, &arguments));
    cases.extend(cases_in("exchange-b/changed", Role::Changed, &arguments));
    cases.extend(light_reports_read_in_detail());
    check_group(
        "exchange b detailed",
        &[
            "exchange-b/accepted",
            "exchange-b/refused",
            "exchange-b/changed",
            "exchange-b/light/accepted at the detailed level",
        ],
        &cases,
    );
}

#[test]
fn exchange_b_at_the_lighter_level_matches_every_case() {
    let arguments = ["--exchange", "b", "--level", "light"];
    // The lighter level reads the accepted examples of the detailed level as well.
    let mut cases = cases_in("exchange-b/accepted", Role::Accepted, &arguments);
    cases.extend(cases_in(
        "exchange-b/light/accepted",
        Role::Accepted,
        &arguments,
    ));
    cases.extend(cases_in(
        "exchange-b/light/refused",
        Role::Refused,
        &arguments,
    ));
    cases.extend(cases_in(
        "exchange-b/light/changed",
        Role::Changed,
        &arguments,
    ));
    check_group(
        "exchange b light",
        &[
            "exchange-b/accepted",
            "exchange-b/light/accepted",
            "exchange-b/light/refused",
            "exchange-b/light/changed",
        ],
        &cases,
    );
}

/// The corpus is read as a whole too, so that a directory that is renamed or emptied is noticed.
#[test]
fn every_exchange_has_a_corpus() {
    for exchange in ["exchange-a", "exchange-b", "exchange-c"] {
        let accepted = records_in(&examples_root().join(exchange).join("accepted"));
        assert!(!accepted.is_empty(), "{exchange} has no accepted example");
    }
}
