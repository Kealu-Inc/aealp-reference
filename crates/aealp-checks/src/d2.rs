//! D2: the validator over every accepted and every refused example of each exchange.
//!
//! The corpus is `examples/<exchange>/accepted/*.json` and `examples/<exchange>/refused/*.json`.
//! Each refused example `<name>.json` has a sibling `<name>.expect.json`:
//!
//! ```json
//! {
//!   "base": "task-original.json",
//!   "item": "A2 task ID",
//!   "pointer": "/task_id",
//!   "change": "removed"
//! }
//! ```
//!
//! `base` is the accepted example the refused one is made from, `pointer` is the JSON pointer of
//! the one item that was removed (`"removed"`) or emptied (`"emptied"`), and `item` is a label for
//! reports.
//!
//! The check fails when an accepted example is refused, when a refused example is accepted or is
//! refused for another item than the one it names, when an exchange has no example of either kind,
//! when an expect file is missing, orphaned or untrue, or when an item that the schema of an
//! exchange requires is named by no expect file of that exchange. The required items are derived
//! from the schema ([`crate::required::required_pointers`]).
//!
//! The control restores the named item from the base into each refused example and expects
//! acceptance. A control that is refused, or a repository that cannot be read, is unmeasured.
//!
//! The exit code follows what was observed. Any failure exits 1, even when something else could not
//! be measured; the `unmeasured:` lines are printed as well. Exit 2 is for a run that observed no
//! failure and could not measure something. Exit 0 is for neither.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use aealp_check::{Checker, Exchange, Violation};
use serde_json::Value;

use crate::required::required_pointers;

/// What the check prints after the date line, and how it exits.
#[derive(Debug)]
pub struct Report {
    pub lines: Vec<String>,
    /// 0 passes, 1 fails, 2 unmeasured.
    pub exit_code: u8,
}

#[derive(Default)]
struct Findings {
    failures: Vec<String>,
    unmeasured: Vec<String>,
}

#[derive(Default)]
struct Counts {
    per_exchange: Vec<(char, usize, usize)>,
    control_total: usize,
    control_ok: usize,
}

#[derive(Default)]
struct Listing {
    examples: Vec<String>,
    expects: Vec<String>,
}

#[derive(PartialEq)]
enum Change {
    Removed,
    Emptied,
}

struct Expect {
    base: String,
    item: String,
    pointer: String,
    change: Change,
}

/// Runs D2 on the repository at `root`.
pub fn run(root: &Path) -> Report {
    let mut findings = Findings::default();
    let mut counts = Counts::default();
    measure(root, &mut findings, &mut counts);
    let mut lines: Vec<String> = findings
        .failures
        .iter()
        .map(|reason| format!("D2 fails: {reason}"))
        .collect();
    lines.extend(
        findings
            .unmeasured
            .iter()
            .map(|reason| format!("unmeasured: {reason}")),
    );
    // A failure that was observed decides the exit code. Something that could not be measured
    // decides it only when no failure was observed.
    let exit_code = if !findings.failures.is_empty() {
        1
    } else if !findings.unmeasured.is_empty() {
        2
    } else {
        let parts: Vec<String> = counts
            .per_exchange
            .iter()
            .map(|(letter, accepted, refused)| {
                format!("{letter} {accepted} accepted {refused} refused")
            })
            .collect();
        lines.push(format!(
            "D2 passes: {}; control {} of {} accepted with the item restored",
            parts.join(", "),
            counts.control_ok,
            counts.control_total
        ));
        0
    };
    Report { lines, exit_code }
}

fn measure(root: &Path, found: &mut Findings, counts: &mut Counts) {
    let schemas = root.join("schemas");
    let examples = root.join("examples");
    for dir in [&schemas, &examples] {
        if !dir.is_dir() {
            found
                .unmeasured
                .push(format!("cannot read {}: no such directory", dir.display()));
        }
    }
    if !found.unmeasured.is_empty() {
        return;
    }
    let checker = match Checker::from_dir(&schemas) {
        Ok(checker) => checker,
        Err(reason) => {
            found.unmeasured.push(reason);
            return;
        }
    };
    for exchange in Exchange::ALL {
        measure_exchange(root, &checker, exchange, found, counts);
    }
}

