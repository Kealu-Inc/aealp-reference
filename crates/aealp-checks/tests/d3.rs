//! D3 on the real repository and on scratch copies of it that are broken in one way each, and
//! with stand-ins for the command line checker that print what a broken checker would.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use aealp_check::Exchange;
use aealp_checks::d3::{build_cli, run, Cli, Report};
use aealp_checks::required::required_pointers;
use serde_json::{json, Value};

mod common;
use common::{copy_tree, plant_strays, read_json, repo, write_json, STRAY_PLACES};

/// The binary of the checker, built once from this workspace.
fn real_cli() -> PathBuf {
    static CLI: OnceLock<PathBuf> = OnceLock::new();
    CLI.get_or_init(|| build_cli(&repo()).expect("the checker builds"))
        .clone()
}

/// `cargo build` replaces the file of the checker under `target/` each time it runs, even when
/// nothing is to be built, and the file is gone for a moment. The test that runs the program `d3`
/// without `--bin` makes it run, so that test holds the write lock and every test that starts the
/// real checker holds a read lock: none starts it while it is gone.
static CHECKER: RwLock<()> = RwLock::new(());

fn checker_in_use() -> RwLockReadGuard<'static, ()> {
    CHECKER
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn checker_being_built() -> RwLockWriteGuard<'static, ()> {
    CHECKER
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A scratch copy of `schemas/` and `examples/`: what D3 reads.
fn scratch() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fill_scratch(dir.path());
    dir
}

fn fill_scratch(root: &Path) {
    for part in ["schemas", "examples"] {
        copy_tree(&repo().join(part), &root.join(part));
    }
}

fn text(report: &Report) -> String {
    report.lines.join("\n")
}

fn run_real(root: &Path) -> Report {
    let _in_use = checker_in_use();
    run(root, &Cli::Path(real_cli()))
}

/// A program in a directory of its own that runs `body` as a shell script. `{real}` in the body
/// is the path of the real checker.
fn stand_in(body: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("aealp-check");
    let real = real_cli();
    let body = body.replace("{real}", &format!("'{}'", real.display()));
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    (dir, path)
}

fn run_with(root: &Path, body: &str) -> Report {
    let _in_use = checker_in_use();
    let (_dir, path) = stand_in(body);
    run(root, &Cli::Path(path))
}

/// The failure lines of a report.
fn failures(report: &Report) -> Vec<&String> {
    report
        .lines
        .iter()
        .filter(|line| line.starts_with("D3 fails: "))
        .collect()
}

/// The number of `<name>.json` files of a directory, not counting `<name>.expect.json`.
fn count_cases(dir: &Path) -> usize {
    // A directory that cannot be read is a failure of the test, not a count of 0.
    fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json") && !name.ends_with(".expect.json"))
        .count()
}

/// How many cases of `examples/<exchange>` the binary should accept and refuse, counted without
/// the code of D3: the files of `accepted/` and `refused/`, and the verdicts of the expect files
/// of `changed/`.
fn counts(exchange: &str) -> (usize, usize) {
    let dir = repo().join("examples").join(exchange);
    let mut accepted = count_cases(&dir.join("accepted"));
    let mut refused = count_cases(&dir.join("refused"));
    for entry in fs::read_dir(dir.join("changed")).unwrap() {
        let path = entry.unwrap().path();
        if path.to_string_lossy().ends_with(".expect.json") {
            if read_json(&path)["verdict"] == "accepted" {
                accepted += 1;
            } else {
                refused += 1;
            }
        }
    }
    (accepted, refused)
}

/// The number of lines that D3 fails with when a checker is wrong on every case: one for each case
/// of the tasks and of the handoffs.
fn every_case() -> usize {
    let (ta, tr) = counts("exchange-a");
    let (ha, hr) = counts("exchange-c");
    ta + tr + ha + hr
}

fn pass_line() -> String {
    let (ta, tr) = counts("exchange-a");
    let (ha, hr) = counts("exchange-c");
    format!(
        "D3 passes: tasks {} cases ({ta} accepted, {tr} refused), handoffs {} cases ({ha} accepted, {hr} refused), every required item of A and C has a refusal case, 0 mismatches",
        ta + tr,
        ha + hr
    )
}

#[test]
fn the_repository_passes_and_counts_every_case() {
    let report = run_real(&repo());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
    // The cases of D2 are all in it: its accepted examples and its refused ones, and the cases of
    // `changed/` come on top of those.
    let (ta, tr) = counts("exchange-a");
    let (ha, hr) = counts("exchange-c");
    assert!(ta >= 2 && tr >= 35, "{ta} {tr}");
    assert!(ha >= 2 && hr >= 39, "{ha} {hr}");
}

#[test]
fn a_scratch_copy_passes_too_without_the_other_files_of_the_repository() {
    let dir = scratch();
    assert!(!dir.path().join("checks").exists());
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
}

#[test]
fn exchange_b_is_not_read() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-b")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn the_lighter_level_of_a_report_is_not_read_either() {
    // D4 reads the schema of the lighter level and its cases. D3 passes without them, and with
    // them broken.
    let dir = scratch();
    fs::remove_file(
        dir.path()
            .join("schemas/exchange-b-report-light.schema.json"),
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
    let dir = scratch();
    fs::write(
        dir.path()
            .join("schemas/exchange-b-report-light.schema.json"),
        "{",
    )
    .unwrap();
    fs::write(
        dir.path()
            .join("examples/exchange-b/light/accepted/report-followed.json"),
        "{",
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
}

#[test]
fn the_default_binary_is_built_from_the_workspace_of_the_current_directory() {
    let _building = checker_being_built();
    let output = Command::new(env!("CARGO_BIN_EXE_d3"))
        .current_dir(repo())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{out}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(lines[0].ends_with('Z') && lines[0].len() == 20, "{out}");
    assert_eq!(lines[1], pass_line());
}

#[test]
fn the_program_takes_the_root_and_the_binary_from_its_arguments() {
    let _in_use = checker_in_use();
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-c")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_d3"))
        .args(["--root"])
        .arg(dir.path())
        .arg("--bin")
        .arg(real_cli())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{out}");
    assert!(
        out.contains("D3 fails: exchange C has no accepted cases"),
        "{out}"
    );
    assert!(!out.contains("D3 passes:"), "{out}");
}

