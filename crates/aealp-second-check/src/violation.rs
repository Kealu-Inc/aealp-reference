//! The vocabulary of a refusal: where in a record a rule was broken, what kind of break it was, and the words for it.

use std::fmt;

use serde_json::Value;

use crate::format::Format;
use crate::schema::TypeName;

/// One step from a value to a value inside it.
///
/// Keys and indexes are kept apart so that a name can be given to a list entry without
/// confusing it with an object member whose key happens to be a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Key(String),
    Index(usize),
}

/// The location of a value inside a record, from the record itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Path {
    steps: Vec<Step>,
}

impl Path {
    pub fn root() -> Self {
        Self::default()
    }

    pub fn push_key(&mut self, key: &str) {
        self.steps.push(Step::Key(key.to_string()));
    }

    pub fn push_index(&mut self, index: usize) {
        self.steps.push(Step::Index(index));
    }

    pub fn pop(&mut self) {
        self.steps.pop();
    }

    /// The path of a member of the value at this path, without changing this path.
    pub fn with_key(&self, key: &str) -> Path {
        let mut child = self.clone();
        child.push_key(key);
        child
    }

    pub fn is_root(&self) -> bool {
        self.steps.is_empty()
    }

    /// Whether this path lies strictly inside the value at the other path.
    pub fn is_below(&self, other: &Path) -> bool {
        self.steps.len() > other.steps.len() && self.steps.starts_with(&other.steps)
    }

    /// The JSON pointer of the location, with the real index of every list entry.
    pub fn pointer(&self) -> String {
        self.render(false)
    }

    /// The JSON pointer with `0` for the index of every list entry, which is the form that the name lists use.
    pub fn normalized_pointer(&self) -> String {
        self.render(true)
    }

    fn render(&self, normalize_indexes: bool) -> String {
        let mut text = String::new();
        for step in &self.steps {
            text.push('/');
            match step {
                Step::Key(key) => text.push_str(&key.replace('~', "~0").replace('/', "~1")),
                Step::Index(_) if normalize_indexes => text.push('0'),
                Step::Index(index) => text.push_str(&index.to_string()),
            }
        }
        text
    }
}

/// Why a value is wrong, in the words that the validator prints after the name of the item.
#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    ExpectedType(TypeName),
    ExpectedValue(Value),
    ExpectedOneOf(Vec<Value>),
    PatternMismatch(String),
    TooShort { minimum: usize },
    TooFewItems { minimum: usize },
    NotValidFormat(Format),
    NoAlternativeMatched,
    ForbiddenValue,
    UnresolvedReference(String),
}

impl Reason {
    /// The rank that decides which reason is printed when one value breaks several rules: a smaller number wins.
    ///
    /// The type comes first because every other rule presupposes it. The shape of a string comes before its
    /// meaning, so a text that is not even shaped like a date-time is reported for its shape.
    fn precedence(&self) -> u8 {
        match self {
            Reason::ExpectedType(_) => 0,
            Reason::ExpectedValue(_) => 1,
            Reason::ExpectedOneOf(_) => 2,
            Reason::PatternMismatch(_) => 3,
            Reason::TooShort { .. } => 4,
            Reason::TooFewItems { .. } => 5,
            Reason::NotValidFormat(_) => 6,
            Reason::NoAlternativeMatched => 7,
            Reason::ForbiddenValue => 8,
            Reason::UnresolvedReference(_) => 9,
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::ExpectedType(type_name) => write!(formatter, "expected {}", type_name.name()),
            Reason::ExpectedValue(value) => write!(formatter, "expected the value {value}"),
            Reason::ExpectedOneOf(values) => {
                let listed: Vec<String> = values.iter().map(Value::to_string).collect();
                write!(formatter, "expected one of {}", listed.join(", "))
            }
            Reason::PatternMismatch(pattern) => {
                write!(formatter, "does not match the pattern {pattern}")
            }
            Reason::TooShort { minimum } => {
                write!(formatter, "is shorter than {minimum} characters")
            }
            Reason::TooFewItems { minimum } => {
                write!(formatter, "has fewer than {minimum} entries")
            }
            Reason::NotValidFormat(format) => {
                write!(formatter, "is not a valid {}", format.name())
            }
            Reason::NoAlternativeMatched => {
                write!(formatter, "is not valid under any of the alternatives")
            }
            Reason::ForbiddenValue => write!(formatter, "is a value that the schema forbids"),
            Reason::UnresolvedReference(target) => {
                write!(
                    formatter,
                    "refers to the schema {target}, which does not exist"
                )
            }
        }
    }
}

/// What kind of break a violation is, which decides the form of the printed line.
#[derive(Debug, Clone, PartialEq)]
pub enum Finding {
    /// Printed as `missing <item>`, for an item that is absent.
    Missing,
    /// Printed as `missing <item> (empty)`. A string or a list of length zero is told apart from a value that
    /// is merely wrong, because the item is there and says nothing.
    Empty,
    /// Printed as `invalid <item>: <reason>`, for an item that is present with a value that breaks a rule.
    Invalid(Reason),
}

impl Finding {
    /// A smaller pair wins when one location breaks several rules.
    pub fn precedence(&self) -> (u8, u8) {
        match self {
            Finding::Missing => (0, 0),
            Finding::Empty => (1, 0),
            Finding::Invalid(reason) => (2, reason.precedence()),
        }
    }
}

/// A rule that a record breaks, at the place where it breaks it.
#[derive(Debug, Clone, PartialEq)]
pub struct Violation {
    pub path: Path,
    pub finding: Finding,
}

impl Violation {
    pub fn new(path: &Path, finding: Finding) -> Self {
        Self {
            path: path.clone(),
            finding,
        }
    }

    pub fn invalid(path: &Path, reason: Reason) -> Self {
        Self::new(path, Finding::Invalid(reason))
    }
}

#[cfg(test)]
mod tests;
