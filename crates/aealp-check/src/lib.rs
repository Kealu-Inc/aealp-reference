//! Validator for the record formats of this repository's reading of AEALP 0.1.
//!
//! The schemas under `schemas/` are the single source. [`validate`] uses a copy embedded at build
//! time from those files; [`Checker::from_dir`] reads them from a directory at run time.
//!
//! This crate does not claim conformance to AEALP. It checks a record against this repository's
//! schemas.
//!
//! It checks four kinds of record: the records of the three exchanges, A, B and C, and the
//! acknowledgement, which a receiving agent can return about a Policy Package and which is a
//! record of its own.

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
const SCHEMA_C: &str = include_str!("../../../schemas/exchange-c-handoff.schema.json");
const SCHEMA_ACK: &str = include_str!("../../../schemas/exchange-ack-acknowledgement.schema.json");

/// One of the three exchanges, or the acknowledgement, which is a record of its own and not part
/// of an exchange.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Exchange {
    A,
    B,
    C,
    /// The acknowledgement that a receiving agent returns about a Policy Package.
    Ack,
}

impl Exchange {
    /// All kinds of record, in order: the exchanges A, B and C, then the acknowledgement.
    pub const ALL: [Exchange; 4] = [Exchange::A, Exchange::B, Exchange::C, Exchange::Ack];

