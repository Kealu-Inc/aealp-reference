//! The judgement of one record: it loads the schemas and the names of the exchange and returns the verdict.

use std::fmt;

use serde_json::Value;

use crate::exchange::{Exchange, Level, SCHEMA_SOURCES};
use crate::interpret;
use crate::names::{Names, NamesError};
use crate::report;
use crate::schema::{Registry, SchemaError};

/// What the validator says about a record.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Accepted,
    /// One line for each refused item, in the order in which they are printed.
    Refused(Vec<String>),
}

/// A fault in the schemas or the name lists that are built into the program, never in the record.
#[derive(Debug)]
pub struct CheckError(String);

impl fmt::Display for CheckError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<SchemaError> for CheckError {
    fn from(problem: SchemaError) -> Self {
        CheckError(format!("the built-in schemas cannot be used: {problem}"))
    }
}

impl From<NamesError> for CheckError {
    fn from(problem: NamesError) -> Self {
        CheckError(format!("the built-in name lists cannot be used: {problem}"))
    }
}

pub fn judge(record: &Value, exchange: Exchange, level: Level) -> Result<Verdict, CheckError> {
    let registry = Registry::compile(&SCHEMA_SOURCES)?;
    let names = Names::load(exchange)?;
    let root = registry.root(exchange.schema_index(level)).ok_or_else(|| {
        CheckError("the built-in schemas lack the schema of the exchange".to_string())
    })?;
    let violations = interpret::validate(&registry, root, record);
    let lines = report::lines(violations, &names);
    Ok(if lines.is_empty() {
        Verdict::Accepted
    } else {
        Verdict::Refused(lines)
    })
}

#[cfg(test)]
mod tests;
