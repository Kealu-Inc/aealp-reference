//! D4: the command line checker over the cases of exchange B (reports).
//!
//! D4 starts the `aealp-check` binary with `--exchange b` on every case, and compares what the
//! binary prints and the exit code with what the case expects, as D3 does for tasks and handoffs:
//! it runs the program and does not call the library. The measurement of the cases is D3's
//! ([`crate::d3::measure_corpus`]). It reads `examples/exchange-b/accepted/`, `refused/` and
//! `changed/`: the examples that D2 reads, and the changed cases besides.
//!
//! The forms of the three directories are D3's: an accepted case prints `accepted`; a refused case
//! is its base with one item removed or emptied, has an expect file (`base`, `item`, `pointer`,
//! `change`) and prints `refused: missing <item>`, with ` (empty)` for an emptied string or list;
//! a changed case is its base with one item replaced or added, has an expect file with a
//! `verdict`, and prints what the verdict says.
//!
//! The same listing rules as D2 apply to the directories of exchange B, and an entry of `examples/`
//! or of `examples/exchange-b/` that is not a directory of an allowed name is an
//! `unexpected entry`.
//!
//! The bare-followed pair is checked on its own, apart from the comparison of the cases: the
//! bare-followed report, `changed/followed-instead-of-statuses.json`, must be the complete
//! per-requirement report of `accepted/report-detailed.json` with its `requirement_statuses`
//! replaced by `followed: true`, and the binary must print `refused: missing <item>` for it, where
//! `<item>` is the name that the lists give `/requirement_statuses`: a bare followed does not stand
//! for the status of each requirement. The pair does not depend on what an expect file says.
//!
//! The check fails when the binary prints another line or exits with another code, when a required
//! item of the schema (derived with [`crate::required::required_pointers`]) has no refusal case in
//! which it is removed, when there is no accepted case or no refused case, when a case, an expect
//! file or the bare-followed pair is not valid, and when `accepted/`, `refused/` or `changed/`
//! holds an entry that the rules of D2 do not allow. The demand reaches the later entries of a
//! list too, as D3's does: a required item inside a list entry has a refusal case at the second
//! entry, and a list that holds a required item has a refusal case at the third entry.
//!
//! It is unmeasured when the binary cannot be built or started, when a case, a schema or the list
//! of the names of the items cannot be read, and where D3 is unmeasured for the same reasons. An
//! unmeasured reason and no failure exits 2, and a pass is printed only when neither was observed
//! and the pair was run.
//!
//! Every name and text that a line holds is written with its control characters escaped, so that a
//! file name or an output of the binary cannot make a line of its own.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aealp_check::{Exchange, Names};
use serde_json::Value;

pub use crate::corpus::Report;
use crate::corpus::{check_examples_directory, check_exchange_directory, load, rel, Findings};
pub use crate::d3::Cli;
use crate::d3::{
    compare_cases, directories_exist, measure_corpus, mismatch, observe, resolve_binary, Case,
    Corpus, Expected, Measured, Tally,
};
use crate::{escape_controls, show_path};

/// The bare-followed report, a file of `changed/`.
const BARE_FOLLOWED: &str = "followed-instead-of-statuses.json";

/// The complete per-requirement report that the bare-followed report is made from, a file of
/// `accepted/`.
const COMPLETE: &str = "report-detailed.json";

/// The field of the status of each requirement, the item that a bare followed does not stand for.
const STATUSES: &str = "requirement_statuses";

/// The field of the bare followed.
const FOLLOWED: &str = "followed";

/// The corpus of exchange B: where its cases are, below `examples/exchange-b/`.
fn corpus(root: &Path) -> Corpus {
    Corpus::of_exchange(root, Exchange::B)
}

/// The directory of the accepted reports, below the root.
fn accepted_dir(root: &Path) -> PathBuf {
    corpus(root).accepted
}

/// The directory of the changed reports, below the root.
fn changed_dir(root: &Path) -> PathBuf {
    corpus(root).changed
}

/// Reads the cases of exchange B into `cases` and counts them in `tally`. Returns what was read of
/// them, or `None` when a directory could not be listed. D5 reads the same cases.
pub(crate) fn measure_reports(
    root: &Path,
    found: &mut Findings,
    tally: &mut Tally,
    cases: &mut Vec<Case>,
) -> Option<Measured> {
    check_examples_directory(root, found);
    check_exchange_directory(root, Exchange::B, found);
    measure_corpus(root, &corpus(root), found, tally, cases)
}

