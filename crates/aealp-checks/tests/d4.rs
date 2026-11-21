//! D4 on the real repository and on scratch copies of it that are broken in one way each, and
//! with stand-ins for the command line checker that print what a broken checker would. It follows
//! the tests of D3 (`d3.rs`) for the reports of exchange B, which have two levels.
//!
//! A stand-in is started as `--exchange b --level <level> <file>`, so `$4` is the level and `$5`
//! the file.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use aealp_check::{Exchange, Level};
use aealp_checks::d3::{build_cli, Cli};
use aealp_checks::d4::{run, Report};
use aealp_checks::required::required_pointers_at;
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
/// nothing is to be built, and the file is gone for a moment. The test that runs the program `d4`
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

/// A scratch copy of `schemas/`, `examples/` and the two lists of `checks/`: what D4 reads.
fn scratch() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fill_scratch(dir.path());
    dir
}

fn fill_scratch(root: &Path) {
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
        .filter(|line| line.starts_with("D4 fails: "))
        .collect()
}

const B: &str = "examples/exchange-b";

/// The directory `kind` of a level below `examples/exchange-b/`: `refused` at the detailed level,
/// `light/refused` at the lighter one.
fn level_dir(root: &Path, level: Level, kind: &str) -> PathBuf {
    match level {
        Level::Detailed => root.join(B).join(kind),
        Level::Light => root.join(B).join("light").join(kind),
    }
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

/// How many of the verdicts of the expect files of a directory are `accepted`, and how many are
/// not.
fn verdicts(dir: &Path) -> (usize, usize) {
    let (mut accepted, mut refused) = (0, 0);
    for entry in fs::read_dir(dir).unwrap() {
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

/// How many cases the binary should accept and refuse at a level, counted without the code of D4:
/// the files of `accepted/` and `refused/`, the verdicts of the expect files of `changed/`, and
/// for the lighter level the accepted reports of `light/accepted/` and of `accepted/` too, for the
/// detailed level the reading of the reports of `light/accepted/` that have an expect file.
fn counts(level: Level) -> (usize, usize) {
    let root = repo();
    let (changed_accepted, changed_refused) = verdicts(&level_dir(&root, level, "changed"));
    let refused = count_cases(&level_dir(&root, level, "refused")) + changed_refused;
    let own = count_cases(&level_dir(&root, level, "accepted"));
    let accepted = match level {
        Level::Detailed => {
            let (crossed_accepted, crossed_refused) =
                verdicts(&level_dir(&root, Level::Light, "accepted"));
            return (
                own + changed_accepted + crossed_accepted,
                refused + crossed_refused,
            );
        }
        Level::Light => own + count_cases(&root.join(B).join("accepted")) + changed_accepted,
    };
    (accepted, refused)
}

fn pass_line() -> String {
    let (la, lr) = counts(Level::Light);
    let (da, dr) = counts(Level::Detailed);
    format!(
        "D4 passes: light {} cases ({la} accepted, {lr} refused), detailed {} cases ({da} accepted, {dr} refused), every required item of B has a refusal case at each level, bare followed accepted at light and refused at detailed, 0 mismatches",
        la + lr,
        da + dr
    )
}

#[test]
fn the_repository_passes_and_counts_every_case_of_each_level() {
    let report = run_real(&repo());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
    // The examples of D2 are all in the detailed level, and the changed cases come on top. The
    // lighter level has its own accepted reports, and reads those of the detailed level too.
    // The counts of the files, which `pass_line` also derives, are these: a case that is added or
    // lost changes them, and this test with them.
    assert_eq!(counts(Level::Light), (10, 79));
    assert_eq!(counts(Level::Detailed), (6, 78));
}

/// The number of lines that D4 fails with when a checker is wrong on every case: one for each case
/// of each level, and one for each of the two runs of the bare-followed pair.
fn every_case_and_the_pair() -> usize {
    let (la, lr) = counts(Level::Light);
    let (da, dr) = counts(Level::Detailed);
    la + lr + da + dr + 2
}

#[test]
fn a_scratch_copy_passes_too_without_the_other_files_of_the_repository() {
    // Of `checks/` D4 reads the two lists and nothing else: not the launchers and not the pins.
    let dir = scratch();
    let mut kept: Vec<_> = fs::read_dir(dir.path().join("checks"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    kept.sort();
    assert_eq!(kept, ["chosen-items.json", "site-items.json"]);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
}

#[test]
fn tasks_and_handoffs_are_not_read() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples/exchange-a")).unwrap();
    fs::remove_dir_all(dir.path().join("examples/exchange-c")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
}

#[test]
fn the_default_binary_is_built_from_the_workspace_of_the_current_directory() {
    let _building = checker_being_built();
    let output = Command::new(env!("CARGO_BIN_EXE_d4"))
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
    fs::remove_dir_all(dir.path().join(B).join("light")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_d4"))
        .args(["--root"])
        .arg(dir.path())
        .arg("--bin")
        .arg(real_cli())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{out}");
    assert!(
        out.contains("D4 fails: exchange B at the light level has no refused cases"),
        "{out}"
    );
    assert!(!out.contains("D4 passes:"), "{out}");
}

#[test]
fn a_bad_argument_to_the_program_is_unmeasured() {
    for args in [
        vec!["--nope"],
        vec!["--root"],
        vec!["--bin"],
        vec!["somewhere"],
        vec!["--level", "light"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_d4"))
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
            !out.contains("D4 passes:") && !out.contains("D4 fails:"),
            "{out}"
        );
    }
}

// What D4 must not pass: the coverage of the required items of each level.

fn remove_case(dir: &Path, level: Level, kind: &str, stem: &str) {
    let base = level_dir(dir, level, kind);
    fs::remove_file(base.join(format!("{stem}.json"))).unwrap();
    fs::remove_file(base.join(format!("{stem}.expect.json"))).unwrap();
}

#[test]
fn a_required_item_without_a_refusal_case_fails_at_its_level_and_names_the_item() {
    let dir = scratch();
    remove_case(dir.path(), Level::Light, "refused", "missing-method");
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: no refusal case for /method (B6 method) in exchange B at the light level"],
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"));

    // The same item at the detailed level: its emptied example does not stand in for it.
    let dir = scratch();
    remove_case(dir.path(), Level::Detailed, "refused", "missing-method");
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: no refusal case for /method (B6 method) in exchange B at the detailed level"],
        "{}",
        text(&report)
    );
}

#[test]
fn the_status_item_has_a_refusal_case_at_each_level_that_cannot_be_lost() {
    // At the lighter level the case is a report with neither statuses nor followed.
    let dir = scratch();
    remove_case(
        dir.path(),
        Level::Light,
        "refused",
        "missing-requirement-statuses",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: no refusal case for /requirement_statuses (B5 status for each requirement) in exchange B at the light level"],
        "{}",
        text(&report)
    );
    let dir = scratch();
    remove_case(
        dir.path(),
        Level::Detailed,
        "refused",
        "missing-requirement-statuses",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: no refusal case for /requirement_statuses (B5 status for each requirement) in exchange B at the detailed level"],
        "{}",
        text(&report)
    );
}

#[test]
fn who_assigned_a_status_and_the_basis_have_a_refusal_case_at_the_detailed_level_only() {
    for field in ["assigned-by", "basis"] {
        let dir = scratch();
        remove_case(
            dir.path(),
            Level::Detailed,
            "refused",
            &format!("missing-requirement-statuses-0-{field}"),
        );
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{field}: {}", text(&report));
        let label = if field == "basis" {
            "basis"
        } else {
            "assigned by"
        };
        assert_eq!(
            failures(&report),
            [&format!("D4 fails: no refusal case for /requirement_statuses/0/{} (B5 status for each requirement: {label}) in exchange B at the detailed level", field.replace('-', "_"))],
            "{field}: {}",
            text(&report)
        );
        // The lighter level has no such case and asks for none: the item is optional there.
        assert!(!text(&report).contains("light"), "{}", text(&report));
    }
}

// The later entries of a list. A pointer that is derived from a schema writes 0 for the index of a
// list entry, so the cases at the second and at the third entry are asked for apart, at each level.

#[test]
fn the_case_at_the_second_status_cannot_be_lost() {
    let dir = scratch();
    remove_case(
        dir.path(),
        Level::Detailed,
        "refused",
        "missing-requirement-statuses-1-assigned-by",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: no refusal case at the second entry for /requirement_statuses/1/assigned_by (B5 status for each requirement: assigned by) in exchange B at the detailed level"],
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"));
}

#[test]
fn a_required_item_of_a_later_entry_needs_its_case_at_the_level_that_requires_it() {
    // The lighter level asks for the second entry of the artifacts and of the identifier and the
    // status of a requirement, and the detailed level for the basis and the assigner as well.
    for (level, stem, line) in [
        (
            Level::Light,
            "missing-input-artifacts-1-artifact-id",
            "no refusal case at the second entry for /input_artifacts/1/artifact_id (B4 exact input artifact identifiers or digests: artifact) in exchange B at the light level",
        ),
        (
            Level::Detailed,
            "missing-output-artifacts-1-artifact-id",
            "no refusal case at the second entry for /output_artifacts/1/artifact_id (B4 exact output artifact identifiers or digests: artifact) in exchange B at the detailed level",
        ),
        (
            Level::Light,
            "missing-requirement-statuses-1-status",
            "no refusal case at the second entry for /requirement_statuses/1/status (B5 status for each requirement: status) in exchange B at the light level",
        ),
        (
            Level::Detailed,
            "missing-requirement-statuses-1-basis",
            "no refusal case at the second entry for /requirement_statuses/1/basis (B5 status for each requirement: basis) in exchange B at the detailed level",
        ),
    ] {
        let dir = scratch();
        remove_case(dir.path(), level, "refused", stem);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{stem}: {}", text(&report));
        assert_eq!(
            failures(&report),
            [&format!("D4 fails: {line}")],
            "{stem}: {}",
            text(&report)
        );
    }
}

#[test]
fn the_lighter_level_has_no_case_at_the_second_basis_and_asks_for_none() {
    let dir = scratch();
    assert!(!level_dir(dir.path(), Level::Light, "refused")
        .join("missing-requirement-statuses-1-basis.json")
        .exists());
    assert!(!level_dir(dir.path(), Level::Light, "refused")
        .join("missing-requirement-statuses-1-assigned-by.json")
        .exists());
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn the_case_at_the_third_entry_of_a_list_cannot_be_lost() {
    for (level, stem, line) in [
        (
            Level::Detailed,
            "missing-requirement-statuses-2-requirement-id",
            "no refusal case at the third entry of /requirement_statuses (B5 status for each requirement) in exchange B at the detailed level",
        ),
        (
            Level::Light,
            "missing-requirement-statuses-2-requirement-id",
            "no refusal case at the third entry of /requirement_statuses (B5 status for each requirement) in exchange B at the light level",
        ),
        (
            Level::Light,
            "missing-input-artifacts-2-artifact-id",
            "no refusal case at the third entry of /input_artifacts (B4 exact input artifact identifiers or digests) in exchange B at the light level",
        ),
        (
            Level::Detailed,
            "missing-output-artifacts-2-artifact-id",
            "no refusal case at the third entry of /output_artifacts (B4 exact output artifact identifiers or digests) in exchange B at the detailed level",
        ),
    ] {
        let dir = scratch();
        remove_case(dir.path(), level, "refused", stem);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{stem}: {}", text(&report));
        assert_eq!(
            failures(&report),
            [&format!("D4 fails: {line}")],
            "{stem}: {}",
            text(&report)
        );
    }
}

#[test]
fn every_later_entry_needs_its_refusal_case_at_each_level() {
    let dir = scratch();
    for level in Level::ALL {
        for case in cases_at(level, &["1", "2"], None) {
            let stem = case
                .split(" at the ")
                .next()
                .and_then(|path| path.rsplit('/').next())
                .and_then(|name| name.strip_suffix(".json"))
                .unwrap()
                .to_owned();
            remove_case(dir.path(), level, "refused", &stem);
        }
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let lists = [
        (
            "/input_artifacts",
            "B4 exact input artifact identifiers or digests",
        ),
        (
            "/output_artifacts",
            "B4 exact output artifact identifiers or digests",
        ),
        ("/requirement_statuses", "B5 status for each requirement"),
    ];
    let seconds = [
        (
            "/input_artifacts/1/artifact_id",
            "B4 exact input artifact identifiers or digests: artifact",
            true,
        ),
        (
            "/output_artifacts/1/artifact_id",
            "B4 exact output artifact identifiers or digests: artifact",
            true,
        ),
        (
            "/requirement_statuses/1/requirement_id",
            "B5 status for each requirement: requirement ID",
            true,
        ),
        (
            "/requirement_statuses/1/status",
            "B5 status for each requirement: status",
            true,
        ),
        (
            "/requirement_statuses/1/assigned_by",
            "B5 status for each requirement: assigned by",
            false,
        ),
        (
            "/requirement_statuses/1/basis",
            "B5 status for each requirement: basis",
            false,
        ),
    ];
    let mut expected = BTreeSet::new();
    for (level, every) in [(Level::Light, true), (Level::Detailed, false)] {
        for (pointer, item, at_every_level) in seconds {
            if at_every_level || !every {
                expected.insert(format!(
                    "D4 fails: no refusal case at the second entry for {pointer} ({item}) in exchange B at the {} level",
                    level.name()
                ));
            }
        }
        for (list, item) in lists {
            expected.insert(format!(
                "D4 fails: no refusal case at the third entry of {list} ({item}) in exchange B at the {} level",
                level.name()
            ));
        }
    }
    let found: BTreeSet<String> = failures(&report).into_iter().cloned().collect();
    assert_eq!(found, expected, "{}", text(&report));
    assert_eq!(expected.len(), (4 + 3) + (6 + 3));
}

/// Copies every report below `dir`, a directory below `root`, to the same path below `side`, with
/// `edit` laid over it: what a checker sees that reads a report otherwise than the schemas say.
fn copy_edited(root: &Path, dir: &Path, side: &Path, edit: &dyn Fn(&mut Value)) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            copy_edited(root, &path, side, edit);
            continue;
        }
        let name = path.to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.ends_with(".expect.json") {
            continue;
        }
        let mut report = read_json(&path);
        edit(&mut report);
        let copy = side.join(path.strip_prefix(root).unwrap());
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        write_json(&copy, &report);
    }
}

/// A scratch directory that holds the reports of `root` edited by `edit`.
fn edited_copy(root: &Path, edit: &dyn Fn(&mut Value)) -> tempfile::TempDir {
    let side = tempfile::tempdir().unwrap();
    copy_edited(root, &root.join(B), side.path(), edit);
    side
}

/// A stand-in that starts the real checker on the copy of the case in `light` when it is started at
/// the lighter level and in `detailed` when it is started at the detailed level, and on the case
/// itself where a level has no copy. `$4` is the level and `$5` the case.
fn on_the_copies(root: &Path, light: Option<&Path>, detailed: Option<&Path>) -> String {
    let arm = |level: &str, side: Option<&Path>| match side {
        None => format!("{level}) file=$5;;"),
        Some(side) => format!(
            "{level}) case \"$5\" in {root}/*) file={side}/${{5#{root}/}};; *) file=$5;; esac;;",
            root = root.display(),
            side = side.display()
        ),
    };
    format!(
        "case \"$4\" in\n{}\n{}\nesac\nexec {{real}} \"$1\" \"$2\" \"$3\" \"$4\" \"$file\"",
        arm("light", light),
        arm("detailed", detailed)
    )
}

/// The entries of a list of `report` from the one at `from` on.
fn later_entries<'a>(report: &'a mut Value, list: &str, from: usize) -> Vec<&'a mut Value> {
    report
        .get_mut(list)
        .and_then(Value::as_array_mut)
        .map(|entries| entries.iter_mut().skip(from).collect())
        .unwrap_or_default()
}

/// The lists of a report that hold a required item.
const LISTS: [&str; 3] = [
    "requirement_statuses",
    "input_artifacts",
    "output_artifacts",
];

/// The report of a checker that reads the first `count` entries of each list that holds a required
/// item and nothing after them.
fn cut_after(count: usize) -> impl Fn(&mut Value) {
    move |report| {
        for list in LISTS {
            if let Some(entries) = report.get_mut(list).and_then(Value::as_array_mut) {
                entries.truncate(count);
            }
        }
    }
}

/// The report of a checker that never demands `member` of a status past the first entry: what is
/// not there is there.
fn fill_status_member(member: &'static str, value: Value) -> impl Fn(&mut Value) {
    move |report| {
        for status in later_entries(report, "requirement_statuses", 1) {
            if let Some(status) = status.as_object_mut() {
                status.entry(member).or_insert_with(|| value.clone());
            }
        }
    }
}

/// The refused cases of a level, each as a line shows it (`<path> at the <level> level`), whose
/// pointer has a list index among `indices` and, when `member` is given, ends in that member.
fn cases_at(level: Level, indices: &[&str], member: Option<&str>) -> BTreeSet<String> {
    let dir = level_dir(&repo(), level, "refused");
    let mut out = BTreeSet::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".expect.json") else {
            continue;
        };
        let pointer = read_json(&path)["pointer"].as_str().unwrap().to_owned();
        let at_index = pointer.split('/').any(|token| indices.contains(&token));
        let at_member = member.is_none_or(|member| pointer.ends_with(&format!("/{member}")));
        if at_index && at_member {
            let shown = match level {
                Level::Detailed => format!("{B}/refused/{stem}.json"),
                Level::Light => format!("{B}/light/refused/{stem}.json"),
            };
            out.insert(format!("{shown} at the {} level", level.name()));
        }
    }
    out
}

/// What each failure line `case <file> at the <level> level: expected ...` names.
fn failing_cases(report: &Report) -> BTreeSet<String> {
    failures(report)
        .iter()
        .filter_map(|line| {
            let rest = line.strip_prefix("D4 fails: case ")?;
            rest.split_once(": expected ")
                .map(|(case, _)| case.to_owned())
        })
        .collect()
}

#[test]
fn a_checker_that_reads_the_first_status_only_fails_on_every_case_that_removes_an_item_of_a_later_one(
) {
    let dir = scratch();
    let side = tempfile::tempdir().unwrap();
    let only_the_first = |report: &mut Value| {
        if let Some(statuses) = report
            .get_mut("requirement_statuses")
            .and_then(Value::as_array_mut)
        {
            statuses.truncate(1);
        }
    };
    copy_edited(
        dir.path(),
        &dir.path().join(B),
        side.path(),
        &only_the_first,
    );
    let body = on_the_copies(dir.path(), Some(side.path()), Some(side.path()));
    let report = run_with(dir.path(), &body);
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    // The case at the second status that the corpus held before the later entries were asked for
    // is among them, with the cases at the second and the third status of both levels.
    let mut expected = BTreeSet::new();
    for level in Level::ALL {
        for status in cases_at(level, &["1", "2"], None) {
            if status.contains("-statuses-") {
                expected.insert(status);
            }
        }
    }
    assert!(expected.contains(
        "examples/exchange-b/refused/missing-requirement-statuses-1-assigned-by.json at the detailed level"
    ));
    assert_eq!(expected.len(), 4 + 4, "{expected:?}");
    assert_eq!(failing_cases(&report), expected, "{}", text(&report));
    // The real checker reads every entry, and the same corpus passes.
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    assert_eq!(report.lines, [pass_line()]);
}

#[test]
fn a_checker_that_never_demands_a_member_of_a_status_past_the_first_entry_fails() {
    // For each member of a status: the cases that remove it at the second and the third status, at
    // each level that requires it. `assigned_by` and `basis` are required at the detailed level only.
    for (member, value, (light, detailed)) in [
        ("requirement_id", json!("x"), (2, 2)),
        ("status", json!("met"), (1, 1)),
        ("assigned_by", json!("x"), (0, 1)),
        ("basis", json!("x"), (0, 1)),
    ] {
        let dir = scratch();
        let side = edited_copy(dir.path(), &fill_status_member(member, value));
        let body = on_the_copies(dir.path(), Some(side.path()), Some(side.path()));
        let report = run_with(dir.path(), &body);
        assert_eq!(report.exit_code, 1, "{member}: {}", text(&report));
        let status = |level: Level| {
            cases_at(level, &["1", "2"], Some(member))
                .into_iter()
                .filter(|case| case.contains("-statuses-"))
                .collect::<BTreeSet<_>>()
        };
        let expected: BTreeSet<String> = status(Level::Light)
            .union(&status(Level::Detailed))
            .cloned()
            .collect();
        assert_eq!(
            (status(Level::Light).len(), status(Level::Detailed).len()),
            (light, detailed),
            "{member}"
        );
        assert_eq!(
            failing_cases(&report),
            expected,
            "{member}: {}",
            text(&report)
        );
    }
}

#[test]
fn a_checker_that_reads_two_entries_only_fails_on_the_cases_at_the_third_entry() {
    let dir = scratch();
    let side = edited_copy(dir.path(), &cut_after(2));
    let body = on_the_copies(dir.path(), Some(side.path()), Some(side.path()));
    let report = run_with(dir.path(), &body);
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let expected: BTreeSet<String> = Level::ALL
        .iter()
        .flat_map(|level| cases_at(*level, &["2"], None))
        .collect();
    // One case for each of the three lists, at each level.
    assert_eq!(expected.len(), 6, "{expected:?}");
    assert_eq!(failing_cases(&report), expected, "{}", text(&report));
    assert_eq!(failures(&report).len(), 6, "{}", text(&report));
}

#[test]
fn a_checker_that_reads_the_first_entry_only_at_the_lighter_level_fails_at_that_level_only() {
    let dir = scratch();
    let side = edited_copy(dir.path(), &cut_after(1));
    let body = on_the_copies(dir.path(), Some(side.path()), None);
    let report = run_with(dir.path(), &body);
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let expected = cases_at(Level::Light, &["1", "2"], None);
    // The second entry of the artifacts and of the statuses, and the third entry of the three lists.
    assert_eq!(expected.len(), 4 + 3, "{expected:?}");
    assert_eq!(failing_cases(&report), expected, "{}", text(&report));
}

#[test]
fn a_lighter_schema_that_asks_for_more_needs_more_cases() {
    // The lighter schema requires an assigner: no refusal case removes it, and the report of the
    // lighter level that has none is refused by the schema that D4 reads, though not by the
    // command, which holds its own copy of the schema.
    let dir = scratch();
    let path = dir
        .path()
        .join("schemas/exchange-b-report-light.schema.json");
    let mut schema = read_json(&path);
    schema["properties"]["requirement_statuses"]["items"]["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("assigned_by"));
    write_json(&path, &schema);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D4 fails: no refusal case for /requirement_statuses/0/assigned_by (B5 status for each requirement: assigned by) in exchange B at the light level",
            "D4 fails: no refusal case at the second entry for /requirement_statuses/1/assigned_by (B5 status for each requirement: assigned by) in exchange B at the light level",
        ],
        "{}",
        text(&report)
    );
}

