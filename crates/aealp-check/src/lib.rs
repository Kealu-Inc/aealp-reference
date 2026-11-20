//! Validator for the record formats of this repository's reading of AEALP 0.1.
//!
//! The schemas under `schemas/` are the single source. [`validate`] uses a copy embedded at build
//! time from those files; [`Checker::from_dir`] reads them from a directory at run time.
//!
//! A report (exchange B) is judged at one of two [`Level`]s. [`validate`] and [`Checker::validate`]
//! judge it at the detailed level, and [`validate_at`] and [`Checker::validate_at`] take the level.
//!
//! This crate does not claim conformance to AEALP. It checks a record against this repository's
//! schemas.

mod names;

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::sync::OnceLock;

use jsonschema::error::{TypeKind, ValidationErrorKind};
use jsonschema::{Registry, ValidationError, Validator};
use serde_json::Value;

pub use names::Names;

const SCHEMA_A: &str = include_str!("../../../schemas/exchange-a-task.schema.json");
const SCHEMA_B: &str = include_str!("../../../schemas/exchange-b-report.schema.json");
const SCHEMA_B_LIGHT: &str = include_str!("../../../schemas/exchange-b-report-light.schema.json");
const SCHEMA_C: &str = include_str!("../../../schemas/exchange-c-handoff.schema.json");

/// One of the three exchanges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Exchange {
    A,
    B,
    C,
}

impl Exchange {
    /// All exchanges, in order.
    pub const ALL: [Exchange; 3] = [Exchange::A, Exchange::B, Exchange::C];

    /// The letter of the exchange, upper case.
    pub fn letter(self) -> char {
        match self {
            Exchange::A => 'A',
            Exchange::B => 'B',
            Exchange::C => 'C',
        }
    }

    /// Parses `a`, `b` or `c`, in either case.
    pub fn parse(text: &str) -> Option<Exchange> {
        match text {
            "a" | "A" => Some(Exchange::A),
            "b" | "B" => Some(Exchange::B),
            "c" | "C" => Some(Exchange::C),
            _ => None,
        }
    }

    /// The file name of the schema under `schemas/`.
    pub fn schema_file(self) -> &'static str {
        match self {
            Exchange::A => "exchange-a-task.schema.json",
            Exchange::B => "exchange-b-report.schema.json",
            Exchange::C => "exchange-c-handoff.schema.json",
        }
    }

    /// The directory name under `examples/`.
    pub fn example_dir(self) -> &'static str {
        match self {
            Exchange::A => "exchange-a",
            Exchange::B => "exchange-b",
            Exchange::C => "exchange-c",
        }
    }

    /// The file name of the schema under `schemas/` at `level`: the schema of the lighter level of
    /// exchange B is a file of its own, and every other schema is [`Exchange::schema_file`].
    pub fn schema_file_at(self, level: Level) -> &'static str {
        match (self, level) {
            (Exchange::B, Level::Light) => "exchange-b-report-light.schema.json",
            (Exchange::A | Exchange::B | Exchange::C, Level::Detailed)
            | (Exchange::A | Exchange::C, Level::Light) => self.schema_file(),
        }
    }

    fn index(self) -> usize {
        match self {
            Exchange::A => 0,
            Exchange::B => 1,
            Exchange::C => 2,
        }
    }
}

/// The level at which a report (exchange B) is judged. Both levels require the nine items of the
/// Evidence Record. They differ in the status of each requirement (item 5).
///
/// Exchanges A and C have one level. For them the level is ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Level {
    /// Each requirement has a status, with who assigned it and on what basis. The default.
    #[default]
    Detailed,
    /// A bare `followed` stands for the statuses. When a report has statuses, `assigned_by` and
    /// `basis` are optional.
    Light,
}

impl Level {
    /// Both levels, the default first.
    pub const ALL: [Level; 2] = [Level::Detailed, Level::Light];

    /// The word that names the level on the command line: `detailed` or `light`.
    pub fn name(self) -> &'static str {
        match self {
            Level::Detailed => "detailed",
            Level::Light => "light",
        }
    }

    /// Parses `detailed` or `light`, in lower case.
    pub fn parse(text: &str) -> Option<Level> {
        match text {
            "detailed" => Some(Level::Detailed),
            "light" => Some(Level::Light),
            _ => None,
        }
    }
}

