//! D3: the command line checker over the cases of exchange A (tasks) and exchange C (handoffs).
//!
//! D3 starts the `aealp-check` binary on every case, and compares what the binary prints and the
//! exit code with what the case expects. It does not call the library: what is measured is the
//! printed verdict. The three kinds of case, for each exchange:
//!
//! - `examples/<exchange>/accepted/<name>.json`: the binary prints `accepted` and exits 0.
//! - `examples/<exchange>/refused/<name>.json`, with the expect file of D2,
//!   `<name>.expect.json`: the binary prints one line, `refused: missing <item>` where `<item>` is
//!   the `item` of the expect file, and exits 1. When `change` is `emptied` and the item that the
//!   case holds is a string or a list, the line ends with ` (empty)`: the binary says that a blank
//!   or empty value is missing. An emptied object is `missing` without it: an object that lacks
//!   what it must hold is missing it, and holds no empty value. D3 also checks the case file
//!   against its expect file, as D2's control does: the base is an accepted example that has the
//!   pointer, and the case is that base with the item removed or emptied and nothing else changed.
//!   A case that is not, such as a copy of another case with an expect file that claims another
//!   pointer, fails and is not counted as a refusal case of that item.
//! - `examples/<exchange>/changed/<name>.json`, a case that only D3 reads: an accepted example with
//!   one item replaced or added, and `<name>.expect.json`:
//!
//!   ```json
//!   {
//!     "base": "task-original.json",
//!     "pointer": "/protocol_version",
//!     "change": "replaced",
//!     "verdict": "invalid",
//!     "item": "A1 protocol version",
//!     "reason": "expected the value \"0.1\""
//!   }
//!   ```
//!
//!   `base` is the accepted example that the case is made from. `pointer` is the one item of it that
//!   differs (`""` for the whole record), and `change` is `replaced` (the base has the item) or
//!   `added` (it does not). `verdict` says what the binary prints and `item` names the item that its
//!   line names, which can be another than the one that was changed: an `accepted` case needs no
//!   `item`; `invalid` prints `refused: invalid <item>: <reason>`; `empty` prints
//!   `refused: missing <item> (empty)`; `missing` prints `refused: missing <item>`. A refusal
//!   exits 1, and the binary prints nothing else, on either stream.
//!
//! The same listing rules as D2 apply to all three directories: an entry that is not a regular file
//! of an allowed name is an `unexpected entry`, and so is an entry of `examples/` or of the
//! directory of A or C that is not a directory of an allowed name (D2 lists the same). D3 does not
//! read exchange B.
//!
//! The check fails when the binary prints another line or exits with another code, when a required
//! item of A or C (derived from its schema with [`crate::required::required_pointers`]) has no
//! refusal case of `refused/` in which it is removed (a case counts only when its file bears out
//! the pointer and the change that its expect file names: the case is its base with that item
//! removed or emptied), when an exchange has no accepted case or no refused case, and when a case
//! or its expect file is not valid. The derived pointers write `0` for the index of a list entry,
//! so the demand reaches the first entry of a list only. It reaches the later entries too: a
//! required item inside a list entry has a refusal case at the second entry (index 1), and a list
//! that holds a required item has a refusal case at the third entry (index 2). Cases past the
//! first entry that constrain a value that is present, such as a blank text, are not demanded. It
//! does not check how the work of an agent was done, and it does not compare a report with the
//! limits statement of a task.
//!
//! It is unmeasured when the binary cannot be built or started, when a case or schema cannot be
//! read, and where D2 is unmeasured for the same reasons about the schemas. An unmeasured reason
//! and no failure exits 2, and a pass is printed only when neither was observed.
//!
//! Every name and text that a line holds is written with its control characters escaped, so that a
//! file name or an output of the binary cannot make a line of its own.
//!
//! D4 reads the cases of exchange B with the same measurement ([`measure_corpus`]) and the same
//! comparison ([`compare_cases`]): a [`Corpus`] says which directories hold the cases of one
//! exchange.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use aealp_check::{Exchange, Names};
use serde_json::Value;

pub use crate::corpus::Report;
use crate::corpus::{
    check_examples_directory, check_exchange_directory, list, load, parse_expect, rel, restore,
    Change, Expect, Findings, Kind, Listing, Skipped,
};
use crate::required::{required_pointers, Error as RequiredError};
use crate::{escape_controls, escape_name, show_path};

/// The exchanges D3 reads, and the word for the records of each in the pass line.
const EXCHANGES: [(Exchange, &str); 2] = [(Exchange::A, "tasks"), (Exchange::C, "handoffs")];

/// The checker that D3 starts.
#[derive(Debug, Clone)]
pub enum Cli {
    /// This program, which exists.
    Path(PathBuf),
    /// The `aealp-check` binary of the workspace in this directory, built with `cargo build` first.
    Build(PathBuf),
}

/// What the binary did with one case.
#[derive(PartialEq, Eq)]
pub(crate) struct Observed {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Observed {
    /// The exit code and the output as a line says them: `exit 1 and output "<text>"`, with
    /// ` and error output "<text>"` when the binary wrote to standard error. The texts are escaped.
    pub(crate) fn describe(&self) -> String {
        let code = self
            .code
            .map_or_else(|| "no exit code".to_owned(), |code| format!("exit {code}"));
        let mut message = format!("{code} and output {}", quote(&self.stdout));
        if !self.stderr.is_empty() {
            message = format!("{message} and error output {}", quote(&self.stderr));
        }
        message
    }
}

/// `bytes` as a line says them: in quotes, with the control characters escaped.
fn quote(bytes: &[u8]) -> String {
    format!("\"{}\"", escape_name(&String::from_utf8_lossy(bytes)))
}

/// What a case expects of the binary: the lines it prints and its exit code.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Expected {
    pub(crate) code: i32,
    pub(crate) lines: Vec<String>,
}

impl Expected {
    pub(crate) fn accepted() -> Expected {
        Expected {
            code: 0,
            lines: vec!["accepted".to_owned()],
        }
    }

    pub(crate) fn refused(line: String) -> Expected {
        Expected {
            code: 1,
            lines: vec![line],
        }
    }

    /// What the binary prints: each line, ended by a newline.
    fn stdout(&self) -> String {
        self.lines
            .iter()
            .flat_map(|line| [line.as_str(), "\n"])
            .collect()
    }

