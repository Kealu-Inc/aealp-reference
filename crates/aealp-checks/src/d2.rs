//! D2: the validator over every accepted and every refused example of each exchange.
//!
//! The corpus is `examples/<exchange>/accepted/<name>.json` and
//! `examples/<exchange>/refused/<name>.json`. Each refused example `<name>.json` has a sibling
//! `<name>.expect.json`:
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
//! reports. A removed item is absent from the refused example. An emptied item is present in it
//! and is an empty string, an empty list or an empty object.
//!
//! The check fails when an accepted example is refused, when a refused example is accepted or is
//! refused for another item than the one it names, when an exchange has no example of either kind,
//! when an expect file is missing, orphaned or untrue, or when `accepted/` or `refused/` holds an
//! entry that is not a regular file of the names above (`accepted/` holds `<name>.json` only,
//! `refused/` holds `<name>.json` and `<name>.expect.json`; another extension or case, a
//! directory and a symlink are `unexpected entry`).
//!
//! The required items of each exchange are derived from its schema
//! ([`crate::required::required_pointers`]). The check fails when such an item is named by no
//! expect file of the exchange, and when no expect file of the exchange names it as `removed`: a
//! required item has a refused example in which it is absent.
//!
//! The items that the site states are read from `checks/site-items.json` ([`crate::site`]). The
//! check fails when the schema of an exchange does not require one of them, which is what a schema
//! that quietly stops requiring an item, and loses that item's refused examples with it, looks like.
//!
//! The control restores the named item from the base into each refused example and expects
//! acceptance. A control that is refused, a repository that cannot be read, a site list that is
//! missing or invalid, a schema keyword that carries `required` and is not followed (also through
//! a `$ref`), a `$dynamicRef` or `$recursiveRef`, a `$ref` that cannot be resolved or that D2
//! cannot be sure to resolve to the node that the validator reaches (a percent-encoded fragment, a
//! `$id` below the root), and an expect file that cannot be read are unmeasured. An expect file
//! that cannot be read leaves the coverage of its exchange unmeasured: the check then does not say
//! that an item has no refused example.
//!
//! Every file name and path that a line holds is written with its control characters escaped
//! ([`crate::escape_name`]), and so is any other control character in a line
//! ([`crate::escape_controls`]), so that a name cannot make a line of its own.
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

use crate::required::{required_pointers, Error as RequiredError};
use crate::site::{self, SiteItems};
use crate::{escape_controls, escape_name, show_path};

/// What the check prints after the date line, and how it exits.
#[derive(Debug)]
pub struct Report {
    pub lines: Vec<String>,
    /// 0 passes, 1 fails, 2 unmeasured.
    pub exit_code: u8,
}

/// What a check has observed: failures, and what it could not measure. D3 reads the corpus with the
/// same functions as D2 and records its findings the same way.
#[derive(Default)]
pub(crate) struct Findings {
    pub(crate) failures: Vec<String>,
    pub(crate) unmeasured: Vec<String>,
}

impl Findings {
    /// Records an unmeasured reason that two exchanges can share, such as a keyword of the schema
    /// of A that the schema of C takes in. It is printed once.
    pub(crate) fn unmeasured_once(&mut self, reason: String) {
        if !self.unmeasured.contains(&reason) {
            self.unmeasured.push(reason);
        }
    }
}

#[derive(Default)]
struct Counts {
    per_exchange: Vec<(char, usize, usize)>,
    control_total: usize,
    control_ok: usize,
}

#[derive(Default)]
pub(crate) struct Listing {
    pub(crate) examples: Vec<String>,
    pub(crate) expects: Vec<String>,
}

#[derive(PartialEq)]
pub(crate) enum Change {
    Removed,
    Emptied,
}

pub(crate) struct Expect {
    pub(crate) base: String,
    pub(crate) item: String,
    pub(crate) pointer: String,
    pub(crate) change: Change,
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
    // Whatever a name or a text read from a file held, no line has a control character in it.
    let lines = lines.iter().map(|line| escape_controls(line)).collect();
    Report { lines, exit_code }
}

fn measure(root: &Path, found: &mut Findings, counts: &mut Counts) {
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
    let checker = match Checker::from_dir(&schemas) {
        Ok(checker) => checker,
        Err(reason) => {
            // The reason names a schema file by its path, which holds the root.
            found
                .unmeasured
                .push(reason.replace(&schemas.display().to_string(), &show_path(&schemas)));
            return;
        }
    };
    let site = match site::read(root) {
        Ok(site) => Some(site),
        Err(reason) => {
            found.unmeasured.push(reason);
            None
        }
    };
    for exchange in Exchange::ALL {
        measure_exchange(root, &checker, site.as_ref(), exchange, found, counts);
    }
}