#[test]
fn a_bad_argument_to_the_program_is_unmeasured() {
    for args in [
        vec!["--nope"],
        vec!["--root"],
        vec!["--bin"],
        vec!["somewhere"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_d3"))
            .args(&args)
            .current_dir(repo())
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {out}");
        assert!(
            out.lines()
                .nth(1)
                .is_some_and(|line| line.starts_with("unmeasured: ")),
            "{args:?}: {out}"
        );
        assert!(
            !out.contains("D3 passes:") && !out.contains("D3 fails:"),
            "{out}"
        );
    }
}

// What D3 must not pass.

fn remove_case(dir: &Path, exchange: &str, kind: &str, stem: &str) {
    let base = dir.join("examples").join(exchange).join(kind);
    fs::remove_file(base.join(format!("{stem}.json"))).unwrap();
    fs::remove_file(base.join(format!("{stem}.expect.json"))).unwrap();
}

#[test]
fn a_required_item_without_a_refusal_case_fails_and_names_the_item() {
    let dir = scratch();
    remove_case(dir.path(), "exchange-a", "refused", "missing-task-id");
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D3 fails: no refusal case for /task_id (A2 task ID) in exchange A"],
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D3 passes:"));

    let dir = scratch();
    remove_case(
        dir.path(),
        "exchange-c",
        "refused",
        "missing-requirements-0-origin",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D3 fails: no refusal case for /requirements/0/origin (C origin of an inherited requirement) in exchange C"],
        "{}",
        text(&report)
    );
}

#[test]
fn the_item_of_the_limits_statement_has_a_refusal_case_that_cannot_be_lost() {
    let dir = scratch();
    remove_case(
        dir.path(),
        "exchange-a",
        "refused",
        "missing-delegated-scope-may-change",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D3 fails: no refusal case for /delegated_scope/may_change (A4 delegated scope: what the recipient may change) in exchange A"]
    );
}

// The coverage of the required items is read from the case files. A verifier deleted the refusal
// pair of /task_id, copied the case of /record_id into its place and gave it an expect file that
// claims /task_id with the item that the command prints for the copy: the command prints what the
// expect file expects and the expect file names /task_id, so only a comparison of the case with its
// base finds that it does not remove /task_id.

fn refused_dir(dir: &Path, exchange: &str) -> PathBuf {
    dir.join("examples").join(exchange).join("refused")
}

/// Replaces the refusal pair `stem` of `exchange` with the case file of `copy_of`, and an expect
/// file that is `expect` laid over the expect file of `stem`.
fn forge_case(dir: &Path, exchange: &str, stem: &str, copy_of: &str, expect: Value) {
    let refused = refused_dir(dir, exchange);
    fs::copy(
        refused.join(format!("{copy_of}.json")),
        refused.join(format!("{stem}.json")),
    )
    .unwrap();
    let path = refused.join(format!("{stem}.expect.json"));
    let mut doc = read_json(&path);
    for (key, value) in expect.as_object().unwrap() {
        doc[key] = value.clone();
    }
    write_json(&path, &doc);
}

#[test]
fn a_copy_of_another_refusal_case_with_an_expect_file_that_claims_another_item_fails() {
    // The forged fixture of the verifier: the /record_id case stands in for /task_id.
    let dir = scratch();
    forge_case(
        dir.path(),
        "exchange-a",
        "missing-task-id",
        "missing-record-id",
        json!({"item": "A1 record ID"}),
    );
    let expect =
        read_json(&refused_dir(dir.path(), "exchange-a").join("missing-task-id.expect.json"));
    assert_eq!(expect["pointer"], "/task_id");
    assert_eq!(expect["change"], "removed");
    assert_eq!(expect["item"], "A1 record ID");
    // The command prints the line that the expect file expects, so no case is a mismatch.
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D3 fails: refused case examples/exchange-a/refused/missing-task-id.json does not hold with examples/exchange-a/refused/missing-task-id.expect.json: the expect file says /task_id is removed, and the case still has it",
            "D3 fails: no refusal case for /task_id (A2 task ID) in exchange A",
        ],
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D3 passes:"), "{}", text(&report));
}

#[test]
fn the_forged_fixture_fails_for_a_handoff_too() {
    // The case that removes the whole lineage stands in for the one that removes its prior
    // evidence. The case has no /lineage, so the prior evidence cannot be put back into it.
    let dir = scratch();
    forge_case(
        dir.path(),
        "exchange-c",
        "missing-lineage-prior-evidence-refs",
        "missing-lineage",
        json!({"item": "A8 parent-task or prior-evidence references"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D3 fails: refused case examples/exchange-c/refused/missing-lineage-prior-evidence-refs.json does not hold with examples/exchange-c/refused/missing-lineage-prior-evidence-refs.expect.json: cannot restore /lineage/prior_evidence_refs from the base: the refused example has no /lineage",
            "D3 fails: no refusal case for /lineage/prior_evidence_refs (A8 parent-task or prior-evidence references: prior evidence references) in exchange C",
        ],
        "{}",
        text(&report)
    );
}

#[test]
fn a_refusal_case_that_differs_from_its_base_in_more_than_its_item_fails() {
    // The case removes /task_id and also changes the intended outcome to a value that is allowed.
    let dir = scratch();
    let path = refused_dir(dir.path(), "exchange-a").join("missing-task-id.json");
    let mut record = read_json(&path);
    record["intended_outcome"] = json!("Another outcome.");
    write_json(&path, &record);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D3 fails: refused case examples/exchange-a/refused/missing-task-id.json does not hold with examples/exchange-a/refused/missing-task-id.expect.json: the case differs from its base task-original.json in more than /task_id",
            "D3 fails: no refusal case for /task_id (A2 task ID) in exchange A",
        ],
        "{}",
        text(&report)
    );
}

