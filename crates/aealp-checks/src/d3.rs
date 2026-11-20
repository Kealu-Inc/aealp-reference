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
//! of an allowed name is an `unexpected entry`. D3 does not read exchange B.
//!
//! The check fails when the binary prints another line or exits with another code, when a required
//! item of A or C (derived from its schema with [`crate::required::required_pointers`]) has no
//! refusal case of `refused/` in which it is removed (a case counts only when its file bears out
//! the pointer and the change that its expect file names: the case is its base with that item
//! removed or emptied), when an exchange has no accepted case or no refused case, and when a case
//! or its expect file is not valid. It does not check how the work of an agent was done, and it
//! does not compare a report with the limits statement of a task.
//!
//! It is unmeasured when the binary cannot be built or started, when a case or schema cannot be
//! read, and where D2 is unmeasured for the same reasons about the schemas. An unmeasured reason
//! and no failure exits 2, and a pass is printed only when neither was observed.
//!
//! Every name and text that a line holds is written with its control characters escaped, so that a
//! file name or an output of the binary cannot make a line of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use aealp_check::{Exchange, Names};
use serde_json::Value;

pub use crate::d2::Report;
use crate::d2::{list, load, parse_expect, rel, restore, Change, Expect, Findings, Kind, Skipped};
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
struct Observed {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// What a case expects of the binary: the lines it prints and its exit code.
#[derive(Debug, PartialEq, Eq)]
struct Expected {
    code: i32,
    lines: Vec<String>,
}

impl Expected {
    fn accepted() -> Expected {
        Expected {
            code: 0,
            lines: vec!["accepted".to_owned()],
        }
    }

    fn refused(line: String) -> Expected {
        Expected {
            code: 1,
            lines: vec![line],
        }
    }

