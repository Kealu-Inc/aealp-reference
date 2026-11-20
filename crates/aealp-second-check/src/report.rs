//! The report: it turns the violations that the interpreter found into the lines that the validator prints.
//!
//! The interpreter reports every rule that a value breaks, and some rules overlap. This module decides which
//! findings stay, so that the record is described by one line for each refused item, and a list entry that is
//! refused is an item of its own.

use std::collections::BTreeMap;

use crate::names::Names;
use crate::violation::{Finding, Path, Violation};

/// Turns violations into lines, one for each refused item, in the order of the pointers of the items.
///
/// Two rules decide what stays.
///
/// - Nothing is reported below an item that is reported as missing. An object that lacks what an alternative
///   asks for is one missing item, and the members that it lacks are not reported again.
/// - When one location breaks several rules, one finding stays. A missing item comes before an empty one, an
///   empty one before a wrong one, and among the wrong ones the order of `Reason::precedence` decides. When two
///   findings rank the same, the later one stays, because a schema that extends another states its own rule
///   after it, and its rule is the stricter.
pub fn lines(violations: Vec<Violation>, names: &Names) -> Vec<String> {
    let absent: Vec<Path> = violations
        .iter()
        .filter(|violation| violation.finding == Finding::Missing)
        .map(|violation| violation.path.clone())
        .collect();
    let mut chosen: BTreeMap<String, Violation> = BTreeMap::new();
    for violation in violations {
        if absent.iter().any(|path| violation.path.is_below(path)) {
            continue;
        }
        let pointer = violation.path.pointer();
        let replaces = chosen
            .get(&pointer)
            .is_none_or(|kept| violation.finding.precedence() <= kept.finding.precedence());
        if replaces {
            chosen.insert(pointer, violation);
        }
    }
    chosen
        .values()
        .map(|violation| render(violation, names))
        .collect()
}

fn render(violation: &Violation, names: &Names) -> String {
    let item = names.item(&violation.path);
    match &violation.finding {
        Finding::Missing => format!("refused: missing {item}"),
        Finding::Empty => format!("refused: missing {item} (empty)"),
        Finding::Invalid(reason) => format!("refused: invalid {item}: {reason}"),
    }
}

#[cfg(test)]
mod tests;
