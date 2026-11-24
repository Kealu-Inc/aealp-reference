//! The exchanges that the command line names, and the schemas and name lists that are built in.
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
        "/../../schemas/exchange-c-handoff.schema.json"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../schemas/exchange-ack-acknowledgement.schema.json"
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

/// A kind of record that the command line names: one of the three exchanges, or the acknowledgement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exchange {
    A,
    B,
    C,
    /// The acknowledgement that a receiving agent returns about a Policy Package.
    Ack,
}

impl Exchange {
    pub fn from_flag(text: &str) -> Option<Exchange> {
        match text {
            "a" => Some(Exchange::A),
            "b" => Some(Exchange::B),
            "c" => Some(Exchange::C),
            "ack" => Some(Exchange::Ack),
            _ => None,
        }
    }

    /// The key under which the name lists keep the items of this exchange.
    pub fn letter(self) -> &'static str {
        match self {
            Exchange::A => "A",
            Exchange::B => "B",
            Exchange::C => "C",
            Exchange::Ack => "ACK",
        }
    }

    /// The position in `SCHEMA_SOURCES` of the schema that judges this exchange.
    pub fn schema_index(self) -> usize {
        match self {
            Exchange::A => 0,
            Exchange::B => 1,
            Exchange::C => 2,
            Exchange::Ack => 3,
        }
    }
}