    /// What the binary prints: each line, ended by a newline.
    fn stdout(&self) -> String {
        self.lines.iter().map(|line| format!("{line}\n")).collect()
    }
}

/// A case, with the path that lines print for it.
struct Case {
    exchange: Exchange,
    file: PathBuf,
    shown: String,
    expected: Expected,
}

#[derive(Default)]
struct Tally {
    accepted: usize,
    refused: usize,
}

/// Runs D3 on the repository at `root`, with the binary `cli`.
pub fn run(root: &Path, cli: &Cli) -> Report {
    let mut found = Findings::default();
    let mut tallies: BTreeMap<char, Tally> = BTreeMap::new();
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
                let tally = tallies.get(&exchange.letter());
                let (accepted, refused) = tally.map_or((0, 0), |t| (t.accepted, t.refused));
                format!(
                    "{word} {} cases ({accepted} accepted, {refused} refused)",
                    accepted + refused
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
pub fn build_cli(workspace: &Path) -> Result<PathBuf, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(&cargo)
        .args([
            "build",
            "-q",
            "-p",
            "aealp-check",
            "--bin",
            "aealp-check",
            "--message-format=json",
            "--manifest-path",
            "Cargo.toml",
        ])
        .current_dir(workspace)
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
    let mut found = None;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let is_checker = message["reason"] == "compiler-artifact"
            && message["target"]["name"] == "aealp-check"
            && message["target"]["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "bin"));
        if let (true, Some(path)) = (is_checker, message["executable"].as_str()) {
            found = Some(PathBuf::from(path));
        }
    }
    found.ok_or_else(|| "cargo build named no executable for aealp-check".to_owned())
}

fn measure(
    root: &Path,
    found: &mut Findings,
    tallies: &mut BTreeMap<char, Tally>,
    cases: &mut Vec<Case>,
) {
    let schemas = root.join("schemas");
    let examples = root.join("examples");
    for dir in [&schemas, &examples] {
        if !dir.is_dir() {
            found
                .unmeasured
                .push(format!("cannot read {}: no such directory", show_path(dir)));
        }
    }
    if !found.unmeasured.is_empty() {
        return;
    }
    for (exchange, _) in EXCHANGES {
        measure_exchange(root, exchange, found, tallies, cases);
    }
}

fn measure_exchange(
    root: &Path,
    exchange: Exchange,
    found: &mut Findings,
    tallies: &mut BTreeMap<char, Tally>,
    cases: &mut Vec<Case>,
) {
    let letter = exchange.letter();
    let dir = root.join("examples").join(exchange.example_dir());
    let accepted_dir = dir.join("accepted");
    let refused_dir = dir.join("refused");
    let changed_dir = dir.join("changed");
    let (Some(accepted_list), Some(refused_list), Some(changed_list)) = (
        list(&accepted_dir, root, Kind::Accepted, found),
        list(&refused_dir, root, Kind::Refused, found),
        list(&changed_dir, root, Kind::Refused, found),
    ) else {
        return;
    };
    let tally = tallies.entry(letter).or_default();
    if accepted_list.examples.is_empty() {
        found.failures.push(format!(
            "exchange {letter} has no accepted cases ({})",
            rel(root, &accepted_dir)
        ));
    }

    // The accepted cases: the binary prints `accepted`.
    let mut accepted: BTreeMap<String, Value> = BTreeMap::new();
    // The accepted cases that cannot be read or are not JSON: the failure or the unmeasured reason
    // is recorded, and a changed case that is made from one is not said to lack its base.
    let mut unusable: BTreeSet<String> = BTreeSet::new();
    for name in &accepted_list.examples {
        let path = accepted_dir.join(name);
        let Ok(doc) = load(&path, root, "accepted case", found) else {
            unusable.insert(name.clone());
            continue;
        };
        accepted.insert(name.clone(), doc);
        tally.accepted += 1;
        cases.push(Case {
            exchange,
            file: path.clone(),
            shown: rel(root, &path),
            expected: Expected::accepted(),
        });
    }

    // The refused cases that D2 reads, and the cases that only D3 reads.
    let mut removed: BTreeSet<String> = BTreeSet::new();
    let mut expect_unreadable = false;
    for (listing, dir, is_changed) in [
        (&refused_list, &refused_dir, false),
        (&changed_list, &changed_dir, true),
    ] {
        let what = if is_changed {
            "changed case"
        } else {
            "refused case"
        };
        let mut seen = BTreeSet::new();
        for name in &listing.examples {
            let path = dir.join(name);
            let here = rel(root, &path);
            let stem = name.strip_suffix(".json").unwrap_or(name);
            let expect_name = format!("{stem}.expect.json");
            let expect_path = dir.join(&expect_name);
            if !listing.expects.contains(&expect_name) {
                found.failures.push(format!(
                    "{what} {here} has no expect file {}",
                    rel(root, &expect_path)
                ));
                continue;
            }
            seen.insert(expect_name.clone());
            let expect_doc = match load(&expect_path, root, "expect file", found) {
                Ok(doc) => doc,
                Err(Skipped::Unreadable) => {
                    expect_unreadable = true;
                    continue;
                }
                Err(Skipped::Invalid) => continue,
            };
            let expected = if is_changed {
                let Ok(record) = load(&path, root, what, found) else {
                    continue;
                };
                let base = expect_doc.get("base").and_then(Value::as_str);
                if base.is_some_and(|base| unusable.contains(base)) {
                    continue;
                }
                match changed_case(&expect_doc, &record, &accepted) {
                    Ok(expected) => expected,
                    Err(why) => {
                        found.failures.push(format!(
                            "{what} {here} does not hold with {}: {why}",
                            rel(root, &expect_path)
                        ));
                        continue;
                    }
                }
            } else {
                match parse_expect(&expect_doc) {
                    Ok(expect) => {
                        let Ok(record) = load(&path, root, what, found) else {
                            // The expect file names the item, as in D2, whether or not the case
                            // can be read: a case that cannot be read is unmeasured, and no pass
                            // is printed.
                            if expect.change == Change::Removed {
                                removed.insert(expect.pointer.clone());
                            }
                            continue;
                        };
                        // The coverage of the required items is read from the case files and not
                        // from what an expect file claims: an item counts as removed only by a
                        // case that is its base with that item removed. A base that cannot be
                        // read has been reported, and says nothing about the case.
                        let why = match accepted.get(&expect.base) {
                            Some(base) => not_its_base(&expect, &record, base),
                            None if unusable.contains(&expect.base) => None,
                            None => Some(format!(
                                "base {} is not an accepted example of the exchange",
                                escape_name(&expect.base)
                            )),
                        };
                        match why {
                            Some(why) => found.failures.push(format!(
                                "{what} {here} does not hold with {}: {why}",
                                rel(root, &expect_path)
                            )),
                            None if expect.change == Change::Removed => {
                                removed.insert(expect.pointer.clone());
                            }
                            None => {}
                        }
                        let empty = expect.change == Change::Emptied
                            && !record
                                .pointer(&expect.pointer)
                                .is_some_and(Value::is_object);
                        let suffix = if empty { " (empty)" } else { "" };
                        Expected::refused(format!("refused: missing {}{suffix}", expect.item))
                    }
                    Err(why) => {
                        found.failures.push(format!(
                            "expect file {} is not valid: {why}",
                            rel(root, &expect_path)
                        ));
                        continue;
                    }
                }
            };
            if expected.code == 0 {
                tally.accepted += 1;
            } else {
                tally.refused += 1;
            }
            cases.push(Case {
                exchange,
                file: path.clone(),
                shown: here,
                expected,
            });
        }
        for expect_name in listing.expects.iter().filter(|name| !seen.contains(*name)) {
            let stem = expect_name
                .strip_suffix(".expect.json")
                .unwrap_or(expect_name);
            if !listing.examples.contains(&format!("{stem}.json")) {
                found.failures.push(format!(
                    "expect file {} has no {what}",
                    rel(root, &dir.join(expect_name))
                ));
            }
        }
    }
    if tally.refused == 0 {
        found.failures.push(format!(
            "exchange {letter} has no refused cases ({})",
            rel(root, &refused_dir)
        ));
    }

    // Every item that the schema requires has a refusal case in which it is removed. An expect
    // file that cannot be read may be the one that removes an item, so coverage is then not
    // measured.
    match required_pointers(&root.join("schemas"), exchange) {
        Ok(required) => {
            if expect_unreadable {
                found.unmeasured.push(format!(
                    "refusal-case coverage of the required items of exchange {letter}, because an expect file cannot be read"
                ));
            } else {
                for pointer in required
                    .iter()
                    .filter(|pointer| !removed.contains(*pointer))
                {
                    let label = Names::embedded()
                        .ok()
                        .and_then(|names| names.lookup(exchange, pointer))
                        .map_or_else(String::new, |label| format!(" ({label})"));
                    found.failures.push(format!(
                        "no refusal case for {pointer}{label} in exchange {letter}"
                    ));
                }
            }
        }
        Err(RequiredError::Unfollowed(list)) => {
            for keyword in list {
                found.unmeasured_once(keyword.to_string());
            }
        }
        Err(RequiredError::Other(why)) => found.unmeasured.push(format!(
            "cannot derive the required items of exchange {letter} from its schema: {why}"
        )),
    }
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

/// What the binary prints for a changed case, read from its expect file, after checking that the
/// case is its base with the one item replaced or added.
fn changed_case(
    expect: &Value,
    record: &Value,
    accepted: &BTreeMap<String, Value>,
) -> Result<Expected, String> {
    let text = |key: &str| {
        expect
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or(format!("{key} must be a non-empty string"))
    };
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
    let expected = match text("verdict")? {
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
    };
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
    let at_base = base_doc.pointer(pointer);
    let at_case = record
        .pointer(pointer)
        .ok_or_else(|| format!("the case has no {pointer}"))?;
    let mut undone = record.clone();
    if change == "replaced" {
        let before = at_base.ok_or_else(|| format!("the base has no {pointer}"))?;
        if at_case == before {
            return Err(format!("{pointer} is the same as in the base"));
        }
        undone = restore(record, base_doc, pointer)
            .map_err(|why| format!("cannot restore {pointer} from the base: {why}"))?;
    } else {
        if at_base.is_some() {
            return Err(format!("the base has {pointer}, so it is not added"));
        }
        let split = pointer.rfind('/').unwrap_or(0);
        let key = pointer[split + 1..].replace("~1", "/").replace("~0", "~");
        let parent = undone
            .pointer_mut(&pointer[..split])
            .and_then(Value::as_object_mut)
            .ok_or_else(|| format!("{pointer} is not a member of an object"))?;
        parent.remove(&key);
    }
    if undone != *base_doc {
        return Err(format!(
            "the case differs from its base in more than {pointer}"
        ));
    }
    Ok(expected)
}

/// Starts the binary on every case and compares.
fn run_cases(cli: &Cli, cases: &[Case], found: &mut Findings) {
    let binary = match cli {
        Cli::Path(path) => path.clone(),
        Cli::Build(workspace) => match build_cli(workspace) {
            Ok(path) => path,
            Err(why) => {
                found
                    .unmeasured
                    .push(format!("cannot build the checker: {why}"));
                return;
            }
        },
    };
    for case in cases {
        let observed = match observe(&binary, case) {
            Ok(observed) => observed,
            Err(e) => {
                // Without a binary nothing can be measured, and the reason is the same for every
                // case: it is said once.
                found.unmeasured.push(format!(
                    "cannot run the checker {}: {e}",
                    show_path(&binary)
                ));
                return;
            }
        };
        let expected_out = case.expected.stdout();
        if observed.code == Some(case.expected.code)
            && observed.stdout == expected_out.as_bytes()
            && observed.stderr.is_empty()
        {
            continue;
        }
        let code = |code: Option<i32>| {
            code.map_or_else(|| "no exit code".to_owned(), |code| format!("exit {code}"))
        };
        let quote = |bytes: &[u8]| format!("\"{}\"", escape_name(&String::from_utf8_lossy(bytes)));
        let mut message = format!(
            "case {}: expected exit {} and output {}, got {} and output {}",
            case.shown,
            case.expected.code,
            quote(expected_out.as_bytes()),
            code(observed.code),
            quote(&observed.stdout),
        );
        if !observed.stderr.is_empty() {
            message.push_str(&format!(" and error output {}", quote(&observed.stderr)));
        }
        found.failures.push(message);
    }
}

fn observe(binary: &Path, case: &Case) -> std::io::Result<Observed> {
    // An absolute path, so that a directory whose name begins with `-` is not read as an option.
    let file = std::path::absolute(&case.file).unwrap_or_else(|_| case.file.clone());
    let output = Command::new(binary)
        .arg("--exchange")
        .arg(case.exchange.letter().to_ascii_lowercase().to_string())
        .arg(&file)
        .stdin(Stdio::null())
        .output()?;
    Ok(Observed {
        code: output.status.code(),
        stdout: output.stdout,
        stderr: output.stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::{changed_case, not_its_base, Expected};
    use crate::d2::{Change, Expect};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;

    fn accepted() -> BTreeMap<String, Value> {
        BTreeMap::from([("base.json".to_owned(), json!({"a": {"b": "x"}, "c": [1]}))])
    }

    fn expect(extra: Value) -> Value {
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
            lines(changed_case(&expect(json!({})), &record, &accepted())),
            line("refused: invalid I: why")
        );
        assert_eq!(
            lines(changed_case(
                &expect(json!({"verdict": "empty"})),
                &record,
                &accepted()
            )),
            line("refused: missing I (empty)")
        );
        assert_eq!(
            lines(changed_case(
                &expect(json!({"verdict": "missing"})),
                &record,
                &accepted()
            )),
            line("refused: missing I")
        );
        assert_eq!(
            lines(changed_case(
                &expect(json!({"verdict": "accepted", "item": null, "reason": null})),
                &record,
                &accepted()
            )),
            (0, vec!["accepted".to_owned()])
        );
        // An item that is added, and the whole record.
        let added = json!({"a": {"b": "x"}, "c": [1], "d": 1});
        assert!(changed_case(
            &expect(json!({"pointer": "/d", "change": "added"})),
            &added,
            &accepted()
        )
        .is_ok());
        assert!(changed_case(&expect(json!({"pointer": ""})), &json!([]), &accepted()).is_ok());
    }

    #[test]
    fn a_changed_case_that_does_not_hold_is_an_error() {
        let accepted = accepted();
        let record = json!({"a": {"b": 5}, "c": [1]});
        let added = json!({"a": {"b": "x"}, "c": [1], "d": 1});
        let cases = [
            (expect(json!({"base": "other.json"})), record.clone()),
            (expect(json!({"change": "removed"})), record.clone()),
            (expect(json!({"verdict": "refused"})), record.clone()),
            (expect(json!({"reason": null})), record.clone()),
            (expect(json!({"item": null})), record.clone()),
            (expect(json!({"item": ""})), record.clone()),
            (expect(json!({"pointer": "a/b"})), record.clone()),
            (expect(json!({"pointer": "/a/none"})), record.clone()),
            // The item is the same as in the base, or something else differs too.
            (expect(json!({})), json!({"a": {"b": "x"}, "c": [1]})),
            (expect(json!({})), json!({"a": {"b": 5}, "c": [2]})),
            (expect(json!({})), json!({"a": {"b": 5}})),
            // Added where the base has the item, replaced where it has not, and added twice.
            (expect(json!({"change": "added"})), record.clone()),
            (expect(json!({"pointer": "/d"})), added.clone()),
            (
                expect(json!({"pointer": "/d", "change": "added"})),
                json!({"a": {"b": "x"}, "c": [1], "d": 1, "e": 2}),
            ),
            (expect(json!({"pointer": "", "change": "added"})), json!([])),
            (
                expect(json!({"pointer": ""})),
                json!({"a": {"b": "x"}, "c": [1]}),
            ),
        ];
        for (expect, record) in cases {
            assert!(
                changed_case(&expect, &record, &accepted).is_err(),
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
}
