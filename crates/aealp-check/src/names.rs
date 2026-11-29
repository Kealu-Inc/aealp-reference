//! The names under which the validator refuses an item.
//!
//! An item of a record is named by the label of the list that holds its pointer. Two lists are
//! embedded at build time: `checks/site-items.json`, the items that the site states, and
//! `checks/chosen-items.json`, the fields that this repository chose and the site does not state.
//! Both have the shape
//!
//! ```json
//! {"exchanges": {"A": [{"item": "A2 task ID", "pointer": "/task_id"}], "B": [], "C": [], "ACK": []}}
//! ```
//!
//! The file of the site has the keys `A`, `B` and `C` and no `ACK`: the site states no item for the
//! acknowledgement, and its list is read as empty.
//!
//! A pointer writes `0` for the index of a list entry. A pointer that an exchange names in both
//! lists is an error: an item has one name.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::Value;

use crate::Exchange;

const SITE_ITEMS: &str = include_str!("../../../checks/site-items.json");
const CHOSEN_ITEMS: &str = include_str!("../../../checks/chosen-items.json");

/// What the validator prints for a pointer that no list names, and for the whole record.
const RECORD: &str = "(record)";

/// The name of each item, by exchange and pointer.
#[derive(Debug)]
pub struct Names {
    by_exchange: [BTreeMap<String, String>; 4],
}

impl Names {
    /// Reads the two lists from their JSON text. The error is the reason, ready for `error:`.
    ///
    /// # Errors
    ///
    /// Returns the reason, which starts with the name of the file (`checks/site-items.json` or
    /// `checks/chosen-items.json`), for the first list, the site list before the chosen one, that
    /// has one of these faults: the text is not valid JSON; `exchanges` is absent or is not an
    /// object; an exchange is named by a key other than `A`, `B`, `C` or `ACK`; the value of an
    /// exchange is not a list; an entry has no `item` or no `pointer` that is a string with a
    /// character other than white space; a pointer does not start with `/`; or a pointer is named
    /// twice for one exchange, in one list or in both.
    pub fn from_sources(site: &str, chosen: &str) -> Result<Names, String> {
        let mut names = Names {
            by_exchange: [
                BTreeMap::new(),
                BTreeMap::new(),
                BTreeMap::new(),
                BTreeMap::new(),
            ],
        };
        for (file, text) in [
            ("checks/site-items.json", site),
            ("checks/chosen-items.json", chosen),
        ] {
            let doc: Value =
                serde_json::from_str(text).map_err(|e| format!("{file} is not valid JSON: {e}"))?;
            names.add(&doc).map_err(|why| format!("{file}: {why}"))?;
        }
        Ok(names)
    }

    /// The names embedded from `checks/site-items.json` and `checks/chosen-items.json`.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Names::from_sources`] for the embedded lists, which is the same on
    /// every call: the lists are read once. It is returned only by a build whose embedded lists are
    /// not valid.
    pub fn embedded() -> Result<&'static Names, String> {
        static EMBEDDED: OnceLock<Result<Names, String>> = OnceLock::new();
        EMBEDDED
            .get_or_init(|| Names::from_sources(SITE_ITEMS, CHOSEN_ITEMS))
            .as_ref()
            .map_err(Clone::clone)
    }

    fn add(&mut self, doc: &Value) -> Result<(), String> {
        let exchanges = doc
            .get("exchanges")
            .and_then(Value::as_object)
            .ok_or("exchanges must be an object")?;
        for (letter, list) in exchanges {
            let exchange = Exchange::ALL
                .into_iter()
                .find(|exchange| exchange.letter() == letter)
                .ok_or_else(|| format!("exchanges names {letter:?}, not A, B, C or ACK"))?;
            let list = list
                .as_array()
                .ok_or_else(|| format!("exchange {letter} must be a list"))?;
            for (index, entry) in list.iter().enumerate() {
                let text = |key: &str| {
                    entry
                        .get(key)
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| {
                            format!(
                                "entry {index} of exchange {letter}: {key} must be a non-empty string"
                            )
                        })
                };
                let (item, pointer) = (text("item")?, text("pointer")?);
                if !pointer.starts_with('/') {
                    return Err(format!(
                        "entry {index} of exchange {letter}: pointer must start with /"
                    ));
                }
                if exchange
                    .pick_mut(&mut self.by_exchange)
                    .insert(pointer.to_owned(), item.to_owned())
                    .is_some()
                {
                    return Err(format!(
                        "exchange {letter} names {pointer} more than once, in this list or in the other"
                    ));
                }
            }
        }
        Ok(())
    }

    /// The name of the item at `pointer` in a record of `exchange`, or `None`. A list index in the
    /// pointer is read as `0`.
    pub fn lookup(&self, exchange: Exchange, pointer: &str) -> Option<&str> {
        exchange
            .pick(&self.by_exchange)
            .get(&generic(pointer))
            .map(String::as_str)
    }

    /// The name that the validator prints for the item at `pointer`: its name in the lists, else
    /// the pointer itself. The whole record, whose pointer is empty, is `(record)`.
    pub fn item(&self, exchange: Exchange, pointer: &str) -> String {
        if pointer.is_empty() {
            return RECORD.to_owned();
        }
        self.lookup(exchange, pointer)
            .map_or_else(|| pointer.to_owned(), str::to_owned)
    }
}