    /// The exit code and the output as a line says them, in the form of [`Observed::describe`].
    pub(crate) fn describe(&self) -> String {
        format!(
            "exit {} and output {}",
            self.code,
            quote(self.stdout().as_bytes())
        )
    }
}

/// A case, with the path that lines print for it.
pub(crate) struct Case {
    pub(crate) exchange: Exchange,
    pub(crate) file: PathBuf,
    pub(crate) shown: String,
    pub(crate) expected: Expected,
}

#[derive(Default)]
pub(crate) struct Tally {
    pub(crate) accepted: usize,
    pub(crate) refused: usize,
}

/// The directories that hold the cases of one exchange.
pub(crate) struct Corpus {
    pub(crate) exchange: Exchange,
    /// What a line calls the corpus: `exchange A`, `exchange B`.
    pub(crate) name: String,
    pub(crate) accepted: PathBuf,
    pub(crate) refused: PathBuf,
    pub(crate) changed: PathBuf,
}

impl Corpus {
    /// The corpus of `examples/<exchange>/`.
    pub(crate) fn of_exchange(root: &Path, exchange: Exchange) -> Corpus {
        let dir = root.join("examples").join(exchange.example_dir());
        Corpus {
            exchange,
            name: format!("exchange {}", exchange.letter()),
            accepted: dir.join("accepted"),
            refused: dir.join("refused"),
            changed: dir.join("changed"),
        }
    }
}

/// What `measure_corpus` read of the accepted and the changed cases.
pub(crate) struct Measured {
    /// The listing of the directory of accepted cases.
    pub(crate) accepted_listing: Listing,
    /// The accepted cases that could be read, by file name.
    pub(crate) accepted: BTreeMap<String, Value>,
    /// The listing of the directory of changed cases.
    pub(crate) changed_listing: Listing,
}

/// Runs D3 on the repository at `root`, with the binary `cli`.
#[must_use]
pub fn run(root: &Path, cli: &Cli) -> Report {
    let mut found = Findings::default();
    let mut tallies: BTreeMap<&'static str, Tally> = BTreeMap::new();
    let mut cases = Vec::new();
    measure(root, &mut found, &mut tallies, &mut cases);
    run_cases(cli, &cases, &mut found);
    let mut lines: Vec<String> = found
        .failures
        .iter()
        .map(|reason| format!("D3 fails: {reason}"))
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
    } else {
        let parts: Vec<String> = EXCHANGES
            .iter()
            .map(|(exchange, word)| {
                let tally = tallies.get(exchange.letter());
                let (accepted, refused) = tally.map_or((0, 0), |t| (t.accepted, t.refused));
                format!(
                    "{word} {} cases ({accepted} accepted, {refused} refused)",
                    accepted.saturating_add(refused)
                )
            })
            .collect();
        lines.push(format!(
            "D3 passes: {}, every required item of A and C has a refusal case, 0 mismatches",
            parts.join(", ")
        ));
        0
    };
    let lines = lines.iter().map(|line| escape_controls(line)).collect();
    Report { lines, exit_code }
}

/// Builds the binary and returns its path: the `compiler-artifact` message of `cargo build` names
/// it, wherever the target directory is. The `Cargo.toml` that is built is the one in `workspace`
/// itself: without `--manifest-path` cargo takes the nearest one in a parent directory, so a
/// directory with no manifest that lies inside another clone would build that clone's command.
///
/// # Errors
///
/// Returns the reason when cargo cannot be run, when `cargo build` fails (the reason holds its exit
/// code, or says it was ended by a signal, and the first line of its error output), or when it
/// names no executable for `aealp-check`.
pub fn build_cli(workspace: &Path) -> Result<PathBuf, String> {
    let args = [
        "-p",
        "aealp-check",
        "--bin",
        "aealp-check",
        "--manifest-path",
        "Cargo.toml",
    ]
    .map(OsStr::new);
    build_artifact(workspace, &args, "aealp-check")
}

/// Runs `cargo build -q --message-format=json` with `args` in `dir` and returns the path of the
/// executable of the binary target `name`: the `compiler-artifact` message of cargo names it.
pub(crate) fn build_artifact(dir: &Path, args: &[&OsStr], name: &str) -> Result<PathBuf, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(&cargo)
        .args(["build", "-q", "--message-format=json"])
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !output.status.success() {
        let status = output
            .status
            .code()
            .map_or_else(|| "a signal".to_owned(), |code| code.to_string());
        let first = String::from_utf8_lossy(&output.stderr)
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .to_owned();
        return Err(format!("cargo build exited {status}: {first}"));
    }
    executable_in(&String::from_utf8_lossy(&output.stdout), name)
        .ok_or_else(|| format!("cargo build named no executable for {name}"))
}

/// The executable that the `compiler-artifact` messages of cargo in `stdout` name for the binary
/// target `name`: the last such message that names one, or none. A line that is not JSON is
/// skipped.
fn executable_in(stdout: &str, name: &str) -> Option<PathBuf> {
    let mut found = None;
    for line in stdout.lines() {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let is_wanted = message
            .get("reason")
            .is_some_and(|reason| reason == "compiler-artifact")
            && message
                .pointer("/target/name")
                .is_some_and(|target| target == name)
            && message
                .pointer("/target/kind")
                .and_then(Value::as_array)
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "bin"));
        if let (true, Some(path)) = (is_wanted, message.get("executable").and_then(Value::as_str)) {
            found = Some(PathBuf::from(path));
        }
    }
    found
}

fn measure(
    root: &Path,
    found: &mut Findings,
    tallies: &mut BTreeMap<&'static str, Tally>,
    cases: &mut Vec<Case>,
) {
    if directories_exist(root, found) {
        measure_exchanges(root, found, tallies, cases);
    }
}

/// Reads the cases of exchanges A and C, which `root` holds `schemas/` and `examples/` for, into
/// `cases` and counts them in `tallies` by the letter of the exchange. D5 reads the same cases.
pub(crate) fn measure_exchanges(
    root: &Path,
    found: &mut Findings,
    tallies: &mut BTreeMap<&'static str, Tally>,
    cases: &mut Vec<Case>,
) {
    check_examples_directory(root, found);
    for (exchange, _) in EXCHANGES {
        check_exchange_directory(root, exchange, found);
        let corpus = Corpus::of_exchange(root, exchange);
        let tally = tallies.entry(exchange.letter()).or_default();
        measure_corpus(root, &corpus, found, tally, cases);
    }
}