fn measure_exchange(
    root: &Path,
    checker: &Checker,
    exchange: Exchange,
    found: &mut Findings,
    counts: &mut Counts,
) {
    let letter = exchange.letter();
    let dir = root.join("examples").join(exchange.example_dir());
    let accepted_dir = dir.join("accepted");
    let refused_dir = dir.join("refused");
    let (Some(accepted_list), Some(refused_list)) = (
        list(&accepted_dir, root, found),
        list(&refused_dir, root, found),
    ) else {
        return;
    };
    for (kind, listing, path) in [
        ("accepted", &accepted_list, &accepted_dir),
        ("refused", &refused_list, &refused_dir),
    ] {
        if listing.examples.is_empty() {
            found.failures.push(format!(
                "exchange {letter} has no {kind} examples ({})",
                rel(root, path)
            ));
        }
    }

    // Every accepted example is accepted.
    let mut accepted: BTreeMap<String, Value> = BTreeMap::new();
    for name in &accepted_list.examples {
        let path = accepted_dir.join(name);
        let Some(doc) = load(&path, root, "accepted example", found) else {
            continue;
        };
        match checker.validate(exchange, &doc) {
            Ok(()) => {
                accepted.insert(name.clone(), doc);
            }
            Err(violations) => found.failures.push(format!(
                "accepted example {} is refused: {}",
                rel(root, &path),
                summary(&violations)
            )),
        }
    }

    // Every refused example is refused for the item it names, and the control accepts it with
    // that item restored.
    let mut named: BTreeSet<String> = BTreeSet::new();
    for name in &refused_list.examples {
        let path = refused_dir.join(name);
        let here = rel(root, &path);
        let stem = name.strip_suffix(".json").unwrap_or(name);
        let expect_name = format!("{stem}.expect.json");
        let expect_path = refused_dir.join(&expect_name);
        if !refused_list.expects.contains(&expect_name) {
            found.failures.push(format!(
                "refused example {here} has no expect file {}",
                rel(root, &expect_path)
            ));
            continue;
        }
        let Some(expect_doc) = load(&expect_path, root, "expect file", found) else {
            continue;
        };
        let expect = match parse_expect(&expect_doc) {
            Ok(expect) => expect,
            Err(why) => {
                found.failures.push(format!(
                    "expect file {} is not valid: {why}",
                    rel(root, &expect_path)
                ));
                continue;
            }
        };
        named.insert(expect.pointer.clone());
        let Some(refused) = load(&path, root, "refused example", found) else {
            continue;
        };
        if !accepted_list.examples.contains(&expect.base) {
            found.failures.push(format!(
                "expect file {} names base {}, which is not an accepted example of exchange {letter}",
                rel(root, &expect_path),
                expect.base
            ));
            continue;
        }
        // A base that is itself refused is reported above; its refused examples are still
        // checked for the item they name, but not controlled.
        let base = accepted.get(&expect.base);

        let present = refused.pointer(&expect.pointer).is_some();
        if expect.change == Change::Removed && present {
            found.failures.push(format!(
                "expect file {} says {} is removed, but refused example {here} still has it",
                rel(root, &expect_path),
                expect.pointer
            ));
            continue;
        }
        if expect.change == Change::Emptied && !present {
            found.failures.push(format!(
                "expect file {} says {} is emptied, but refused example {here} does not have it",
                rel(root, &expect_path),
                expect.pointer
            ));
            continue;
        }
        if let Some(base) = base {
            if base.pointer(&expect.pointer).is_none() {
                found.failures.push(format!(
                    "expect file {} names {}, which base {} does not have",
                    rel(root, &expect_path),
                    expect.pointer,
                    expect.base
                ));
                continue;
            }
        }

        match checker.validate(exchange, &refused) {
            Ok(()) => {
                found.failures.push(format!(
                    "refused example {here} is accepted, but it lacks {} ({})",
                    expect.pointer, expect.item
                ));
                continue;
            }
            Err(violations) => {
                let names_item = violations.iter().any(|v| v.pointer == expect.pointer);
                let elsewhere = violations
                    .iter()
                    .any(|v| !within(&v.pointer, &expect.pointer));
                if !names_item || elsewhere {
                    found.failures.push(format!(
                        "refused example {here} is refused for the wrong item: expected {} ({}), got {}",
                        expect.pointer,
                        expect.item,
                        summary(&violations)
                    ));
                    continue;
                }
            }
        }

        let Some(base) = base else {
            continue;
        };
        counts.control_total += 1;
        match restore(&refused, base, &expect.pointer) {
            Err(why) => found.unmeasured.push(format!(
                "control cannot restore {} in {here}: {why}",
                expect.pointer
            )),
            Ok(restored) => match checker.validate(exchange, &restored) {
                Ok(()) => {
                    counts.control_ok += 1;
                    if restored != *base {
                        found.failures.push(format!(
                            "refused example {here} differs from its base {} in more than {} ({})",
                            expect.base, expect.pointer, expect.item
                        ));
                    }
                }
                Err(violations) => found.unmeasured.push(format!(
                    "control refused for {here}: {} restored from {}, still refused: {}",
                    expect.pointer,
                    expect.base,
                    summary(&violations)
                )),
            },
        }
    }

    // Every expect file belongs to a refused example.
    for expect_name in &refused_list.expects {
        let stem = expect_name
            .strip_suffix(".expect.json")
            .unwrap_or(expect_name);
        if !refused_list.examples.contains(&format!("{stem}.json")) {
            found.failures.push(format!(
                "expect file {} has no refused example",
                rel(root, &refused_dir.join(expect_name))
            ));
        }
    }

    // Every item the schema requires is named by an expect file of this exchange.
    match required_pointers(&root.join("schemas"), exchange) {
        Ok(required) => {
            for pointer in required.difference(&named) {
                found.failures.push(format!(
                    "no refused example for {pointer} in exchange {letter}"
                ));
            }
        }
        Err(why) => found.unmeasured.push(format!(
            "cannot derive the required items of exchange {letter} from its schema: {why}"
        )),
    }

    counts.per_exchange.push((
        letter,
        accepted_list.examples.len(),
        refused_list.examples.len(),
    ));
}

