//! The names that the validator prints for the items of a record.
//!
//! The names come from the two lists in `checks/`: one for the items that the site states and one for the fields
//! that this repository chose. Each list gives the name of a field by its JSON pointer, with `0` for the index of
//! every list entry.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

use crate::exchange::{Exchange, NAME_SOURCES};
use crate::violation::Path;

/// The name that stands for the record as a whole.
const RECORD_NAME: &str = "(record)";

/// The letter of the acknowledgement, the one exchange for which a list may leave out its entry.
const ACKNOWLEDGEMENT: &str = "ACK";

#[derive(Debug)]
pub struct NamesError(String);

impl fmt::Display for NamesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The name of each field of one exchange, by normalized pointer.
#[derive(Debug)]
pub struct Names {
    by_pointer: BTreeMap<String, String>,
}

impl Names {
    pub fn load(exchange: Exchange) -> Result<Names, NamesError> {
        Names::from_documents(exchange.letter(), &NAME_SOURCES)
    }

    /// Reads the entries of one exchange from each document. When two documents name one pointer, the earlier
    /// document keeps it, so that a field of the site is never renamed by a field that this repository chose.
    pub fn from_documents(letter: &str, documents: &[&str]) -> Result<Names, NamesError> {
        let mut by_pointer = BTreeMap::new();
        for (index, document) in documents.iter().enumerate() {
            let parsed: Value = serde_json::from_str(document).map_err(|problem| {
                NamesError(format!("name list {index} is not JSON: {problem}"))
            })?;
            let list = parsed
                .get("exchanges")
                .and_then(|exchanges| exchanges.get(letter));
            // The site states no item for the acknowledgement, so a list that has none for it is read as empty.
            let entries: &[Value] = match list {
                None if letter == ACKNOWLEDGEMENT => &[],
                other => other.and_then(Value::as_array).ok_or_else(|| {
                    NamesError(format!(
                        "name list {index} has no list for exchange {letter}"
                    ))
                })?,
            };
            for entry in entries {
                let (item, pointer) = read_entry(entry).ok_or_else(|| {
                    NamesError(format!(
                        "name list {index} has an entry without an item and a pointer"
                    ))
                })?;
                by_pointer.entry(pointer).or_insert(item);
            }
        }
        Ok(Names { by_pointer })
    }

    /// The name of the item at a path. A field that no list names is printed as its pointer, so that a refusal
    /// still says where the fault is.
    pub fn item(&self, path: &Path) -> String {
        if path.is_root() {
            return RECORD_NAME.to_string();
        }
        match self.by_pointer.get(&path.normalized_pointer()) {
            Some(item) => item.clone(),
            None => path.pointer(),
        }
    }

    #[cfg(test)]
    pub fn pointers(&self) -> impl Iterator<Item = &String> {
        self.by_pointer.keys()
    }
}

fn read_entry(entry: &Value) -> Option<(String, String)> {
    let item = entry.get("item")?.as_str()?;
    let pointer = entry.get("pointer")?.as_str()?;
    Some((item.to_string(), pointer.to_string()))
}

#[cfg(test)]
mod tests;
