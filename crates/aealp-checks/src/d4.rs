//! D4: the command line checker over the cases of exchange B (reports) at both levels.
//!
//! D4 starts the `aealp-check` binary with `--exchange b --level light|detailed` on every case, and
//! compares what the binary prints and the exit code with what the case expects, as D3 does for
//! tasks and handoffs: it runs the program and does not call the library. The measurement of the
//! cases is D3's ([`crate::d3::measure_corpus`]), run once for each level:
//!
//! - The detailed level reads `examples/exchange-b/accepted/`, `refused/` and `changed/`: the
//!   examples that D2 reads, and the changed cases besides. This is the level that the binary uses
//!   when it is not told one.
//! - The lighter level reads `examples/exchange-b/light/accepted/`, `light/refused/` and
//!   `light/changed/`, and the examples of `accepted/` too, so the binary prints `accepted` for
//!   each of them at both levels (the detailed schema does not read `followed`, so this is a
//!   property of those examples and not of every report). A file name is in one of the two directories of accepted cases only.
//!
//! The forms of the three directories are D3's: an accepted case prints `accepted`; a refused case
//! is its base with one item removed or emptied, has an expect file (`base`, `item`, `pointer`,
//! `change`) and prints `refused: missing <item>`, with ` (empty)` for an emptied string or list;
//! a changed case is its base with one item replaced or added, has an expect file with a
//! `verdict`, and prints what the verdict says.
//!
//! One report is read at both levels: the bare-followed report, `light/accepted/report-followed.json`.
//! It is accepted at the lighter level, as every case of `light/accepted/` is, and the expect file
//! beside it, `light/accepted/report-followed.expect.json`, says what the binary prints for it at
//! the detailed level: `refused: missing <item>` for the status of each requirement. The expect
//! file has a `verdict` and the `item` and `reason` that the verdict needs, as the expect file of a
//! changed case has them; D4 reads those keys and ignores any other. A report of `light/accepted/` has an expect file when
//! it is read at the detailed level too.
//!
//! The same listing rules as D2 apply to the directories of exchange B, and an entry of `examples/`,
//! of `examples/exchange-b/` or of `examples/exchange-b/light/` that is not a directory of an
//! allowed name is an `unexpected entry`.
//!
//! The bare-followed pair is also checked on its own, apart from the comparison of the cases: the
//! report must be the complete per-requirement report of `light/accepted/report-statuses.json`
//! with its `requirement_statuses` replaced by `followed: true`, and the binary must print
//! `accepted` for it at the lighter level and `refused: missing <item>` at the detailed level,
//! where `<item>` is the name that the lists give `/requirement_statuses`. The pair does not
//! depend on what an expect file says.
//!
//! The check fails when the binary prints another line or exits with another code, when a required
//! item of the schema of a level (derived with [`crate::required::required_pointers_at`]) has no
//! refusal case at that level in which it is removed, when a level has no accepted case or no
//! refused case, when a case, an expect file or the bare-followed pair is not valid, and when
//! `accepted/`, `refused/` or `changed/` holds an entry that the rules of D2 do not allow. It fails
//! too when the schema of the lighter level does not require an item that the site states
//! (`checks/site-items.json`, [`crate::site`]) or a chosen field that the lighter level requires
//! (`checks/chosen-items.json`, [`crate::chosen`]): D2 makes that demand of the schemas that it
//! reads and does not read this one.
//!
//! It is unmeasured when the binary cannot be built or started, when a case, a schema or one of the
//! two lists cannot be read, and where D3 is unmeasured for the same reasons. An unmeasured reason
//! and no failure exits 2, and a pass is printed only when neither was observed and the pair was
//! run.
//!
//! Every name and text that a line holds is written with its control characters escaped, so that a
//! file name or an output of the binary cannot make a line of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use aealp_check::{Exchange, Level, Names};
use serde_json::Value;