#[test]
fn every_required_item_of_each_level_needs_its_refusal_case() {
    let dir = scratch();
    for level in Level::ALL {
        let refused = level_dir(dir.path(), level, "refused");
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
    for (level, word) in [(Level::Light, "light"), (Level::Detailed, "detailed")] {
        let required = required_pointers_at(&repo().join("schemas"), Exchange::B, level).unwrap();
        let named: BTreeSet<String> = failures(&report)
            .iter()
            .filter_map(|line| {
                let rest = line.strip_prefix("D4 fails: no refusal case for ")?;
                let (pointer, _) = rest.split_once(' ')?;
                rest.ends_with(&format!(" in exchange B at the {word} level"))
                    .then(|| pointer.to_owned())
            })
            .collect();
        assert_eq!(named, required, "{word}");
    }
    // The detailed level requires two items more than the lighter one.
    let count = |word: &str| {
        failures(&report)
            .iter()
            .filter(|line| line.ends_with(&format!("at the {word} level")))
            .filter(|line| line.contains("no refusal case for "))
            .count()
    };
    assert_eq!((count("light"), count("detailed")), (26, 28));
}

#[test]
fn a_required_item_added_to_the_schema_of_a_level_needs_a_refusal_case_at_that_level() {
    for (file, word, other) in [
        ("exchange-b-report.schema.json", "detailed", "light"),
        ("exchange-b-report-light.schema.json", "light", "detailed"),
    ] {
        let dir = scratch();
        let path = dir.path().join("schemas").join(file);
        let mut schema = read_json(&path);
        schema["required"]
            .as_array_mut()
            .unwrap()
            .push(json!("note"));
        write_json(&path, &schema);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{word}: {}", text(&report));
        assert_eq!(
            failures(&report),
            [&format!(
                "D4 fails: no refusal case for /note in exchange B at the {word} level"
            )],
            "{word}: {}",
            text(&report)
        );
        assert!(!text(&report).contains(other), "{}", text(&report));
    }
}

/// Takes `item` out of the `required` of the schema node at `parent` of a schema file, a JSON
/// pointer in the file (`""` for the root).
fn drop_required(root: &Path, file: &str, parent: &str, item: &str) {
    let path = root.join("schemas").join(file);
    let mut schema = read_json(&path);
    schema.pointer_mut(parent).unwrap()["required"]
        .as_array_mut()
        .unwrap()
        .retain(|entry| entry != item);
    write_json(&path, &schema);
}

const LIGHT_SCHEMA: &str = "exchange-b-report-light.schema.json";

// The lists of `checks/`: the lighter schema requires what the site states and what the chosen list
// says the lighter level requires. D2 makes the same demand of the schemas that it reads.

#[test]
fn a_site_item_that_the_lighter_schema_stops_requiring_fails_though_its_case_is_deleted() {
    let dir = scratch();
    drop_required(dir.path(), LIGHT_SCHEMA, "", "method");
    remove_case(dir.path(), Level::Light, "refused", "missing-method");
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: site item B6 method (/method) is not required by the exchange B schema at the light level"],
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"));
}

#[test]
fn every_site_item_at_the_top_of_the_lighter_schema_is_demanded_of_it() {
    // The cases stay, so other lines follow the one of the item, and that line is the one read.
    let list = read_json(&repo().join("checks/site-items.json"));
    let light = read_json(&repo().join("schemas").join(LIGHT_SCHEMA));
    let at_top = light["required"].as_array().unwrap();
    let mut demanded = 0;
    for entry in list["exchanges"]["B"].as_array().unwrap() {
        let pointer = entry["pointer"].as_str().unwrap();
        let name = &pointer[1..];
        if name.contains('/') || !at_top.iter().any(|required| required == name) {
            continue;
        }
        let dir = scratch();
        drop_required(dir.path(), LIGHT_SCHEMA, "", name);
        let report = run_real(dir.path());
        let line = format!(
            "D4 fails: site item {} ({pointer}) is not required by the exchange B schema at the light level",
            entry["item"].as_str().unwrap()
        );
        assert_eq!(report.exit_code, 1, "{pointer}: {}", text(&report));
        assert!(
            failures(&report).iter().any(|failure| **failure == line),
            "{pointer}: {}",
            text(&report)
        );
        demanded += 1;
    }
    assert_eq!(demanded, 14);
}

#[test]
fn a_chosen_item_that_the_lighter_schema_stops_requiring_fails_though_its_case_is_deleted() {
    let dir = scratch();
    drop_required(
        dir.path(),
        LIGHT_SCHEMA,
        "/properties/timestamps",
        "started_at",
    );
    remove_case(
        dir.path(),
        Level::Light,
        "refused",
        "missing-timestamps-started-at",
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: chosen item B7 timestamps: started (/timestamps/started_at) is not required by the exchange B schema at the light level"],
        "{}",
        text(&report)
    );
}

#[test]
fn the_detailed_schema_is_measured_against_the_lists_by_d2_and_not_by_d4() {
    // The detailed schema stops requiring a site item and its cases go. D4 derives what is required
    // from the schema that it reads and finds nothing missing; D2 fails for it.
    let dir = scratch();
    drop_required(dir.path(), "exchange-b-report.schema.json", "", "method");
    remove_case(dir.path(), Level::Detailed, "refused", "missing-method");
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
}

#[test]
fn who_assigned_a_status_and_the_basis_are_not_demanded_of_the_lighter_schema() {
    // The chosen list marks both for the detailed level, so the lighter schema leaves them optional
    // and the repository passes. A list that marks one for every level demands it there.
    let list: Value = read_json(&repo().join("checks/chosen-items.json"));
    for field in ["assigned_by", "basis"] {
        let pointer = format!("/requirement_statuses/0/{field}");
        let entry = list["exchanges"]["B"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["pointer"] == pointer.as_str())
            .unwrap();
        assert_eq!(entry["required"], "detailed", "{field}");
    }
    let dir = scratch();
    let path = dir.path().join("checks/chosen-items.json");
    let mut list = read_json(&path);
    for entry in list["exchanges"]["B"].as_array_mut().unwrap() {
        if entry["pointer"] == "/requirement_statuses/0/assigned_by" {
            entry["required"] = json!(true);
        }
    }
    write_json(&path, &list);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: chosen item B5 status for each requirement: assigned by (/requirement_statuses/0/assigned_by) is not required by the exchange B schema at the light level"],
        "{}",
        text(&report)
    );
}

