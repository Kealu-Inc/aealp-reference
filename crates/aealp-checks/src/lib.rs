//! Repository checks of a checker for records of the AEALP exchanges (version 0.1, Proposed). Each
//! check is one binary under `src/bin/`. The checks D2 to D5 are started by a shell launcher under
//! `checks/`: [`d2`] runs the validator over the examples, [`d3`] runs its command line over the
//! cases of exchanges A and C, and [`d4`] does the same for the reports of exchange B at both
//! levels. [`d5`] runs a second program, written apart from the first, over the same cases and
//! compares its verdicts with the checker's. [`d6`] runs the installer of the skill through
//! `install.sh` under an empty home, and its binary `d6-install` has no launcher under `checks/`.
//! [`pins`] measures which value-level constraints of the schemas those cases pin, and the program
//! `pins` prints it.

pub mod d2;
pub mod d3;
pub mod d4;
pub mod d5;
pub mod d6;
pub mod pins;
mod pointer;
pub mod required;
pub mod sha256;
pub mod site;

use std::fmt::Write;
use std::path::Path;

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

/// `text` with every control character written out, and a backslash doubled, so that what a check
/// prints of a file name cannot start a line of its own or be read as another line. A newline is
/// `\n`, a carriage return `\r`, another control character `\xNN` (two lower-case hexadecimal
/// digits) and a backslash `\\`. The doubled backslash keeps the output unambiguous: a name that
/// holds the two characters `\n` is written `\\n`.
pub fn escape_name(text: &str) -> String {
    escape(text, true)
}

/// A path as a check prints it: [`escape_name`] of its lossy text.
pub fn show_path(path: &Path) -> String {
    escape_name(&path.display().to_string())
}

/// `text` with every control character written out as [`escape_name`] does and the backslashes
/// left as they are. It is for a line that is already composed, where a backslash may be the
/// message's own.
pub fn escape_controls(text: &str) -> String {
    escape(text, false)
}

fn escape(text: &str, backslash: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' if backslash => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                // `write!` to a `String` cannot fail.
                let _ = write!(out, "\\x{:02x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{escape_controls, escape_name, show_path};
    use std::path::Path;

    #[test]
    fn control_characters_and_backslashes_are_written_out() {
        assert_eq!(escape_name("a\nb"), "a\\nb");
        assert_eq!(escape_name("a\rb"), "a\\rb");
        assert_eq!(escape_name("a\u{1b}[31mb"), "a\\x1b[31mb");
        assert_eq!(
            escape_name("a\u{0}b\u{7f}c\u{85}d\te"),
            "a\\x00b\\x7fc\\x85d\\x09e"
        );
        assert_eq!(escape_name("a\\nb"), "a\\\\nb");
        assert_eq!(escape_name("a\\b"), "a\\\\b");
    }

    #[test]
    fn a_name_without_them_is_left_as_it_is() {
        for name in ["task-original.json", "a b/c.json", "ü/日本.json", ""] {
            assert_eq!(escape_name(name), name);
        }
    }

    #[test]
    fn a_path_is_escaped_as_a_name() {
        assert_eq!(
            show_path(Path::new("examples/a\nD2 passes: x.json")),
            "examples/a\\nD2 passes: x.json"
        );
    }

    #[test]
    fn a_composed_line_keeps_its_backslashes() {
        assert_eq!(escape_controls("a\\d\nb\u{1}"), "a\\d\\nb\\x01");
    }
}