use crate::chosen;
pub use crate::corpus::Report;
use crate::corpus::{
    check_examples_directory, check_exchange_directory, check_light_directory, load, rel, Findings,
    Kind, Skipped,
};
pub use crate::d3::Cli;
use crate::d3::{
    compare_cases, directories_exist, measure_corpus, mismatch, observe, resolve_binary,
    verdict_expected, Case, Corpus, Expected, Measured, Tally,
};
use crate::required::required_pointers_at;
use crate::site;
use crate::{escape_controls, show_path};

/// The bare-followed report, a file of `light/accepted/`.
const BARE_FOLLOWED: &str = "report-followed.json";

/// The complete per-requirement report that the bare-followed report is made from, a file of
/// `light/accepted/`.
const COMPLETE: &str = "report-statuses.json";

/// The field of the status of each requirement, the item that a bare followed stands for.
const STATUSES: &str = "requirement_statuses";

/// The field of the bare followed.
const FOLLOWED: &str = "followed";

/// The levels in the order of the pass line. The word for each is `Level::name`.
const LEVELS: [Level; 2] = [Level::Light, Level::Detailed];

/// The directory of the accepted reports of the lighter level, below the root.
fn light_accepted(root: &Path) -> PathBuf {
    root.join("examples")
        .join(Exchange::B.example_dir())
        .join("light")
        .join("accepted")
}

/// The corpus of `level`: where its cases are, below `examples/exchange-b/`.
fn corpus(root: &Path, level: Level) -> Corpus {
    let dir = root.join("examples").join(Exchange::B.example_dir());
    let (own, accepted) = match level {
        Level::Detailed => (dir.clone(), vec![(dir.join("accepted"), Kind::Accepted)]),
        Level::Light => {
            let own = dir.join("light");
            // The directory of the lighter level lists an expect file beside an accepted case: it
            // says how the report is read at the detailed level. Every report of `accepted/` is
            // read at the lighter level too.
            let accepted = vec![
                (light_accepted(root), Kind::AcceptedWithExpect),
                (dir.join("accepted"), Kind::Accepted),
            ];
            (own, accepted)
        }
    };
    Corpus {
        exchange: Exchange::B,
        level: Some(level),
        name: format!("exchange B at the {} level", level.name()),
        accepted,
        refused: own.join("refused"),
        changed: own.join("changed"),
    }
}

/// Reads the cases of exchange B at both levels into `cases` and counts them in `tallies` by the
/// word of the level (`light` and `detailed`), the reports of `light/accepted/` that are read at
/// the detailed level too among them. Returns what was read of the accepted cases of the lighter
/// level, or `None` when a directory of it could not be listed. D5 reads the same cases.
pub(crate) fn measure_reports(
    root: &Path,
    found: &mut Findings,
    tallies: &mut BTreeMap<&'static str, Tally>,
    cases: &mut Vec<Case>,
) -> Option<Measured> {
    check_examples_directory(root, found);
    check_exchange_directory(root, Exchange::B, found);
    check_light_directory(root, found);
    let mut light = None;
    for level in LEVELS {
        let tally = tallies.entry(level.name()).or_default();
        let measured = measure_corpus(root, &corpus(root, level), found, tally, cases);
        if level == Level::Light {
            light = measured;
        }
    }
    if let Some(measured) = &light {
        let tally = tallies.entry(Level::Detailed.name()).or_default();
        read_at_detailed(root, measured, found, tally, cases);
    }
    light
}

