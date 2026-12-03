//! Which value-level constraint of the schemas each case of the corpus pins.
//!
//! D2 tests that an item is present and not empty. A constraint on a value that is present, such
//! as its type, an enumeration, a constant, a pattern, a minimum length or a format, is tested by
//! a record that holds a wrong value. This module measures which of those constraints a case of
//! the corpus tests, by mutation: a class is one change to the schemas, and a case pins the class
//! when the lines that the validator prints for the case differ between the schemas and the
//! mutant, which is what D3 compares.
//!
//! The classes are:
//!
//! - the deletion of one keyword of `KEYWORDS` from a schema, written
//!   `<schema>:<pointer of the keyword in the schema file>`, for example
//!   `A:/$defs/identifier/pattern`. A `$ref` is such a keyword: with it deleted, a field is no
//!   longer held to the definition that it names, and each field that names `$defs/identifier` or
//!   `$defs/text` has a class of its own, apart from the classes of the keywords of the
//!   definition;
//! - the removal of one value from an `enum` that has more than one, written
//!   `<schema>:<pointer of the enum> without <value>`.
//!
//! `<schema>` is `A`, `B`, `C` or `ACK`, the schema file that is changed ([`Schema`]). A mutant of A
//! changes the records of C too, as the schema of C takes in the schema of A. The schema of the
//! acknowledgement stands alone.
//!
//! The cases are `examples/<exchange>/accepted/*.json`, `refused/*.json` and `changed/*.json`. The
//! list that the tests read, `checks/constraint-pins.json`, names for each class cases that pin it,
//! or says that no case does and why. D3 reads the cases of exchanges A and C, D4 those of
//! exchange B, and D5 those of the acknowledgement as well as all the others.
//!
//! A class survives D2 when D2 would not fail with the mutant in place: every accepted example is
//! still accepted, and every refused example is still refused, for the item that its expect file
//! names and no other.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use aealp_check::{Checker, Exchange, Names};
use serde_json::Value;

use crate::pointer::{escape, unescape, within};
use crate::show_path;

/// The keywords whose deletion is a class.
const KEYWORDS: [&str; 8] = [
    "$ref",
    "type",
    "enum",
    "const",
    "pattern",
    "minLength",
    "minItems",
    "format",
];

/// The path of the list under the repository root.
pub const FILE: &str = "checks/constraint-pins.json";

/// A directory of cases of an exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Accepted,
    Refused,
    Changed,
}

impl Dir {
    /// The directories that every exchange has.
    const OF_AN_EXCHANGE: [Dir; 3] = [Dir::Accepted, Dir::Refused, Dir::Changed];

    /// The path of the directory below `examples/<exchange>/`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Dir::Accepted => "accepted",
            Dir::Refused => "refused",
            Dir::Changed => "changed",
        }
    }
}

/// A schema file that a class changes: one for each exchange, and one for the acknowledgement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schema {
    A,
    B,
    C,
    Ack,
}

impl Schema {
    /// The schemas in the order of their classes.
    const ALL: [Schema; 4] = [Schema::A, Schema::B, Schema::C, Schema::Ack];

    /// What a class id begins with: `A`, `B`, `C` or `ACK`.
    #[must_use]
    pub fn letter(self) -> &'static str {
        match self {
            Schema::A => "A",
            Schema::B => "B",
            Schema::C => "C",
            Schema::Ack => "ACK",
        }
    }

    /// The exchange whose records the schema judges.
    fn exchange(self) -> Exchange {
        match self {
            Schema::A => Exchange::A,
            Schema::B => Exchange::B,
            Schema::C => Exchange::C,
            Schema::Ack => Exchange::Ack,
        }
    }

    fn file(self) -> &'static str {
        self.exchange().schema_file()
    }
}

/// What a class changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mutation {
    /// The keyword is deleted.
    Delete,
    /// One value is removed from an `enum`.
    DropEnumValue(Value),
}

/// One change to the schemas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    /// `<schema>:<pointer>`, with ` without <value>` for an enumeration value.
    pub id: String,
    /// The schema file that the class changes.
    pub schema: Schema,
    /// The JSON pointer of the keyword in that file.
    pub pointer: String,
    pub mutation: Mutation,
}

