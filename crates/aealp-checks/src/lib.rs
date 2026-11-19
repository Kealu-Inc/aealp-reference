//! Repository checks of a checker for records of the AEALP exchanges (version 0.1, Proposed). Each
//! check is one binary under `src/bin/`, started by a shell launcher under `checks/`.

pub mod d2;
pub mod required;
pub mod site;

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// The current time in UTC as an RFC 3339 string with whole seconds, for the date line that every
/// check prints first.
pub fn utc_now_rfc3339() -> String {
    let now = OffsetDateTime::now_utc();
    let now = now.replace_nanosecond(0).unwrap_or(now);
    now.format(&Rfc3339)
        .unwrap_or_else(|e| format!("unknown-time ({e})"))
}