/// Runs D4 on the repository at `root`, with the binary `cli`.
pub fn run(root: &Path, cli: &Cli) -> Report {
    let mut found = Findings::default();
    let mut tallies: BTreeMap<&str, Tally> = BTreeMap::new();
    let mut cases = Vec::new();
    let mut pair_run = false;
    // Without the directories there is nothing to run the checker on, and it is not built for it.
    if directories_exist(root, &mut found) {
        let light = measure_reports(root, &mut found, &mut tallies, &mut cases);
        check_light_schema(root, &mut found);
        if let Some(binary) = resolve_binary(cli, &mut found) {
            if compare_cases(&binary, &cases, &mut found) {
                if let Some(measured) = &light {
                    pair_run = check_pair(root, &binary, measured, &mut found);
                }
            }
        }
    }
    // The accepted examples are cases of both levels, and a failure of one is a failure of both.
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
        lines.push(pass_line(&tallies));
        0
    };
    let lines = lines.iter().map(|line| escape_controls(line)).collect();
    Report { lines, exit_code }
}

/// The schema of the lighter level requires each item that the site states and each chosen field
/// that the lighter level requires. D2 makes the same demand of the schemas that it reads. A schema
/// that cannot be walked is unmeasured where the coverage of the level reads it, and is not said
/// again here.
fn check_light_schema(root: &Path, found: &mut Findings) {
    let site = found.unmeasured_unless(site::read(root));
    let chosen = found.unmeasured_unless(chosen::read(root));
    let Ok(required) = required_pointers_at(&root.join("schemas"), Exchange::B, Level::Light)
    else {
        return;
    };
    let letter = Exchange::B.letter();
    let at = format!(
        "exchange {letter} schema at the {} level",
        Level::Light.name()
    );
    if let Some(items) = site.as_ref().and_then(|site| site.get(&letter)) {
        for item in items
            .iter()
            .filter(|item| !required.contains(&item.pointer))
        {
            found.failures.push(format!(
                "site item {} ({}) is not required by the {at}",
                item.item, item.pointer
            ));
        }
    }
    if let Some(items) = chosen.as_ref().and_then(|chosen| chosen.get(&letter)) {
        for item in items
            .iter()
            .filter(|item| item.at.holds_at(Level::Light) && !required.contains(&item.pointer))
        {
            found.failures.push(format!(
                "chosen item {} ({}) is not required by the {at}",
                item.item, item.pointer
            ));
        }
    }
}

/// The line of a pass: the cases of each level that were run, counted as accepted and refused.
fn pass_line(tallies: &BTreeMap<&str, Tally>) -> String {
    let part = |level: Level| {
        let tally = tallies.get(level.name());
        let (accepted, refused) = tally.map_or((0, 0), |t| (t.accepted, t.refused));
        format!(
            "{} {} cases ({accepted} accepted, {refused} refused)",
            level.name(),
            accepted + refused
        )
    };
    format!(
        "D4 passes: {}, {}, every required item of B has a refusal case at each level, bare followed accepted at light and refused at detailed, 0 mismatches",
        part(Level::Light),
        part(Level::Detailed)
    )
}

/// Keeps the first of equal lines, in order.
pub(crate) fn dedupe(lines: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    lines.retain(|line| seen.insert(line.clone()));
}