/// A record of the corpus.
#[derive(Debug, Clone)]
pub struct Case {
    /// The path under the repository root, as D3 and D4 print it.
    pub path: String,
    pub exchange: Exchange,
    /// The directory of the case.
    pub dir: Dir,
    pub record: Value,
    /// For a refused case, the pointer that its expect file names.
    pub expect_pointer: Option<String>,
}

/// A class and the cases that pin it.
#[derive(Debug, Clone)]
pub struct Row {
    pub class: Class,
    /// Every case whose printed lines differ under the mutant, accepted, refused and changed ones,
    /// of every exchange, in the order of the paths.
    pub pinned_by: Vec<String>,
    /// Whether D2 would still pass with the mutant in place.
    pub survives_d2: bool,
}

impl Row {
    /// The cases of exchanges A and C that pin the class: the ones that D3 reads.
    pub fn pinned_by_d3(&self) -> Vec<&str> {
        self.pinned_by
            .iter()
            .filter(|path| {
                path.starts_with("examples/exchange-a/") || path.starts_with("examples/exchange-c/")
            })
            .map(String::as_str)
            .collect()
    }

    /// The cases of exchange B that pin the class: the ones that D4 reads.
    pub fn pinned_by_d4(&self) -> Vec<&str> {
        self.pinned_by
            .iter()
            .filter(|path| path.starts_with("examples/exchange-b/"))
            .map(String::as_str)
            .collect()
    }

    /// The cases that pin the class and that a check compares: those of D3, those of D4 and those
    /// of the acknowledgement, which D5 compares.
    fn pinned_by_cases(&self) -> Vec<&str> {
        self.pinned_by.iter().map(String::as_str).collect()
    }
}

/// What `checks/constraint-pins.json` says of one class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    /// Whether D2 would still pass with the mutant in place.
    pub survives_d2: bool,
    /// The cases that pin the class, or `None`.
    pub pinned_by: Option<Vec<String>>,
    /// Why no case pins the class, or `None`.
    pub unpinned: Option<String>,
}

/// The pointers of the keywords of [`KEYWORDS`] in a schema, in the order of the keys of each object.
fn keyword_sites(node: &Value, pointer: &str, out: &mut Vec<String>) {
    match node {
        Value::Object(map) => {
            for (key, value) in map {
                let at = format!("{pointer}/{}", escape(key));
                if KEYWORDS.contains(&key.as_str()) {
                    out.push(at.clone());
                }
                match key.as_str() {
                    // Data, not schemas.
                    "const" | "enum" | "default" | "examples" => {}
                    // The keys of these maps are names, not keywords.
                    "properties" | "patternProperties" | "dependentSchemas" | "$defs"
                    | "definitions" => {
                        if let Value::Object(entries) = value {
                            for (name, entry) in entries {
                                keyword_sites(entry, &format!("{at}/{}", escape(name)), out);
                            }
                        }
                    }
                    _ => keyword_sites(value, &at, out),
                }
            }
        }
        Value::Array(list) => {
            for (index, entry) in list.iter().enumerate() {
                keyword_sites(entry, &format!("{pointer}/{index}"), out);
            }
        }
        _ => {}
    }
}

/// Every class of the four schemas, in the order of the schemas, and in each schema in the order
/// of the keys of each object.
fn classes(docs: &[(Schema, Value)]) -> Vec<Class> {
    let mut out = Vec::new();
    for (schema, doc) in docs {
        let mut sites = Vec::new();
        keyword_sites(doc, "", &mut sites);
        for pointer in sites {
            let letter = schema.letter();
            out.push(Class {
                id: format!("{letter}:{pointer}"),
                schema: *schema,
                pointer: pointer.clone(),
                mutation: Mutation::Delete,
            });
            if pointer.ends_with("/enum") {
                let values = doc.pointer(&pointer).and_then(Value::as_array);
                if let Some(values) = values.filter(|values| values.len() > 1) {
                    for value in values {
                        out.push(Class {
                            id: format!("{letter}:{pointer} without {value}"),
                            schema: *schema,
                            pointer: pointer.clone(),
                            mutation: Mutation::DropEnumValue(value.clone()),
                        });
                    }
                }
            }
        }
    }
    out
}