/// How an item fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViolationKind {
    /// A required item is absent.
    Missing,
    /// An item is present and empty (an empty string, list or object).
    Empty,
    /// An item is present and wrong (a wrong type, value or format).
    Invalid,
    /// The schemas themselves could not be compiled, so no record can be judged.
    Schema,
}

/// A way in which a record is refused, with the JSON pointer of the item concerned.
///
/// The pointer is `""` when the record as a whole is concerned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub pointer: String,
    pub kind: ViolationKind,
    /// The text of the schema validator, which is not stable from one version of it to the next.
    pub message: String,
    /// For [`ViolationKind::Invalid`], what is wrong with the value, in wording that this crate
    /// fixes: `expected string`, `expected the value "0.1"`, `expected one of "a", "b"`, `does not
    /// match the pattern ^\S+$` or `is not a valid date-time`. For any other wrong value and for
    /// the other kinds it is the `message`.
    pub reason: String,
}

impl Violation {
    /// The line that names the item by its JSON pointer, as D2 prints it in its own lines. The
    /// `aealp-check` binary prints [`Violation::item_line`] instead.
    pub fn refusal_line(&self) -> String {
        let at = if self.pointer.is_empty() {
            "(record)"
        } else {
            self.pointer.as_str()
        };
        match self.kind {
            ViolationKind::Missing => format!("refused: missing {at}"),
            ViolationKind::Empty => format!("refused: missing {at} (empty)"),
            ViolationKind::Invalid => format!("refused: invalid {at}: {}", self.message),
            ViolationKind::Schema => format!("refused: {}", self.message),
        }
    }
}

impl Violation {
    /// The line the `aealp-check` binary prints for this violation of a record of `exchange`: the
    /// item is named as `names` names it, and a value that is present and wrong is
    /// `refused: invalid <item>: <reason>`.
    pub fn item_line(&self, exchange: Exchange, names: &Names) -> String {
        let item = names.item(exchange, &self.pointer);
        match self.kind {
            ViolationKind::Missing => format!("refused: missing {item}"),
            ViolationKind::Empty => format!("refused: missing {item} (empty)"),
            ViolationKind::Invalid => format!("refused: invalid {item}: {}", self.reason),
            ViolationKind::Schema => format!("refused: {}", self.message),
        }
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.refusal_line())
    }
}

/// The compiled schemas: A, B, C, and the schema of B at the lighter level when it was given.
pub struct Checker {
    validators: [Validator; 3],
    light: Option<Validator>,
}

impl Checker {
    /// Compiles the three schemas from their JSON text, in the order A, B, C. The checker holds no
    /// schema for the lighter level of B, and [`Checker::validate_at`] with [`Level::Light`] on a
    /// report is then refused as a schema that is missing.
    pub fn from_sources(a: &str, b: &str, c: &str) -> Result<Checker, String> {
        Checker::compile(a, b, c, None)
    }

    /// Compiles the three schemas and the schema of B at the lighter level.
    pub fn from_sources_with_light(
        a: &str,
        b: &str,
        c: &str,
        light: &str,
    ) -> Result<Checker, String> {
        Checker::compile(a, b, c, Some(light))
    }

    fn compile(a: &str, b: &str, c: &str, light: Option<&str>) -> Result<Checker, String> {
        let a_doc = parse(a, "exchange A schema")?;
        let b_doc = parse(b, "exchange B schema")?;
        let c_doc = parse(c, "exchange C schema")?;
        let light_doc = light
            .map(|text| parse(text, "exchange B schema at the lighter level"))
            .transpose()?;
        let a_id = a_doc
            .get("$id")
            .and_then(Value::as_str)
            .ok_or("exchange A schema has no $id")?
            .to_owned();
        // Exchange C refers to exchange A by its $id. The registry holds A, so no reference is
        // fetched from disk or from the network.
        let registry = Registry::new()
            .add(&a_id, a_doc.clone())
            .map_err(|e| format!("exchange A schema: {e}"))?
            .prepare()
            .map_err(|e| format!("exchange A schema: {e}"))?;
        let build = |doc: &Value, name: &str| {
            jsonschema::options()
                .with_registry(&registry)
                .should_validate_formats(true)
                .build(doc)
                .map_err(|e| format!("{name} does not compile: {e}"))
        };
        Ok(Checker {
            validators: [
                build(&a_doc, "exchange A schema")?,
                build(&b_doc, "exchange B schema")?,
                build(&c_doc, "exchange C schema")?,
            ],
            light: light_doc
                .as_ref()
                .map(|doc| build(doc, "exchange B schema at the lighter level"))
                .transpose()?,
        })
    }