/// Lists the `*.json` files of `dir`. A directory that does not exist lists as empty; one that
/// cannot be read is unmeasured.
fn list(dir: &Path, root: &Path, found: &mut Findings) -> Option<Listing> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Some(Listing::default()),
        Err(e) => {
            found
                .unmeasured
                .push(format!("cannot read {}: {e}", rel(root, dir)));
            return None;
        }
    };
    let mut listing = Listing::default();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                found
                    .unmeasured
                    .push(format!("cannot read {}: {e}", rel(root, dir)));
                return None;
            }
        };
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".expect.json") {
            listing.expects.push(name);
        } else if name.ends_with(".json") {
            listing.examples.push(name);
        }
    }
    listing.examples.sort();
    listing.expects.sort();
    Some(listing)
}

/// Reads and parses a JSON file. A file that cannot be read is unmeasured; one that is not JSON
/// is a failure.
fn load(path: &Path, root: &Path, what: &str, found: &mut Findings) -> Option<Value> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            found
                .unmeasured
                .push(format!("cannot read {}: {e}", rel(root, path)));
            return None;
        }
    };
    match serde_json::from_str(&text) {
        Ok(doc) => Some(doc),
        Err(e) => {
            found
                .failures
                .push(format!("{what} {} is not valid JSON: {e}", rel(root, path)));
            None
        }
    }
}