fn mutate(doc: &Value, class: &Class) -> Result<Value, String> {
    let mut doc = doc.clone();
    let (parent, key) = class
        .pointer
        .rsplit_once('/')
        .ok_or("a keyword pointer has a /")?;
    let key = unescape(key);
    let parent = doc
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("{}: the schema has no object at {parent}", class.id))?;
    match &class.mutation {
        Mutation::Delete => {
            parent
                .remove(&key)
                .ok_or_else(|| format!("{}: the schema has no keyword {key}", class.id))?;
        }
        Mutation::DropEnumValue(value) => {
            let list = parent
                .get_mut(&key)
                .and_then(Value::as_array_mut)
                .ok_or_else(|| format!("{}: {key} is not a list", class.id))?;
            list.retain(|entry| entry != value);
        }
    }
    Ok(doc)
}

/// Reads and parses a JSON file. A path in a reason is written as [`show_path`] writes it, with a
/// backslash doubled. The `pins` program writes out the control characters of a whole line and
/// leaves its backslashes as they are, so a directory named `a`, a backslash, `n` and `b` and one
/// named `a`, a newline and `b` would otherwise print the same line.
fn read_json(path: &Path) -> Result<Value, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", show_path(path)))?;
    serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON: {e}", show_path(path)))
}

/// The `<name>.json` files of a directory that exists, sorted (a name that ends in
/// `.expect.json` is an expect file). `None` for a directory that does not exist.
#[expect(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "a case is a file whose name ends in `.json` in lower case, as the files of the repository are named, and a match that ignores case would read a name that ends in `.JSON` as a case"
)]
fn listed(path: &Path, rel: &str) -> Result<Option<Vec<String>>, String> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {rel}: {e}")),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {rel}: {e}"))?;
        if let Some(name) = entry.file_name().to_str() {
            if name.ends_with(".json") && !name.ends_with(".expect.json") {
                names.push(name.to_owned());
            }
        }
    }
    names.sort();
    Ok(Some(names))
}

/// The cases under `examples/`: for each exchange, the `<name>.json` files of the directories that
/// exist.
///
/// # Errors
///
/// Returns the reason when a directory of cases cannot be read, or when a case, or the expect file
/// of a refused case, cannot be read or is not valid JSON.
pub fn load_cases(root: &Path) -> Result<Vec<Case>, String> {
    let mut cases = Vec::new();
    for exchange in Exchange::ALL {
        for dir in Dir::OF_AN_EXCHANGE {
            let rel = format!("examples/{}/{}", exchange.example_dir(), dir.name());
            let path = root.join(&rel);
            let Some(names) = listed(&path, &rel)? else {
                continue;
            };
            for name in names {
                let record = read_json(&path.join(&name))?;
                let expect_pointer = if dir == Dir::Refused {
                    let sidecar = format!(
                        "{}.expect.json",
                        name.strip_suffix(".json").unwrap_or(&name)
                    );
                    read_json(&path.join(sidecar))?
                        .get("pointer")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                } else {
                    None
                };
                cases.push(Case {
                    path: format!("{rel}/{name}"),
                    exchange,
                    dir,
                    record,
                    expect_pointer,
                });
            }
        }
    }
    Ok(cases)
}

/// The lines that the `aealp-check` binary prints for the record, in the checker `checker`.
fn printed(checker: &Checker, case: &Case, names: &Names) -> Vec<String> {
    match checker.validate(case.exchange, &case.record) {
        Ok(()) => vec!["accepted".to_owned()],
        Err(violations) => violations
            .iter()
            .map(|violation| violation.item_line(case.exchange, names))
            .collect(),
    }
}

/// Whether D2 would fail on the case: an accepted case that is refused, or a refused case that is
/// accepted, is not refused for the item its expect file names, or is refused for another too.
fn d2_fails_on(checker: &Checker, case: &Case) -> bool {
    let result = checker.validate(case.exchange, &case.record);
    match (case.dir, case.expect_pointer.as_deref(), result) {
        (Dir::Accepted, _, result) => result.is_err(),
        (Dir::Refused, Some(pointer), result) => match result {
            Ok(()) => true,
            Err(violations) => {
                !violations.iter().any(|v| v.pointer == pointer)
                    || violations.iter().any(|v| !within(&v.pointer, pointer))
            }
        },
        // A refused case without a pointer is read as an error of the case, and D2 reads no other
        // directory.
        (Dir::Refused, None, _) | (Dir::Changed, _, _) => false,
    }
}