/// Reads the cases of the acknowledgement, `examples/exchange-ack/`, into `cases` and counts them
/// in `tally`. Returns what was read of them, or `None` when a directory could not be listed. D5
/// reads these cases, with the measurement that D3 and D4 make of theirs. D3 reads the exchanges A
/// and C, and D4 reads B, so no launcher of them starts the command line on the acknowledgement:
/// D2 reads its accepted and refused examples with the library, and D5 reads all three
/// directories with the command line of both programs.
pub(crate) fn measure_acknowledgements(
    root: &Path,
    found: &mut Findings,
    tally: &mut Tally,
    cases: &mut Vec<Case>,
) -> Option<Measured> {
    check_examples_directory(root, found);
    check_exchange_directory(root, Exchange::Ack, found);
    measure_corpus(
        root,
        &Corpus::of_exchange(root, Exchange::Ack),
        found,
        tally,
        cases,
    )
}

/// True when `schemas/` and `examples/` exist under `root`; the unmeasured line names each that
/// does not.
pub(crate) fn directories_exist(root: &Path, found: &mut Findings) -> bool {
    let schemas = root.join("schemas");
    let examples = root.join("examples");
    for dir in [&schemas, &examples] {
        if !dir.is_dir() {
            found
                .unmeasured
                .push(format!("cannot read {}: no such directory", show_path(dir)));
        }
    }
    found.unmeasured.is_empty()
}

/// Reads the cases of one corpus: the accepted cases, the refused cases that D2 reads and the
/// changed cases that only D3 and D4 read. Pushes a [`Case`] for each that can be run, tallies the
/// accepted and the refused, and records a failure or an unmeasured reason for what is wrong with
/// the corpus. Returns `None` when a directory could not be listed.
pub(crate) fn measure_corpus(
    root: &Path,
    corpus: &Corpus,
    found: &mut Findings,
    tally: &mut Tally,
    cases: &mut Vec<Case>,
) -> Option<Measured> {
    let Listed {
        accepted: accepted_list,
        refused: refused_list,
        changed: changed_list,
    } = list_corpus(root, corpus, found)?;
    if accepted_list.examples.is_empty() {
        found.failures.push(format!(
            "{} has no accepted cases ({})",
            corpus.name,
            rel(root, &corpus.accepted)
        ));
    }
    let mut reading = Reading {
        root,
        corpus,
        found,
        tally,
        cases,
        accepted: BTreeMap::new(),
        unusable: BTreeSet::new(),
        removed: BTreeSet::new(),
        expect_unreadable: false,
        refused_cases: 0,
    };
    reading.read_accepted(&accepted_list);
    // The refused cases that D2 reads, and the cases that only D3 and D4 read.
    reading.read_directory(&refused_list, &corpus.refused, false);
    reading.read_directory(&changed_list, &corpus.changed, true);
    if reading.refused_cases == 0 {
        reading.found.failures.push(format!(
            "{} has no refused cases ({})",
            corpus.name,
            rel(root, &corpus.refused)
        ));
    }
    reading.check_coverage();
    Some(Measured {
        accepted_listing: accepted_list,
        accepted: reading.accepted,
        changed_listing: changed_list,
    })
}

/// The listings of the directories of a corpus.
struct Listed {
    accepted: Listing,
    refused: Listing,
    changed: Listing,
}

/// Lists the directories of a corpus. `None` when one could not be listed.
fn list_corpus(root: &Path, corpus: &Corpus, found: &mut Findings) -> Option<Listed> {
    let accepted_listing = list(&corpus.accepted, root, Kind::Accepted, found);
    let refused_listing = list(&corpus.refused, root, Kind::Refused, found);
    let changed_listing = list(&corpus.changed, root, Kind::Changed, found);
    let (Some(accepted_list), Some(refused_list), Some(changed_list)) =
        (accepted_listing, refused_listing, changed_listing)
    else {
        return None;
    };
    Some(Listed {
        accepted: accepted_list,
        refused: refused_list,
        changed: changed_list,
    })
}

/// What the reading of one corpus shares: where it reads, what it records and what it has read.
struct Reading<'a> {
    root: &'a Path,
    corpus: &'a Corpus,
    found: &'a mut Findings,
    tally: &'a mut Tally,
    cases: &'a mut Vec<Case>,
    /// The accepted cases that could be read, by file name.
    accepted: BTreeMap<String, Value>,
    /// The accepted cases that cannot be read or are not JSON: the failure or the unmeasured reason
    /// is recorded, and a changed case that is made from one is not said to lack its base.
    unusable: BTreeSet<String>,
    /// The pointers that a refused case removes from its base.
    removed: BTreeSet<String>,
    /// Whether an expect file could not be read. It may be the one that removes an item.
    expect_unreadable: bool,
    /// The cases of the refused directory that can be run: the changed cases that are refused
    /// are no refusal cases of the directory.
    refused_cases: usize,
}