#[test]
fn an_emptying_case_is_held_to_its_base_as_a_removing_case_is() {
    // The case of /intended_outcome emptied stands in for the one of /requirements, with the item
    // that the command prints for the copy, in the way of the forged fixture. An emptying case is
    // no coverage, so the failure is the case alone.
    let dir = scratch();
    forge_case(
        dir.path(),
        "exchange-a",
        "empty-requirements",
        "empty-intended-outcome",
        json!({"item": "A2 intended outcome"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D3 fails: refused case examples/exchange-a/refused/empty-requirements.json does not hold with examples/exchange-a/refused/empty-requirements.expect.json: the case differs from its base task-original.json in more than /requirements"],
        "{}",
        text(&report)
    );
}

#[test]
fn an_expect_file_that_does_not_fit_its_case_fails_naming_the_case() {
    // Each change to the expect file of `missing-task-id`, and the reason that D3 gives. The case
    // is the base without /task_id and the command refuses it for A2 task ID, whatever the
    // expect file says.
    let cases = [
        (
            json!({"base": "task-original-2.json"}),
            "base task-original-2.json is not an accepted example of the exchange",
        ),
        (
            json!({"pointer": "/no_such_item"}),
            "base task-original.json does not have /no_such_item",
        ),
        (
            json!({"change": "emptied"}),
            "the expect file says /task_id is emptied, and the case does not have it",
        ),
    ];
    for (change, why) in cases {
        let dir = scratch();
        let path = refused_dir(dir.path(), "exchange-a").join("missing-task-id.expect.json");
        let mut expect = read_json(&path);
        for (key, value) in change.as_object().unwrap() {
            expect[key] = value.clone();
        }
        write_json(&path, &expect);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{why}: {}", text(&report));
        let first = format!(
            "D3 fails: refused case examples/exchange-a/refused/missing-task-id.json does not hold with examples/exchange-a/refused/missing-task-id.expect.json: {why}"
        );
        assert_eq!(failures(&report)[0], &first, "{}", text(&report));
    }
}

#[test]
fn a_base_that_cannot_be_read_is_not_said_to_be_missing_by_the_refusal_cases() {
    // The base is not JSON. That is one failure, for the base, and the refusal cases made from it
    // are not each said not to hold: nothing can be compared with it.
    let dir = scratch();
    fs::write(
        dir.path()
            .join("examples/exchange-a/accepted/task-original.json"),
        "{not json",
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let lines = failures(&report);
    assert!(
        lines.iter().any(|line| line.contains(
            "accepted case examples/exchange-a/accepted/task-original.json is not valid JSON"
        )),
        "{}",
        text(&report)
    );
    assert!(
        lines
            .iter()
            .all(|line| !line.contains("does not hold with")),
        "{}",
        text(&report)
    );
}

#[test]
fn a_required_item_with_only_a_case_that_empties_it_has_no_refusal_case() {
    // `/intended_outcome` has a case that removes it and one that empties it.
    let dir = scratch();
    remove_case(
        dir.path(),
        "exchange-a",
        "refused",
        "missing-intended-outcome",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D3 fails: no refusal case for /intended_outcome (A2 intended outcome) in exchange A"]
    );
}

#[test]
fn every_required_item_of_a_and_c_needs_its_refusal_case() {
    let dir = scratch();
    for exchange in [Exchange::A, Exchange::C] {
        let refused = dir
            .path()
            .join("examples")
            .join(exchange.example_dir())
            .join("refused");
        for entry in fs::read_dir(&refused).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if let Some(stem) = name.strip_suffix(".expect.json") {
                if read_json(&path)["change"] == "removed" {
                    fs::remove_file(&path).unwrap();
                    fs::remove_file(refused.join(format!("{stem}.json"))).unwrap();
                }
            }
        }
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    for (exchange, letter) in [(Exchange::A, 'A'), (Exchange::C, 'C')] {
        let required = required_pointers(&repo().join("schemas"), exchange).unwrap();
        let named: BTreeSet<String> = failures(&report)
            .iter()
            .filter_map(|line| {
                let rest = line.strip_prefix("D3 fails: no refusal case for ")?;
                let (pointer, _) = rest.split_once(' ')?;
                rest.ends_with(&format!(" in exchange {letter}"))
                    .then(|| pointer.to_owned())
            })
            .collect();
        assert_eq!(named, required, "exchange {letter}");
    }
}

#[test]
fn a_required_item_added_to_a_schema_needs_a_refusal_case() {
    let dir = scratch();
    let path = dir.path().join("schemas/exchange-a-task.schema.json");
    let mut schema = read_json(&path);
    schema["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("note"));
    write_json(&path, &schema);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    for letter in ['A', 'C'] {
        assert!(
            report.lines.contains(&format!(
                "D3 fails: no refusal case for /note in exchange {letter}"
            )),
            "{}",
            text(&report)
        );
    }
}

// The later entries of a list. A pointer that is derived from a schema writes 0 for the index of a
// list entry, so the cases at the second and at the third entry are asked for apart.

/// The pointer of each expect file of the refused cases of `exchange`, with the stem of the case.
fn refused_pointers(exchange: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for entry in fs::read_dir(refused_dir(&repo(), exchange)).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".expect.json") {
            let pointer = read_json(&path)["pointer"].as_str().unwrap().to_owned();
            out.push((stem.to_owned(), pointer));
        }
    }
    out.sort();
    out
}

/// The refused cases of `exchange` that remove an item of a list entry at an index of `indices`, as
/// a line shows the path of each.
fn cases_at(exchange: &str, indices: &[&str]) -> BTreeSet<String> {
    refused_pointers(exchange)
        .into_iter()
        .filter(|(_, pointer)| pointer.split('/').any(|token| indices.contains(&token)))
        .map(|(stem, _)| format!("examples/{exchange}/refused/{stem}.json"))
        .collect()
}

/// The path that each failure line `case <file>: expected ...` names.
fn failing_cases(report: &Report) -> BTreeSet<String> {
    failures(report)
        .iter()
        .filter_map(|line| {
            let rest = line.strip_prefix("D3 fails: case ")?;
            rest.split_once(": expected ")
                .map(|(file, _)| file.to_owned())
        })
        .collect()
}

/// Copies every case below `examples/<exchange>` of `exchanges` to the same path below a scratch
/// directory of its own, with `edit` laid over each record: what a checker that reads a record
/// otherwise than the schemas say sees. An expect file is not copied.
fn edited_copy(root: &Path, exchanges: &[&str], edit: &dyn Fn(&mut Value)) -> tempfile::TempDir {
    let side = tempfile::tempdir().unwrap();
    for exchange in exchanges {
        for kind in ["accepted", "refused", "changed"] {
            let dir = root.join("examples").join(exchange).join(kind);
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path.to_string_lossy().into_owned();
                if !name.ends_with(".json") || name.ends_with(".expect.json") {
                    continue;
                }
                let mut record = read_json(&path);
                edit(&mut record);
                let copy = side.path().join(path.strip_prefix(root).unwrap());
                fs::create_dir_all(copy.parent().unwrap()).unwrap();
                write_json(&copy, &record);
            }
        }
    }
    side
}

/// A stand-in that starts the real checker on the copy of the case in `side` (`$3` is the case).
fn on_the_copy(root: &Path, side: &Path) -> String {
    format!(
        "case \"$3\" in\n{root}/*) file={side}/${{3#{root}/}};;\n*) file=$3;;\nesac\nexec {{real}} \"$1\" \"$2\" \"$file\"",
        root = root.display(),
        side = side.display()
    )
}

/// The entries of a list of `record` from the one at `from` on.
fn later_entries<'a>(record: &'a mut Value, list: &str, from: usize) -> Vec<&'a mut Value> {
    record
        .get_mut(list)
        .and_then(Value::as_array_mut)
        .map(|entries| entries.iter_mut().skip(from).collect())
        .unwrap_or_default()
}

/// Lays `members` over `entry` where it has none, down the objects that both hold.
fn fill_missing(entry: &mut Value, members: &Value) {
    let (Some(entry), Some(members)) = (entry.as_object_mut(), members.as_object()) else {
        return;
    };
    for (key, value) in members {
        match entry.get_mut(key) {
            None => {
                entry.insert(key.clone(), value.clone());
            }
            Some(inner) if value.is_object() => fill_missing(inner, value),
            Some(_) => {}
        }
    }
}