fn parse_expect(doc: &Value) -> Result<Expect, String> {
    let text = |key: &str| {
        doc.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or(format!("{key} must be a non-empty string"))
    };
    let base = text("base")?;
    if base.contains('/') {
        return Err("base must be a file name in accepted/".to_owned());
    }
    let item = text("item")?;
    let pointer = text("pointer")?;
    if !pointer.starts_with('/') {
        return Err("pointer must be a JSON pointer that starts with /".to_owned());
    }
    let change = match text("change")?.as_str() {
        "removed" => Change::Removed,
        "emptied" => Change::Emptied,
        other => return Err(format!("change must be removed or emptied, not {other}")),
    };
    Ok(Expect {
        base,
        item,
        pointer,
        change,
    })
}

/// True when `candidate` is `ancestor` or lies under it.
fn within(candidate: &str, ancestor: &str) -> bool {
    candidate == ancestor
        || candidate
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Puts the item at `pointer` back into a copy of `refused`, taking it from `base`.
fn restore(refused: &Value, base: &Value, pointer: &str) -> Result<Value, String> {
    let item = base
        .pointer(pointer)
        .ok_or_else(|| format!("the base has no {pointer}"))?
        .clone();
    let split = pointer
        .rfind('/')
        .ok_or_else(|| "the pointer does not start with /".to_owned())?;
    let (parent_pointer, last) = (&pointer[..split], unescape(&pointer[split + 1..]));
    let mut doc = refused.clone();
    let parent = doc
        .pointer_mut(parent_pointer)
        .ok_or_else(|| format!("the refused example has no {parent_pointer}"))?;
    match parent {
        Value::Object(map) => {
            map.insert(last, item);
        }
        Value::Array(list) => {
            let index: usize = last
                .parse()
                .map_err(|_| format!("{last} is not a list index"))?;
            if index < list.len() {
                list[index] = item;
            } else if index == list.len() {
                list.push(item);
            } else {
                return Err(format!("index {index} is past the end of {parent_pointer}"));
            }
        }
        _ => return Err(format!("{parent_pointer} is neither an object nor a list")),
    }
    Ok(doc)
}

fn unescape(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}

fn summary(violations: &[Violation]) -> String {
    violations
        .iter()
        .map(|v| {
            v.refusal_line()
                .strip_prefix("refused: ")
                .map(str::to_owned)
                .unwrap_or_else(|| v.refusal_line())
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{restore, unescape, within};
    use serde_json::json;

    #[test]
    fn within_is_the_pointer_or_a_descendant() {
        assert!(within("/a", "/a"));
        assert!(within("/a/b", "/a"));
        assert!(!within("/ab", "/a"));
        assert!(!within("", "/a"));
    }

    #[test]
    fn restore_puts_back_a_removed_member() {
        let base = json!({"a": {"b": 1, "c": 2}});
        let refused = json!({"a": {"c": 2}});
        assert_eq!(restore(&refused, &base, "/a/b"), Ok(base));
    }

    #[test]
    fn restore_replaces_an_emptied_member() {
        let base = json!({"a": ["x"]});
        let refused = json!({"a": []});
        assert_eq!(restore(&refused, &base, "/a"), Ok(base));
    }

    #[test]
    fn restore_reaches_into_a_list() {
        let base = json!({"a": [{"id": 1}, {"id": 2}]});
        let refused = json!({"a": [{"id": 1}, {}]});
        assert_eq!(restore(&refused, &base, "/a/1/id"), Ok(base));
    }

    #[test]
    fn restore_refuses_what_it_cannot_do() {
        let base = json!({"a": {"b": 1}});
        assert!(restore(&json!({}), &base, "/a/b").is_err());
        assert!(restore(&json!({"a": {}}), &base, "/a/missing").is_err());
        assert!(restore(&json!({"a": 3}), &base, "/a/b").is_err());
    }

    #[test]
    fn pointer_tokens_are_unescaped() {
        assert_eq!(unescape("a~1b~0c"), "a/b~c");
    }
}
