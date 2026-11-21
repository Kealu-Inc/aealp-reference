//! The items that the site states as minimum information, read from `checks/site-items.json`.
//!
//! D2 holds no list of its own. The schema of an exchange can lose a required item and the
//! refused examples of that item can be deleted with it, and nothing in the schema or the corpus
//! says that the item is missing. This file is the list that says so: for each exchange, the
//! items that the site states, each as a label and the JSON pointer of the field that carries it.
//! The items that this repository chose and the site does not state are not in it.
//!
//! ```json
//! {
//!   "note": "text, not read",
//!   "exchanges": {
//!     "A": [{"item": "A2 task ID", "pointer": "/task_id"}],
//!     "B": [{"item": "B6 method", "pointer": "/method"}],
//!     "C": [{"item": "A2 task ID", "pointer": "/task_id"}]
//!   }
//! }
//! ```
//!
//! The file must name each of the exchanges A, B and C with at least one item, and no other
//! exchange. A pointer starts with `/` and writes `0` for the index of a list entry, as in
//! [`crate::required`].

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

/// The path of the file under the repository root.
pub const FILE: &str = "checks/site-items.json";

/// One item that the site states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteItem {
    /// The label of the item, for reports.
    pub item: String,
    /// The JSON pointer of the field that carries it.
    pub pointer: String,
}

/// The site items of each exchange, by the letter of the exchange.
pub type SiteItems = BTreeMap<char, Vec<SiteItem>>;

/// Reads the list from `root`. An error is the reason, ready for an `unmeasured:` line.
pub fn read(root: &Path) -> Result<SiteItems, String> {
    let text =
        fs::read_to_string(root.join(FILE)).map_err(|e| format!("cannot read {FILE}: {e}"))?;
    let doc: Value =
        serde_json::from_str(&text).map_err(|e| format!("{FILE} is not valid JSON: {e}"))?;
    parse(&doc).map_err(|why| format!("{FILE} is not a valid list of site items: {why}"))
}

/// Checks the shape of a parsed list and returns its items.
pub fn parse(doc: &Value) -> Result<SiteItems, String> {
    let lists = parse_lists(doc, |_| Ok(()))?;
    Ok(lists
        .into_iter()
        .map(|(letter, list)| (letter, list.into_iter().map(|(item, ())| item).collect()))
        .collect())
}

/// Checks the shape that `checks/site-items.json` and `checks/chosen-items.json` share, and
/// returns the entries of each exchange: the item and the pointer, and what `extra` reads of the
/// entry beside them. An error of `extra` is the reason that the entry is not valid.
pub(crate) fn parse_lists<T>(
    doc: &Value,
    extra: impl Fn(&Value) -> Result<T, String>,
) -> Result<BTreeMap<char, Vec<(SiteItem, T)>>, String> {
    let exchanges = doc
        .get("exchanges")
        .and_then(Value::as_object)
        .ok_or("exchanges must be an object")?;
    let mut out = BTreeMap::new();
    for (letter, list) in exchanges {
        let letter = match letter.as_str() {
            "A" => 'A',
            "B" => 'B',
            "C" => 'C',
            other => return Err(format!("exchanges names {other:?}, not A, B or C")),
        };
        let list = list
            .as_array()
            .ok_or_else(|| format!("exchange {letter} must be a list"))?;
        let mut items = Vec::new();
        for (index, entry) in list.iter().enumerate() {
            let text = |key: &str| {
                entry
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        format!(
                            "entry {index} of exchange {letter}: {key} must be a non-empty string"
                        )
                    })
            };
            let item = text("item")?;
            let pointer = text("pointer")?;
            if !pointer.starts_with('/') {
                return Err(format!(
                    "entry {index} of exchange {letter}: pointer must start with /"
                ));
            }
            let more =
                extra(entry).map_err(|why| format!("entry {index} of exchange {letter}: {why}"))?;
            items.push((SiteItem { item, pointer }, more));
        }
        out.insert(letter, items);
    }
    for letter in ['A', 'B', 'C'] {
        if out.get(&letter).is_none_or(Vec::is_empty) {
            return Err(format!("exchange {letter} has no items"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::parse;
    use serde_json::{json, Value};

    fn valid() -> Value {
        json!({
            "note": "not read",
            "exchanges": {
                "A": [{"item": "A2 task ID", "pointer": "/task_id"}],
                "B": [{"item": "B6 method", "pointer": "/method"}],
                "C": [{"item": "A2 task ID", "pointer": "/task_id"}]
            }
        })
    }

    #[test]
    fn a_list_with_every_exchange_is_read() {
        let items = parse(&valid()).unwrap();
        assert_eq!(items[&'A'][0].item, "A2 task ID");
        assert_eq!(items[&'B'][0].pointer, "/method");
        assert_eq!(items.len(), 3);
    }

    #[test]
    fn a_list_that_is_not_valid_is_refused() {
        let mut cases = Vec::new();
        cases.push(json!({}));
        cases.push(json!({"exchanges": []}));
        let mut no_c = valid();
        no_c["exchanges"].as_object_mut().unwrap().remove("C");
        cases.push(no_c);
        let mut empty_b = valid();
        empty_b["exchanges"]["B"] = json!([]);
        cases.push(empty_b);
        let mut other = valid();
        other["exchanges"]["D"] = json!([{"item": "x", "pointer": "/x"}]);
        cases.push(other);
        let mut not_a_list = valid();
        not_a_list["exchanges"]["A"] = json!({});
        cases.push(not_a_list);
        for (key, bad) in [
            ("item", json!("")),
            ("item", json!("  ")),
            ("item", json!(3)),
            ("pointer", json!("")),
            ("pointer", json!("task_id")),
            ("pointer", json!(null)),
        ] {
            let mut case = valid();
            case["exchanges"]["A"][0][key] = bad;
            cases.push(case);
        }
        let mut missing_pointer = valid();
        missing_pointer["exchanges"]["A"][0]
            .as_object_mut()
            .unwrap()
            .remove("pointer");
        cases.push(missing_pointer);
        for case in cases {
            assert!(parse(&case).is_err(), "{case}");
        }
    }
}
