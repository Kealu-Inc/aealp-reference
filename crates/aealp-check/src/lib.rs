//! Validator for the record formats of this repository's reading of AEALP 0.1.
//!
//! The schemas under `schemas/` are the single source. [`validate`] uses a copy embedded at build
//! time from those files; [`Checker::from_dir`] reads them from a directory at run time.
//!
//! This crate does not claim conformance to AEALP. It checks a record against this repository's
//! schemas.

use std::fmt;
use std::path::Path;
use std::sync::OnceLock;

use jsonschema::error::ValidationErrorKind;
use jsonschema::{Registry, ValidationError, Validator};
use serde_json::Value;

const SCHEMA_A: &str = include_str!("../../../schemas/exchange-a-task.schema.json");
const SCHEMA_B: &str = include_str!("../../../schemas/exchange-b-report.schema.json");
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

    fn index(self) -> usize {
        match self {
            Exchange::A => 0,
            Exchange::B => 1,
            Exchange::C => 2,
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
    pub message: String,
}

impl Violation {
    /// The line the `aealp-check` binary prints for this violation.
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

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.refusal_line())
    }
}

/// The three compiled schemas.
pub struct Checker {
    validators: [Validator; 3],
}

impl Checker {
    /// Compiles the three schemas from their JSON text, in the order A, B, C.
    pub fn from_sources(a: &str, b: &str, c: &str) -> Result<Checker, String> {
        let a_doc = parse(a, "exchange A schema")?;
        let b_doc = parse(b, "exchange B schema")?;
        let c_doc = parse(c, "exchange C schema")?;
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
        })
    }

    /// Reads the three schema files from `dir` and compiles them.
    pub fn from_dir(dir: &Path) -> Result<Checker, String> {
        let read = |exchange: Exchange| {
            let path = dir.join(exchange.schema_file());
            std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))
        };
        Checker::from_sources(
            &read(Exchange::A)?,
            &read(Exchange::B)?,
            &read(Exchange::C)?,
        )
    }

    /// The schemas embedded at build time from `schemas/`.
    pub fn embedded() -> Result<&'static Checker, String> {
        static EMBEDDED: OnceLock<Result<Checker, String>> = OnceLock::new();
        EMBEDDED
            .get_or_init(|| Checker::from_sources(SCHEMA_A, SCHEMA_B, SCHEMA_C))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Validates a record of `exchange`. On refusal, returns every violation, one per item,
    /// ordered by pointer.
    pub fn validate(&self, exchange: Exchange, instance: &Value) -> Result<(), Vec<Violation>> {
        let validator = &self.validators[exchange.index()];
        let mut violations: Vec<Violation> =
            validator.iter_errors(instance).map(violation).collect();
        if violations.is_empty() {
            return Ok(());
        }
        violations.sort_by(|x, y| {
            x.pointer
                .cmp(&y.pointer)
                .then(rank(x.kind).cmp(&rank(y.kind)))
        });
        violations.dedup_by(|later, earlier| later.pointer == earlier.pointer);
        Err(violations)
    }
}

/// Validates a record of `exchange` against the schemas embedded from `schemas/`.
///
/// On refusal, the violations name the missing or wrong items by JSON pointer.
pub fn validate(exchange: Exchange, instance: &Value) -> Result<(), Vec<Violation>> {
    match Checker::embedded() {
        Ok(checker) => checker.validate(exchange, instance),
        Err(message) => Err(vec![Violation {
            pointer: String::new(),
            kind: ViolationKind::Schema,
            message: message.clone(),
        }]),
    }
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
    Violation {
        pointer,
        kind,
        message,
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
