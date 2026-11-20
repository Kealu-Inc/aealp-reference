//! The command line: what the program takes, how it reads its arguments and what it says when they are wrong.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

use crate::exchange::{Exchange, Level};

pub const USAGE: &str = "\
Usage: aealp-second-check --exchange a|b|c [--level light|detailed] <file>

Checks one JSON record against the rules of an AEALP exchange, version 0.1.

Options:
  --exchange a|b|c        The exchange whose rules apply: a for a task with its Policy Package,
                          b for a report with its Evidence Record, c for a handoff.
  --level light|detailed  The level at which a report is checked. It applies to exchange b only.
                          The default is detailed. When it is given twice, the last one applies.
  --help                  Print this usage and exit.

When the record is accepted, the program prints accepted and exits 0. When it is refused, the program
prints one line for each refused item and exits 1. When the command line is wrong, or the file cannot be
read or is not JSON, the program prints an error on standard error and exits 2.
";

/// What the arguments ask the program to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Check(Request),
}

/// A record to check, and the rules to check it against.
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub exchange: Exchange,
    pub level: Level,
    pub file: PathBuf,
}

/// A command line that the program does not take.
#[derive(Debug, PartialEq, Eq)]
pub struct UsageError(String);

impl UsageError {
    fn new(message: &str) -> Self {
        Self(message.to_string())
    }
}

impl fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} Run with --help for the usage.", self.0)
    }
}

/// Reads the arguments in order. The first fault ends the reading, and `--help` ends it with the usage.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, UsageError> {
    let mut words = Vec::new();
    for arg in args {
        let word = arg
            .into_string()
            .map_err(|_| UsageError::new("An argument is not valid UTF-8."))?;
        words.push(word);
    }
    let mut draft = Draft::default();
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--help" => return Ok(Command::Help),
            "--exchange" => draft.take_exchange(words.next())?,
            "--level" => draft.take_level(words.next())?,
            option if option.starts_with('-') && option != "-" => {
                return Err(UsageError(format!("The option {option} is not known.")));
            }
            _ => draft.take_file(word)?,
        }
    }
    draft.finish()
}

/// The arguments read so far.
#[derive(Default)]
struct Draft {
    exchange: Option<Exchange>,
    level: Option<Level>,
    file: Option<String>,
}

impl Draft {
    /// An exchange that is given twice is refused, because two exchanges cannot both be the one to check against.
    fn take_exchange(&mut self, value: Option<String>) -> Result<(), UsageError> {
        let value = value
            .ok_or_else(|| UsageError::new("The option --exchange needs a value: a, b or c."))?;
        let exchange = Exchange::from_flag(&value).ok_or_else(|| {
            UsageError(format!("The exchange {value} is not known: use a, b or c."))
        })?;
        match self.exchange.replace(exchange) {
            Some(_) => Err(UsageError::new("The option --exchange is given twice.")),
            None => Ok(()),
        }
    }

    /// A level that is given twice is the last one, as the specification says.
    fn take_level(&mut self, value: Option<String>) -> Result<(), UsageError> {
        let value = value.ok_or_else(|| {
            UsageError::new("The option --level needs a value: light or detailed.")
        })?;
        let level = Level::from_flag(&value).ok_or_else(|| {
            UsageError(format!(
                "The level {value} is not known: use light or detailed."
            ))
        })?;
        self.level = Some(level);
        Ok(())
    }

    fn take_file(&mut self, value: String) -> Result<(), UsageError> {
        match self.file.replace(value) {
            Some(_) => Err(UsageError::new("Only one file can be checked at a time.")),
            None => Ok(()),
        }
    }

    fn finish(self) -> Result<Command, UsageError> {
        let exchange = self
            .exchange
            .ok_or_else(|| UsageError::new("The option --exchange is required."))?;
        if self.level.is_some() && exchange != Exchange::B {
            return Err(UsageError::new(
                "The option --level applies to exchange b only.",
            ));
        }
        let file = self
            .file
            .ok_or_else(|| UsageError::new("A file to check is required."))?;
        Ok(Command::Check(Request {
            exchange,
            level: self.level.unwrap_or(Level::Detailed),
            file: PathBuf::from(file),
        }))
    }
}

#[cfg(test)]
mod tests;