impl Reading<'_> {
    /// The accepted cases: the binary prints `accepted`.
    fn read_accepted(&mut self, listing: &Listing) {
        for file_name in &listing.examples {
            let path = self.corpus.accepted.join(file_name);
            let Ok(doc) = load(&path, self.root, "accepted case", self.found) else {
                self.unusable.insert(file_name.clone());
                continue;
            };
            self.accepted.insert(file_name.clone(), doc);
            self.push_case(&path, rel(self.root, &path), Expected::accepted());
        }
    }

    /// Records a case that can be run, and counts it as accepted or refused by what is expected: the
    /// file, what a line says of it, and what is expected.
    fn push_case(&mut self, file: &Path, here: String, expected: Expected) {
        if expected.code == 0 {
            self.tally.accepted = self.tally.accepted.saturating_add(1);
        } else {
            self.tally.refused = self.tally.refused.saturating_add(1);
        }
        self.cases.push(Case {
            exchange: self.corpus.exchange,
            file: file.to_path_buf(),
            shown: here,
            expected,
        });
    }

    /// The cases of `dir`, which `listing` lists, each with its expect file: the refused cases, or
    /// the changed cases when `is_changed`. An expect file without a case is a failure.
    fn read_directory(&mut self, listing: &Listing, dir: &Path, is_changed: bool) {
        let what = if is_changed {
            "changed case"
        } else {
            "refused case"
        };
        let mut seen = BTreeSet::new();
        for file_name in &listing.examples {
            let path = dir.join(file_name);
            let here = rel(self.root, &path);
            let stem = file_name.strip_suffix(".json").unwrap_or(file_name);
            let expect_name = format!("{stem}.expect.json");
            let expect_path = dir.join(&expect_name);
            if !listing.expects.contains(&expect_name) {
                self.found.failures.push(format!(
                    "{what} {here} has no expect file {}",
                    rel(self.root, &expect_path)
                ));
                continue;
            }
            seen.insert(expect_name.clone());
            let expect_doc = match load(&expect_path, self.root, "expect file", self.found) {
                Ok(doc) => doc,
                Err(Skipped::Unreadable) => {
                    self.expect_unreadable = true;
                    continue;
                }
                Err(Skipped::Invalid) => continue,
            };
            let case = Located {
                what,
                path: &path,
                here: &here,
                expect_path: &expect_path,
            };
            let expected = if is_changed {
                self.changed_expected(&expect_doc, &case)
            } else {
                self.refused_expected(&expect_doc, &case)
            };
            if let Some(expected) = expected {
                self.refused_cases = self.refused_cases.saturating_add(usize::from(!is_changed));
                self.push_case(&path, here, expected);
            }
        }
        self.report_orphans(listing, dir, &seen, what);
    }

    /// An expect file of `listing` that no case of the directory reads, and that has no case, is a
    /// failure. `seen` holds the expect files that a case read.
    fn report_orphans(
        &mut self,
        listing: &Listing,
        dir: &Path,
        seen: &BTreeSet<String>,
        what: &str,
    ) {
        for expect_name in listing.expects.iter().filter(|name| !seen.contains(*name)) {
            let stem = expect_name
                .strip_suffix(".expect.json")
                .unwrap_or(expect_name);
            if !listing.examples.contains(&format!("{stem}.json")) {
                self.found.failures.push(format!(
                    "expect file {} has no {what}",
                    rel(self.root, &dir.join(expect_name))
                ));
            }
        }
    }

    /// What a changed case expects, or `None` when it cannot be run: it cannot be read, its base
    /// cannot be read, or it does not hold with its expect file.
    fn changed_expected(&mut self, expect_doc: &Value, case: &Located<'_>) -> Option<Expected> {
        let record = load(case.path, self.root, case.what, self.found).ok()?;
        let base = expect_doc.get("base").and_then(Value::as_str);
        if base.is_some_and(|base| self.unusable.contains(base)) {
            return None;
        }
        match changed_case(expect_doc, &record, &self.accepted) {
            Ok(expected) => Some(expected),
            Err(why) => {
                self.found.failures.push(format!(
                    "{} {} does not hold with {}: {why}",
                    case.what,
                    case.here,
                    rel(self.root, case.expect_path)
                ));
                None
            }
        }
    }

    /// What a refused case expects, or `None` when it cannot be run: its expect file is not valid,
    /// or the case cannot be read.
    fn refused_expected(&mut self, expect_doc: &Value, case: &Located<'_>) -> Option<Expected> {
        let expect = match parse_expect(expect_doc) {
            Ok(expect) => expect,
            Err(why) => {
                self.found.failures.push(format!(
                    "expect file {} is not valid: {why}",
                    rel(self.root, case.expect_path)
                ));
                return None;
            }
        };
        let Ok(record) = load(case.path, self.root, case.what, self.found) else {
            // The expect file names the item, as in D2, whether or not the case can be read: a case
            // that cannot be read is unmeasured, and no pass is printed.
            if expect.change == Change::Removed {
                self.removed.insert(expect.pointer.clone());
            }
            return None;
        };
        // The coverage of the required items is read from the case files and not from what an
        // expect file claims: an item counts as removed only by a case that is its base with that
        // item removed. A base that cannot be read has been reported, and says nothing about the
        // case.
        let why = match self.accepted.get(&expect.base) {
            Some(base) => not_its_base(&expect, &record, base),
            None if self.unusable.contains(&expect.base) => None,
            None => Some(format!(
                "base {} is not an accepted example of the exchange",
                escape_name(&expect.base)
            )),
        };
        match why {
            Some(why) => self.found.failures.push(format!(
                "{} {} does not hold with {}: {why}",
                case.what,
                case.here,
                rel(self.root, case.expect_path)
            )),
            None if expect.change == Change::Removed => {
                self.removed.insert(expect.pointer.clone());
            }
            None => {}
        }
        let empty = expect.change == Change::Emptied
            && !record
                .pointer(&expect.pointer)
                .is_some_and(Value::is_object);
        let suffix = if empty { " (empty)" } else { "" };
        Some(Expected::refused(format!(
            "refused: missing {}{suffix}",
            expect.item
        )))
    }

    /// Every item that the schema requires has a refusal case in which it is removed, and so do
    /// the later entries of a list that hold one ([`later_entries`]). An expect file that cannot
    /// be read may be the one that removes an item, so coverage is then not measured.
    fn check_coverage(&mut self) {
        let exchange = self.corpus.exchange;
        let name = &self.corpus.name;
        match required_pointers(&self.root.join("schemas"), exchange) {
            Ok(required) => {
                if self.expect_unreadable {
                    self.found.unmeasured.push(format!(
                        "refusal-case coverage of the required items of {name}, because an expect file cannot be read"
                    ));
                    return;
                }
                let names = match Names::embedded() {
                    Ok(names) => Some(names),
                    Err(why) => {
                        self.found
                            .unmeasured
                            .push(format!("cannot read the names of the items: {why}"));
                        None
                    }
                };
                let label = |pointer: &str| {
                    names
                        .as_ref()
                        .and_then(|names| names.lookup(exchange, pointer))
                        .map_or_else(String::new, |label| format!(" ({label})"))
                };
                for pointer in required
                    .iter()
                    .filter(|pointer| !self.removed.contains(*pointer))
                {
                    let label = label(pointer);
                    self.found
                        .failures
                        .push(format!("no refusal case for {pointer}{label} in {name}"));
                }
                let later = later_entries(&required);
                for pointer in later
                    .second
                    .iter()
                    .filter(|pointer| !self.removed.contains(*pointer))
                {
                    let label = label(pointer);
                    self.found.failures.push(format!(
                        "no refusal case at the second entry for {pointer}{label} in {name}"
                    ));
                }
                let third = lists_at_third_entry(&self.removed, &required);
                for list in later.lists.iter().filter(|list| !third.contains(*list)) {
                    let label = label(list);
                    self.found.failures.push(format!(
                        "no refusal case at the third entry of {list}{label} in {name}"
                    ));
                }
            }
            Err(RequiredError::Unfollowed(list)) => {
                for keyword in list {
                    self.found.unmeasured_once(keyword.to_string());
                }
            }
            Err(RequiredError::Other(why)) => self.found.unmeasured.push(format!(
                "cannot derive the required items of {name} from its schema: {why}"
            )),
        }
    }
}