/// The list of `checks/` to damage, the line that D4 prints for it, and what to do to the file.
type Damage = (&'static str, &'static str, Box<dyn Fn(&Path)>);

#[test]
fn a_missing_or_invalid_list_of_checks_is_unmeasured_and_never_a_pass() {
    let cases: [Damage; 4] = [
        (
            "site-items.json",
            "unmeasured: cannot read checks/site-items.json: ",
            Box::new(|file| fs::remove_file(file).unwrap()),
        ),
        (
            "site-items.json",
            "unmeasured: checks/site-items.json is not a valid list of site items: ",
            Box::new(|file| fs::write(file, "{}").unwrap()),
        ),
        (
            "chosen-items.json",
            "unmeasured: cannot read checks/chosen-items.json: ",
            Box::new(|file| fs::remove_file(file).unwrap()),
        ),
        (
            "chosen-items.json",
            "unmeasured: checks/chosen-items.json is not a valid list of chosen items: ",
            Box::new(|file| fs::write(file, "{}").unwrap()),
        ),
    ];
    for (name, line, damage) in cases {
        let dir = scratch();
        damage(&dir.path().join("checks").join(name));
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 2, "{line}: {}", text(&report));
        assert_eq!(report.lines.len(), 1, "{line}: {}", text(&report));
        assert!(report.lines[0].starts_with(line), "{}", text(&report));
    }
    // A failure decides the exit code over a list that cannot be read.
    let dir = scratch();
    fs::remove_file(dir.path().join("checks/chosen-items.json")).unwrap();
    remove_case(dir.path(), Level::Detailed, "refused", "missing-task-id");
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(text(&report).contains("D4 fails: no refusal case for /task_id"));
    assert!(text(&report).contains("unmeasured: cannot read checks/chosen-items.json: "));
}