/// Measures every class against every case. The schemas are read from `root/schemas`, and the
/// names of the items are the ones that the validator embeds.
///
/// # Errors
///
/// Returns the reason when a schema cannot be read or is not valid JSON, when the embedded names
/// cannot be read, when a case cannot be read ([`load_cases`]), when the schemas, or the schemas with
/// the change of one class, do not compile as a checker, or when a class names a keyword that its
/// schema does not hold.
pub fn sweep(root: &Path) -> Result<Vec<Row>, String> {
    let mut texts = Vec::new();
    for schema in Schema::ALL {
        let path = root.join("schemas").join(schema.file());
        texts.push((schema, read_json(&path)?));
    }
    let names = Names::embedded()?;
    let cases = load_cases(root)?;
    let compile = |docs: &[(Schema, Value)]| {
        let text = |schema: Schema| {
            docs.iter()
                .find(|(of, _)| *of == schema)
                .map(|(_, doc)| doc.to_string())
                .ok_or_else(|| format!("the schema {} is not read", schema.letter()))
        };
        Checker::from_sources(
            &text(Schema::A)?,
            &text(Schema::B)?,
            &text(Schema::C)?,
            &text(Schema::Ack)?,
        )
    };
    let baseline = compile(&texts)?;
    let before: Vec<Vec<String>> = cases
        .iter()
        .map(|case| printed(&baseline, case, names))
        .collect();
    let mut rows = Vec::new();
    for class in classes(&texts) {
        let mut mutant = texts.clone();
        let (_, doc) = mutant
            .iter_mut()
            .find(|(schema, _)| *schema == class.schema)
            .ok_or("the schema of a class is not read")?;
        *doc = mutate(doc, &class)?;
        let checker = compile(&mutant).map_err(|e| format!("{}: {e}", class.id))?;
        let mut pinned_by = Vec::new();
        let mut d2_fails = false;
        for (case, before) in cases.iter().zip(&before) {
            if printed(&checker, case, names) != *before {
                pinned_by.push(case.path.clone());
            }
            d2_fails |= d2_fails_on(&checker, case);
        }
        rows.push(Row {
            class,
            pinned_by,
            survives_d2: !d2_fails,
        });
    }
    Ok(rows)
}

/// Reads `checks/constraint-pins.json`:
///
/// ```json
/// {
///   "note": "text, not read",
///   "classes": {
///     "A:/$defs/identifier/pattern": {
///       "survives_d2": true,
///       "pinned_by": ["examples/exchange-a/changed/task-id-blank.json"]
///     },
///     "C:/type": {
///       "survives_d2": true,
///       "unpinned": "Equivalent."
///     }
///   }
/// }
/// ```
///
/// # Errors
///
/// Returns the reason when the file cannot be read or is not valid JSON, and the reason that begins
/// with the name of the file when it is not a valid list of classes.
pub fn read_declared(root: &Path) -> Result<BTreeMap<String, Declared>, String> {
    let doc = read_json(&root.join(FILE))?;
    parse_declared(&doc).map_err(|why| format!("{FILE} is not a valid list of classes: {why}"))
}