/// What a corpus must refuse past the first entry of a list, derived from the required items.
#[derive(Debug, Default, PartialEq, Eq)]
struct Later {
    /// The pointer of each required item inside a list entry, at the second entry: the pointer
    /// with the index `0` written `1`, once for each index in it.
    second: BTreeSet<String>,
    /// The pointer of each list that holds a required item.
    lists: BTreeSet<String>,
}

/// The later entries that the required items ask a refusal case for. `required` writes `0` for the
/// index of a list entry ([`crate::required::required_pointers`]), so a required item that
/// stands inside a list entry has no case past the first entry until the corpus is asked for one.
fn later_entries(required: &BTreeSet<String>) -> Later {
    let mut later = Later::default();
    for pointer in required {
        let parts: Vec<&str> = pointer.split('/').collect();
        for (at, _) in parts.iter().enumerate().filter(|(_, part)| **part == "0") {
            let second: Vec<&str> = parts
                .iter()
                .enumerate()
                .map(|(index, part)| if index == at { "1" } else { *part })
                .collect();
            later.second.insert(second.join("/"));
            let list: Vec<&str> = parts.iter().take(at).copied().collect();
            later.lists.insert(list.join("/"));
        }
    }
    later
}

/// `pointer` with the index of each list entry written `0`, the form of `required`.
fn generic(pointer: &str) -> String {
    let parts: Vec<&str> = pointer
        .split('/')
        .map(|part| {
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                "0"
            } else {
                part
            }
        })
        .collect();
    parts.join("/")
}

/// The lists that a removed pointer reaches at the third entry (index 2): the pointer is a
/// required item once its indices are written `0`, and one of its indices is `2`. A list is named
/// as `required` writes it, with `0` for the index of an entry of a list that holds it.
fn lists_at_third_entry(
    removed: &BTreeSet<String>,
    required: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut lists = BTreeSet::new();
    for pointer in removed.iter().filter(|p| required.contains(&generic(p))) {
        let parts: Vec<&str> = pointer.split('/').collect();
        for (at, _) in parts.iter().enumerate().filter(|(_, part)| **part == "2") {
            let list: Vec<&str> = parts.iter().take(at).copied().collect();
            lists.insert(generic(&list.join("/")));
        }
    }
    lists
}

/// Where a refused or a changed case is, as a line says it.
struct Located<'a> {
    /// `refused case` or `changed case`.
    what: &'a str,
    path: &'a Path,
    here: &'a str,
    expect_path: &'a Path,
}

/// Why a refused case is not its base with the item of its expect file removed or emptied, or
/// `None` when it is. D2 makes the same comparison with its control: the item is put back from the
/// base into the case (`restore`) and the result must be the base. The pointer must also be in the
/// base, and the case must lack the item when the expect file says removed and have it when it says
/// emptied.
fn not_its_base(expect: &Expect, record: &Value, base: &Value) -> Option<String> {
    let pointer = &expect.pointer;
    if base.pointer(pointer).is_none() {
        return Some(format!(
            "base {} does not have {pointer}",
            escape_name(&expect.base)
        ));
    }
    let present = record.pointer(pointer).is_some();
    if expect.change == Change::Removed && present {
        return Some(format!(
            "the expect file says {pointer} is removed, and the case still has it"
        ));
    }
    if expect.change == Change::Emptied && !present {
        return Some(format!(
            "the expect file says {pointer} is emptied, and the case does not have it"
        ));
    }
    match restore(record, base, pointer) {
        Err(why) => Some(format!("cannot restore {pointer} from the base: {why}")),
        Ok(restored) if restored != *base => Some(format!(
            "the case differs from its base {} in more than {pointer}",
            escape_name(&expect.base)
        )),
        Ok(_) => None,
    }
}

/// The non-empty string at `key` of an expect file.
fn text_of<'a>(expect: &'a Value, key: &str) -> Result<&'a str, String> {
    expect
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(format!("{key} must be a non-empty string"))
}

/// What the binary prints for the `verdict` of an expect file: `accepted`, `invalid` with an `item`
/// and a `reason`, `empty` or `missing` with an `item`.
pub(crate) fn verdict_expected(expect: &Value) -> Result<Expected, String> {
    let text = |key: &str| text_of(expect, key);
    Ok(match text("verdict")? {
        "accepted" => Expected::accepted(),
        "invalid" => Expected::refused(format!(
            "refused: invalid {}: {}",
            text("item")?,
            text("reason")?
        )),
        "empty" => Expected::refused(format!("refused: missing {} (empty)", text("item")?)),
        "missing" => Expected::refused(format!("refused: missing {}", text("item")?)),
        other => {
            return Err(format!(
                "verdict must be accepted, invalid, empty or missing, not {other}"
            ))
        }
    })
}

/// What the binary prints for a changed case, read from its expect file, after checking that the
/// case is its base with the one item replaced or added.
fn changed_case(
    expect: &Value,
    record: &Value,
    accepted: &BTreeMap<String, Value>,
) -> Result<Expected, String> {
    let text = |key: &str| text_of(expect, key);
    let base = text("base")?;
    let pointer = expect
        .get("pointer")
        .and_then(Value::as_str)
        .ok_or("pointer must be a string")?;
    if !pointer.is_empty() && !pointer.starts_with('/') {
        return Err("pointer must be empty or a JSON pointer that starts with /".to_owned());
    }
    let change = text("change")?;
    if change != "replaced" && change != "added" {
        return Err(format!("change must be replaced or added, not {change}"));
    }
    let expected = verdict_expected(expect)?;
    let Some(base_doc) = accepted.get(base) else {
        return Err(format!(
            "base {} is not an accepted example of the exchange",
            escape_name(base)
        ));
    };
    if record == base_doc {
        return Err("the case is the same as its base".to_owned());
    }
    if pointer.is_empty() {
        return if change == "replaced" {
            Ok(expected)
        } else {
            Err("the whole record cannot be added".to_owned())
        };
    }
    let base_item = base_doc.pointer(pointer);
    let case_item = record
        .pointer(pointer)
        .ok_or_else(|| format!("the case has no {pointer}"))?;
    // The case with the change undone: the item put back from the base, or the added item removed.
    let undone = if change == "replaced" {
        let before = base_item.ok_or_else(|| format!("the base has no {pointer}"))?;
        if case_item == before {
            return Err(format!("{pointer} is the same as in the base"));
        }
        restore(record, base_doc, pointer)
            .map_err(|why| format!("cannot restore {pointer} from the base: {why}"))?
    } else {
        if base_item.is_some() {
            return Err(format!("the base has {pointer}, so it is not added"));
        }
        let (parent_pointer, last) = pointer
            .rsplit_once('/')
            .ok_or_else(|| format!("{pointer} does not start with /"))?;
        let key = crate::pointer::unescape(last);
        let mut undone = record.clone();
        let parent = undone
            .pointer_mut(parent_pointer)
            .and_then(Value::as_object_mut)
            .ok_or_else(|| format!("{pointer} is not a member of an object"))?;
        parent.remove(&key);
        undone
    };
    if undone != *base_doc {
        return Err(format!(
            "the case differs from its base in more than {pointer}"
        ));
    }
    Ok(expected)
}