// The coverage is read from the case files. A verifier deleted the refusal pair of an item, copied
// the case of another item into its place and gave it an expect file that claims the item with the
// name that the command prints for the copy: the command prints what the expect file expects, so
// only a comparison of the case with its base finds that it does not remove the item.

/// Replaces the refusal pair `stem` at `level` with the case file of `copy_of`, and an expect file
/// that is `expect` laid over the expect file of `stem`.
fn forge_case(dir: &Path, level: Level, stem: &str, copy_of: &str, expect: Value) {
    let refused = level_dir(dir, level, "refused");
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
fn a_copy_of_another_light_refusal_case_relabelled_under_another_pointer_fails() {
    // The forged fixture: the /record_id case of the lighter level stands in for /task_id.
    let dir = scratch();
    forge_case(
        dir.path(),
        Level::Light,
        "missing-task-id",
        "missing-record-id",
        json!({"item": "B1 record ID"}),
    );
    let expect = read_json(
        &level_dir(dir.path(), Level::Light, "refused").join("missing-task-id.expect.json"),
    );
    assert_eq!(expect["pointer"], "/task_id");
    assert_eq!(expect["change"], "removed");
    assert_eq!(expect["item"], "B1 record ID");
    // The command prints the line that the expect file expects, so no case is a mismatch.
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D4 fails: refused case examples/exchange-b/light/refused/missing-task-id.json does not hold with examples/exchange-b/light/refused/missing-task-id.expect.json: the expect file says /task_id is removed, and the case still has it",
            "D4 fails: no refusal case for /task_id (B1 task ID) in exchange B at the light level",
        ],
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"), "{}", text(&report));
}

