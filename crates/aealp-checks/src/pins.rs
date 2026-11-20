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
//! - the deletion of one keyword of [`KEYWORDS`] from a schema, written
//!   `<schema>:<pointer of the keyword in the schema file>`, for example
//!   `A:/$defs/identifier/pattern`. A `$ref` is such a keyword: with it deleted, a field is no
//!   longer held to the definition that it names, and each field that names `$defs/identifier` or
//!   `$defs/text` has a class of its own, apart from the classes of the keywords of the
//!   definition;
//! - the removal of one value from an `enum` that has more than one, written
//!   `<schema>:<pointer of the enum> without <value>`.
//!
//! `<schema>` is `A`, `B`, `B-light` or `C`, the schema file that is changed ([`Schema`]): `B` is
//! the schema of a report at the detailed level and `B-light` the one at the lighter level. A
//! mutant of A changes the records of C too, as the schema of C takes in the schema of A.
//!
//! The cases are `examples/<exchange>/accepted/*.json`, `refused/*.json` and `changed/*.json`, and
//! for exchange B the same three directories of `examples/exchange-b/light/`. A case is read at the
//! level that D4 reads it at: the three directories of `light/` at the lighter level and the others
//! at the detailed level, except that the reports of `examples/exchange-b/accepted/` are read at
//! both levels, and a report of `light/accepted/` with an expect file is read at the detailed level
//! too, as D4 reads them. The list that the tests read, `checks/constraint-pins.json`, names for
//! each class cases that pin it, or says that no case does and why. D3 reads the cases of
//! exchanges A and C, and D4 those of exchange B.
//!
//! A class survives D2 when D2 would not fail with the mutant in place: every accepted example is
//! still accepted, and every refused example is still refused, for the item that its expect file
//! names and no other. D2 reads the examples of `accepted/` and `refused/` at the detailed level
//! only, so a class of `B-light` always survives it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use aealp_check::{Checker, Exchange, Level, Names};
use serde_json::Value;

use crate::pointer::{escape, unescape, within};

/// The keywords whose deletion is a class.
pub const KEYWORDS: [&str; 8] = [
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

/// A directory of cases of an exchange: the three kinds, and the three of the lighter level of a
/// report, which are below `light/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Accepted,
    Refused,
    Changed,
    LightAccepted,
    LightRefused,
    LightChanged,
}

impl Dir {
    /// The three directories that every exchange has.
    const OF_AN_EXCHANGE: [Dir; 3] = [Dir::Accepted, Dir::Refused, Dir::Changed];

    /// The three directories of the lighter level of a report.
    const OF_THE_LIGHTER_LEVEL: [Dir; 3] =
        [Dir::LightAccepted, Dir::LightRefused, Dir::LightChanged];

    /// The path of the directory below `examples/<exchange>/`.
    pub fn name(self) -> &'static str {
        match self {
            Dir::Accepted => "accepted",
            Dir::Refused => "refused",
            Dir::Changed => "changed",
            Dir::LightAccepted => "light/accepted",
            Dir::LightRefused => "light/refused",
            Dir::LightChanged => "light/changed",
        }
    }

    /// Whether the directory is one of the lighter level.
    pub fn is_light(self) -> bool {
        Dir::OF_THE_LIGHTER_LEVEL.contains(&self)
    }
}

/// A schema file that a class changes: one for each exchange, and the schema of exchange B at the
/// lighter level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schema {
    A,
    /// Exchange B at the detailed level.
    B,
    /// Exchange B at the lighter level.
    BLight,
    C,
}

impl Schema {
    /// The schemas in the order of their classes.
    pub const ALL: [Schema; 4] = [Schema::A, Schema::B, Schema::BLight, Schema::C];

    /// What a class id begins with: `A`, `B`, `B-light` or `C`.
    pub fn letter(self) -> &'static str {
        match self {
            Schema::A => "A",
            Schema::B => "B",
            Schema::BLight => "B-light",
            Schema::C => "C",
        }
    }

    /// The exchange whose records the schema judges.
    pub fn exchange(self) -> Exchange {
        match self {
            Schema::A => Exchange::A,
            Schema::B | Schema::BLight => Exchange::B,
            Schema::C => Exchange::C,
        }
    }

    /// The level at which the schema judges a report.
    pub fn level(self) -> Level {
        match self {
            Schema::BLight => Level::Light,
            Schema::A | Schema::B | Schema::C => Level::Detailed,
        }
    }

    fn file(self) -> &'static str {
        self.exchange().schema_file_at(self.level())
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
    /// The level at which the case is read: only a report has the lighter one.
    pub level: Level,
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
    /// of every exchange, in the order of the paths. A report that is read at both levels is named
    /// once: the class says which level.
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

    /// The cases that pin the class and that a check compares: those of D3 and those of D4.
    pub fn pinned_by_cases(&self) -> Vec<&str> {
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
    let split = class
        .pointer
        .rfind('/')
        .ok_or("a keyword pointer has a /")?;
    let (parent, key) = (&class.pointer[..split], &class.pointer[split + 1..]);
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

fn read_json(path: &Path) -> Result<Value, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON: {e}", path.display()))
}