/// Checks the shape of a parsed list and returns its classes.
fn parse_declared(doc: &Value) -> Result<BTreeMap<String, Declared>, String> {
    let classes = doc
        .get("classes")
        .and_then(Value::as_object)
        .ok_or("classes must be an object")?;
    let mut out = BTreeMap::new();
    for (id, entry) in classes {
        let survives_d2 = entry
            .get("survives_d2")
            .and_then(Value::as_bool)
            .ok_or_else(|| format!("{id}: survives_d2 must be true or false"))?;
        let pinned_by = match entry.get("pinned_by") {
            None => None,
            Some(list) => {
                let list = list
                    .as_array()
                    .filter(|list| !list.is_empty())
                    .ok_or_else(|| format!("{id}: pinned_by must be a list with an entry"))?;
                let paths: Option<Vec<String>> = list
                    .iter()
                    .map(|path| path.as_str().map(str::to_owned))
                    .collect();
                Some(
                    paths
                        .ok_or_else(|| format!("{id}: pinned_by holds a path that is not text"))?,
                )
            }
        };
        let unpinned = match entry.get("unpinned") {
            None => None,
            Some(reason) => Some(
                reason
                    .as_str()
                    .filter(|reason| !reason.trim().is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{id}: unpinned must be a reason that is not blank"))?,
            ),
        };
        if pinned_by.is_some() == unpinned.is_some() {
            return Err(format!("{id}: say pinned_by or unpinned, and not both"));
        }
        out.insert(
            id.clone(),
            Declared {
                survives_d2,
                pinned_by,
                unpinned,
            },
        );
    }
    Ok(out)
}

/// What differs between the classes that were measured and the list: one line each. An empty list
/// of lines means that the list is true.
#[must_use]
pub fn disagreements(rows: &[Row], declared: &BTreeMap<String, Declared>) -> Vec<String> {
    let mut lines = Vec::new();
    let measured: BTreeSet<&str> = rows.iter().map(|row| row.class.id.as_str()).collect();
    for id in declared.keys().filter(|id| !measured.contains(id.as_str())) {
        lines.push(format!("{id} is listed and is not a class of the schemas"));
    }
    for row in rows {
        let id = &row.class.id;
        let Some(says) = declared.get(id) else {
            lines.push(format!("{id} is a class of the schemas and is not listed"));
            continue;
        };
        let pinning = row.pinned_by_cases();
        if says.survives_d2 != row.survives_d2 {
            lines.push(format!(
                "{id}: the list says D2 {} with the mutant in place, and it does {}",
                if says.survives_d2 { "passes" } else { "fails" },
                if row.survives_d2 { "pass" } else { "fail" },
            ));
        }
        if let Some(listed) = &says.pinned_by {
            for path in listed {
                if !pinning.contains(&path.as_str()) {
                    lines.push(format!(
                        "{id}: the list says {path} pins it, and {path} prints the same lines with the mutant in place, or is not a case that the class can change"
                    ));
                }
            }
        }
        if says.unpinned.is_some() && !pinning.is_empty() {
            lines.push(format!(
                "{id}: the list says no case pins it, and {} do",
                pinning.join(", ")
            ));
        }
    }
    lines
}

/// The lines of the `pins` program, and whether the list is true. First a summary; then, with
/// `classes`, each class, whether it survives D2 and the cases that pin it; then each case with
/// the classes that it pins; then the classes that none pins with the reason that the list gives;
/// then each way in which the list differs.
#[must_use]
pub fn report(
    rows: &[Row],
    declared: &BTreeMap<String, Declared>,
    classes: bool,
) -> (Vec<String>, bool) {
    let differences = disagreements(rows, declared);
    let pinned = rows
        .iter()
        .filter(|r| !r.pinned_by_cases().is_empty())
        .count();
    let survive = rows.iter().filter(|r| r.survives_d2).count();
    let survive_pinned = rows
        .iter()
        .filter(|r| r.survives_d2 && !r.pinned_by_cases().is_empty())
        .count();
    let mut lines = vec![format!(
        "pins: {} classes, {} of them pinned by a case and {} by none; {} survive D2, and {} of those are pinned by a case",
        rows.len(),
        pinned,
        rows.len().saturating_sub(pinned),
        survive,
        survive_pinned
    )];
    if classes {
        for row in rows {
            lines.push(format!(
                "class {}: D2 {}; pinned by {}",
                row.class.id,
                if row.survives_d2 { "passes" } else { "fails" },
                match row.pinned_by_cases().as_slice() {
                    [] => "no case".to_owned(),
                    cases => cases.join(", "),
                }
            ));
        }
    }
    let mut by_case: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for row in rows {
        for path in row.pinned_by_cases() {
            by_case.entry(path).or_default().push(&row.class.id);
        }
    }
    for (path, ids) in &by_case {
        lines.push(format!("case {path} pins {}", ids.join(", ")));
    }
    for row in rows.iter().filter(|r| r.pinned_by_cases().is_empty()) {
        let why = declared
            .get(&row.class.id)
            .and_then(|says| says.unpinned.as_deref())
            .unwrap_or("not listed");
        lines.push(format!("unpinned {}: {why}", row.class.id));
    }
    lines.extend(
        differences
            .iter()
            .map(|difference| format!("pins differ: {difference}")),
    );
    let lines = lines
        .iter()
        .map(|line| crate::escape_controls(line))
        .collect();
    (lines, differences.is_empty())
}

#[cfg(test)]
mod tests {
    use super::Schema;
    use super::{keyword_sites, mutate, parse_declared, sweep, Class, Mutation};
    use serde_json::json;
    use std::fs;

    #[test]
    fn keywords_are_found_at_every_depth_and_names_and_data_are_not() {
        let schema = json!({
            "type": "object",
            "properties": {
                "type": {"type": "string", "enum": ["type", "pattern"]},
                "list": {"type": "array", "minItems": 1, "items": {"$ref": "#/$defs/id"}}
            },
            "if": {"properties": {"k": {"const": "x"}}},
            "$defs": {"id": {"pattern": "^a$", "format": "date-time", "minLength": 1, "default": {"type": "x"}}}
        });
        let mut found = Vec::new();
        keyword_sites(&schema, "", &mut found);
        // The order is that of the keys of each object, which serde_json keeps sorted.
        assert_eq!(
            found,
            [
                "/$defs/id/format",
                "/$defs/id/minLength",
                "/$defs/id/pattern",
                "/if/properties/k/const",
                "/properties/list/items/$ref",
                "/properties/list/minItems",
                "/properties/list/type",
                "/properties/type/enum",
                "/properties/type/type",
                "/type",
            ]
        );
    }

    #[test]
    fn a_mutation_deletes_a_keyword_or_drops_an_enum_value() {
        let schema = json!({"properties": {"a~b": {"enum": [1, 2, 3], "type": "number"}}});
        let delete = Class {
            id: "A:x".to_owned(),
            schema: Schema::A,
            pointer: "/properties/a~0b/type".to_owned(),
            mutation: Mutation::Delete,
        };
        assert_eq!(
            mutate(&schema, &delete).unwrap(),
            json!({"properties": {"a~b": {"enum": [1, 2, 3]}}})
        );
        let drop = Class {
            id: "A:y".to_owned(),
            schema: Schema::A,
            pointer: "/properties/a~0b/enum".to_owned(),
            mutation: Mutation::DropEnumValue(json!(2)),
        };
        assert_eq!(
            mutate(&schema, &drop).unwrap(),
            json!({"properties": {"a~b": {"enum": [1, 3], "type": "number"}}})
        );
        let missing = Class {
            pointer: "/properties/none/type".to_owned(),
            ..delete
        };
        assert!(mutate(&schema, &missing).is_err());
    }

    /// The line that the `pins` program prints when the sweep of the root `root` gives no
    /// measure: the reason, as `bin/pins.rs` writes it.
    fn unmeasured_line(root: &std::path::Path) -> String {
        let Err(reason) = sweep(root) else {
            panic!("a root without schemas is measured");
        };
        crate::escape_controls(&format!("unmeasured: {reason}"))
    }

    #[test]
    fn a_backslash_and_a_newline_in_the_name_of_a_directory_print_different_lines() {
        let base = tempfile::tempdir().unwrap();
        let backslash = base.path().join("a\\nb");
        let newline = base.path().join("a\nb");
        fs::create_dir(&backslash).unwrap();
        fs::create_dir(&newline).unwrap();
        let (with_backslash, with_newline) =
            (unmeasured_line(&backslash), unmeasured_line(&newline));
        assert_ne!(with_backslash, with_newline);
        // The backslash is doubled, and the newline is the two characters `\n`.
        assert!(
            with_backslash.contains("/a\\\\nb/schemas/"),
            "{with_backslash}"
        );
        assert!(with_newline.contains("/a\\nb/schemas/"), "{with_newline}");
        assert!(
            !with_backslash.contains(char::is_control) && !with_newline.contains(char::is_control)
        );
    }

    #[test]
    fn a_list_of_classes_that_is_not_valid_is_refused() {
        let valid = json!({"classes": {"A:/x/type": {"survives_d2": true, "pinned_by": ["p"]},
            "B:/x/type": {"survives_d2": false, "unpinned": "why"}}});
        assert_eq!(parse_declared(&valid).unwrap().len(), 2);
        for bad in [
            json!({}),
            json!({"classes": []}),
            json!({"classes": {"A:/x": {"pinned_by": ["p"]}}}),
            json!({"classes": {"A:/x": {"survives_d2": true}}}),
            json!({"classes": {"A:/x": {"survives_d2": true, "pinned_by": []}}}),
            json!({"classes": {"A:/x": {"survives_d2": true, "pinned_by": [3]}}}),
            json!({"classes": {"A:/x": {"survives_d2": true, "unpinned": " "}}}),
            json!({"classes": {"A:/x": {"survives_d2": true, "pinned_by": ["p"], "unpinned": "why"}}}),
        ] {
            assert!(parse_declared(&bad).is_err(), "{bad}");
        }
    }
}