#[test]
fn the_forged_fixture_fails_at_the_detailed_level_too() {
    let dir = scratch();
    forge_case(
        dir.path(),
        Level::Detailed,
        "missing-requirement-statuses-0-basis",
        "missing-requirement-statuses-0-assigned-by",
        json!({"item": "B5 status for each requirement: assigned by"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            "D4 fails: refused case examples/exchange-b/refused/missing-requirement-statuses-0-basis.json does not hold with examples/exchange-b/refused/missing-requirement-statuses-0-basis.expect.json: the expect file says /requirement_statuses/0/basis is removed, and the case still has it",
            "D4 fails: no refusal case for /requirement_statuses/0/basis (B5 status for each requirement: basis) in exchange B at the detailed level",
        ],
        "{}",
        text(&report)
    );
}

#[test]
fn a_refusal_case_that_differs_from_its_base_in_more_than_its_item_fails_at_each_level() {
    for (level, word) in [(Level::Light, "light/"), (Level::Detailed, "")] {
        let dir = scratch();
        let path = level_dir(dir.path(), level, "refused").join("missing-task-id.json");
        let mut record = read_json(&path);
        record["method"] = json!("Another method.");
        write_json(&path, &record);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{word}: {}", text(&report));
        let base = if level == Level::Light {
            "report-statuses.json"
        } else {
            "report-minimal.json"
        };
        assert_eq!(
            failures(&report)[0],
            &format!("D4 fails: refused case examples/exchange-b/{word}refused/missing-task-id.json does not hold with examples/exchange-b/{word}refused/missing-task-id.expect.json: the case differs from its base {base} in more than /task_id"),
            "{word}: {}",
            text(&report)
        );
    }
}

#[test]
fn an_emptying_case_is_held_to_its_base_as_a_removing_case_is() {
    // The case of the statuses emptied stands in for the one of the method, with the item that the
    // command prints for the copy.
    let dir = scratch();
    forge_case(
        dir.path(),
        Level::Detailed,
        "empty-method",
        "empty-requirement-statuses",
        json!({"item": "B5 status for each requirement"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: refused case examples/exchange-b/refused/empty-method.json does not hold with examples/exchange-b/refused/empty-method.expect.json: the case differs from its base report-minimal.json in more than /method"],
        "{}",
        text(&report)
    );
}

#[test]
fn an_expect_file_that_does_not_fit_its_case_fails_naming_the_case() {
    let cases = [
        (
            json!({"base": "report-minimal-2.json"}),
            "base report-minimal-2.json is not an accepted example of the exchange",
        ),
        (
            json!({"pointer": "/no_such_item"}),
            "base report-statuses.json does not have /no_such_item",
        ),
        (
            json!({"change": "emptied"}),
            "the expect file says /task_id is emptied, and the case does not have it",
        ),
    ];
    for (change, why) in cases {
        let dir = scratch();
        let path =
            level_dir(dir.path(), Level::Light, "refused").join("missing-task-id.expect.json");
        let mut expect = read_json(&path);
        for (key, value) in change.as_object().unwrap() {
            expect[key] = value.clone();
        }
        write_json(&path, &expect);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{why}: {}", text(&report));
        let first = format!(
            "D4 fails: refused case examples/exchange-b/light/refused/missing-task-id.json does not hold with examples/exchange-b/light/refused/missing-task-id.expect.json: {why}"
        );
        assert_eq!(failures(&report)[0], &first, "{}", text(&report));
    }
}

#[test]
fn a_base_that_cannot_be_read_is_one_failure_at_each_level_and_not_one_per_case() {
    // The base of the lighter level's refusal cases is not JSON. That is one failure, for the base,
    // and the refusal cases made from it are not each said not to hold.
    let dir = scratch();
    fs::write(
        dir.path()
            .join(B)
            .join("light/accepted/report-statuses.json"),
        "{not json",
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let lines = failures(&report);
    assert!(
        lines.iter().any(|line| line.contains(
            "accepted case examples/exchange-b/light/accepted/report-statuses.json is not valid JSON"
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

// The two levels are read apart.

#[test]
fn a_checker_that_prints_accepted_for_everything_fails_for_every_refused_case_at_each_level() {
    let dir = scratch();
    let report = run_with(dir.path(), "echo accepted");
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let (_, light_refused) = counts(Level::Light);
    let (_, detailed_refused) = counts(Level::Detailed);
    let cases: Vec<_> = failures(&report)
        .into_iter()
        .filter(|line| line.starts_with("D4 fails: case "))
        .collect();
    let at = |word: &str| {
        cases
            .iter()
            .filter(|line| {
                line.split(": expected")
                    .next()
                    .unwrap()
                    .ends_with(&format!("at the {word} level"))
            })
            .count()
    };
    assert_eq!(at("light"), light_refused, "{}", text(&report));
    assert_eq!(at("detailed"), detailed_refused, "{}", text(&report));
    assert_eq!(cases.len(), light_refused + detailed_refused);
    assert!(cases
        .iter()
        .all(|line| line.contains("got exit 0 and output \"accepted\\n\"")));
    // The accepted cases are not among the failures, and the pair fails at the detailed level.
    assert!(cases.iter().all(|line| !line.contains("expected exit 0")));
    assert!(
        text(&report).contains("D4 fails: the bare-followed pair: examples/exchange-b/light/accepted/report-followed.json at the detailed level: expected exit 1"),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"));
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
            every_case_and_the_pair(),
            "{body}: {}",
            text(&report)
        );
        assert!(!text(&report).contains("D4 passes:"), "{body}");
    }
}

#[test]
fn a_checker_that_ignores_the_level_fails_at_the_level_that_it_ignores() {
    // Always the detailed level: the bare followed and the statuses without an assigner are
    // refused where the lighter level accepts them.
    let dir = scratch();
    let report = run_with(dir.path(), "exec {real} --exchange \"$2\" \"$5\"");
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert!(
        found
            .iter()
            .all(|line| !line.contains("at the detailed level")
                || line.contains("the bare-followed pair")),
        "{}",
        text(&report)
    );
    for case in [
        "light/accepted/report-followed.json",
        "light/accepted/report-statuses.json",
        "light/changed/followed-true-beside-statuses.json",
        "light/changed/requirement-statuses-assigned-by-only.json",
    ] {
        assert!(
            found.iter().any(|line| line.starts_with(&format!(
                "D4 fails: case examples/exchange-b/{case} at the light level: expected exit 0"
            ))),
            "{case}\n{}",
            text(&report)
        );
    }
    // Always the lighter level: a missing assigner is accepted where the detailed level refuses it.
    let report = run_with(
        dir.path(),
        "exec {real} --exchange \"$2\" --level light \"$5\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    for case in [
        "refused/missing-requirement-statuses-0-assigned-by.json",
        "refused/missing-requirement-statuses-0-basis.json",
        "light/accepted/report-followed.json",
    ] {
        assert!(
            found.iter().any(|line| line.starts_with(&format!(
                "D4 fails: case examples/exchange-b/{case} at the detailed level: expected exit 1"
            ))),
            "{case}\n{}",
            text(&report)
        );
    }
    assert!(
        found.iter().all(|line| !line.contains("at the light level")
            && !line.contains("the bare-followed pair: examples/exchange-b/light/accepted/report-followed.json at the light")),
        "{}",
        text(&report)
    );
}

#[test]
fn a_checker_that_accepts_one_record_at_one_level_fails_for_that_case_at_that_level_only() {
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "case \"$4:$5\" in\nlight:*/exchange-b/light/refused/missing-method.json) echo accepted; exit 0;; esac\nexec {real} \"$@\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert_eq!(found.len(), 1, "{}", text(&report));
    assert!(
        found[0].starts_with("D4 fails: case examples/exchange-b/light/refused/missing-method.json at the light level: expected exit 1 and output \"refused: missing B6 method\\n\", got exit 0 and output \"accepted\\n\""),
        "{}",
        found[0]
    );
}

#[test]
fn a_checker_that_reads_followed_false_at_the_detailed_level_as_it_does_at_the_lighter_one_fails() {
    // The detailed level does not read `followed`: complete statuses beside `followed: false` are
    // accepted there and refused at the lighter level, which is why the levels are not nested.
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "case \"$4:$5\" in\ndetailed:*/exchange-b/changed/followed-false-beside-statuses.json) echo 'refused: invalid B5 status for each requirement: bare confirmation of the lighter level: expected the value true'; exit 1;; esac\nexec {real} \"$@\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert_eq!(found.len(), 1, "{}", text(&report));
    assert!(
        found[0].starts_with("D4 fails: case examples/exchange-b/changed/followed-false-beside-statuses.json at the detailed level: expected exit 0 and output \"accepted\\n\", got exit 1"),
        "{}",
        found[0]
    );
}

#[test]
fn an_accepted_report_of_the_detailed_level_is_read_at_the_lighter_level_too() {
    // A checker that refuses it at the lighter level only: one failure, at that level.
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "case \"$4:$5\" in\nlight:*/exchange-b/accepted/report-minimal.json) echo 'refused: missing X'; exit 1;; esac\nexec {real} \"$@\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert_eq!(found.len(), 1, "{}", text(&report));
    assert!(
        found[0].starts_with("D4 fails: case examples/exchange-b/accepted/report-minimal.json at the light level: expected exit 0"),
        "{}",
        found[0]
    );
    // Refused at both levels: two lines, one for each level, and neither hides the other.
    let report = run_with(
        dir.path(),
        "case \"$5\" in\n*/exchange-b/accepted/report-minimal.json) echo 'refused: missing X'; exit 1;; esac\nexec {real} \"$@\"",
    );
    let found = failures(&report);
    let at = |word: &str| {
        found
            .iter()
            .filter(|line| line.starts_with(&format!("D4 fails: case examples/exchange-b/accepted/report-minimal.json at the {word} level")))
            .count()
    };
    assert_eq!((at("light"), at("detailed")), (1, 1), "{}", text(&report));
}

#[test]
fn what_the_checker_prints_beyond_the_line_fails() {
    let dir = scratch();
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
            every_case_and_the_pair(),
            "{why}: {}",
            text(&report)
        );
    }
    let report = run_with(dir.path(), "{real} \"$@\"\nrc=$?\necho oops >&2\nexit $rc");
    assert!(failures(&report)[0].contains("and error output \"oops\\n\""));
}

#[test]
fn a_checker_that_names_an_item_differently_fails() {
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "out=$({real} \"$@\")\nrc=$?\nprintf '%s\\n' \"$out\" | sed 's/B5 status for each requirement/B5 status of each requirement/'\nexit $rc",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert!(!found.is_empty());
    for line in found {
        assert!(
            line.contains("B5 status for each requirement")
                && line.contains("got exit 1 and output")
                && line.contains("B5 status of each requirement"),
            "{line}"
        );
    }
}

#[test]
fn an_expect_file_that_names_another_item_than_the_checker_prints_fails() {
    for (level, word) in [(Level::Detailed, ""), (Level::Light, "light/")] {
        let dir = scratch();
        let path = level_dir(dir.path(), level, "refused").join("missing-task-id.expect.json");
        let mut expect = read_json(&path);
        expect["item"] = json!("B1 task identifier");
        write_json(&path, &expect);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{}", text(&report));
        let found = failures(&report);
        assert_eq!(found.len(), 1, "{}", text(&report));
        assert!(
            found[0].contains(&format!("examples/exchange-b/{word}refused/missing-task-id.json at the "))
                && found[0].contains("expected exit 1 and output \"refused: missing B1 task identifier\\n\", got exit 1 and output \"refused: missing B1 task ID\\n\""),
            "{}",
            found[0]
        );
    }
    // The same in a case of `changed/`, and with the reason.
    let dir = scratch();
    let path = level_dir(dir.path(), Level::Light, "changed").join("followed-false.expect.json");
    let mut expect = read_json(&path);
    expect["reason"] = json!("expected the value false");
    write_json(&path, &expect);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(failures(&report).len(), 1, "{}", text(&report));
}

#[test]
fn a_checker_that_dies_of_a_signal_fails() {
    let dir = scratch();
    let report = run_with(dir.path(), "kill -9 $$");
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(failures(&report)[0].contains(", got no exit code and output \"\""));
}

// The bare-followed pair, which is checked on its own.

const FOLLOWED: &str = "examples/exchange-b/light/accepted/report-followed.json";

#[test]
fn a_checker_that_accepts_the_bare_followed_report_at_the_detailed_level_fails_the_case_and_the_pair(
) {
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "case \"$4:$5\" in\ndetailed:*/light/accepted/report-followed.json) echo accepted; exit 0;; esac\nexec {real} \"$@\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [
            &format!("D4 fails: case {FOLLOWED} at the detailed level: expected exit 1 and output \"refused: missing B5 status for each requirement\\n\", got exit 0 and output \"accepted\\n\""),
            &format!("D4 fails: the bare-followed pair: {FOLLOWED} at the detailed level: expected exit 1 and output \"refused: missing B5 status for each requirement\\n\", got exit 0 and output \"accepted\\n\""),
        ],
        "{}",
        text(&report)
    );
}

#[test]
fn a_checker_that_refuses_the_bare_followed_report_at_the_lighter_level_fails_the_case_and_the_pair(
) {
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "case \"$4:$5\" in\nlight:*/light/accepted/report-followed.json) echo 'refused: missing B5 status for each requirement'; exit 1;; esac\nexec {real} \"$@\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let found = failures(&report);
    assert_eq!(found.len(), 2, "{}", text(&report));
    assert!(found[0].starts_with(&format!(
        "D4 fails: case {FOLLOWED} at the light level: expected exit 0 and output \"accepted\\n\""
    )));
    assert!(found[1].starts_with(&format!(
        "D4 fails: the bare-followed pair: {FOLLOWED} at the light level: expected exit 0"
    )));
}

#[test]
fn the_pair_does_not_depend_on_what_the_expect_file_says() {
    // The expect file says that the bare-followed report is accepted at the detailed level, and the
    // checker agrees with it. The comparison of the cases passes, and the pair does not.
    let dir = scratch();
    let path = dir
        .path()
        .join(B)
        .join("light/accepted/report-followed.expect.json");
    write_json(&path, &json!({"verdict": "accepted"}));
    let report = run_with(
        dir.path(),
        "case \"$4:$5\" in\ndetailed:*/light/accepted/report-followed.json) echo accepted; exit 0;; esac\nexec {real} \"$@\"",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        [&format!("D4 fails: the bare-followed pair: {FOLLOWED} at the detailed level: expected exit 1 and output \"refused: missing B5 status for each requirement\\n\", got exit 0 and output \"accepted\\n\"")],
        "{}",
        text(&report)
    );
    // With the real checker, the expect file that says accepted is a mismatch of its own.
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        failures(&report)[0].starts_with(&format!(
            "D4 fails: case {FOLLOWED} at the detailed level: expected exit 0 and output \"accepted\\n\""
        )),
        "{}",
        text(&report)
    );
}

#[test]
fn a_bare_followed_report_that_is_not_the_complete_report_with_followed_fails() {
    let dir = scratch();
    let path = dir.path().join(FOLLOWED);
    let mut record = read_json(&path);
    record["task_id"] = json!("task-9999");
    write_json(&path, &record);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    // The pair fails, and so does each changed case that is made from the report: it is no longer
    // its base with one item changed. The binary judges the report as before, so no case is a
    // mismatch.
    let found = failures(&report);
    assert!(
        found.contains(&&"D4 fails: the bare-followed pair: examples/exchange-b/light/accepted/report-followed.json is not examples/exchange-b/light/accepted/report-statuses.json with its requirement statuses replaced by followed true".to_owned()),
        "{}",
        text(&report)
    );
    assert!(
        found
            .iter()
            .all(|line| line.contains("the bare-followed pair")
                || (line.starts_with("D4 fails: changed case examples/exchange-b/light/changed/")
                    && line.contains("does not hold with"))),
        "{}",
        text(&report)
    );
    // It carries statuses beside the followed: that is not a bare followed.
    let dir = scratch();
    let path = dir.path().join(FOLLOWED);
    let complete = read_json(
        &dir.path()
            .join(B)
            .join("light/accepted/report-statuses.json"),
    );
    let mut record = read_json(&path);
    record["requirement_statuses"] = complete["requirement_statuses"].clone();
    write_json(&path, &record);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        failures(&report).iter().any(|line| line.contains("is not examples/exchange-b/light/accepted/report-statuses.json with its requirement statuses replaced by followed true")),
        "{}",
        text(&report)
    );
    // A followed that is not true.
    let dir = scratch();
    let path = dir.path().join(FOLLOWED);
    let mut record = read_json(&path);
    record["followed"] = json!(false);
    write_json(&path, &record);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        failures(&report).iter().any(|line| line
            .contains("is not examples/exchange-b/light/accepted/report-statuses.json with")),
        "{}",
        text(&report)
    );
}