/// Runs D4 on the repository at `root`, with the binary `cli`.
#[must_use]
pub fn run(root: &Path, cli: &Cli) -> Report {
    let mut found = Findings::default();
    let mut tally = Tally::default();
    let mut cases = Vec::new();
    let mut pair_run = false;
    // Without the directories there is nothing to run the checker on, and it is not built for it.
    if directories_exist(root, &mut found) {
        let measured = measure_reports(root, &mut found, &mut tally, &mut cases);
        if let Some(binary) = resolve_binary(cli, &mut found) {
            if compare_cases(&binary, &cases, &mut found) {
                if let Some(measured) = &measured {
                    pair_run = check_pair(root, &binary, measured, &mut found);
                }
            }
        }
    }
    conclude(found, &tally, pair_run)
}

/// The lines and the exit code of a run: the failures, then what is unmeasured, and the line of a
/// pass only when nothing failed, nothing is unmeasured and the bare-followed pair was run.
fn conclude(mut found: Findings, tally: &Tally, pair_run: bool) -> Report {
    // The pair reads a case that the measurement has read, and a failure of the one is a failure of
    // the other.
    dedupe(&mut found.failures);
    dedupe(&mut found.unmeasured);
    let mut lines: Vec<String> = found
        .failures
        .iter()
        .map(|reason| format!("D4 fails: {reason}"))
        .collect();
    lines.extend(
        found
            .unmeasured
            .iter()
            .map(|reason| format!("unmeasured: {reason}")),
    );
    let exit_code = if !found.failures.is_empty() {
        1
    } else if !found.unmeasured.is_empty() {
        2
    } else if !pair_run {
        // Nothing failed and nothing is unmeasured, and the pair was still not run: a pass would
        // say what was not measured.
        lines.push("unmeasured: the bare-followed pair was not run".to_owned());
        2
    } else {
        lines.push(pass_line(tally));
        0
    };
    let lines = lines.iter().map(|line| escape_controls(line)).collect();
    Report { lines, exit_code }
}

/// The line of a pass: the cases that were run, counted as accepted and refused.
fn pass_line(tally: &Tally) -> String {
    format!(
        "D4 passes: reports {} cases ({} accepted, {} refused), every required item of B has a refusal case, bare followed refused, 0 mismatches",
        tally.accepted.saturating_add(tally.refused),
        tally.accepted,
        tally.refused
    )
}

/// Keeps the first of equal lines, in order.
pub(crate) fn dedupe(lines: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    lines.retain(|line| seen.insert(line.clone()));
}

/// The complete per-requirement report with its statuses replaced by `followed: true`: what a
/// bare-followed report is. `None` when the report has no statuses to replace.
fn bare_followed_of(complete: &Value) -> Option<Value> {
    let mut doc = complete.clone();
    let object = doc.as_object_mut()?;
    object.remove(STATUSES)?;
    object.insert(FOLLOWED.to_owned(), Value::Bool(true));
    Some(doc)
}

/// Checks the bare-followed pair on its own: the report is the complete report with the statuses
/// replaced by `followed: true`, and the binary refuses it for the status of each requirement.
/// Returns whether the pair was run, which it is when both reports could be read and the binary
/// was started on the bare-followed report.
fn check_pair(root: &Path, binary: &Path, measured: &Measured, found: &mut Findings) -> bool {
    match pair_report(root, measured, found) {
        Some(followed_path) => run_pair(root, binary, &followed_path, found),
        None => false,
    }
}