/// `pointer` with the index of each list entry written as `0`.
fn generic(pointer: &str) -> String {
    pointer
        .split('/')
        .map(|token| {
            if !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit()) {
                "0"
            } else {
                token
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::{generic, Names};
    use crate::Exchange;

    const SITE: &str = r#"{"exchanges": {"A": [{"item": "A2 task ID", "pointer": "/task_id"}],
        "B": [{"item": "B6 method", "pointer": "/method"}],
        "C": [{"item": "A2 task ID", "pointer": "/task_id"}]}}"#;
    const CHOSEN: &str = r#"{"exchanges": {"A": [{"item": "A4 may change", "pointer": "/delegated_scope/may_change"},
        {"item": "A6 entry", "pointer": "/requirements/0"}]}}"#;

    #[test]
    fn list_indices_are_read_as_zero() {
        assert_eq!(generic("/requirements/12/text"), "/requirements/0/text");
        assert_eq!(generic("/a/b"), "/a/b");
        assert_eq!(generic("/a/1b/0"), "/a/1b/0");
        assert_eq!(generic(""), "");
    }

    #[test]
    fn an_item_is_named_by_either_list_and_by_the_exchange() {
        let names = Names::from_sources(SITE, CHOSEN).unwrap();
        assert_eq!(names.item(Exchange::A, "/task_id"), "A2 task ID");
        assert_eq!(
            names.item(Exchange::A, "/delegated_scope/may_change"),
            "A4 may change"
        );
        assert_eq!(names.item(Exchange::A, "/requirements/3"), "A6 entry");
        // Exchange B has no chosen items here, and exchange A has no /method.
        assert_eq!(
            names.item(Exchange::B, "/delegated_scope/may_change"),
            "/delegated_scope/may_change"
        );
        assert_eq!(names.item(Exchange::A, "/method"), "/method");
        assert_eq!(names.item(Exchange::B, "/method"), "B6 method");
    }

    #[test]
    fn what_no_list_names_is_the_pointer_and_the_whole_record_is_the_record() {
        let names = Names::from_sources(SITE, CHOSEN).unwrap();
        assert_eq!(names.item(Exchange::C, "/nowhere/0"), "/nowhere/0");
        assert_eq!(names.item(Exchange::C, ""), "(record)");
        assert_eq!(names.lookup(Exchange::C, "/nowhere"), None);
    }

    /// The message of the error for the chosen list `chosen` beside the site list `SITE`.
    fn error_of(chosen: &str) -> String {
        Names::from_sources(SITE, chosen).unwrap_err()
    }

    #[test]
    fn a_list_that_is_not_valid_is_an_error_that_says_which_and_why() {
        let file = "checks/chosen-items.json";
        let bad = [
            ("{}", "exchanges must be an object"),
            (
                r#"{"exchanges": {"D": []}}"#,
                r#"exchanges names "D", not A, B, C or ACK"#,
            ),
            (
                r#"{"exchanges": {"a": []}}"#,
                r#"exchanges names "a", not A, B, C or ACK"#,
            ),
            (r#"{"exchanges": {"A": {}}}"#, "exchange A must be a list"),
            (
                r#"{"exchanges": {"A": [{"item": " ", "pointer": "/x"}]}}"#,
                "entry 0 of exchange A: item must be a non-empty string",
            ),
            (
                r#"{"exchanges": {"A": [{"item": "x"}]}}"#,
                "entry 0 of exchange A: pointer must be a non-empty string",
            ),
            (
                r#"{"exchanges": {"A": [{"item": "x", "pointer": "x"}]}}"#,
                "entry 0 of exchange A: pointer must start with /",
            ),
            // A pointer twice in one list, and a pointer in both lists.
            (
                r#"{"exchanges": {"A": [{"item": "x", "pointer": "/x"}, {"item": "y", "pointer": "/x"}]}}"#,
                "exchange A names /x more than once, in this list or in the other",
            ),
            (
                r#"{"exchanges": {"A": [{"item": "x", "pointer": "/task_id"}]}}"#,
                "exchange A names /task_id more than once, in this list or in the other",
            ),
        ];
        for (chosen, why) in bad {
            assert_eq!(error_of(chosen), format!("{file}: {why}"), "{chosen}");
        }
        // Text that is not JSON: the reason is the parser's, after the name of the file.
        let message = error_of("not json");
        assert!(
            message.starts_with("checks/chosen-items.json is not valid JSON: "),
            "{message}"
        );
        // The site list is read first, and its errors name it.
        assert_eq!(
            Names::from_sources("{}", CHOSEN).unwrap_err(),
            "checks/site-items.json: exchanges must be an object"
        );
    }

    #[test]
    fn the_acknowledgement_has_a_list_of_its_own() {
        let chosen =
            r#"{"exchanges": {"ACK": [{"item": "ACK1 record ID", "pointer": "/record_id"}]}}"#;
        let names = Names::from_sources(SITE, chosen).unwrap();
        assert_eq!(names.item(Exchange::Ack, "/record_id"), "ACK1 record ID");
        // The lists of the exchanges A, B and C do not name the pointers of the acknowledgement,
        // and the acknowledgement has none of theirs.
        assert_eq!(names.item(Exchange::A, "/record_id"), "/record_id");
        assert_eq!(names.item(Exchange::Ack, "/task_id"), "/task_id");
        // Only the letters ACK name it: not a lower-case spelling, and not a longer one.
        for letter in ["ack", "ACKS", "Ack"] {
            let chosen = format!(r#"{{"exchanges": {{"{letter}": []}}}}"#);
            assert_eq!(
                Names::from_sources(SITE, &chosen).unwrap_err(),
                format!(
                    "checks/chosen-items.json: exchanges names \"{letter}\", not A, B, C or ACK"
                )
            );
        }
    }

    #[test]
    fn the_embedded_lists_are_valid() {
        let names = Names::embedded().unwrap();
        assert_eq!(names.item(Exchange::A, "/task_id"), "A2 task ID");
    }
}