#[test]
fn a_complete_report_without_statuses_is_no_base_for_the_pair() {
    let dir = scratch();
    let path = dir
        .path()
        .join(B)
        .join("light/accepted/report-statuses.json");
    let mut record = read_json(&path);
    record
        .as_object_mut()
        .unwrap()
        .remove("requirement_statuses");
    write_json(&path, &record);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D4 fails: the bare-followed pair: examples/exchange-b/light/accepted/report-statuses.json has no requirement statuses to replace"),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"));
}

#[test]
fn a_missing_bare_followed_report_or_complete_report_fails() {
    for name in ["report-followed", "report-statuses"] {
        let dir = scratch();
        let light = dir.path().join(B).join("light/accepted");
        fs::remove_file(light.join(format!("{name}.json"))).unwrap();
        let _ = fs::remove_file(light.join(format!("{name}.expect.json")));
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{name}: {}", text(&report));
        assert!(
            text(&report).contains(&format!(
                "D4 fails: the bare-followed pair needs examples/exchange-b/light/accepted/{name}.json, which is not an accepted case"
            )),
            "{name}\n{}",
            text(&report)
        );
        assert!(!text(&report).contains("D4 passes:"), "{name}");
    }
}

#[test]
fn the_expect_file_of_the_bare_followed_report_is_required() {
    let dir = scratch();
    fs::remove_file(
        dir.path()
            .join(B)
            .join("light/accepted/report-followed.expect.json"),
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: the bare-followed pair: examples/exchange-b/light/accepted/report-followed.json has no expect file for its reading at the detailed level"],
        "{}",
        text(&report)
    );
}

