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
//!     "B": [{"item": "B5 status for each requirement: basis", "pointer": "/requirement_statuses/0/basis", "required": true}],
//!     "C": [{"item": "C derivation: a handoff is derived or delegated work", "pointer": "/derivation", "required": true}],
//!     "ACK": [{"item": "ACK1 record ID", "pointer": "/record_id", "required": true}]
//!   }
//! }
//! ```
//!
//! `"required": true` says that the schema of the exchange requires the field. An entry without
//! the flag is a field that the schemas do not require, or one that this list does not demand. D2
//! reads the flag, as it reads the list of [`crate::site`]: the schema of an exchange can stop
//! requiring a chosen field and lose that field's refused examples with it, and nothing else says
//! that the field is missing. The validator and the second program read the item and the pointer
//! of each entry and ignore the flag.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::site::{parse_lists, SiteItem};

/// The path of the file under the repository root.
pub const FILE: &str = "checks/chosen-items.json";

/// One chosen field that a schema requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenItem {
    /// The label of the item, for reports.
    pub item: String,
    /// The JSON pointer of the field.
    pub pointer: String,
}

/// The chosen fields that a schema requires, by the letter of the exchange (`A`, `B`, `C` or
/// `ACK`). A field that carries no flag is not in it.
pub type ChosenItems = BTreeMap<&'static str, Vec<ChosenItem>>;

/// Reads the list from `root`. An error is the reason, ready for an `unmeasured:` line.
///
/// # Errors
///
/// Returns the reason, which starts with `cannot read` and the name of the file when the file cannot
/// be read, and with the name of the file when its text is not valid JSON or is not a valid list as
/// [`parse`] describes.
pub fn read(root: &Path) -> Result<ChosenItems, String> {
    let text =
        fs::read_to_string(root.join(FILE)).map_err(|e| format!("cannot read {FILE}: {e}"))?;
    let doc: Value =
        serde_json::from_str(&text).map_err(|e| format!("{FILE} is not valid JSON: {e}"))?;
    parse(&doc).map_err(|why| format!("{FILE} is not a valid list of chosen items: {why}"))
}

/// Checks the shape of a parsed list and returns the fields that carry a flag.
///
/// # Errors
///
/// Returns the reason that the list is not valid: `exchanges` is absent or is not an object; an
/// exchange is named by a key other than `A`, `B`, `C` or `ACK`; the value of an exchange is not a
/// list; an entry has no `item` or no `pointer` that is a string with a character other than white
/// space; a pointer does not start with `/`; or `A`, `B` or `C` has no entry; or the `required`
/// flag of an entry is present and is not `true`.
pub fn parse(doc: &Value) -> Result<ChosenItems, String> {
    let lists = parse_lists(doc, |entry| match entry.get("required") {
        None => Ok(false),
        Some(Value::Bool(true)) => Ok(true),
        Some(_) => Err("required must be true".to_owned()),
    })?;
    Ok(lists
        .into_iter()
        .map(|(letter, list)| {
            let required = list
                .into_iter()
                .filter_map(|(SiteItem { item, pointer }, required)| {
                    required.then_some(ChosenItem { item, pointer })
                })
                .collect();
            (letter, required)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::parse;
    use serde_json::{json, Value};

    fn valid() -> Value {
        json!({
            "note": "not read",
            "exchanges": {
                "A": [
                    {"item": "A4 may change", "pointer": "/delegated_scope/may_change", "required": true},
                    {"item": "A4 description", "pointer": "/delegated_scope/description"}
                ],
                "B": [{"item": "B5 basis", "pointer": "/requirement_statuses/0/basis", "required": true}],
                "C": [{"item": "C origin", "pointer": "/requirements/0/origin"}]
            }
        })
    }

    #[test]
    fn the_fields_that_carry_a_flag_are_read_and_the_others_are_not() {
        let items = parse(&valid()).unwrap();
        assert_eq!(items["A"].len(), 1);
        assert_eq!(items["A"][0].pointer, "/delegated_scope/may_change");
        assert_eq!(items["B"].len(), 1);
        assert_eq!(items["B"][0].pointer, "/requirement_statuses/0/basis");
        assert!(items["C"].is_empty());
    }

    #[test]
    fn the_fields_of_the_acknowledgement_that_carry_a_flag_are_read_under_ack() {
        let mut doc = valid();
        doc["exchanges"]["ACK"] = json!([
            {"item": "ACK1 record ID", "pointer": "/record_id", "required": true},
            {"item": "ACK protocol version", "pointer": "/protocol_version"}
        ]);
        let items = parse(&doc).unwrap();
        assert_eq!(items["ACK"].len(), 1);
        assert_eq!(items["ACK"][0].item, "ACK1 record ID");
        assert_eq!(items["ACK"][0].pointer, "/record_id");
        // The list of the acknowledgement is held to the same shape as the others.
        doc["exchanges"]["ACK"][0]["required"] = json!(false);
        assert_eq!(
            parse(&doc).unwrap_err(),
            "entry 0 of exchange ACK: required must be true"
        );
    }

    #[test]
    fn a_list_that_is_not_valid_is_refused() {
        for flag in [
            json!(false),
            json!("detailed"),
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
                "entry 0 of exchange A: required must be true",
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