    /// Reads the three schema files from `dir` and compiles them, without the schema of the
    /// lighter level.
    pub fn from_dir(dir: &Path) -> Result<Checker, String> {
        Checker::from_sources(
            &read_schema(dir, Exchange::A.schema_file())?,
            &read_schema(dir, Exchange::B.schema_file())?,
            &read_schema(dir, Exchange::C.schema_file())?,
        )
    }

    /// Reads the three schema files and the schema of B at the lighter level from `dir` and
    /// compiles them.
    pub fn from_dir_with_light(dir: &Path) -> Result<Checker, String> {
        Checker::from_sources_with_light(
            &read_schema(dir, Exchange::A.schema_file())?,
            &read_schema(dir, Exchange::B.schema_file())?,
            &read_schema(dir, Exchange::C.schema_file())?,
            &read_schema(dir, Exchange::B.schema_file_at(Level::Light))?,
        )
    }

    /// The schemas embedded at build time from `schemas/`, with the schema of the lighter level.
    pub fn embedded() -> Result<&'static Checker, String> {
        static EMBEDDED: OnceLock<Result<Checker, String>> = OnceLock::new();
        EMBEDDED
            .get_or_init(|| {
                Checker::from_sources_with_light(SCHEMA_A, SCHEMA_B, SCHEMA_C, SCHEMA_B_LIGHT)
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Validates a record of `exchange` at the detailed level, which is the only level of
    /// exchanges A and C. See [`Checker::validate_at`].
    pub fn validate(&self, exchange: Exchange, instance: &Value) -> Result<(), Vec<Violation>> {
        self.validate_at(exchange, Level::Detailed, instance)
    }

    /// Validates a record of `exchange` at `level`. The level matters for a report (exchange B)
    /// only: for A and C it is ignored. On refusal, returns every violation, one per item, ordered
    /// by pointer. A member that is missing from an object that is itself reported missing is not
    /// returned. The rule compares pointers and does not read the schema; the README says what
    /// that means for a schema with alternative required members.
    pub fn validate_at(
        &self,
        exchange: Exchange,
        level: Level,
        instance: &Value,
    ) -> Result<(), Vec<Violation>> {
        let validator = match (exchange, level) {
            (Exchange::B, Level::Light) => match &self.light {
                Some(validator) => validator,
                None => {
                    let message = "the checker holds no schema for the lighter level".to_owned();
                    return Err(vec![Violation {
                        pointer: String::new(),
                        kind: ViolationKind::Schema,
                        reason: message.clone(),
                        message,
                    }]);
                }
            },
            (Exchange::A | Exchange::B | Exchange::C, Level::Detailed)
            | (Exchange::A | Exchange::C, Level::Light) => &self.validators[exchange.index()],
        };
        let mut violations: Vec<Violation> =
            validator.iter_errors(instance).map(violation).collect();
        if violations.is_empty() {
            return Ok(());
        }
        // Two violations of one item that rank alike are ordered by their reason and then by their
        // message, so that the one that is kept does not depend on the order in which the schema
        // validator finds them.
        violations.sort_by(|x, y| {
            x.pointer
                .cmp(&y.pointer)
                .then(rank(x.kind).cmp(&rank(y.kind)))
                .then_with(|| x.reason.cmp(&y.reason))
                .then_with(|| x.message.cmp(&y.message))
        });
        violations.dedup_by(|later, earlier| later.pointer == earlier.pointer);
        // An object that is reported missing as a whole is not also reported member by member: a
        // handoff whose lineage is `{}` is missing its lineage references (the `anyOf` of the
        // schema of A) and also its prior evidence (the `required` of the schema of C), and the one
        // line for the lineage says it. A record then has one line for each item that is wrong.
        let missing: BTreeSet<String> = violations
            .iter()
            .filter(|v| v.kind == ViolationKind::Missing)
            .map(|v| v.pointer.clone())
            .collect();
        violations.retain(|v| {
            v.kind != ViolationKind::Missing
                || !v
                    .pointer
                    .rsplit_once('/')
                    .is_some_and(|(parent, _)| !parent.is_empty() && missing.contains(parent))
        });
        Err(violations)
    }
}

/// Validates a record of `exchange` against the schemas embedded from `schemas/`. A report
/// (exchange B) is judged at the detailed level; [`validate_at`] takes the level.
///
/// On refusal, the violations name the missing or wrong items by JSON pointer.
pub fn validate(exchange: Exchange, instance: &Value) -> Result<(), Vec<Violation>> {
    validate_at(exchange, Level::Detailed, instance)
}

/// Validates a record of `exchange` at `level` against the schemas embedded from `schemas/`. The
/// level matters for a report (exchange B) only.
pub fn validate_at(
    exchange: Exchange,
    level: Level,
    instance: &Value,
) -> Result<(), Vec<Violation>> {
    match Checker::embedded() {
        Ok(checker) => checker.validate_at(exchange, level, instance),
        Err(message) => Err(vec![Violation {
            pointer: String::new(),
            kind: ViolationKind::Schema,
            message: message.clone(),
            reason: message.clone(),
        }]),
    }
}

fn read_schema(dir: &Path, file: &str) -> Result<String, String> {
    let path = dir.join(file);
    std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn parse(text: &str, name: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| format!("{name} is not valid JSON: {e}"))
}

fn rank(kind: ViolationKind) -> u8 {
    match kind {
        ViolationKind::Schema => 0,
        ViolationKind::Missing => 1,
        ViolationKind::Empty => 2,
        ViolationKind::Invalid => 3,
    }
}

fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

fn violation(error: ValidationError<'_>) -> Violation {
    let at = error.instance_path().to_string();
    let message = error.to_string();
    let (pointer, kind) = match error.kind() {
        ValidationErrorKind::Required { property } => {
            let name = property.as_str().unwrap_or_default();
            (format!("{at}/{}", escape(name)), ViolationKind::Missing)
        }
        ValidationErrorKind::MinItems { .. }
        | ValidationErrorKind::MinLength { .. }
        | ValidationErrorKind::MinProperties { .. } => (at, ViolationKind::Empty),
        ValidationErrorKind::AnyOf { context } if only_required(context) => {
            (at, ViolationKind::Missing)
        }
        _ => (at, ViolationKind::Invalid),
    };
    let reason = reason(&error, kind).unwrap_or_else(|| message.clone());
    Violation {
        pointer,
        kind,
        message,
        reason,
    }
}

/// What is wrong with a value that is present and wrong, in the wording of this crate. `None` for
/// every kind of error that has no wording of its own.
fn reason(error: &ValidationError<'_>, kind: ViolationKind) -> Option<String> {
    if kind != ViolationKind::Invalid {
        return None;
    }
    match error.kind() {
        ValidationErrorKind::Type { kind } => Some(format!("expected {}", type_names(kind))),
        ValidationErrorKind::Constant { expected_value } => {
            Some(format!("expected the value {expected_value}"))
        }
        ValidationErrorKind::Enum { options } => {
            let list = options.as_array().map_or_else(
                || options.to_string(),
                |options| {
                    options
                        .iter()
                        .map(Value::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                },
            );
            Some(format!("expected one of {list}"))
        }
        ValidationErrorKind::Pattern { pattern } => {
            Some(format!("does not match the pattern {pattern}"))
        }
        ValidationErrorKind::Format { format } => Some(format!("is not a valid {format}")),
        _ => None,
    }
}

fn type_names(kind: &TypeKind) -> String {
    match kind {
        TypeKind::Single(one) => one.to_string(),
        TypeKind::Multiple(set) => set
            .iter()
            .map(|one| one.to_string())
            .collect::<Vec<_>>()
            .join(" or "),
    }
}

/// True when every branch of an `anyOf` failed only because a required item is absent.
fn only_required(context: &[Vec<ValidationError<'static>>]) -> bool {
    context.iter().all(|branch| {
        !branch.is_empty()
            && branch
                .iter()
                .all(|e| matches!(e.kind(), ValidationErrorKind::Required { .. }))
    })
}
