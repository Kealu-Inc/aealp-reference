//! The exchanges and levels that the command line names, and the schemas and name lists that are built in.
//!
//! The schemas and the two lists are read from the repository when the program is built, so that they stay the
//! single source of every rule and every name.

/// The schemas, in the order in which `Exchange::schema_index` counts them.
pub const SCHEMA_SOURCES: [&str; 4] = [
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../schemas/exchange-a-task.schema.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../schemas/exchange-b-report.schema.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../schemas/exchange-b-report-light.schema.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../schemas/exchange-c-handoff.schema.json"
    )),
];

/// The items that the site states, then the items that this repository chose.
pub const NAME_SOURCES: [&str; 2] = [
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../checks/site-items.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../checks/chosen-items.json"
    )),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exchange {
    A,
    B,
    C,
}

impl Exchange {
    pub fn from_flag(text: &str) -> Option<Exchange> {
        match text {
            "a" => Some(Exchange::A),
            "b" => Some(Exchange::B),
            "c" => Some(Exchange::C),
            _ => None,
        }
    }

    /// The key under which the name lists keep the items of this exchange.
    pub fn letter(self) -> &'static str {
        match self {
            Exchange::A => "A",
            Exchange::B => "B",
            Exchange::C => "C",
        }
    }

    /// The position in `SCHEMA_SOURCES` of the schema that judges this exchange at this level.
    pub fn schema_index(self, level: Level) -> usize {
        match (self, level) {
            (Exchange::A, Level::Light | Level::Detailed) => 0,
            (Exchange::B, Level::Detailed) => 1,
            (Exchange::B, Level::Light) => 2,
            (Exchange::C, Level::Light | Level::Detailed) => 3,
        }
    }
}

/// The level at which a report is checked. The other exchanges have one level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Light,
    Detailed,
}

impl Level {
    pub fn from_flag(text: &str) -> Option<Level> {
        match text {
            "light" => Some(Level::Light),
            "detailed" => Some(Level::Detailed),
            _ => None,
        }
    }
}