/// Starts the binary on every case and compares.
fn run_cases(cli: &Cli, cases: &[Case], found: &mut Findings) {
    if let Some(binary) = resolve_binary(cli, found) {
        compare_cases(&binary, cases, found);
    }
}

/// The binary that `cli` names, built when it is to be: an unmeasured reason is recorded when it
/// cannot be built.
pub(crate) fn resolve_binary(cli: &Cli, found: &mut Findings) -> Option<PathBuf> {
    match cli {
        Cli::Path(path) => Some(path.clone()),
        Cli::Build(workspace) => match build_cli(workspace) {
            Ok(path) => Some(path),
            Err(why) => {
                found
                    .unmeasured
                    .push(format!("cannot build the checker: {why}"));
                None
            }
        },
    }
}

/// Starts `binary` on each case and records a failure for each that prints or exits otherwise
/// than the case expects. Returns false when the binary cannot be started: that is one unmeasured
/// reason, said once, and no further case is run.
pub(crate) fn compare_cases(binary: &Path, cases: &[Case], found: &mut Findings) -> bool {
    for case in cases {
        let observed = match observe(binary, case.exchange, &case.file) {
            Ok(observed) => observed,
            Err(e) => {
                // Without a binary nothing can be measured, and the reason is the same for every
                // case: it is said once.
                found
                    .unmeasured
                    .push(format!("cannot run the checker {}: {e}", show_path(binary)));
                return false;
            }
        };
        if let Some(difference) = mismatch(&case.expected, &observed) {
            found
                .failures
                .push(format!("case {}: {difference}", case.shown));
        }
    }
    true
}

/// How what the binary did differs from what is expected, or `None` when it is what is expected:
/// the exit code, the lines on standard output, and nothing on standard error.
pub(crate) fn mismatch(expected: &Expected, observed: &Observed) -> Option<String> {
    if observed.code == Some(expected.code)
        && observed.stdout == expected.stdout().as_bytes()
        && observed.stderr.is_empty()
    {
        return None;
    }
    Some(format!(
        "expected {}, got {}",
        expected.describe(),
        observed.describe()
    ))
}

