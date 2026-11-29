//! D2: the validator over every accepted and every refused example of each exchange.
//!
//! The acknowledgement, a record of its own that a receiving agent returns about a Policy Package,
//! is read as a fourth exchange: its directory is `examples/exchange-ack/`, its letter in the
//! lines and in the two lists of items is `ACK`, and everything below holds for it as for A, B and
//! C.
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
//! directory and a symlink are `unexpected entry`). So is an entry of `examples/` that is not the
//! directory of an exchange, and an entry of an exchange directory that is not `accepted/`,
//! `refused/` or `changed/`: a file, a directory of another name and a symlink, even one named
//! like an allowed directory.
//!
//! The required items of each exchange are derived from its schema
//! ([`crate::required::required_pointers`]). The check fails when such an item is named by no
//! expect file of the exchange, and when no expect file of the exchange names it as `removed`: a
//! required item has a refused example in which it is absent.
//!
//! The items that the site states are read from `checks/site-items.json` ([`crate::site`]). The
//! check fails when the schema of an exchange does not require one of them, which is what a schema
//! that quietly stops requiring an item, and loses that item's refused examples with it, looks like.
//! The fields that this repository chose and requires are read from `checks/chosen-items.json`
//! ([`crate::chosen`]) and held to the same demand.
//!
//! The control restores the named item from the base into each refused example and expects
//! acceptance. A control that is refused, a repository that cannot be read, a site list or a
//! chosen list that is missing or invalid, a schema keyword that carries `required` and is not
//! followed (also through a `$ref`), a `$dynamicRef` or `$recursiveRef`, a `$ref` that cannot be
//! resolved or that D2 cannot be sure to resolve to the node that the validator reaches (a
//! percent-encoded fragment, a `$id` below the root), and an expect file that cannot be read are
//! unmeasured. An expect file that cannot be read leaves the coverage of its exchange unmeasured:
//! the check then does not say that an item has no refused example.
//!
//! Every file name and path that a line holds is written with its control characters escaped
//! ([`crate::escape_name`]), and so is any other control character in a line
//! ([`crate::escape_controls`]), so that a name cannot make a line of its own.
//!
//! The exit code follows what was observed. Any failure exits 1, even when something else could not
//! be measured; the `unmeasured:` lines are printed as well. Exit 2 is for a run that observed no
//! failure and could not measure something. Exit 0 is for neither.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use aealp_check::{Checker, Exchange, Violation};
use serde_json::Value;

use crate::chosen::{self, ChosenItems};
pub use crate::corpus::Report;
use crate::corpus::{
    check_examples_directory, check_exchange_directory, list, load, parse_expect, rel, restore,
    Change, Findings, Kind, Skipped,
};
use crate::pointer::within;
use crate::required::{required_pointers, Error as RequiredError};
use crate::site::{self, SiteItems};
use crate::{escape_controls, escape_name, show_path};

#[derive(Default)]
struct Counts {
    per_exchange: Vec<(&'static str, usize, usize)>,
    control_total: usize,
    control_ok: usize,
}

/// Runs D2 on the repository at `root`.
#[must_use]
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
    let site = found.unmeasured_unless(site::read(root));
    let chosen = found.unmeasured_unless(chosen::read(root));
    let lists = Lists {
        site: site.as_ref(),
        chosen: chosen.as_ref(),
    };
    check_examples_directory(root, found);
    for exchange in Exchange::ALL {
        check_exchange_directory(root, exchange, found);
        measure_exchange(root, &checker, &lists, exchange, found, counts);
    }
}

/// The two lists that the schemas are measured against. A list that could not be read is `None`,
/// and has been recorded as unmeasured.
struct Lists<'a> {
    site: Option<&'a SiteItems>,
    chosen: Option<&'a ChosenItems>,
}

#[expect(
    clippy::too_many_lines,
    reason = "the function is one pass over the files of an exchange that records into one set of findings and counts, and a split of it is a change of its own"
)]
fn measure_exchange(
    root: &Path,
    checker: &Checker,
    lists: &Lists<'_>,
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
        counts.control_total = counts.control_total.saturating_add(1);
        match restore(&refused, base, &expect.pointer) {
            Err(why) => found.unmeasured.push(format!(
                "control cannot restore {} in {here}: {why}",
                expect.pointer
            )),
            Ok(restored) => match checker.validate(exchange, &restored) {
                Ok(()) => {
                    counts.control_ok = counts.control_ok.saturating_add(1);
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
            // Every item the site states, and every field that this repository chose and
            // requires, is required by the schema.
            if let Some(items) = lists.site.and_then(|site| site.get(letter)) {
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
            if let Some(items) = lists.chosen.and_then(|chosen| chosen.get(letter)) {
                for item in items
                    .iter()
                    .filter(|item| !required.contains(&item.pointer))
                {
                    found.failures.push(format!(
                        "chosen item {} ({}) is not required by the exchange {letter} schema",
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

fn summary(violations: &[Violation]) -> String {
    violations
        .iter()
        .map(|v| {
            v.refusal_line()
                .strip_prefix("refused: ")
                .map_or_else(|| v.refusal_line(), str::to_owned)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::is_empty;
    use serde_json::json;

    #[test]
    fn an_emptied_value_is_an_empty_string_list_or_object() {
        for value in [json!(""), json!([]), json!({})] {
            assert!(is_empty(&value), "{value}");
        }
        for value in [
            json!(" "),
            json!("a"),
            json!([null]),
            json!(["x"]),
            json!({"a": 1}),
            json!(null),
            json!(0),
            json!(5),
            json!(false),
        ] {
            assert!(!is_empty(&value), "{value}");
        }
    }
}