fn measure_exchange(
    root: &Path,
    checker: &Checker,
    site: Option<&SiteItems>,
    exchange: Exchange,
    found: &mut Findings,
    counts: &mut Counts,
) {
    let letter = exchange.letter();
    let dir = root.join("examples").join(exchange.example_dir());
    let accepted_dir = dir.join("accepted");
    let refused_dir = dir.join("refused");
    let (Some(accepted_list), Some(refused_list)) = (
        list(&accepted_dir, root, Kind::Accepted, found),
        list(&refused_dir, root, Kind::Refused, found),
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
        let Ok(doc) = load(&path, root, "accepted example", found) else {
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
    let mut removed: BTreeSet<String> = BTreeSet::new();
    let mut expect_unreadable = false;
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
        let expect_doc = match load(&expect_path, root, "expect file", found) {
            Ok(doc) => doc,
            Err(Skipped::Unreadable) => {
                expect_unreadable = true;
                continue;
            }
            Err(Skipped::Invalid) => continue,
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
        let base_name = escape_name(&expect.base);
        named.insert(expect.pointer.clone());
        if expect.change == Change::Removed {
            removed.insert(expect.pointer.clone());
        }
        let Ok(refused) = load(&path, root, "refused example", found) else {
            continue;
        };
        if !accepted_list.examples.contains(&expect.base) {
            found.failures.push(format!(
                "expect file {} names base {base_name}, which is not an accepted example of exchange {letter}",
                rel(root, &expect_path)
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
                    "expect file {} names {}, which base {base_name} does not have",
                    rel(root, &expect_path),
                    expect.pointer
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

        // The example is refused for the item that its expect file names. An item that the expect
        // file calls emptied is also empty there.
        if expect.change == Change::Emptied
            && refused
                .pointer(&expect.pointer)
                .is_some_and(|value| !is_empty(value))
        {
            found.failures.push(format!(
                "expect file {} says {} is emptied, but refused example {here} has a value there that is not an empty string, an empty list or an empty object",
                rel(root, &expect_path),
                expect.pointer
            ));
            continue;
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
                            "refused example {here} differs from its base {base_name} in more than {} ({})",
                            expect.pointer, expect.item
                        ));
                    }
                }
                Err(violations) => found.unmeasured.push(format!(
                    "control refused for {here}: {} restored from {base_name}, still refused: {}",
                    expect.pointer,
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

    // Every item the schema requires is named by an expect file of this exchange, and one of
    // them removes it. An expect file that cannot be read may be the one that names an item, so
    // the coverage of the exchange is then not measured.
    match required_pointers(&root.join("schemas"), exchange) {
        Ok(required) => {
            if expect_unreadable {
                found.unmeasured.push(format!(
                    "refused-example coverage of the required items of exchange {letter}, because an expect file cannot be read"
                ));
            } else {
                for pointer in &required {
                    if !named.contains(pointer) {
                        found.failures.push(format!(
                            "no refused example for {pointer} in exchange {letter}"
                        ));
                    } else if !removed.contains(pointer) {
                        found.failures.push(format!(
                            "no removed example for {pointer} in exchange {letter}"
                        ));
                    }
                }
            }
            // Every item the site states is required by the schema.
            if let Some(items) = site.and_then(|site| site.get(&letter)) {
                for item in items
                    .iter()
                    .filter(|item| !required.contains(&item.pointer))
                {
                    found.failures.push(format!(
                        "site item {} ({}) is not required by the exchange {letter} schema",
                        item.item, item.pointer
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

    counts.per_exchange.push((
        letter,
        accepted_list.examples.len(),
        refused_list.examples.len(),
    ));
}

/// Which directory of an exchange is listed. D3 lists `changed/` as it lists `refused/`.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Accepted,
    Refused,
}

/// What a name in `accepted/` or `refused/` is.
#[derive(PartialEq)]
enum Entry {
    Example,
    Expect,
    Unexpected,
}

/// A file named `<name>.json` is an example, and in `refused/` a file named `<name>.expect.json`
/// is an expect file. An empty `<name>`, another extension or case, and `<name>.expect.json` in
/// `accepted/` are unexpected. Whether the entry is a regular file is decided by the caller.
fn classify(name: &str, kind: Kind) -> Entry {
    if let Some(stem) = name.strip_suffix(".expect.json") {
        return if kind == Kind::Refused && !stem.is_empty() {
            Entry::Expect
        } else {
            Entry::Unexpected
        };
    }
    match name.strip_suffix(".json") {
        Some(stem) if !stem.is_empty() => Entry::Example,
        _ => Entry::Unexpected,
    }
}

/// Lists the examples and expect files of `dir`. A directory that does not exist lists as empty;
/// one that cannot be read is unmeasured. Every entry that is not a regular file of an allowed name
/// is a failure, `unexpected entry`: the check would otherwise skip it without a word. A symlink is
/// not a regular file, whether it dangles or not, and `entry.file_type()` does not follow it.
pub(crate) fn list(dir: &Path, root: &Path, kind: Kind, found: &mut Findings) -> Option<Listing> {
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
    let mut unexpected = Vec::new();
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
        let regular = match entry.file_type() {
            Ok(file_type) => file_type.is_file(),
            Err(e) => {
                found
                    .unmeasured
                    .push(format!("cannot read {}: {e}", rel(root, &entry.path())));
                return None;
            }
        };
        let file_name = entry.file_name();
        let kind_of = match file_name.to_str() {
            Some(name) if regular => classify(name, kind),
            _ => Entry::Unexpected,
        };
        let name = file_name.to_string_lossy().into_owned();
        match kind_of {
            Entry::Example => listing.examples.push(name),
            Entry::Expect => listing.expects.push(name),
            Entry::Unexpected => unexpected.push(rel(root, &entry.path())),
        }
    }
    unexpected.sort();
    found.failures.extend(
        unexpected
            .into_iter()
            .map(|path| format!("unexpected entry {path}")),
    );
    listing.examples.sort();
    listing.expects.sort();
    Some(listing)
}

/// Why a file gave no document.
pub(crate) enum Skipped {
    /// It cannot be read. That is unmeasured.
    Unreadable,
    /// It is not JSON. That is a failure, already recorded.
    Invalid,
}

/// Reads and parses a JSON file. A file that cannot be read is unmeasured; one that is not JSON
/// is a failure.
pub(crate) fn load(
    path: &Path,
    root: &Path,
    what: &str,
    found: &mut Findings,
) -> Result<Value, Skipped> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            found
                .unmeasured
                .push(format!("cannot read {}: {e}", rel(root, path)));
            return Err(Skipped::Unreadable);
        }
    };
    match serde_json::from_str(&text) {
        Ok(doc) => Ok(doc),
        Err(e) => {
            found
                .failures
                .push(format!("{what} {} is not valid JSON: {e}", rel(root, path)));
            Err(Skipped::Invalid)
        }
    }
}

pub(crate) fn parse_expect(doc: &Value) -> Result<Expect, String> {
    let text = |key: &str| {
        doc.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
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

/// True for the values that an `emptied` item holds: an empty string, an empty list or an empty
/// object. A string of whitespace is not empty.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::String(text) => text.is_empty(),
        Value::Array(list) => list.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// True when `candidate` is `ancestor` or lies under it.
fn within(candidate: &str, ancestor: &str) -> bool {
    candidate == ancestor
        || candidate
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Puts the item at `pointer` back into a copy of `refused`, taking it from `base`.
pub(crate) fn restore(refused: &Value, base: &Value, pointer: &str) -> Result<Value, String> {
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

/// The path of `path` under `root`, as a line prints it: with control characters escaped.
pub(crate) fn rel(root: &Path, path: &Path) -> String {
    show_path(path.strip_prefix(root).unwrap_or(path))
}

#[cfg(test)]
mod tests {
    use super::{is_empty, parse_expect, restore, unescape, within};
    use serde_json::{json, Value};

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
        assert_eq!(
            restore(&json!({}), &base, "/a/b"),
            Err("the refused example has no /a".to_owned())
        );
        assert_eq!(
            restore(&json!({"a": {}}), &base, "/a/missing"),
            Err("the base has no /a/missing".to_owned())
        );
        assert_eq!(
            restore(&json!({"a": 3}), &base, "/a/b"),
            Err("/a is neither an object nor a list".to_owned())
        );
        let base = json!({"a": [1, 2]});
        assert_eq!(
            restore(&json!({"a": []}), &base, "/a/1"),
            Err("index 1 is past the end of /a".to_owned())
        );
    }

    #[test]
    fn pointer_tokens_are_unescaped() {
        assert_eq!(unescape("a~1b~0c"), "a/b~c");
        // `~01` is the escape of the two characters `~1`. Read `~0` first and the result is `/`.
        assert_eq!(unescape("~01"), "~1");
    }

    #[test]
    fn an_emptied_value_is_an_empty_string_list_or_object() {
        for value in [json!(""), json!([]), json!({})] {
            assert!(is_empty(&value), "{value}");
        }
        for value in [
            json!(" "),
            json!("a"),
            json!([null]),
            json!({"a": 1}),
            json!(null),
            json!(0),
            json!(5),
            json!(false),
        ] {
            assert!(!is_empty(&value), "{value}");
        }
    }

    #[test]
    fn a_label_of_whitespace_is_not_a_label() {
        let expect = |item: Value| {
            parse_expect(&json!({
                "base": "task-original.json",
                "item": item,
                "pointer": "/task_id",
                "change": "removed"
            }))
        };
        assert!(expect(json!("A2 task ID")).is_ok());
        for blank in ["", " ", "\t\n"] {
            assert_eq!(
                expect(json!(blank)).err(),
                Some("item must be a non-empty string".to_owned()),
                "{blank:?}"
            );
        }
    }
}