/// The record of a checker that never demands the items of a requirement or of an entry of expected
/// evidence past the first entry: what is not there is there.
fn fill_later_entries(record: &mut Value) {
    let requirement = json!({
        "requirement_id": "x", "text": "x", "scope": "x", "mandatory": true,
        "reference": "x", "verification": "x",
        "enforcement": {"kind": "narrative", "control": "x"},
        "origin": {"policy_id": "x", "immutable_ref": "x"}
    });
    for entry in later_entries(record, "requirements", 1) {
        fill_missing(entry, &requirement);
    }
    for entry in later_entries(record, "expected_evidence", 1) {
        fill_missing(entry, &json!({"description": "x"}));
    }
}

/// The record of a checker that reads the first `count` entries of `requirements` and of
/// `expected_evidence` and nothing after them.
fn cut_after(count: usize) -> impl Fn(&mut Value) {
    move |record| {
        for list in ["requirements", "expected_evidence"] {
            if let Some(entries) = record.get_mut(list).and_then(Value::as_array_mut) {
                entries.truncate(count);
            }
        }
    }
}

const BOTH: [&str; 2] = ["exchange-a", "exchange-c"];

/// The refused cases of A and C at the second and at the third entry of a list: eleven for a task
/// and fourteen for a handoff.
fn cases_past_the_first_entry() -> BTreeSet<String> {
    let all: BTreeSet<String> = BOTH.iter().flat_map(|e| cases_at(e, &["1", "2"])).collect();
    assert_eq!(all.len(), 25, "{all:?}");
    all
}

#[test]
fn a_checker_that_never_demands_the_items_of_a_later_entry_fails_on_the_cases_that_remove_them() {
    let dir = scratch();
    let side = edited_copy(dir.path(), &BOTH, &fill_later_entries);
    let report = run_with(dir.path(), &on_the_copy(dir.path(), side.path()));
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failing_cases(&report),
        cases_past_the_first_entry(),
        "{}",
        text(&report)
    );
    assert_eq!(failures(&report).len(), 25, "{}", text(&report));
    // The real checker reads every entry, and the same corpus passes.
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
}

#[test]
fn a_checker_that_reads_two_entries_only_fails_on_the_cases_at_the_third_entry() {
    let dir = scratch();
    let side = edited_copy(dir.path(), &BOTH, &cut_after(2));
    let report = run_with(dir.path(), &on_the_copy(dir.path(), side.path()));
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let third: BTreeSet<String> = BOTH.iter().flat_map(|e| cases_at(e, &["2"])).collect();
    assert_eq!(third.len(), 4, "{third:?}");
    assert_eq!(failing_cases(&report), third, "{}", text(&report));
    assert_eq!(failures(&report).len(), 4, "{}", text(&report));
}

#[test]
fn a_checker_that_reads_the_first_entry_only_fails_on_the_later_cases_and_on_the_changed_one() {
    let dir = scratch();
    let side = edited_copy(dir.path(), &BOTH, &cut_after(1));
    let report = run_with(dir.path(), &on_the_copy(dir.path(), side.path()));
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let mut expected = cases_past_the_first_entry();
    // The one changed case at a later entry: the origin of the second requirement is not an object.
    expected.insert("examples/exchange-c/changed/origin-not-an-object.json".to_owned());
    assert_eq!(failing_cases(&report), expected, "{}", text(&report));
}

/// The pointers that a corpus must hold a case for past the first entry, with the name of the item
/// that each line prints, by exchange: the second entry of each required item inside a list entry,
/// and the third entry of each list.
const SECOND_A: [(&str, &str); 9] = [
    ("/requirements/1/requirement_id", "A6 individually identified requirements: requirement ID"),
    ("/requirements/1/text", "A6 individually identified requirements: requirement text"),
    ("/requirements/1/scope", "A6 individually identified requirements: task or artifact scope"),
    ("/requirements/1/mandatory", "A6 individually identified requirements: whether mandatory"),
    ("/requirements/1/reference", "A6 individually identified requirements: instruction or policy reference"),
    ("/requirements/1/verification", "A6 individually identified requirements: expected verification or evidence"),
    ("/requirements/1/enforcement/kind", "A6 individually identified requirements: enforcement kind"),
    ("/requirements/1/enforcement/control", "A6 individually identified requirements: implementing control of a deterministic obligation"),
    ("/expected_evidence/1/description", "A7 expected evidence: description"),
];
const SECOND_C_ADDS: [(&str, &str); 3] = [
    (
        "/requirements/1/origin",
        "C origin of an inherited requirement",
    ),
    (
        "/requirements/1/origin/policy_id",
        "C origin of an inherited requirement: policy",
    ),
    (
        "/requirements/1/origin/immutable_ref",
        "C origin of an inherited requirement: immutable version reference or digest",
    ),
];
const THIRD: [(&str, &str); 2] = [
    ("/requirements", "A6 individually identified requirements"),
    ("/expected_evidence", "A7 expected evidence"),
];

/// Removes every refused case of `exchange` that removes an item at the second or third entry.
fn remove_cases_past_the_first_entry(dir: &Path, exchange: &str) {
    for (stem, pointer) in refused_pointers(exchange) {
        if pointer.split('/').any(|token| token == "1" || token == "2") {
            remove_case(dir, exchange, "refused", &stem);
        }
    }
}

#[test]
fn a_required_item_of_a_later_entry_needs_its_refusal_case() {
    let dir = scratch();
    for exchange in BOTH {
        remove_cases_past_the_first_entry(dir.path(), exchange);
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let mut expected = BTreeSet::new();
    for (letter, adds) in [('A', &[][..]), ('C', &SECOND_C_ADDS[..])] {
        for (pointer, item) in SECOND_A.iter().chain(adds) {
            expected.insert(format!(
                "D3 fails: no refusal case at the second entry for {pointer} ({item}) in exchange {letter}"
            ));
        }
        for (list, item) in THIRD {
            expected.insert(format!(
                "D3 fails: no refusal case at the third entry of {list} ({item}) in exchange {letter}"
            ));
        }
    }
    let found: BTreeSet<String> = failures(&report).into_iter().cloned().collect();
    assert_eq!(found, expected, "{}", text(&report));
    assert_eq!(expected.len(), 9 + 12 + 4);
    assert!(!text(&report).contains("D3 passes:"));
}

#[test]
fn the_case_at_the_second_entry_of_one_item_cannot_be_lost() {
    let dir = scratch();
    remove_case(
        dir.path(),
        "exchange-a",
        "refused",
        "missing-requirements-1-text",
    );
    remove_case(
        dir.path(),
        "exchange-c",
        "refused",
        "missing-requirements-1-origin",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D3 fails: no refusal case at the second entry for /requirements/1/text (A6 individually identified requirements: requirement text) in exchange A",
            "D3 fails: no refusal case at the second entry for /requirements/1/origin (C origin of an inherited requirement) in exchange C",
        ],
        "{}",
        text(&report)
    );
}

