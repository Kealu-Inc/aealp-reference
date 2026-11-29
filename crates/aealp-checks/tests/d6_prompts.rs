//! The three delegation prompts of D6, `trials/prompts/`: each describes a delegation in plain words
//! and asks for the task record of exchange A in the file `task.json`. A prompt that named a field or
//! an item of the records would tell an agent without the skill what the skill tells it, and the trial
//! would not measure the skill. A name is held by a prompt when its words stand in the prompt one after
//! the other, in any case and whatever stands between them: `may_change` is held by "may change" and
//! by "May-Change", `task_id` by "the task ID", and `policy` by "the policy version".
//!
//! The names are read from the files that the validator is built from: every property name of the
//! four schemas, and every item name and pointer of the two lists that the validator embeds.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde_json::Value;

mod common;
use common::{read_json, repo};

fn prompts_dir() -> PathBuf {
    repo().join("trials/prompts")
}

/// The prompts: file name and text, in the order of the file names.
fn prompts() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = fs::read_dir(prompts_dir())
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            let text = fs::read_to_string(entry.path()).unwrap();
            (name, text)
        })
        .collect();
    found.sort();
    found
}

/// The words of `text`: its runs of letters and digits, in lower case.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Every property name that a schema holds at any depth.
fn property_names(schema: &Value, out: &mut Vec<String>) {
    match schema {
        Value::Object(map) => {
            if let Some(Value::Object(properties)) = map.get("properties") {
                out.extend(properties.keys().cloned());
            }
            for value in map.values() {
                property_names(value, out);
            }
        }
        Value::Array(list) => {
            for value in list {
                property_names(value, out);
            }
        }
        _ => {}
    }
}

/// The names of the fields, as the schemas and the pointers of the two lists write them.
fn field_names() -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(repo().join("schemas")).unwrap() {
        let path = entry.unwrap().path();
        property_names(&read_json(&path), &mut names);
    }
    for (_, pointer) in listed_items() {
        names.extend(
            pointer
                .split('/')
                .filter(|token| !token.is_empty() && !token.bytes().all(|b| b.is_ascii_digit()))
                .map(str::to_owned),
        );
    }
    names.sort();
    names.dedup();
    names
}

/// The item and the pointer of every entry of `checks/site-items.json` and
/// `checks/chosen-items.json`, the two lists that the validator embeds.
fn listed_items() -> Vec<(String, String)> {
    let mut items = Vec::new();
    for file in ["site-items.json", "chosen-items.json"] {
        let doc = read_json(&repo().join("checks").join(file));
        for (_, list) in doc["exchanges"].as_object().unwrap() {
            for entry in list.as_array().unwrap() {
                items.push((
                    entry["item"].as_str().unwrap().to_owned(),
                    entry["pointer"].as_str().unwrap().to_owned(),
                ));
            }
        }
    }
    items
}

/// The names of the items, as the validator prints them (`A2 task ID`) and without the label that
/// stands before the words (`task ID`).
fn item_names() -> Vec<String> {
    let mut names = Vec::new();
    for (item, _) in listed_items() {
        let mut after_label = item.splitn(2, ' ');
        let label = after_label.next().unwrap();
        let rest = after_label.next().unwrap_or("");
        let is_label = label
            .strip_prefix(['A', 'B', 'C'])
            .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_digit()));
        names.push(item.clone());
        if is_label && !rest.is_empty() {
            names.push(rest.to_owned());
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Whether the words of `name` stand in `text` one after the other.
fn holds(text: &str, name: &str) -> bool {
    let text = words(text);
    let name = words(name);
    !name.is_empty() && text.windows(name.len()).any(|window| window == name)
}

/// Every field name and item name, read once.
fn all_names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| field_names().into_iter().chain(item_names()).collect())
}

/// The names that `text` holds.
fn names_held(text: &str) -> Vec<String> {
    all_names()
        .iter()
        .filter(|name| holds(text, name))
        .cloned()
        .collect()
}

#[test]
fn there_are_three_prompts_and_each_asks_for_the_task_record_of_exchange_a_in_task_json() {
    let prompts = prompts();
    let names: Vec<&str> = prompts.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    for (name, text) in &prompts {
        assert!(
            name.chars().next().is_some_and(|c| c.is_ascii_digit()),
            "{name} is not numbered"
        );
        assert!(text.ends_with('\n'), "{name}");
        assert_eq!(text.trim_end().lines().count(), 1, "{name}: one paragraph");
        assert!(!text.starts_with('-'), "{name}: it would read as an option");
        assert!(
            text.trim_end().ends_with(
                "Write the AEALP 0.1 task record (exchange A) for this delegation to the file task.json in the current directory."
            ),
            "{name}"
        );
    }
    let texts: Vec<&String> = prompts.iter().map(|(_, text)| text).collect();
    assert!(texts[0] != texts[1] && texts[1] != texts[2] && texts[0] != texts[2]);
}

#[test]
fn a_prompt_names_neither_a_field_nor_an_item_of_the_records() {
    for (name, text) in prompts() {
        let held = names_held(&text);
        assert!(held.is_empty(), "{name} holds {held:?}");
    }
}

#[test]
fn a_prompt_does_not_mention_the_checker() {
    for (name, text) in prompts() {
        let lower = text.to_lowercase();
        for word in ["check", "validat", "schema"] {
            assert!(!lower.contains(word), "{name} holds {word:?}");
        }
    }
}

#[test]
fn the_lists_of_names_are_read_and_are_not_empty() {
    let fields = field_names();
    let items = item_names();
    // 53 property names of the schemas, and the tokens of the pointers add none that is new.
    assert!(fields.len() >= 53, "{} field names", fields.len());
    for name in [
        "task_id",
        "may_change",
        "policy",
        "requirements",
        "party_id",
        "assigned_by",
    ] {
        assert!(fields.iter().any(|f| f == name), "no field {name}");
    }
    assert!(items.len() >= 150, "{} item names", items.len());
    for name in [
        "A2 task ID",
        "task ID",
        "A6 individually identified requirements",
    ] {
        assert!(items.iter().any(|i| i == name), "no item {name}");
    }
}

#[test]
fn a_prompt_with_any_one_name_planted_in_it_is_found_to_hold_it() {
    let (_, text) = prompts().remove(0);
    assert!(names_held(&text).is_empty());
    for name in field_names() {
        // As the schema writes it, as words and in capitals.
        for planted in [
            name.clone(),
            name.replace('_', " "),
            name.replace('_', "-").to_uppercase(),
        ] {
            let found = names_held(&format!("{text} Use {planted} here."));
            assert!(
                found.contains(&name),
                "{planted:?} planted, found {found:?}"
            );
        }
    }
    for name in item_names() {
        let found = names_held(&format!("{text} Give the {name}."));
        assert!(found.contains(&name), "{name:?} planted, found {found:?}");
    }
}

#[test]
fn the_names_are_held_as_words_and_not_as_letters_of_other_words() {
    for plain in [
        "The context is textual and the polices are not policies.",
        "The recipients and the scopes of a requirement are plural words.",
        "taskid and may changes and task-ids",
    ] {
        assert_eq!(names_held(plain), Vec::<String>::new(), "{plain}");
    }
    assert!(names_held("the task ID").contains(&"task_id".to_owned()));
    assert!(names_held("it may change nothing").contains(&"may_change".to_owned()));
    assert!(names_held("the policy version").contains(&"policy".to_owned()));
}