/// The `<name>.json` files of a directory that exists, sorted (a name that ends in
/// `.expect.json` is an expect file), and whether each has an expect file beside it. `None` for a
/// directory that does not exist.
fn listed(path: &Path, rel: &str) -> Result<Option<Vec<(String, bool)>>, String> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {rel}: {e}")),
    };
    let mut names = Vec::new();
    let mut expects = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {rel}: {e}"))?;
        if let Some(name) = entry.file_name().to_str() {
            if let Some(stem) = name.strip_suffix(".expect.json") {
                expects.insert(format!("{stem}.json"));
            } else if name.ends_with(".json") {
                names.push(name.to_owned());
            }
        }
    }
    names.sort();
    Ok(Some(
        names
            .into_iter()
            .map(|name| {
                let has_expect = expects.contains(&name);
                (name, has_expect)
            })
            .collect(),
    ))
}

/// The cases under `examples/`: for each exchange, the `<name>.json` files of the directories that
/// exist, read at the level that the check reads them at. A report of `accepted/` is read at both
/// levels, and a report of `light/accepted/` that has an expect file is read at both: the lighter
/// level, and the detailed level for which the expect file says what is printed.
pub fn load_cases(root: &Path) -> Result<Vec<Case>, String> {
    let mut cases = Vec::new();
    for exchange in Exchange::ALL {
        // The directories of the exchange and the levels that each is read at. The lighter level
        // of a report is a directory of its own.
        let mut places: Vec<(String, Dir, Vec<Level>)> = Dir::OF_AN_EXCHANGE
            .iter()
            .map(|dir| {
                let levels = if exchange == Exchange::B && *dir == Dir::Accepted {
                    vec![Level::Detailed, Level::Light]
                } else {
                    vec![Level::Detailed]
                };
                (
                    format!("examples/{}/{}", exchange.example_dir(), dir.name()),
                    *dir,
                    levels,
                )
            })
            .collect();
        if exchange == Exchange::B {
            for dir in Dir::OF_THE_LIGHTER_LEVEL {
                places.push((
                    format!("examples/{}/{}", exchange.example_dir(), dir.name()),
                    dir,
                    vec![Level::Light],
                ));
            }
        }
        for (rel, dir, levels) in places {
            let path = root.join(&rel);
            let Some(names) = listed(&path, &rel)? else {
                continue;
            };
            for (name, has_expect) in names {
                let record = read_json(&path.join(&name))?;
                let expect_pointer = if matches!(dir, Dir::Refused | Dir::LightRefused) {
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
                let mut levels = levels.clone();
                if dir == Dir::LightAccepted && has_expect {
                    levels.push(Level::Detailed);
                }
                for level in levels {
                    cases.push(Case {
                        path: format!("{rel}/{name}"),
                        exchange,
                        level,
                        dir,
                        record: record.clone(),
                        expect_pointer: expect_pointer.clone(),
                    });
                }
            }
        }
    }
    Ok(cases)
}

/// The lines that the `aealp-check` binary prints for the record, in the checker `checker`.
fn printed(checker: &Checker, case: &Case, names: &Names) -> Vec<String> {
    match checker.validate_at(case.exchange, case.level, &case.record) {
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
    // D2 reads the examples of `accepted/` and `refused/` at the detailed level only.
    if case.level != Level::Detailed {
        return false;
    }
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
        (Dir::Refused, None, _)
        | (Dir::Changed | Dir::LightAccepted | Dir::LightRefused | Dir::LightChanged, _, _) => {
            false
        }
    }
}

/// Measures every class against every case. The schemas are read from `root/schemas`, and the
/// names of the items are the ones that the validator embeds.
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
        Checker::from_sources_with_light(
            &text(Schema::A)?,
            &text(Schema::B)?,
            &text(Schema::C)?,
            &text(Schema::BLight)?,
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
        let at = mutant
            .iter()
            .position(|(schema, _)| *schema == class.schema)
            .ok_or("the schema of a class is not read")?;
        mutant[at].1 = mutate(&mutant[at].1, &class)?;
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
///       "unpinned": "Equivalent mutant."
///     }
///   }
/// }
/// ```
pub fn read_declared(root: &Path) -> Result<BTreeMap<String, Declared>, String> {
    let doc = read_json(&root.join(FILE))?;
    parse_declared(&doc).map_err(|why| format!("{FILE} is not a valid list of classes: {why}"))
}

/// Checks the shape of a parsed list and returns its classes.
pub fn parse_declared(doc: &Value) -> Result<BTreeMap<String, Declared>, String> {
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
        rows.len() - pinned,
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
    use super::{keyword_sites, mutate, parse_declared, Class, Mutation};
    use serde_json::json;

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