/// Starts the binary on `file` as a record of `exchange`.
pub(crate) fn observe(binary: &Path, exchange: Exchange, file: &Path) -> std::io::Result<Observed> {
    // An absolute path, so that a directory whose name begins with `-` is not read as an option.
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    let mut command = Command::new(binary);
    command
        .arg("--exchange")
        .arg(exchange.letter().to_ascii_lowercase());
    let output = command.arg(&file).stdin(Stdio::null()).output()?;
    Ok(Observed {
        code: output.status.code(),
        stdout: output.stdout,
        stderr: output.stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        changed_case, executable_in, generic, later_entries, lists_at_third_entry, not_its_base,
        Expected, Later,
    };
    use crate::corpus::{Change, Expect};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::collections::BTreeSet;

    fn accepted() -> BTreeMap<String, Value> {
        BTreeMap::from([("base.json".to_owned(), json!({"a": {"b": "x"}, "c": [1]}))])
    }

    fn expect(extra: &Value) -> Value {
        let mut doc = json!({
            "base": "base.json", "pointer": "/a/b", "change": "replaced",
            "verdict": "invalid", "item": "I", "reason": "why"
        });
        for (key, value) in extra.as_object().unwrap() {
            if value.is_null() {
                doc.as_object_mut().unwrap().remove(key);
            } else {
                doc[key] = value.clone();
            }
        }
        doc
    }

    fn lines(expected: Result<Expected, String>) -> (i32, Vec<String>) {
        let expected = expected.unwrap();
        (expected.code, expected.lines)
    }

    #[test]
    fn a_changed_case_is_its_base_with_one_item_replaced_or_added() {
        let record = json!({"a": {"b": 5}, "c": [1]});
        let line = |text: &str| (1, vec![text.to_owned()]);
        assert_eq!(
            lines(changed_case(&expect(&json!({})), &record, &accepted())),
            line("refused: invalid I: why")
        );
        assert_eq!(
            lines(changed_case(
                &expect(&json!({"verdict": "empty"})),
                &record,
                &accepted()
            )),
            line("refused: missing I (empty)")
        );
        assert_eq!(
            lines(changed_case(
                &expect(&json!({"verdict": "missing"})),
                &record,
                &accepted()
            )),
            line("refused: missing I")
        );
        assert_eq!(
            lines(changed_case(
                &expect(&json!({"verdict": "accepted", "item": null, "reason": null})),
                &record,
                &accepted()
            )),
            (0, vec!["accepted".to_owned()])
        );
        // An item that is added, and the whole record.
        let added = json!({"a": {"b": "x"}, "c": [1], "d": 1});
        assert!(changed_case(
            &expect(&json!({"pointer": "/d", "change": "added"})),
            &added,
            &accepted()
        )
        .is_ok());
        assert!(changed_case(&expect(&json!({"pointer": ""})), &json!([]), &accepted()).is_ok());
    }

    #[test]
    fn a_changed_case_that_does_not_hold_is_an_error() {
        let accepted = accepted();
        let record = json!({"a": {"b": 5}, "c": [1]});
        let added = json!({"a": {"b": "x"}, "c": [1], "d": 1});
        let cases = [
            (
                expect(&json!({"base": "other.json"})),
                record.clone(),
                "base other.json is not an accepted example of the exchange",
            ),
            (
                expect(&json!({"change": "removed"})),
                record.clone(),
                "change must be replaced or added, not removed",
            ),
            (
                expect(&json!({"verdict": "refused"})),
                record.clone(),
                "verdict must be accepted, invalid, empty or missing, not refused",
            ),
            (
                expect(&json!({"reason": null})),
                record.clone(),
                "reason must be a non-empty string",
            ),
            (
                expect(&json!({"item": null})),
                record.clone(),
                "item must be a non-empty string",
            ),
            (
                expect(&json!({"item": ""})),
                record.clone(),
                "item must be a non-empty string",
            ),
            (
                expect(&json!({"pointer": "a/b"})),
                record.clone(),
                "pointer must be empty or a JSON pointer that starts with /",
            ),
            (
                expect(&json!({"pointer": "/a/none"})),
                record.clone(),
                "the case has no /a/none",
            ),
            // The item is the same as in the base, or something else differs too.
            (
                expect(&json!({})),
                json!({"a": {"b": "x"}, "c": [1]}),
                "the case is the same as its base",
            ),
            (
                expect(&json!({})),
                json!({"a": {"b": 5}, "c": [2]}),
                "the case differs from its base in more than /a/b",
            ),
            (
                expect(&json!({})),
                json!({"a": {"b": 5}}),
                "the case differs from its base in more than /a/b",
            ),
            // Added where the base has the item, replaced where it has not, and added twice.
            (
                expect(&json!({"change": "added"})),
                record.clone(),
                "the base has /a/b, so it is not added",
            ),
            (
                expect(&json!({"pointer": "/d"})),
                added.clone(),
                "the base has no /d",
            ),
            (
                expect(&json!({"pointer": "/d", "change": "added"})),
                json!({"a": {"b": "x"}, "c": [1], "d": 1, "e": 2}),
                "the case differs from its base in more than /d",
            ),
            (
                expect(&json!({"pointer": "", "change": "added"})),
                json!([]),
                "the whole record cannot be added",
            ),
            // The parent of an added item is a list: an entry is no member of an object.
            (
                expect(&json!({"pointer": "/c/1", "change": "added"})),
                json!({"a": {"b": "x"}, "c": [1, 2]}),
                "/c/1 is not a member of an object",
            ),
            (
                expect(&json!({"pointer": ""})),
                json!({"a": {"b": "x"}, "c": [1]}),
                "the case is the same as its base",
            ),
        ];
        for (expect, record, message) in cases {
            assert_eq!(
                changed_case(&expect, &record, &accepted).err().as_deref(),
                Some(message),
                "{expect} {record}"
            );
        }
    }

    fn refusal(pointer: &str, change: Change) -> Expect {
        Expect {
            base: "base.json".to_owned(),
            item: "I".to_owned(),
            pointer: pointer.to_owned(),
            change,
        }
    }

    #[test]
    fn a_refused_case_is_its_base_with_the_item_removed_or_emptied() {
        let base = json!({"a": {"b": "x", "c": [1]}, "d": 1});
        let removed = |pointer: &str| refusal(pointer, Change::Removed);
        let emptied = |pointer: &str| refusal(pointer, Change::Emptied);
        assert_eq!(
            not_its_base(&removed("/a/b"), &json!({"a": {"c": [1]}, "d": 1}), &base),
            None
        );
        assert_eq!(
            not_its_base(&removed("/d"), &json!({"a": {"b": "x", "c": [1]}}), &base),
            None
        );
        assert_eq!(
            not_its_base(
                &emptied("/a/c"),
                &json!({"a": {"b": "x", "c": []}, "d": 1}),
                &base
            ),
            None
        );
    }

    #[test]
    fn a_refused_case_that_is_not_its_base_with_the_item_changed_says_why() {
        let base = json!({"a": {"b": "x", "c": [1]}, "d": 1});
        let removed = |pointer: &str| refusal(pointer, Change::Removed);
        let emptied = |pointer: &str| refusal(pointer, Change::Emptied);
        let why = |expect: Expect, record: Value| not_its_base(&expect, &record, &base).unwrap();
        assert_eq!(
            why(removed("/z"), json!({})),
            "base base.json does not have /z"
        );
        // Another case stands in: the item is still there.
        assert_eq!(
            why(removed("/d"), json!({"a": {"c": [1]}, "d": 1})),
            "the expect file says /d is removed, and the case still has it"
        );
        assert_eq!(
            why(emptied("/a/b"), json!({"a": {"c": [1]}, "d": 1})),
            "the expect file says /a/b is emptied, and the case does not have it"
        );
        // Something else differs too.
        assert_eq!(
            why(removed("/a/b"), json!({"a": {"c": [2]}, "d": 1})),
            "the case differs from its base base.json in more than /a/b"
        );
        assert_eq!(
            why(emptied("/a/c"), json!({"a": {"b": "y", "c": []}, "d": 1})),
            "the case differs from its base base.json in more than /a/c"
        );
        // The item cannot be put back.
        assert_eq!(
            why(removed("/a/b"), json!({"d": 1})),
            "cannot restore /a/b from the base: the refused example has no /a"
        );
    }

    #[test]
    fn what_a_case_expects_is_printed_one_line_each() {
        let expected = Expected::refused("refused: missing X".to_owned());
        assert_eq!(
            (expected.code, expected.stdout()),
            (1, "refused: missing X\n".to_owned())
        );
        assert_eq!(Expected::accepted().stdout(), "accepted\n");
    }

    fn set(pointers: &[&str]) -> BTreeSet<String> {
        pointers.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn an_item_inside_a_list_entry_asks_for_a_case_at_the_second_entry_and_its_list_for_the_third()
    {
        let required = set(&[
            "/task_id",
            "/requirements",
            "/requirements/0/text",
            "/requirements/0/enforcement/kind",
            "/expected_evidence/0/description",
        ]);
        let later = later_entries(&required);
        assert_eq!(
            later.second,
            set(&[
                "/requirements/1/text",
                "/requirements/1/enforcement/kind",
                "/expected_evidence/1/description",
            ])
        );
        assert_eq!(later.lists, set(&["/requirements", "/expected_evidence"]));
        // No item stands in a list entry: nothing is asked of the later entries.
        assert_eq!(
            later_entries(&set(&["/task_id", "/requirements"])),
            Later::default()
        );
    }

    #[test]
    fn each_index_of_a_pointer_with_two_lists_is_asked_for_apart() {
        let later = later_entries(&set(&["/a/0/b/0/c"]));
        assert_eq!(later.second, set(&["/a/1/b/0/c", "/a/0/b/1/c"]));
        assert_eq!(later.lists, set(&["/a", "/a/0/b"]));
    }

    #[test]
    fn a_list_is_reached_at_the_third_entry_by_a_removed_item_of_that_entry_only() {
        let required = set(&["/requirements/0/text", "/expected_evidence/0/description"]);
        let removed = set(&[
            "/requirements/0/text",
            "/requirements/1/text",
            "/expected_evidence/2/description",
        ]);
        assert_eq!(
            lists_at_third_entry(&removed, &required),
            set(&["/expected_evidence"])
        );
        // An item that no schema requires reaches no list, and neither does a later index.
        let removed = set(&["/requirements/2/note", "/requirements/3/text"]);
        assert!(lists_at_third_entry(&removed, &required).is_empty());
    }

    #[test]
    fn a_property_named_zero_is_read_as_the_index_of_a_list_entry() {
        // The limit that `docs/checks.md` names: `required` writes `0` for an index, so a property of
        // that name cannot be told from one.
        let later = later_entries(&set(&["/0/x"]));
        assert_eq!(later.second, set(&["/1/x"]));
        assert_eq!(later.lists, set(&[""]));
    }

    #[test]
    fn a_list_inside_a_list_is_named_with_the_index_of_its_parent_written_zero() {
        let required = set(&["/grid/0/0/c"]);
        let removed = set(&["/grid/1/2/c"]);
        assert_eq!(lists_at_third_entry(&removed, &required), set(&["/grid/0"]));
    }

    #[test]
    fn the_index_of_every_list_entry_is_written_zero() {
        assert_eq!(generic("/requirements/12/text"), "/requirements/0/text");
        assert_eq!(generic("/a/1b/0"), "/a/1b/0");
        assert_eq!(generic("/a/1/b/2"), "/a/0/b/0");
        assert_eq!(generic(""), "");
    }

    /// A `compiler-artifact` message of cargo for the target `name` of the kind `kind`, with the
    /// executable `executable` (null for a target that has none).
    fn artifact(name: &str, kind: &str, executable: &Value) -> String {
        json!({
            "reason": "compiler-artifact",
            "target": {"name": name, "kind": [kind]},
            "executable": executable
        })
        .to_string()
    }

    #[test]
    fn the_executable_is_read_from_the_artifact_message_of_the_binary_target() {
        let stream = [
            r#"{"reason":"compiler-message","message":{"rendered":"warning"}}"#.to_owned(),
            "not json at all".to_owned(),
            artifact("serde", "lib", &Value::Null),
            artifact("aealp-check", "lib", &json!("/t/libaealp_check.rlib")),
            artifact("aealp-check", "bin", &json!("/t/aealp-check")),
            r#"{"reason":"build-finished","success":true}"#.to_owned(),
        ]
        .join("\n");
        assert_eq!(
            executable_in(&stream, "aealp-check"),
            Some("/t/aealp-check".into())
        );
        // Another name, a library of the same name alone, and an empty stream name nothing.
        assert_eq!(executable_in(&stream, "other"), None);
        assert_eq!(
            executable_in(
                &artifact("aealp-check", "lib", &json!("/t/x")),
                "aealp-check"
            ),
            None
        );
        assert_eq!(executable_in("", "aealp-check"), None);
        // A name is the whole name: a longer name that starts with it, a shorter name that it
        // starts with, and a name that differs only in case are other targets.
        let executable = json!("/t/x");
        assert_eq!(
            executable_in(
                &artifact("aealp-check-extra", "bin", &executable),
                "aealp-check"
            ),
            None
        );
        assert_eq!(
            executable_in(&artifact("aealp", "bin", &executable), "aealp-check"),
            None
        );
        assert_eq!(
            executable_in(&artifact("Aealp-Check", "bin", &executable), "aealp-check"),
            None
        );
        // A target is a binary target if `bin` is any of its kinds, and not if its kind is the
        // string `bin` and not a list; a message is an artifact only if its reason is the whole
        // reason.
        let message = |reason: &str, kind: Value| {
            json!({
                "reason": reason,
                "target": {"name": "aealp-check", "kind": kind},
                "executable": "/t/x"
            })
            .to_string()
        };
        assert_eq!(
            executable_in(
                &message("compiler-artifact", json!(["lib", "bin"])),
                "aealp-check"
            ),
            Some("/t/x".into())
        );
        assert_eq!(
            executable_in(&message("compiler-artifact", json!("bin")), "aealp-check"),
            None
        );
        assert_eq!(
            executable_in(
                &message("compiler-artifact-extra", json!(["bin"])),
                "aealp-check"
            ),
            None
        );
        // A target with no kind at all is no binary target.
        assert_eq!(
            executable_in(&message("compiler-artifact", json!([])), "aealp-check"),
            None
        );
        // An executable is a string: a number, a list and an object are no path.
        for not_a_path in [json!(7), json!(["/t/x"]), json!({"path": "/t/x"})] {
            assert_eq!(
                executable_in(&artifact("aealp-check", "bin", &not_a_path), "aealp-check"),
                None
            );
        }
        // The whole stream is read, whatever its length: the message that names the executable
        // comes after two thousand lines that are not JSON.
        let long = format!(
            "{}{}",
            "not json\n".repeat(2000),
            artifact("aealp-check", "bin", &executable)
        );
        assert_eq!(executable_in(&long, "aealp-check"), Some("/t/x".into()));
    }

    #[test]
    fn a_binary_artifact_without_an_executable_is_skipped_and_the_last_that_names_one_wins() {
        let stream = [
            artifact("aealp-check", "bin", &json!("/t/first")),
            artifact("aealp-check", "bin", &Value::Null),
            artifact("aealp-check", "bin", &json!("/t/last")),
            artifact("aealp-check", "bin", &Value::Null),
        ]
        .join("\n");
        assert_eq!(
            executable_in(&stream, "aealp-check"),
            Some("/t/last".into())
        );
        // A message that is not an artifact names no executable, whatever else it holds.
        let other = json!({
            "reason": "build-script-executed",
            "target": {"name": "aealp-check", "kind": ["bin"]},
            "executable": "/t/x"
        })
        .to_string();
        assert_eq!(executable_in(&other, "aealp-check"), None);
    }
}