/// The reports of `light/accepted/` that have an expect file are read at the detailed level too:
/// the expect file says what the binary prints there.
fn read_at_detailed(
    root: &Path,
    measured: &Measured,
    found: &mut Findings,
    tally: &mut Tally,
    cases: &mut Vec<Case>,
) {
    let Some((dir, listing)) = measured.listing_of(&light_accepted(root)) else {
        return;
    };
    for expect_name in &listing.expects {
        let stem = expect_name
            .strip_suffix(".expect.json")
            .unwrap_or(expect_name);
        let name = format!("{stem}.json");
        let expect_path = dir.join(expect_name);
        if !listing.examples.contains(&name) {
            found.failures.push(format!(
                "expect file {} has no accepted case",
                rel(root, &expect_path)
            ));
            continue;
        }
        let doc = match load(&expect_path, root, "expect file", found) {
            Ok(doc) => doc,
            Err(Skipped::Unreadable | Skipped::Invalid) => continue,
        };
        let expected = match verdict_expected(&doc) {
            Ok(expected) => expected,
            Err(why) => {
                found.failures.push(format!(
                    "expect file {} is not valid: {why}",
                    rel(root, &expect_path)
                ));
                continue;
            }
        };
        // A report that cannot be read has been reported, and is not run.
        if !measured.accepted.contains_key(&name) {
            continue;
        }
        if expected.code == 0 {
            tally.accepted += 1;
        } else {
            tally.refused += 1;
        }
        let file = dir.join(&name);
        cases.push(Case {
            exchange: Exchange::B,
            level: Some(Level::Detailed),
            shown: format!("{} at the detailed level", rel(root, &file)),
            file,
            expected,
        });
    }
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
/// replaced by `followed: true`, and the binary accepts it at the lighter level and refuses it for
/// the status of each requirement at the detailed level. Returns whether the pair was run, which it
/// is when both reports could be read and the binary was started on the bare-followed report at both
/// levels.
fn check_pair(root: &Path, binary: &Path, measured: &Measured, found: &mut Findings) -> bool {
    match pair_report(root, measured, found) {
        Some(followed_path) => run_pair(root, binary, &followed_path, found),
        None => false,
    }
}

/// Reads the bare-followed pair: the two reports must be accepted cases that could be read, the
/// first must be the second with its statuses replaced, and the first must have its expect file.
/// Returns the path of the bare-followed report, or `None` when the pair cannot be run.
fn pair_report(root: &Path, measured: &Measured, found: &mut Findings) -> Option<PathBuf> {
    let (dir, listing) = measured.listing_of(&light_accepted(root))?;
    let followed_path = dir.join(BARE_FOLLOWED);
    let complete_path = dir.join(COMPLETE);
    let mut ready = true;
    for (name, path) in [(BARE_FOLLOWED, &followed_path), (COMPLETE, &complete_path)] {
        if !listing.examples.iter().any(|example| example == name) {
            found.failures.push(format!(
                "the bare-followed pair needs {}, which is not an accepted case",
                rel(root, path)
            ));
            ready = false;
        } else if !measured.accepted.contains_key(name) {
            // The file is there and cannot be used: that is reported where it was read.
            ready = false;
        }
    }
    if !ready {
        return None;
    }
    let (Some(followed), Some(complete)) = (
        measured.accepted.get(BARE_FOLLOWED),
        measured.accepted.get(COMPLETE),
    ) else {
        return None;
    };
    match bare_followed_of(complete) {
        None => {
            found.failures.push(format!(
                "the bare-followed pair: {} has no requirement statuses to replace",
                rel(root, &complete_path)
            ));
            return None;
        }
        Some(expected) if expected != *followed => found.failures.push(format!(
            "the bare-followed pair: {} is not {} with its requirement statuses replaced by followed true",
            rel(root, &followed_path),
            rel(root, &complete_path)
        )),
        Some(_) => {}
    }
    let expect_name = format!(
        "{}.expect.json",
        BARE_FOLLOWED.strip_suffix(".json").unwrap_or(BARE_FOLLOWED)
    );
    if !listing.expects.contains(&expect_name) {
        found.failures.push(format!(
            "the bare-followed pair: {} has no expect file for its reading at the detailed level",
            rel(root, &followed_path)
        ));
    }
    Some(followed_path)
}

/// Starts the binary on the bare-followed report at both levels: it must accept it at the lighter
/// level and refuse it for the status of each requirement at the detailed level. Returns whether
/// both runs were made.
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
    let pair = [
        (Level::Light, Expected::accepted()),
        (
            Level::Detailed,
            Expected::refused(format!("refused: missing {item}")),
        ),
    ];
    for (level, expected) in pair {
        let observed = match observe(binary, Exchange::B, Some(level), followed_path) {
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
                "the bare-followed pair: {} at the {} level: {difference}",
                rel(root, followed_path),
                level.name()
            ));
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{bare_followed_of, dedupe};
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