#[test]
fn an_expect_file_beside_an_accepted_case_must_be_valid_and_have_a_case() {
    let light = |dir: &Path| dir.join(B).join("light/accepted");
    // A verdict that is not one.
    let dir = scratch();
    write_json(
        &light(dir.path()).join("report-followed.expect.json"),
        &json!({"verdict": "refused", "item": "B5 status for each requirement"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D4 fails: expect file examples/exchange-b/light/accepted/report-followed.expect.json is not valid: verdict must be accepted, invalid, empty or missing, not refused"),
        "{}",
        text(&report)
    );
    // A verdict that needs an item and has none; not JSON.
    for (body, why) in [
        (
            r#"{"verdict": "missing"}"#,
            "is not valid: item must be a non-empty string",
        ),
        ("{", "is not valid JSON"),
    ] {
        let dir = scratch();
        fs::write(light(dir.path()).join("report-followed.expect.json"), body).unwrap();
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{}", text(&report));
        assert!(
            text(&report).contains(&format!("D4 fails: expect file examples/exchange-b/light/accepted/report-followed.expect.json {why}")),
            "{}",
            text(&report)
        );
    }
    // An expect file that no report goes with.
    let dir = scratch();
    write_json(
        &light(dir.path()).join("other.expect.json"),
        &json!({"verdict": "accepted"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: expect file examples/exchange-b/light/accepted/other.expect.json has no accepted case"],
        "{}",
        text(&report)
    );
    // The detailed level takes none beside an accepted report: that is an unexpected entry.
    let dir = scratch();
    write_json(
        &dir.path()
            .join(B)
            .join("accepted/report-minimal.expect.json"),
        &json!({"verdict": "accepted"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: unexpected entry examples/exchange-b/accepted/report-minimal.expect.json"],
        "{}",
        text(&report)
    );
}

#[test]
fn a_report_that_is_read_at_the_detailed_level_and_accepted_there_is_counted_there() {
    // A second report of the lighter level whose expect file says `accepted` at the detailed
    // level: a complete report, which both levels accept.
    let dir = scratch();
    let light = dir.path().join(B).join("light/accepted");
    fs::copy(
        dir.path().join(B).join("accepted/report-detailed.json"),
        light.join("report-both.json"),
    )
    .unwrap();
    write_json(
        &light.join("report-both.expect.json"),
        &json!({"verdict": "accepted"}),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 0, "{}", text(&report));
    let (la, lr) = counts(Level::Light);
    let (da, dr) = counts(Level::Detailed);
    assert_eq!(
        report.lines,
        [format!("D4 passes: light {} cases ({} accepted, {lr} refused), detailed {} cases ({} accepted, {dr} refused), every required item of B has a refusal case at each level, bare followed accepted at light and refused at detailed, 0 mismatches", la + 1 + lr, la + 1, da + 1 + dr, da + 1)]
    );
}

// The directories of the two levels.

#[test]
fn a_name_in_both_directories_of_accepted_cases_fails() {
    let dir = scratch();
    fs::copy(
        dir.path().join(B).join("accepted/report-minimal.json"),
        dir.path()
            .join(B)
            .join("light/accepted/report-minimal.json"),
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: accepted case report-minimal.json is in examples/exchange-b/light/accepted and in examples/exchange-b/accepted: a base is named by its file name"],
        "{}",
        text(&report)
    );
}

#[test]
fn a_level_without_accepted_cases_fails() {
    // The lighter level reads the accepted reports of the detailed level too, so it has cases of
    // its own only when `light/accepted/` has them; D4 says that the pair is missing.
    let dir = scratch();
    fs::remove_dir_all(dir.path().join(B).join("light/accepted")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        text(&report).contains("D4 fails: the bare-followed pair needs examples/exchange-b/light/accepted/report-followed.json, which is not an accepted case"),
        "{}",
        text(&report)
    );
    // Without either directory of accepted cases neither level has one.
    let dir = scratch();
    fs::remove_dir_all(dir.path().join(B).join("light/accepted")).unwrap();
    fs::remove_dir_all(dir.path().join(B).join("accepted")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    for expected in [
        "D4 fails: exchange B at the light level has no accepted cases (examples/exchange-b/light/accepted)",
        "D4 fails: exchange B at the detailed level has no accepted cases (examples/exchange-b/accepted)",
    ] {
        assert!(
            report.lines.contains(&expected.to_owned()),
            "{expected}\n{}",
            text(&report)
        );
    }
    assert!(!text(&report).contains("D4 passes:"));
}

#[test]
fn a_level_without_refused_cases_fails_and_the_other_is_not_affected() {
    let dir = scratch();
    for kind in ["refused", "changed"] {
        fs::remove_dir_all(dir.path().join(B).join("light").join(kind)).unwrap();
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        report.lines.contains(
            &"D4 fails: exchange B at the light level has no refused cases (examples/exchange-b/light/refused)".to_owned()
        ),
        "{}",
        text(&report)
    );
    // Every required item of the lighter level lacks its case; the detailed level lacks none.
    assert!(text(&report).contains(
        "D4 fails: no refusal case for /task_id (B1 task ID) in exchange B at the light level"
    ));
    assert!(
        !text(&report).contains("at the detailed level"),
        "{}",
        text(&report)
    );

    let dir = scratch();
    for kind in ["refused", "changed"] {
        fs::remove_dir_all(dir.path().join(B).join(kind)).unwrap();
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        report.lines.contains(
            &"D4 fails: exchange B at the detailed level has no refused cases (examples/exchange-b/refused)".to_owned()
        ),
        "{}",
        text(&report)
    );
    assert!(
        !text(&report).contains("at the light level"),
        "{}",
        text(&report)
    );
}

#[test]
fn an_empty_corpus_fails_and_a_missing_one_is_unmeasured() {
    let dir = scratch();
    fs::remove_dir_all(dir.path().join(B)).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    for word in ["light", "detailed"] {
        assert!(
            text(&report).contains(&format!(
                "D4 fails: exchange B at the {word} level has no accepted cases"
            )),
            "{}",
            text(&report)
        );
        assert!(
            text(&report).contains(&format!(
                "D4 fails: exchange B at the {word} level has no refused cases"
            )),
            "{}",
            text(&report)
        );
    }
    assert!(!text(&report).contains("D4 passes:"));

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
    for (level, kind, stem) in [
        (Level::Detailed, "refused", "missing-task-id"),
        (Level::Light, "refused", "missing-method"),
        (Level::Detailed, "changed", "run-id-empty"),
        (Level::Light, "changed", "followed-false"),
    ] {
        fs::remove_file(level_dir(dir.path(), level, kind).join(format!("{stem}.expect.json")))
            .unwrap();
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    for expected in [
        "D4 fails: refused case examples/exchange-b/refused/missing-task-id.json has no expect file examples/exchange-b/refused/missing-task-id.expect.json",
        "D4 fails: refused case examples/exchange-b/light/refused/missing-method.json has no expect file examples/exchange-b/light/refused/missing-method.expect.json",
        "D4 fails: changed case examples/exchange-b/changed/run-id-empty.json has no expect file examples/exchange-b/changed/run-id-empty.expect.json",
        "D4 fails: changed case examples/exchange-b/light/changed/followed-false.json has no expect file examples/exchange-b/light/changed/followed-false.expect.json",
        "D4 fails: no refusal case for /task_id (B1 task ID) in exchange B at the detailed level",
        "D4 fails: no refusal case for /method (B6 method) in exchange B at the light level",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}

#[test]
fn an_expect_file_without_a_case_fails_and_does_not_count_as_a_case() {
    let dir = scratch();
    for (level, kind, stem) in [
        (Level::Detailed, "refused", "missing-task-id"),
        (Level::Light, "refused", "missing-method"),
        (Level::Detailed, "changed", "run-id-empty"),
        (Level::Light, "changed", "followed-false"),
    ] {
        fs::remove_file(level_dir(dir.path(), level, kind).join(format!("{stem}.json"))).unwrap();
    }
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    for expected in [
        "D4 fails: expect file examples/exchange-b/refused/missing-task-id.expect.json has no refused case",
        "D4 fails: expect file examples/exchange-b/light/refused/missing-method.expect.json has no refused case",
        "D4 fails: expect file examples/exchange-b/changed/run-id-empty.expect.json has no changed case",
        "D4 fails: expect file examples/exchange-b/light/changed/followed-false.expect.json has no changed case",
        "D4 fails: no refusal case for /task_id (B1 task ID) in exchange B at the detailed level",
        "D4 fails: no refusal case for /method (B6 method) in exchange B at the light level",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}

#[test]
fn an_expect_file_that_is_not_valid_fails() {
    let dir = scratch();
    let refused = level_dir(dir.path(), Level::Light, "refused");
    let path = refused.join("missing-task-id.expect.json");
    let mut expect = read_json(&path);
    expect["change"] = json!("deleted");
    write_json(&path, &expect);
    fs::write(refused.join("missing-record-id.expect.json"), "{").unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    let out = text(&report);
    assert!(
        out.contains("D4 fails: expect file examples/exchange-b/light/refused/missing-task-id.expect.json is not valid: change must be removed or emptied, not deleted"),
        "{out}"
    );
    assert!(
        out.contains("D4 fails: expect file examples/exchange-b/light/refused/missing-record-id.expect.json is not valid JSON"),
        "{out}"
    );
}

#[test]
fn a_changed_case_that_does_not_hold_with_its_expect_file_fails_at_each_level() {
    let dir = scratch();
    for (level, word, base) in [
        (Level::Detailed, "", "report-detailed.json"),
        (Level::Light, "light/", "report-statuses.json"),
    ] {
        let changed = level_dir(dir.path(), level, "changed");
        // It is made from a base that is not an accepted example.
        let path = changed.join("run-id-empty.expect.json");
        let mut expect = read_json(&path);
        expect["base"] = json!("report-2.json");
        write_json(&path, &expect);
        // Something else differs from the base besides the item that it names.
        let path = changed.join("record-id-with-a-space.json");
        let mut record = read_json(&path);
        record["task_id"] = json!("task-9999");
        write_json(&path, &record);
        // The item is the same as in the base, and the whole case is the same as its base.
        let path = changed.join("requirement-statuses-status-not-met.json");
        let mut record = read_json(&path);
        record["record_id"] = json!("rec-b-9999");
        record["requirement_statuses"][0]["status"] =
            read_json(&level_dir(dir.path(), level, "accepted").join(base))["requirement_statuses"]
                [0]["status"]
                .clone();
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
                "run-id-empty",
                "base report-2.json is not an accepted example of the exchange".to_owned(),
            ),
            (
                "record-id-with-a-space",
                "the case differs from its base in more than /record_id".to_owned(),
            ),
            (
                "requirement-statuses-status-not-met",
                "/requirement_statuses/0/status is the same as in the base".to_owned(),
            ),
            (
                "protocol-version-wrong",
                "the case is the same as its base".to_owned(),
            ),
        ] {
            assert!(
                out.contains(&format!("D4 fails: changed case examples/exchange-b/{word}changed/{stem}.json does not hold with examples/exchange-b/{word}changed/{stem}.expect.json: {why}")),
                "{word}{stem}\n{out}"
            );
        }
    }
}

#[test]
fn a_case_that_is_not_json_fails() {
    let dir = scratch();
    fs::write(
        dir.path().join(B).join("accepted/report-detailed.json"),
        "{",
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    // The report is a case of both levels and is reported once.
    assert_eq!(
        failures(&report)
            .iter()
            .filter(|line| line.contains("is not valid JSON"))
            .count(),
        1,
        "{}",
        text(&report)
    );
    assert!(
        text(&report).contains("D4 fails: accepted case examples/exchange-b/accepted/report-detailed.json is not valid JSON"),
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
        "examples/exchange-b/accepted/report-minimal.json",
        "examples/exchange-b/light/accepted/report-statuses.json",
        "examples/exchange-b/light/refused/missing-task-id.json",
        "examples/exchange-b/changed/run-id-empty.json",
        "examples/exchange-b/light/changed/followed-false.json",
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
fn an_expect_file_that_cannot_be_read_is_unmeasured_and_leaves_the_coverage_of_its_level_unmeasured(
) {
    let dir = scratch();
    let stem = "examples/exchange-b/light/refused/missing-task-id.expect.json";
    make_unreadable(&dir.path().join(stem));
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(
        report.lines[1],
        "unmeasured: refusal-case coverage of the required items of exchange B at the light level, because an expect file cannot be read"
    );
    assert!(
        !text(&report).contains("no refusal case"),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"));

    // An expect file beside an accepted case that cannot be read: the bare-followed reading.
    let dir = scratch();
    make_unreadable(
        &dir.path()
            .join("examples/exchange-b/light/accepted/report-followed.expect.json"),
    );
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        report.lines.iter().any(|line| line.starts_with(
            "unmeasured: cannot read examples/exchange-b/light/accepted/report-followed.expect.json: "
        )),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"));
}

#[test]
fn an_unmeasured_reason_does_not_hide_a_failure() {
    let dir = scratch();
    make_unreadable(
        &dir.path()
            .join("examples/exchange-b/light/changed/followed-false.json"),
    );
    remove_case(dir.path(), Level::Detailed, "refused", "missing-task-id");
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(text(&report).contains("D4 fails: no refusal case for /task_id"));
    assert!(text(&report)
        .contains("unmeasured: cannot read examples/exchange-b/light/changed/followed-false.json"));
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
    assert!(!text(&report).contains("D4 passes:"));
}

#[test]
fn a_workspace_that_cannot_be_built_is_unmeasured() {
    let dir = scratch();
    let empty = tempfile::tempdir().unwrap();
    let report = run(dir.path(), &Cli::Build(empty.path().to_owned()));
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).starts_with("unmeasured: cannot build the checker: "),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:"));
}

#[test]
fn a_failure_decides_the_exit_code_over_a_checker_that_cannot_start() {
    let dir = scratch();
    remove_case(dir.path(), Level::Light, "refused", "missing-task-id");
    let report = run(dir.path(), &Cli::Path(dir.path().join("no-such-checker")));
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(text(&report).contains(
        "D4 fails: no refusal case for /task_id (B1 task ID) in exchange B at the light level"
    ));
    assert!(text(&report).contains("unmeasured: cannot run the checker "));
}

#[test]
fn a_repository_without_its_directories_does_not_build_the_checker() {
    // The workspace that would be built holds no manifest, so a build would say so as a second
    // reason: only the directories that cannot be read are said.
    let dir = scratch();
    fs::remove_dir_all(dir.path().join("examples")).unwrap();
    let empty = tempfile::tempdir().unwrap();
    let report = run(dir.path(), &Cli::Build(empty.path().to_owned()));
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert_eq!(report.lines.len(), 1, "{}", text(&report));
    assert!(
        report.lines[0].starts_with("unmeasured: cannot read ")
            && report.lines[0].ends_with("/examples: no such directory"),
        "{}",
        text(&report)
    );
}

#[test]
fn a_schema_that_cannot_be_read_is_unmeasured() {
    let dir = scratch();
    fs::remove_file(
        dir.path()
            .join("schemas/exchange-b-report-light.schema.json"),
    )
    .unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).contains("unmeasured: cannot derive the required items of exchange B at the light level from its schema: cannot read "),
        "{}",
        text(&report)
    );
    assert!(!text(&report).contains("D4 passes:") && !text(&report).contains("D4 fails:"));

    // The schema of the detailed level, which every walk reads.
    let dir = scratch();
    fs::remove_file(dir.path().join("schemas/exchange-b-report.schema.json")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).contains("unmeasured: cannot derive the required items of exchange B at the detailed level from its schema: cannot read "),
        "{}",
        text(&report)
    );

    let dir = scratch();
    fs::remove_dir_all(dir.path().join("schemas")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(report.lines[0].starts_with("unmeasured: cannot read "));
}

#[test]
fn a_required_item_made_through_a_keyword_that_is_not_followed_is_unmeasured() {
    let dir = scratch();
    let path = dir
        .path()
        .join("schemas/exchange-b-report-light.schema.json");
    let mut schema = read_json(&path);
    schema["properties"]["issuer"]["oneOf"] = json!([{"required": ["party_id"]}]);
    write_json(&path, &schema);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 2, "{}", text(&report));
    assert!(
        text(&report).contains(
            "unmeasured: schema keyword oneOf at /issuer carries required and is not followed"
        ),
        "{}",
        text(&report)
    );
}

// Names that hold control characters.

const NASTY: &str = "x\nD4 passes: light 1 cases\r\u{1b}[2J\\n";
const NASTY_SHOWN: &str = "x\\nD4 passes: light 1 cases\\r\\x1b[2J\\\\n";

fn assert_lines_are_safe(report: &Report) {
    for line in &report.lines {
        assert!(!line.chars().any(char::is_control), "{line:?}");
    }
    assert!(
        !text(report)
            .lines()
            .any(|line| line.starts_with("D4 passes:")),
        "{}",
        text(report)
    );
}

#[test]
fn a_file_name_cannot_forge_a_passes_line() {
    let dir = scratch();
    let accepted = dir.path().join(B).join("light/accepted");
    // A name that is a valid case, which the checker refuses, and one that is not a case.
    fs::copy(
        dir.path()
            .join(B)
            .join("light/refused/missing-task-id.json"),
        accepted.join(format!("{NASTY}.json")),
    )
    .unwrap();
    fs::write(accepted.join(format!("{NASTY}.txt")), "").unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    let shown = format!("examples/exchange-b/light/accepted/{NASTY_SHOWN}");
    assert!(
        report
            .lines
            .contains(&format!("D4 fails: unexpected entry {shown}.txt")),
        "{}",
        text(&report)
    );
    assert!(
        report.lines.iter().any(|line| line.starts_with(&format!(
            "D4 fails: case {shown}.json at the light level: expected exit 0"
        ))),
        "{}",
        text(&report)
    );
}

#[test]
fn a_name_in_the_directories_of_both_levels_is_printed_escaped() {
    let dir = scratch();
    let refused = dir.path().join(B).join("refused");
    let light_refused = dir.path().join(B).join("light/refused");
    let changed = dir.path().join(B).join("changed");
    let light_changed = dir.path().join(B).join("light/changed");
    fs::write(refused.join(format!("{NASTY}.json")), "{}").unwrap();
    fs::write(light_refused.join(format!("{NASTY}.json")), "{}").unwrap();
    fs::write(changed.join(format!("other-{NASTY}.expect.json")), "{}").unwrap();
    fs::create_dir(light_changed.join(format!("dir-{NASTY}"))).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    let shown = format!("examples/exchange-b/refused/{NASTY_SHOWN}");
    let light_shown = format!("examples/exchange-b/light/refused/{NASTY_SHOWN}");
    let other = format!("examples/exchange-b/changed/other-{NASTY_SHOWN}");
    let dir_shown = format!("examples/exchange-b/light/changed/dir-{NASTY_SHOWN}");
    for expected in [
        format!("D4 fails: refused case {shown}.json has no expect file {shown}.expect.json"),
        format!("D4 fails: refused case {light_shown}.json has no expect file {light_shown}.expect.json"),
        format!("D4 fails: expect file {other}.expect.json has no changed case"),
        format!("D4 fails: unexpected entry {dir_shown}"),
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
        .join("examples/exchange-b/light/refused/missing-task-id.expect.json");
    let mut expect = read_json(&path);
    expect["item"] = json!(NASTY);
    write_json(&path, &expect);
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert!(
        text(&report)
            .contains("expected exit 1 and output \"refused: missing x\\nD4 passes: light 1 cases"),
        "{}",
        text(&report)
    );

    // The checker prints a verdict of D4 on a line of its own.
    let dir = scratch();
    let report = run_with(
        dir.path(),
        "echo 'D4 passes: light 1 cases (1 accepted, 0 refused), detailed 0 cases (0 accepted, 0 refused), every required item of B has a refusal case at each level, bare followed accepted at light and refused at detailed, 0 mismatches'\nexit 0",
    );
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_lines_are_safe(&report);
    assert!(
        report
            .lines
            .iter()
            .all(|line| !line.starts_with("D4 passes:")),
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

/// What stands around the directories that hold cases is read too. D4 reads `examples/`, the
/// directory of exchange B and its `light/` directory: each holds directories of allowed names and
/// nothing else.
#[test]
fn a_stray_entry_of_examples_or_of_an_exchange_directory_is_an_unexpected_entry() {
    for place in [STRAY_PLACES[0], STRAY_PLACES[2], STRAY_PLACES[4]] {
        let dir = scratch();
        let planted = plant_strays(dir.path(), place);
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{place}: {}", text(&report));
        let expected: Vec<String> = planted
            .iter()
            .map(|path| format!("D4 fails: unexpected entry {path}"))
            .collect();
        assert_eq!(report.lines, expected, "{place}");
    }
}

#[test]
fn a_link_with_the_name_of_a_directory_of_an_exchange_is_an_unexpected_entry() {
    let dir = scratch();
    let light = dir.path().join("examples/exchange-b/light");
    fs::rename(light.join("changed"), dir.path().join("changed-moved")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("changed-moved"), light.join("changed")).unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert!(
        report
            .lines
            .contains(&"D4 fails: unexpected entry examples/exchange-b/light/changed".to_owned()),
        "{}",
        text(&report)
    );
}

// Entries that D4 would otherwise skip without a word.

#[test]
fn an_entry_that_is_not_a_case_or_an_expect_file_fails_in_every_directory() {
    for kind in [
        "accepted",
        "refused",
        "changed",
        "light/accepted",
        "light/refused",
        "light/changed",
    ] {
        let dir = scratch();
        let path = dir.path().join(B).join(kind);
        fs::write(path.join(".DS_Store"), "").unwrap();
        std::os::unix::fs::symlink("nowhere.json", path.join("link.json")).unwrap();
        let report = run_real(dir.path());
        assert_eq!(report.exit_code, 1, "{kind}: {}", text(&report));
        for entry in [".DS_Store", "link.json"] {
            assert!(
                report.lines.contains(&format!(
                    "D4 fails: unexpected entry examples/exchange-b/{kind}/{entry}"
                )),
                "{kind}: {}",
                text(&report)
            );
        }
    }
}

#[test]
fn an_entry_in_the_accepted_directory_that_both_levels_read_is_one_line() {
    let dir = scratch();
    fs::write(dir.path().join(B).join("accepted/.DS_Store"), "").unwrap();
    let report = run_real(dir.path());
    assert_eq!(report.exit_code, 1, "{}", text(&report));
    assert_eq!(
        failures(&report),
        ["D4 fails: unexpected entry examples/exchange-b/accepted/.DS_Store"],
        "{}",
        text(&report)
    );
}

// What a launcher passes on.

#[test]
fn the_pass_line_has_the_form_that_the_launcher_and_the_card_look_for() {
    let report = run_real(&repo());
    let line = &report.lines[0];
    assert!(line.starts_with("D4 passes: light "), "{line}");
    assert!(
        line.contains(", detailed ")
            && line.ends_with(", every required item of B has a refusal case at each level, bare followed accepted at light and refused at detailed, 0 mismatches"),
        "{line}"
    );
}