#[test]
fn the_case_at_the_third_entry_of_a_list_cannot_be_lost() {
    let dir = scratch();
    remove_case(
        dir.path(),
        "exchange-a",
        "refused",
        "missing-expected-evidence-2-description",
    );
    remove_case(
        dir.path(),
        "exchange-c",
        "refused",
        "missing-requirements-2-requirement-id",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D3 fails: no refusal case at the third entry of /expected_evidence (A7 expected evidence) in exchange A",
            "D3 fails: no refusal case at the third entry of /requirements (A6 individually identified requirements) in exchange C",
        ],
        "{}",
        text(&report)
    );
}

#[test]
fn a_list_with_a_case_at_its_third_entry_for_one_item_is_covered() {
    // The demand is one case for each list: the case of `requirement_id` goes, and a case that
    // removes the text of the third requirement stands in for it.
    let dir = scratch();
    remove_case(
        dir.path(),
        "exchange-a",
        "refused",
        "missing-requirements-2-requirement-id",
    );
    let base = read_json(
        &dir.path()
            .join("examples/exchange-a/accepted/task-three-entries.json"),
    );
    let mut record = base.clone();
    record["requirements"][2]
        .as_object_mut()
        .unwrap()
        .remove("text");
    let refused = refused_dir(dir.path(), "exchange-a");
    write_json(&refused.join("missing-requirements-2-text.json"), &record);
    write_json(
        &refused.join("missing-requirements-2-text.expect.json"),
        &json!({
            "base": "task-three-entries.json",
            "item": "A6 individually identified requirements: requirement text",
            "pointer": "/requirements/2/text",
            "change": "removed"
        }),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn a_copy_of_the_case_of_another_item_does_not_stand_in_for_a_later_entry() {
    // The case of the second entry of the scope stands in for the one of the reference, under an
    // expect file that claims the reference with the name that the command prints for the copy.
    let dir = scratch();
    forge_case(
        dir.path(),
        "exchange-a",
        "missing-requirements-1-reference",
        "missing-requirements-1-scope",
        json!({"item": "A6 individually identified requirements: task or artifact scope"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D3 fails: refused case examples/exchange-a/refused/missing-requirements-1-reference.json does not hold with examples/exchange-a/refused/missing-requirements-1-reference.expect.json: the expect file says /requirements/1/reference is removed, and the case still has it",
            "D3 fails: no refusal case at the second entry for /requirements/1/reference (A6 individually identified requirements: instruction or policy reference) in exchange A",
        ],
        "{}",
        text(&report)
    );
}

#[test]
fn a_checker_that_prints_accepted_for_everything_fails_for_every_refused_case() {
    let dir = scratch();
    let report = run_with(dir.path(), "echo accepted");
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let (_, a_refused) = counts("exchange-a");
    let (_, c_refused) = counts("exchange-c");
    let cases: Vec<_> = failures(&report)
        .into_iter()
        .filter(|line| line.starts_with("D3 fails: case "))
        .collect();
    assert_eq!(cases.len(), a_refused + c_refused, "{}", text(&report));
    // It is wrong about the exit code too, and the accepted cases are not among the failures.
    assert!(cases
        .iter()
        .all(|line| line.contains("expected exit 1 and output \"refused: ")));
    assert!(cases
        .iter()
        .all(|line| line.contains("got exit 0 and output \"accepted\\n\"")));
    assert!(
        cases.iter().all(|line| !line.contains("/accepted/")),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D3 passes:"));
}

#[test]
fn a_checker_that_prints_nothing_or_always_refuses_fails() {
    let dir = scratch();
    for body in [
        "exit 0",
        "exit 1",
        "echo 'refused: missing X'\nexit 1",
        "exit 3",
    ] {
        let report = run_with(dir.path(), body);
        assert_eq!(report.exit_code, 1, "{body}: {}", text(&report));
        assert_eq!(
            failures(&report).len(),
            every_case(),
            "{body}: {}",
            text(&report)
        );
        assert!(!text(&report).contains("D3 passes:"), "{body}");
    }
}

#[test]
fn a_checker_that_accepts_one_record_that_it_should_refuse_fails_for_that_case_only() {
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "case \"$3\" in\n*/exchange-a/refused/missing-task-id.json) echo accepted; exit 0;; esac\nexec {real} \"$@\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert_eq!(found.len(), 1, "{}", text(&report));
    assert!(
        found[0].starts_with("D3 fails: case examples/exchange-a/refused/missing-task-id.json: expected exit 1 and output \"refused: missing A2 task ID\\n\", got exit 0 and output \"accepted\\n\""),
        "{}",
        found[0]
    );
}

#[test]
fn a_checker_that_refuses_a_record_that_it_should_accept_fails() {
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "case \"$3\" in\n*/exchange-c/accepted/handoff-derived.json) echo 'refused: missing A2 task ID'; exit 1;; esac\nexec {real} \"$@\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert_eq!(found.len(), 1, "{}", text(&report));
    assert!(found[0].contains("handoff-derived.json: expected exit 0 and output \"accepted\\n\""));
}

#[test]
fn a_checker_that_names_an_item_differently_fails() {
    let dir = scratch();
    // The exit code is the real one, and only the name is wrong.
    let report = run_with(
        dir.path(),
        "out=$({real} \"$@\")\nrc=$?\nprintf '%s\\n' \"$out\" | sed 's/A2 task ID/A2 task id/'\nexit $rc",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert!(!found.is_empty());
    for line in found {
        assert!(
            line.contains("A2 task ID")
                && line.contains("got exit 1 and output")
                && line.contains("A2 task id"),
            "{line}"
        );
    }
}

#[test]
fn an_expect_file_that_names_another_item_than_the_checker_prints_fails() {
    let dir = scratch();
    let path = dir
        .path()
        .join("examples/exchange-a/refused/missing-task-id.expect.json");
    let mut expect = read_json(&path);
    expect["item"] = json!("A2 task identifier");
    write_json(&path, &expect);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert_eq!(found.len(), 1, "{}", text(&report));
    assert!(found[0].contains("expected exit 1 and output \"refused: missing A2 task identifier\\n\", got exit 1 and output \"refused: missing A2 task ID\\n\""));

    // The same in a case of `changed/`, and with the reason.
    let dir = scratch();
    let path = dir
        .path()
        .join("examples/exchange-a/changed/protocol-version-wrong.expect.json");
    let mut expect = read_json(&path);
    expect["reason"] = json!("expected the value 0.2");
    write_json(&path, &expect);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(failures(&report).len(), 1, "{}", text(&report));
}

#[test]
fn what_the_checker_prints_beyond_the_line_fails() {
    let dir = scratch();
    // A line more, an error stream that is not empty, and a different exit code.
    for (body, why) in [
        ("{real} \"$@\"\nrc=$?\necho extra\nexit $rc", "a line more"),
        (
            "{real} \"$@\"\nrc=$?\necho oops >&2\nexit $rc",
            "error output",
        ),
        (
            "{real} \"$@\"\nrc=$?\nexit $((rc + 2))",
            "another exit code",
        ),
        (
            "{real} \"$@\"\nrc=$?\nprintf '\\n'\nexit $rc",
            "a blank line",
        ),
    ] {
        let report = run_with(dir.path(), body);
        assert_eq!(report.exit_code, 1, "{why}: {}", text(&report));
        assert_eq!(
            failures(&report).len(),
            every_case(),
            "{why}: {}",
            text(&report)
        );
    }
    let report = run_with(dir.path(), "{real} \"$@\"\nrc=$?\necho oops >&2\nexit $rc");
    assert!(failures(&report)[0].contains("and error output \"oops\\n\""));
}

#[test]
fn a_checker_that_dies_of_a_signal_fails() {
    let dir = scratch();
    let report = run_with(dir.path(), "kill -9 $$");
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(failures(&report)[0].contains(", got no exit code and output \"\""));
}

#[test]
fn an_exchange_without_accepted_cases_fails() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-a/accepted")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        report.lines.contains(
            &"D3 fails: exchange A has no accepted cases (examples/exchange-a/accepted)".to_owned()
        ),
        "{}",
        text(&report)
    );
    // Cases whose base is gone fail too, and no exchange C case is among the failures.
    assert!(!text(&report).contains("exchange C"), "{}", text(&report));
    assert!(!text(&report).contains("D3 passes:"));
}

#[test]
fn an_exchange_without_refused_cases_fails() {
    let dir = scratch();
    for kind in ["refused", "changed"] {
        fs::remove_dir_all(dir.path().join("examples/exchange-c").join(kind)).unwrap();
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        report.lines.contains(
            &"D3 fails: exchange C has no refused cases (examples/exchange-c/refused)".to_owned()
        ),
        "{}",
        text(&report)
    );
    // Every required item of C lacks its case.
    assert!(
        text(&report).contains("D3 fails: no refusal case for /task_id (A2 task ID) in exchange C")
    );
}

#[test]
fn an_exchange_whose_refused_directory_is_empty_fails_though_its_changed_cases_are_refused() {
    // The changed cases of C are refused cases too, and are not the refusal cases of `refused/`.
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-c/refused");
    for entry in fs::read_dir(&refused).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        report.lines.contains(
            &"D3 fails: exchange C has no refused cases (examples/exchange-c/refused)".to_owned()
        ),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D3 passes:"));
}

#[test]
fn an_empty_corpus_fails_and_a_missing_one_is_unmeasured() {
    let dir = scratch();
    for exchange in ["exchange-a", "exchange-c"] {
        for kind in ["accepted", "refused", "changed"] {
            fs::remove_dir_all(dir.path().join("examples").join(exchange).join(kind)).unwrap();
        }
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    for letter in ['A', 'C'] {
        assert!(
            text(&report).contains(&format!(
                "D3 fails: exchange {letter} has no accepted cases"
            )),
            "{}",
            text(&report)
        );
        assert!(
            text(&report).contains(&format!("D3 fails: exchange {letter} has no refused cases")),
            "{}",
            text(&report)
        );
    }
    assert!(!text(&report).contains("D3 passes:"));

    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(report.lines.len(), 1, "{}", text(&report));
    assert!(
        report.lines[0].starts_with("unmeasured: cannot read ")
            && report.lines[0].ends_with("/examples: no such directory")
    );
}

#[test]
fn a_case_without_an_expect_file_fails() {
    let dir = scratch();
    for (kind, stem) in [("refused", "missing-task-id"), ("changed", "task-id-empty")] {
        let path = dir
            .path()
            .join("examples/exchange-a")
            .join(kind)
            .join(format!("{stem}.expect.json"));
        fs::remove_file(path).unwrap();
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    assert!(
        out.contains("D3 fails: refused case examples/exchange-a/refused/missing-task-id.json has no expect file examples/exchange-a/refused/missing-task-id.expect.json"),
        "{out}"
    );
    assert!(
        out.contains("D3 fails: changed case examples/exchange-a/changed/task-id-empty.json has no expect file examples/exchange-a/changed/task-id-empty.expect.json"),
        "{out}"
    );
    // The item that the case removed has no refusal case left.
    assert!(
        out.contains("D3 fails: no refusal case for /task_id (A2 task ID) in exchange A"),
        "{out}"
    );
}

#[test]
fn an_expect_file_without_a_case_fails_and_does_not_count_as_a_case() {
    let dir = scratch();
    for (kind, stem) in [("refused", "missing-task-id"), ("changed", "task-id-empty")] {
        let path = dir
            .path()
            .join("examples/exchange-a")
            .join(kind)
            .join(format!("{stem}.json"));
        fs::remove_file(path).unwrap();
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    assert!(
        out.contains("D3 fails: expect file examples/exchange-a/refused/missing-task-id.expect.json has no refused case"),
        "{out}"
    );
    assert!(
        out.contains("D3 fails: expect file examples/exchange-a/changed/task-id-empty.expect.json has no changed case"),
        "{out}"
    );
    assert!(
        out.contains("D3 fails: no refusal case for /task_id (A2 task ID) in exchange A"),
        "{out}"
    );
}

#[test]
fn an_expect_file_that_is_not_valid_fails() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-a/refused");
    let path = refused.join("missing-task-id.expect.json");
    let mut expect = read_json(&path);
    expect["change"] = json!("deleted");
    write_json(&path, &expect);
    fs::write(refused.join("missing-record-id.expect.json"), "{").unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    assert!(
        out.contains("D3 fails: expect file examples/exchange-a/refused/missing-task-id.expect.json is not valid: change must be removed or emptied, not deleted"),
        "{out}"
    );
    assert!(
        out.contains("D3 fails: expect file examples/exchange-a/refused/missing-record-id.expect.json is not valid JSON"),
        "{out}"
    );
}

#[test]
fn a_changed_case_that_does_not_hold_with_its_expect_file_fails() {
    let dir = scratch();
    let changed = dir.path().join("examples/exchange-a/changed");
    // It is made from a base that is not an accepted example.
    let path = changed.join("task-id-empty.expect.json");
    let mut expect = read_json(&path);
    expect["base"] = json!("task-original-2.json");
    write_json(&path, &expect);
    // Something else differs from the base besides the item that it names.
    let path = changed.join("record-id-with-a-space.json");
    let mut record = read_json(&path);
    record["task_id"] = json!("task-9999");
    write_json(&path, &record);
    // The item is the same as in the base, with another item that differs, and the whole case is
    // the same as its base.
    let path = changed.join("capacity-unknown.json");
    let mut record = read_json(&path);
    record["policy_authority"]["capacity"] = json!("owner");
    record["record_id"] = json!("rec-a-9999");
    write_json(&path, &record);
    let path = changed.join("protocol-version-wrong.json");
    let mut record = read_json(&path);
    record["protocol_version"] = json!("0.1");
    write_json(&path, &record);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    for (stem, why) in [
        (
            "task-id-empty",
            "base task-original-2.json is not an accepted example of the exchange",
        ),
        (
            "record-id-with-a-space",
            "the case differs from its base in more than /record_id",
        ),
        (
            "capacity-unknown",
            "/policy_authority/capacity is the same as in the base",
        ),
        ("protocol-version-wrong", "the case is the same as its base"),
    ] {
        assert!(
            out.contains(&format!("D3 fails: changed case examples/exchange-a/changed/{stem}.json does not hold with examples/exchange-a/changed/{stem}.expect.json: {why}")),
            "{stem}\n{out}"
        );
    }
}

#[test]
fn a_case_that_is_not_json_fails() {
    let dir = scratch();
    fs::write(
        dir.path()
            .join("examples/exchange-c/accepted/handoff-derived.json"),
        "{",
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D3 fails: accepted case examples/exchange-c/accepted/handoff-derived.json is not valid JSON"),
        "{}",
        text(&report)
    );
}

/// Makes `path` unreadable by mode 000. A user for whom that does not deny reading, root, cannot
/// run the test.
fn make_unreadable(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    assert!(
        fs::read(path).is_err(),
        "this test needs a user for whom mode 000 denies reading; it cannot run as root"
    );
}

#[test]
fn a_case_that_cannot_be_read_is_unmeasured_and_never_a_pass() {
    for stem in [
        "examples/exchange-a/accepted/task-original.json",
        "examples/exchange-c/refused/missing-task-id.json",
        "examples/exchange-a/changed/task-id-empty.json",
    ] {
        let dir = scratch();
        make_unreadable(&dir.path().join(stem));
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 2, "{stem}: {}", text(&report));
        assert_eq!(report.lines.len(), 1, "{stem}: {}", text(&report));
        assert!(
            report.lines[0].starts_with(&format!("unmeasured: cannot read {stem}: ")),
            "{}",
            text(&report)
        );
    }
}

#[test]
fn an_expect_file_that_cannot_be_read_is_unmeasured_and_leaves_the_coverage_unmeasured() {
    let dir = scratch();
    let stem = "examples/exchange-a/refused/missing-task-id.expect.json";
    make_unreadable(&dir.path().join(stem));
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(
        report.lines[1],
        "unmeasured: refusal-case coverage of the required items of exchange A, because an expect file cannot be read"
    );
    assert!(
        !text(&report).contains("no refusal case"),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D3 passes:"));
}

#[test]
fn an_unmeasured_reason_does_not_hide_a_failure() {
    let dir = scratch();
    make_unreadable(
        &dir.path()
            .join("examples/exchange-c/changed/task-id-with-a-space.json"),
    );
    remove_case(dir.path(), "exchange-a", "refused", "missing-task-id");
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(text(&report).contains("D3 fails: no refusal case for /task_id"));
    assert!(text(&report)
        .contains("unmeasured: cannot read examples/exchange-c/changed/task-id-with-a-space.json"));
}

#[test]
fn a_checker_that_does_not_exist_or_cannot_start_is_unmeasured() {
    let dir = scratch();
    let report = run(dir.path(), &Cli::Path(dir.path().join("no-such-checker")));
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(report.lines.len(), 1, "{}", text(&report));
    assert!(
        report.lines[0].starts_with("unmeasured: cannot run the checker "),
        "{}",
        text(&report)
    );

    // A file that is not executable.
    let plain = dir.path().join("plain");
    fs::write(&plain, "#!/bin/sh\necho accepted\n").unwrap();
    let report = run(dir.path(), &Cli::Path(plain));
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(text(&report).contains("unmeasured: cannot run the checker "));
    assert!(!text(&report).contains("D3 passes:"));
}

#[test]
fn a_workspace_that_cannot_be_built_is_unmeasured() {
    let dir = scratch();
    let empty = tempfile::tempdir().unwrap();
    let report = run(dir.path(), &Cli::Build(empty.path().to_owned()));
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).starts_with("unmeasured: cannot build the checker: cargo build exited 101"),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D3 passes:"));
    let error = build_cli(empty.path()).unwrap_err();
    assert!(error.starts_with("cargo build exited 101"), "{error}");
    // A directory that does not exist: cargo is not started at all.
    let error = build_cli(&empty.path().join("none")).unwrap_err();
    assert!(error.starts_with("cannot run cargo: "), "{error}");
}

/// CE-9581: the regression of a directory that holds no manifest and lies inside another clone.
#[test]
fn an_empty_directory_inside_a_clone_is_not_built_as_that_clone() {
    // `cargo build` without `--manifest-path` takes the nearest `Cargo.toml` of a parent
    // directory, so the empty directory below would build the checker of the stand-in clone that
    // holds it, wherever the temporary directory of the test run is.
    let clone = tempfile::tempdir().unwrap();
    fs::write(
        clone.path().join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/aealp-check\"]\nresolver = \"2\"\n",
    )
    .unwrap();
    let member = clone.path().join("crates/aealp-check");
    fs::create_dir_all(member.join("src")).unwrap();
    fs::write(
        member.join("Cargo.toml"),
        "[package]\nname = \"aealp-check\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(member.join("src/main.rs"), "fn main() {}\n").unwrap();
    let nested = clone.path().join("a/b");
    fs::create_dir_all(&nested).unwrap();
    let error = build_cli(&nested).unwrap_err();
    assert!(error.starts_with("cargo build exited 101"), "{error}");
    let report = run(scratch().path(), &Cli::Build(nested));
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).starts_with("unmeasured: cannot build the checker: cargo build exited 101"),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D3 passes:"));
}

#[test]
fn a_failure_decides_the_exit_code_over_a_checker_that_cannot_start() {
    let dir = scratch();
    remove_case(dir.path(), "exchange-a", "refused", "missing-task-id");
    let report = run(dir.path(), &Cli::Path(dir.path().join("no-such-checker")));
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(text(&report).contains("D3 fails: no refusal case for /task_id"));
    assert!(text(&report).contains("unmeasured: cannot run the checker "));
}

#[test]
fn a_schema_that_cannot_be_read_is_unmeasured() {
    let dir = scratch();
    fs::remove_file(dir.path().join("schemas/exchange-c-handoff.schema.json")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).contains("unmeasured: cannot derive the required items of exchange A from its schema: cannot read "),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D3 passes:") && !text(&report).contains("D3 fails:"));

    let dir = scratch();
    fs::remove_dir_all(dir.path().join("schemas")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(report.lines[0].starts_with("unmeasured: cannot read "));
}

#[test]
fn a_required_item_made_through_a_keyword_that_is_not_followed_is_unmeasured() {
    let dir = scratch();
    let path = dir.path().join("schemas/exchange-a-task.schema.json");
    let mut schema = read_json(&path);
    schema["properties"]["delegated_scope"]["oneOf"] = json!([{"required": ["may_change"]}]);
    write_json(&path, &schema);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).contains("unmeasured: schema keyword oneOf at /delegated_scope carries required and is not followed"),
        "{}",
        text(&report)
    );
}

// Names that hold control characters.

const NASTY: &str = "x\nD3 passes: tasks 1 cases\r\u{1b}[2J\\n";
const NASTY_SHOWN: &str = "x\\nD3 passes: tasks 1 cases\\r\\x1b[2J\\\\n";

fn assert_lines_are_safe(report: &Report) {
    for line in &report.lines {
        assert!(!line.chars().any(char::is_control), "{line:?}");
    }
    assert!(
        !text(report)
            .lines()
            .any(|line| line.starts_with("D3 passes:")),
        "{}",
        text(report)
    );
}

#[test]
fn a_file_name_cannot_forge_a_passes_line() {
    let dir = scratch();
    let accepted = dir.path().join("examples/exchange-a/accepted");
    // A name that is a valid case, which the checker refuses, and one that is not a case.
    fs::copy(
        dir.path()
            .join("examples/exchange-a/refused/missing-task-id.json"),
        accepted.join(format!("{NASTY}.json")),
    )
    .unwrap();
    fs::write(accepted.join(format!("{NASTY}.txt")), "").unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    let shown = format!("examples/exchange-a/accepted/{NASTY_SHOWN}");
    assert!(
        report
            .lines
            .contains(&format!("D3 fails: unexpected entry {shown}.txt")),
        "{}",
        text(&report)
    );
    assert!(
        report
            .lines
            .iter()
            .any(|line| line.starts_with(&format!("D3 fails: case {shown}.json: expected exit 0"))),
        "{}",
        text(&report)
    );
}

#[test]
fn a_name_in_refused_and_changed_is_printed_escaped() {
    let dir = scratch();
    let refused = dir.path().join("examples/exchange-a/refused");
    let changed = dir.path().join("examples/exchange-a/changed");
    fs::write(refused.join(format!("{NASTY}.json")), "{}").unwrap();
    fs::write(changed.join(format!("other-{NASTY}.expect.json")), "{}").unwrap();
    fs::create_dir(changed.join(format!("dir-{NASTY}"))).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    let shown = format!("examples/exchange-a/refused/{NASTY_SHOWN}");
    let other = format!("examples/exchange-a/changed/other-{NASTY_SHOWN}");
    let dir_shown = format!("examples/exchange-a/changed/dir-{NASTY_SHOWN}");
    for expected in [
        format!("D3 fails: refused case {shown}.json has no expect file {shown}.expect.json"),
        format!("D3 fails: expect file {other}.expect.json has no changed case"),
        format!("D3 fails: unexpected entry {dir_shown}"),
    ] {
        assert!(
            report.lines.contains(&expected),
            "{expected}\n{}",
            text(&report)
        );
    }
}

#[test]
fn text_from_a_file_and_from_the_checker_is_printed_escaped() {
    let dir = scratch();
    // The item of an expect file holds a line that looks like a verdict.
    let path = dir
        .path()
        .join("examples/exchange-a/refused/missing-task-id.expect.json");
    let mut expect = read_json(&path);
    expect["item"] = json!(NASTY);
    write_json(&path, &expect);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert!(
        text(&report)
            .contains("expected exit 1 and output \"refused: missing x\\nD3 passes: tasks 1 cases"),
        "{}",
        text(&report)
    );

    // The checker prints a verdict of D3 on a line of its own.
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "echo 'D3 passes: tasks 1 cases (1 accepted, 0 refused), handoffs 0 cases (0 accepted, 0 refused), every required item of A and C has a refusal case, 0 mismatches'\nexit 0",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert!(
        report
            .lines
            .iter()
            .all(|line| !line.starts_with("D3 passes:")),
        "{}",
        text(&report)
    );
}

#[test]
fn a_repository_whose_own_name_has_control_characters_is_printed_escaped() {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join(NASTY);
    fs::create_dir(&root).unwrap();
    let report = run_real(&root);
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert_eq!(
        report.lines,
        vec![
            format!(
                "unmeasured: cannot read {}/{NASTY_SHOWN}/schemas: no such directory",
                outer.path().display()
            ),
            format!(
                "unmeasured: cannot read {}/{NASTY_SHOWN}/examples: no such directory",
                outer.path().display()
            ),
        ]
    );
    // The checker that cannot start is named with its path escaped.
    let scratch_root = outer.path().join(format!("{NASTY}-2"));
    fs::create_dir(&scratch_root).unwrap();
    fill_scratch(&scratch_root);
    let report = run(
        &scratch_root,
        &Cli::Path(scratch_root.join(format!("{NASTY}-none"))),
    );
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_lines_are_safe(&report);
}

/// What stands around the directories that hold cases is read too. D3 reads `examples/` and the
/// directories of exchanges A and C: each holds directories of allowed names and nothing else.
#[test]
fn a_stray_entry_of_examples_or_of_an_exchange_directory_is_an_unexpected_entry() {
    for place in [STRAY_PLACES[0], STRAY_PLACES[1], STRAY_PLACES[3]] {
        let dir = scratch();
        let planted = plant_strays(dir.path(), place);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{place}: {}", text(&report));
        let expected: Vec<String> = planted
            .iter()
            .map(|path| format!("D3 fails: unexpected entry {path}"))
            .collect();
        assert_eq!(report.lines, expected, "{place}");
    }
}

#[test]
fn a_link_with_the_name_of_a_directory_of_an_exchange_is_an_unexpected_entry() {
    let dir = scratch();
    let exchange = dir.path().join("examples/exchange-c");
    fs::rename(exchange.join("refused"), dir.path().join("refused-moved")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("refused-moved"), exchange.join("refused")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        report
            .lines
            .contains(&"D3 fails: unexpected entry examples/exchange-c/refused".to_owned()),
        "{}",
        text(&report)
    );
}

// Entries that D3 would otherwise skip without a word.

#[test]
fn an_entry_that_is_not_a_case_or_an_expect_file_fails_in_every_directory() {
    for kind in ["accepted", "refused", "changed"] {
        let dir = scratch();
        let path = dir.path().join("examples/exchange-c").join(kind);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join(".DS_Store"), "").unwrap();
        std::os::unix::fs::symlink("nowhere.json", path.join("link.json")).unwrap();
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{kind}: {}", text(&report));
        for entry in [".DS_Store", "link.json"] {
            assert!(
                report.lines.contains(&format!(
                    "D3 fails: unexpected entry examples/exchange-c/{kind}/{entry}"
                )),
                "{kind}: {}",
                text(&report)
            );
        }
    }
}