    /// The letter of the exchange, upper case: `A`, `B` or `C`, and `ACK` for the acknowledgement.
    /// It is the key under which `checks/site-items.json` and `checks/chosen-items.json` keep the
    /// items of the exchange.
    #[must_use]
    pub fn letter(self) -> &'static str {
        match self {
            Exchange::A => "A",
            Exchange::B => "B",
            Exchange::C => "C",
            Exchange::Ack => "ACK",
        }
    }

    /// Parses `a`, `b`, `c` or `ack`, in either case.
    #[must_use]
    pub fn parse(text: &str) -> Option<Exchange> {
        match text {
            "a" | "A" => Some(Exchange::A),
            "b" | "B" => Some(Exchange::B),
            "c" | "C" => Some(Exchange::C),
            "ack" | "ACK" => Some(Exchange::Ack),
            _ => None,
        }
    }

    /// The file name of the schema under `schemas/`.
    #[must_use]
    pub fn schema_file(self) -> &'static str {
        match self {
            Exchange::A => "exchange-a-task.schema.json",
            Exchange::B => "exchange-b-report.schema.json",
            Exchange::C => "exchange-c-handoff.schema.json",
            Exchange::Ack => "exchange-ack-acknowledgement.schema.json",
        }
    }

    /// The directory name under `examples/`.
    #[must_use]
    pub fn example_dir(self) -> &'static str {
        match self {
            Exchange::A => "exchange-a",
            Exchange::B => "exchange-b",
            Exchange::C => "exchange-c",
            Exchange::Ack => "exchange-ack",
        }
    }

    /// The entry of `items` that belongs to this kind of record. `items` holds one entry for each
    /// kind, in the order of [`Exchange::ALL`].
    fn pick<T>(self, items: &[T; 4]) -> &T {
        let [a, b, c, ack] = items;
        match self {
            Exchange::A => a,
            Exchange::B => b,
            Exchange::C => c,
            Exchange::Ack => ack,
        }
    }

    /// The entry of `items` that belongs to this kind of record, to change.
    fn pick_mut<T>(self, items: &mut [T; 4]) -> &mut T {
        let [a, b, c, ack] = items;
        match self {
            Exchange::A => a,
            Exchange::B => b,
            Exchange::C => c,
            Exchange::Ack => ack,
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
    /// match the pattern ^\S+$`, `is not a valid date-time` or `is a value that the schema
    /// forbids`. For any other wrong value and for the other kinds it is the `message`.
    pub reason: String,
}

impl Violation {
    /// The line that names the item by its JSON pointer, as D2 prints it in its own lines. The
    /// `aealp-check` binary prints [`Violation::item_line`] instead.
    #[must_use]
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

    /// The line the `aealp-check` binary prints for this violation of a record of `exchange`: the
    /// item is named as `names` names it, and a value that is present and wrong is
    /// `refused: invalid <item>: <reason>`.
    #[must_use]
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

/// The compiled schemas: A, B, C and the acknowledgement.
pub struct Checker {
    validators: [Validator; 4],
}

impl Checker {
    /// Compiles the four schemas from their JSON text, in the order A, B, C, acknowledgement.
    ///
    /// # Errors
    ///
    /// Returns the reason, as text, when a schema is not valid JSON (`exchange A schema is not
    /// valid JSON: ...`, and alike for B, C and the acknowledgement, checked in that order), when
    /// the exchange A schema has no `$id` string, when the registry that lets exchange C refer to
    /// exchange A cannot take or prepare the exchange A schema, or when a schema does not compile
    /// (`<schema> does not compile: ...`, checked in the order A, B, C, acknowledgement).
    pub fn from_sources(a: &str, b: &str, c: &str, ack: &str) -> Result<Checker, String> {
        let a_doc = parse(a, "exchange A schema")?;
        let b_doc = parse(b, "exchange B schema")?;
        let c_doc = parse(c, "exchange C schema")?;
        let ack_doc = parse(ack, "acknowledgement schema")?;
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
                build(&ack_doc, "acknowledgement schema")?,
            ],
        })
    }

    /// Reads the four schema files from `dir` and compiles them.
    ///
    /// # Errors
    ///
    /// Returns `cannot read <path>: <reason>` for the first of the four schema files, in the order
    /// A, B, C, acknowledgement, that cannot be read, and otherwise the errors of
    /// [`Checker::from_sources`] for the text that was read.
    pub fn from_dir(dir: &Path) -> Result<Checker, String> {
        Checker::from_sources(
            &read_schema(dir, Exchange::A.schema_file())?,
            &read_schema(dir, Exchange::B.schema_file())?,
            &read_schema(dir, Exchange::C.schema_file())?,
            &read_schema(dir, Exchange::Ack.schema_file())?,
        )
    }

    /// The schemas embedded at build time from `schemas/`.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Checker::from_sources`] for the embedded text, which is the same on
    /// every call: the schemas are compiled once. It is returned only by a build whose embedded
    /// schemas are not valid.
    pub fn embedded() -> Result<&'static Checker, String> {
        static EMBEDDED: OnceLock<Result<Checker, String>> = OnceLock::new();
        EMBEDDED
            .get_or_init(|| Checker::from_sources(SCHEMA_A, SCHEMA_B, SCHEMA_C, SCHEMA_ACK))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Validates a record of `exchange`.
    ///
    /// # Errors
    ///
    /// Returns every violation, one per item and ordered by pointer, when the record is refused: it
    /// does not satisfy the schema of `exchange`. A member that is missing from an object that is
    /// itself reported missing is not returned. The rule compares pointers and does not read the
    /// schema; `docs/checker.md` says what that means for a schema with alternative required
    /// members.
    pub fn validate(&self, exchange: Exchange, instance: &Value) -> Result<(), Vec<Violation>> {
        let validator = exchange.pick(&self.validators);
        let mut violations: Vec<Violation> = validator
            .iter_errors(instance)
            .map(|error| violation(&error))
            .collect();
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
        // An object that is reported missing as a whole is not also reported member by member: if
        // a schema required a member of an object beside a group of alternative required members
        // of it, an empty object would be missing the group and the member, and the one line for
        // the object says it. A record then has one line for each item that is wrong.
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

/// Validates a record of `exchange` against the schemas embedded from `schemas/`.
///
/// # Errors
///
/// Returns the violations, which name the missing or wrong items by JSON pointer, when the record
/// is refused, as [`Checker::validate`] does. When the embedded schemas do not compile, no record
/// can be judged, and the result is the one violation of kind [`ViolationKind::Schema`], with an
/// empty pointer and the compile error as its message.
pub fn validate(exchange: Exchange, instance: &Value) -> Result<(), Vec<Violation>> {
    match Checker::embedded() {
        Ok(checker) => checker.validate(exchange, instance),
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

fn violation(error: &ValidationError<'_>) -> Violation {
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
    let reason = reason(error, kind).unwrap_or_else(|| message.clone());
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
        ValidationErrorKind::Not { .. } => Some("is a value that the schema forbids".to_owned()),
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