/// Reads the bare-followed pair: the complete report must be an accepted case that could be read,
/// the bare-followed report must be a changed case that could be read, and the second must be the
/// first with its statuses replaced. Returns the path of the bare-followed report, or `None` when
/// the pair cannot be run.
fn pair_report(root: &Path, measured: &Measured, found: &mut Findings) -> Option<PathBuf> {
    let followed_path = changed_dir(root).join(BARE_FOLLOWED);
    let complete_path = accepted_dir(root).join(COMPLETE);
    let mut ready = true;
    if !measured
        .changed_listing
        .examples
        .iter()
        .any(|example| example == BARE_FOLLOWED)
    {
        found.failures.push(format!(
            "the bare-followed pair needs {}, which is not a changed case",
            rel(root, &followed_path)
        ));
        ready = false;
    }
    if !measured
        .accepted_listing
        .examples
        .iter()
        .any(|example| example == COMPLETE)
    {
        found.failures.push(format!(
            "the bare-followed pair needs {}, which is not an accepted case",
            rel(root, &complete_path)
        ));
        ready = false;
    } else if !measured.accepted.contains_key(COMPLETE) {
        // The file is there and cannot be used: that is reported where it was read.
        ready = false;
    }
    if !ready {
        return None;
    }
    let complete = measured.accepted.get(COMPLETE)?;
    // The changed case is read again: a case that cannot be read is reported as the measurement
    // reported it, and the line is kept once.
    let followed = load(&followed_path, root, "changed case", found).ok()?;
    match bare_followed_of(complete) {
        None => {
            found.failures.push(format!(
                "the bare-followed pair: {} has no requirement statuses to replace",
                rel(root, &complete_path)
            ));
            return None;
        }
        Some(expected) if expected != followed => found.failures.push(format!(
            "the bare-followed pair: {} is not {} with its requirement statuses replaced by followed true",
            rel(root, &followed_path),
            rel(root, &complete_path)
        )),
        Some(_) => {}
    }
    Some(followed_path)
}

/// Starts the binary on the bare-followed report: it must refuse it for the status of each
/// requirement. Returns whether the run was made.
fn run_pair(root: &Path, binary: &Path, followed_path: &Path, found: &mut Findings) -> bool {
    // The name of the status item is the one that the lists give the pointer, not what an expect
    // file says.
    let item = match Names::embedded() {
        Ok(names) => names.item(Exchange::B, &format!("/{STATUSES}")),
        Err(why) => {
            found
                .unmeasured
                .push(format!("cannot read the names of the items: {why}"));
            return false;
        }
    };
    let expected = Expected::refused(format!("refused: missing {item}"));
    let observed = match observe(binary, Exchange::B, followed_path) {
        Ok(observed) => observed,
        Err(e) => {
            found
                .unmeasured
                .push(format!("cannot run the checker {}: {e}", show_path(binary)));
            return false;
        }
    };
    if let Some(difference) = mismatch(&expected, &observed) {
        found.failures.push(format!(
            "the bare-followed pair: {}: {difference}",
            rel(root, followed_path)
        ));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{bare_followed_of, conclude, dedupe, Findings, Tally};
    use serde_json::json;

    #[test]
    fn a_bare_followed_report_is_the_complete_one_with_its_statuses_replaced() {
        let complete = json!({"a": 1, "requirement_statuses": [{"requirement_id": "r"}], "b": 2});
        assert_eq!(
            bare_followed_of(&complete),
            Some(json!({"a": 1, "followed": true, "b": 2}))
        );
        // Without statuses there is nothing to replace, and a record that is no object has none.
        assert_eq!(bare_followed_of(&json!({"a": 1})), None);
        assert_eq!(bare_followed_of(&json!([])), None);
    }

    #[test]
    fn a_run_without_a_failure_or_an_unmeasured_reason_passes_only_when_the_pair_was_run() {
        let report = conclude(Findings::default(), &Tally::default(), false);
        assert_eq!(report.exit_code, 2);
        assert_eq!(
            report.lines,
            ["unmeasured: the bare-followed pair was not run"]
        );
        let report = conclude(Findings::default(), &Tally::default(), true);
        assert_eq!(report.exit_code, 0);
        assert_eq!(report.lines.len(), 1);
        assert!(
            report.lines[0].starts_with("D4 passes: "),
            "{:?}",
            report.lines
        );
    }

    #[test]
    fn the_failures_come_before_what_is_unmeasured_and_the_exit_code_is_1() {
        let mut found = Findings::default();
        found.unmeasured.push("cannot read x".to_owned());
        found.failures.push("a refusal case is missing".to_owned());
        let report = conclude(found, &Tally::default(), true);
        assert_eq!(report.exit_code, 1);
        assert_eq!(
            report.lines,
            [
                "D4 fails: a refusal case is missing",
                "unmeasured: cannot read x"
            ]
        );
    }

    #[test]
    fn equal_lines_are_kept_once_in_order() {
        let mut lines = vec![
            "b".to_owned(),
            "a".to_owned(),
            "b".to_owned(),
            "c".to_owned(),
        ];
        dedupe(&mut lines);
        assert_eq!(lines, ["b", "a", "c"]);
    }
}
