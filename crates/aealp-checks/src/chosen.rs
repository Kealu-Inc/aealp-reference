//! The fields that this repository chose and that its schemas require, read from
//! `checks/chosen-items.json`.
//!
//! The file lists every field that the site does not state, for the names that the validator
//! prints. An entry of a field that a schema requires carries a flag beside its item and its
//! pointer:
//!
//! ```json
//! {
//!   "note": "text, not read",
//!   "exchanges": {
//!     "A": [
//!       {"item": "A4 delegated scope: description", "pointer": "/delegated_scope/description"},
//!       {"item": "A4 delegated scope: what the recipient may change", "pointer": "/delegated_scope/may_change", "required": true}
//!     ],
//!     "B": [{"item": "B5 status for each requirement: basis", "pointer": "/requirement_statuses/0/basis", "required": "detailed"}],
//!     "C": [{"item": "C derivation: a handoff is derived or delegated work", "pointer": "/derivation", "required": true}]
//!   }
//! }
//! ```
//!
//! `"required": true` says that the schema of the exchange requires the field at every level, and
//! `"required": "detailed"` that the schema of a report at the detailed level requires it and the
//! lighter level leaves it optional. An entry without the flag is a field that the schemas do not
//! require, or one that this list does not demand. D2 and D4 read the flag, as they read the list
//! of [`crate::site`]: the schema of an exchange can stop requiring a chosen field and lose that
//! field's refused examples with it, and nothing else says that the field is missing. The validator
//! and the second program read the item and the pointer of each entry and ignore the flag.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use aealp_check::Level;
use serde_json::Value;

use crate::site::{parse_lists, SiteItem};

/// The path of the file under the repository root.
pub const FILE: &str = "checks/chosen-items.json";

/// The levels at which the schema of an exchange requires a chosen field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredAt {
    /// Every level of the exchange: the flag is `true`.
    Every,
    /// The detailed level of a report only: the flag is `"detailed"`.
    Detailed,
}

impl RequiredAt {
    /// Whether the schema at `level` requires the field.
    pub fn holds_at(self, level: Level) -> bool {
        match self {
            RequiredAt::Every => true,
            RequiredAt::Detailed => level == Level::Detailed,
        }
    }
}

/// One chosen field that a schema requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenItem {
    /// The label of the item, for reports.
    pub item: String,
    /// The JSON pointer of the field.
    pub pointer: String,
    /// The levels at which the schema requires it.
    pub at: RequiredAt,
}

/// The chosen fields that a schema requires, by the letter of the exchange. A field that carries
/// no flag is not in it.
pub type ChosenItems = BTreeMap<char, Vec<ChosenItem>>;

/// Reads the list from `root`. An error is the reason, ready for an `unmeasured:` line.
pub fn read(root: &Path) -> Result<ChosenItems, String> {
    let text =
        fs::read_to_string(root.join(FILE)).map_err(|e| format!("cannot read {FILE}: {e}"))?;
    let doc: Value =
        serde_json::from_str(&text).map_err(|e| format!("{FILE} is not valid JSON: {e}"))?;
    parse(&doc).map_err(|why| format!("{FILE} is not a valid list of chosen items: {why}"))
}

/// Checks the shape of a parsed list and returns the fields that carry a flag.
pub fn parse(doc: &Value) -> Result<ChosenItems, String> {
    let lists = parse_lists(doc, |entry| match entry.get("required") {
        None => Ok(None),
        Some(Value::Bool(true)) => Ok(Some(RequiredAt::Every)),
        Some(Value::String(level)) if level == "detailed" => Ok(Some(RequiredAt::Detailed)),
        Some(_) => Err("required must be true or \"detailed\"".to_owned()),
    })?;
    Ok(lists
        .into_iter()
        .map(|(letter, list)| {
            let required = list
                .into_iter()
                .filter_map(|(SiteItem { item, pointer }, at)| {
                    at.map(|at| ChosenItem { item, pointer, at })
                })
                .collect();
            (letter, required)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{parse, RequiredAt};
    use aealp_check::Level;
    use serde_json::{json, Value};

    fn valid() -> Value {
        json!({
            "note": "not read",
            "exchanges": {
                "A": [
                    {"item": "A4 may change", "pointer": "/delegated_scope/may_change", "required": true},
                    {"item": "A4 description", "pointer": "/delegated_scope/description"}
                ],
                "B": [{"item": "B5 basis", "pointer": "/requirement_statuses/0/basis", "required": "detailed"}],
                "C": [{"item": "C origin", "pointer": "/requirements/0/origin"}]
            }
        })
    }

    #[test]
    fn the_fields_that_carry_a_flag_are_read_and_the_others_are_not() {
        let items = parse(&valid()).unwrap();
        assert_eq!(items[&'A'].len(), 1);
        assert_eq!(items[&'A'][0].pointer, "/delegated_scope/may_change");
        assert_eq!(items[&'A'][0].at, RequiredAt::Every);
        assert_eq!(items[&'B'][0].at, RequiredAt::Detailed);
        assert!(items[&'C'].is_empty());
    }

    #[test]
    fn a_flag_holds_at_the_levels_that_it_names() {
        assert!(RequiredAt::Every.holds_at(Level::Detailed));
        assert!(RequiredAt::Every.holds_at(Level::Light));
        assert!(RequiredAt::Detailed.holds_at(Level::Detailed));
        assert!(!RequiredAt::Detailed.holds_at(Level::Light));
    }

    #[test]
    fn a_list_that_is_not_valid_is_refused() {
        for flag in [
            json!(false),
            json!("light"),
            json!("true"),
            json!("dummy"),
            json!("Detailed"),
            json!("detailed "),
            json!(1),
            json!(null),
        ] {
            let mut case = valid();
            case["exchanges"]["A"][0]["required"] = flag.clone();
            assert_eq!(
                parse(&case).unwrap_err(),
                "entry 0 of exchange A: required must be true or \"detailed\"",
                "{flag}"
            );
        }
        // The shape of the site list holds here too.
        let mut no_c = valid();
        no_c["exchanges"].as_object_mut().unwrap().remove("C");
        assert!(parse(&no_c).is_err());
        let mut no_pointer = valid();
        no_pointer["exchanges"]["A"][0]["pointer"] = json!("task_id");
        assert!(parse(&no_pointer).is_err());
    }
}
