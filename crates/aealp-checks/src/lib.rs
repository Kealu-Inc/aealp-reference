//! Repository checks of a checker for records of the AEALP exchanges (version 0.1, Proposed). Each
//! check is one binary under `src/bin/`, started with `cargo run -q -p aealp-checks --bin <name>`
//! from the repository root: [`d2`] runs the validator over the examples, [`d3`] runs its command
//! line over the cases of exchanges A and C, and [`d4`] does the same for the reports of exchange B.
//! [`d5`] runs a second program, written apart from the first, over the same cases and over those
//! of the acknowledgement, and compares its verdicts with the checker's. [`d6`] runs the installer
//! of the skill, `cargo run -q -p aealp-install --`, under an empty home, and its binary
//! `d6-install` runs only those four steps. [`trials`] runs an agent with the skill and an agent
//! without it on three prompts and checks what they write. The program `d6` runs the four steps of
//! [`d6`] and then [`trials`]. [`sessions`] runs 18 agent sessions with the skill and keeps the text
//! of each for a reader, and the program `d6-sessions` runs it. [`d7`] runs the programs D3 to D6 one
//! after the other. [`pins`] measures which value-level constraints of the schemas those cases pin,
//! and the program `pins` prints it. [`lint`] is the lint gate, which runs the formatting check,
//! clippy and the dependency audit, and the program `lint` runs it.
//!
//! A program exits 0 when its condition holds, 1 when it does not, and 2 when it cannot measure. A
//! program cannot report its own failed build, so a reader of a run reads any exit code other than 0
//! and 1 as 2: a failed build exits 101.
//!
//! What D2 to D5 read the cases with (the listing of a directory, the loading of a file, the
//! findings and the report) is in the private module `corpus`, and `d2::Report`, `d3::Report`,
//! `d4::Report` and `d5::Report` are its one report type, which `d7::Report` is as well.

pub mod chosen;
mod corpus;
pub mod d2;
pub mod d3;
pub mod d4;
pub mod d5;
pub mod d6;
pub mod d7;
pub mod lint;
pub mod pins;
mod pointer;
pub mod required;
pub mod sessions;
pub mod sha256;
pub mod site;
pub mod trials;

use std::ffi::OsString;
use std::fmt::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// The time `wait` from now. A wait that the clock cannot add to the time now is no wait, so the
/// time is now.
pub(crate) fn after(wait: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(wait).unwrap_or(now)
}

/// The current time in UTC as an RFC 3339 string with whole seconds, for the date line that every
/// check prints first.
#[must_use]
pub fn utc_now_rfc3339() -> String {
    let now = OffsetDateTime::now_utc();
    let now = now.replace_nanosecond(0).unwrap_or(now);
    now.format(&Rfc3339)
        .unwrap_or_else(|e| format!("unknown-time ({e})"))
}

/// The arguments of the running program after its name, each as text, for a check that takes
/// `--root` and its other options. An argument that is not valid UTF-8 is an error that names it,
/// and the check prints it as `unmeasured:` and exits 2 instead of panicking.
///
/// # Errors
///
/// Returns `an argument is not valid UTF-8: ` and the first such argument as `Debug` writes it.
pub fn arguments() -> Result<Vec<String>, String> {
    utf8_arguments(std::env::args_os().skip(1))
}

#[expect(
    clippy::unnecessary_debug_formatting,
    reason = "the error text shows the bytes of an argument that is not UTF-8 as Debug escapes them, which Display of the lossy text would replace with U+FFFD"
)]
fn utf8_arguments(args: impl IntoIterator<Item = OsString>) -> Result<Vec<String>, String> {
    args.into_iter()
        .map(|arg| {
            arg.into_string()
                .map_err(|arg| format!("an argument is not valid UTF-8: {arg:?}"))
        })
        .collect()
}

/// `text` with every control character written out, and a backslash doubled, so that what a check
/// prints of a file name cannot start a line of its own or be read as another line. A newline is
/// `\n`, a carriage return `\r`, another control character `\xNN` (two lower-case hexadecimal
/// digits) and a backslash `\\`. U+2028 and U+2029 are not control characters, but a reader that
/// splits lines splits them too, so they are written `\u{2028}` and `\u{2029}`. The doubled
/// backslash keeps the output unambiguous: a name that holds the two characters `\n` is written
/// `\\n`.
#[must_use]
pub fn escape_name(text: &str) -> String {
    escape(text, true)
}

/// A path as a check prints it: [`escape_name`] of its lossy text.
#[must_use]
pub fn show_path(path: &Path) -> String {
    escape_name(&path.display().to_string())
}

/// `text` with every control character written out as [`escape_name`] does and the backslashes
/// left as they are. It is for a line that is already composed, where a backslash may be the
/// message's own.
#[must_use]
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
            c @ ('\u{2028}' | '\u{2029}') => {
                let _ = write!(out, "\\u{{{:04x}}}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{after, escape_controls, escape_name, show_path, utf8_arguments};
    use std::ffi::OsString;
    use std::path::Path;
    use std::time::{Duration, Instant};

    #[test]
    fn arguments_that_are_text_are_returned_in_order() {
        let args = ["--root", "a b", ""].map(OsString::from);
        assert_eq!(
            utf8_arguments(args),
            Ok(vec!["--root".to_owned(), "a b".to_owned(), String::new()])
        );
        assert_eq!(utf8_arguments(Vec::new()), Ok(Vec::new()));
    }

    #[cfg(unix)]
    #[test]
    fn an_argument_that_is_not_utf_8_is_an_error_that_names_it() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(b"a\xffb".to_vec());
        assert_eq!(
            utf8_arguments(vec![OsString::from("--root"), bad]),
            Err("an argument is not valid UTF-8: \"a\\xFFb\"".to_owned())
        );
    }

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
    fn the_line_and_paragraph_separators_are_written_out_too() {
        assert_eq!(escape_name("a\u{2028}b\u{2029}c"), "a\\u{2028}b\\u{2029}c");
        assert_eq!(
            escape_controls("a\u{2028}b\u{2029}c"),
            "a\\u{2028}b\\u{2029}c"
        );
        // The characters next to them in the table of Unicode are left as they are.
        assert_eq!(escape_name("a\u{2027}b\u{202a}c"), "a\u{2027}b\u{202a}c");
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

    #[test]
    fn a_wait_that_the_clock_cannot_add_to_the_time_now_is_no_wait() {
        let before = Instant::now();
        let time = after(Duration::MAX);
        let then = Instant::now();
        assert!(
            before <= time && time <= then,
            "the time is not the time now"
        );
    }

    #[test]
    fn a_wait_that_the_clock_can_add_ends_that_long_from_now() {
        let before = Instant::now();
        let wait = Duration::from_secs(30);
        let earliest = before.checked_add(wait).unwrap();
        let time = after(wait);
        assert!(time >= earliest, "the wait ends too soon");
        assert!(
            time <= Instant::now().checked_add(wait).unwrap(),
            "the wait ends too late"
        );
    }

    #[test]
    fn each_unicode_scalar_value_is_written_out_as_the_doc_comment_says() {
        // Each scalar value on its own. The surrogates are no `char`, so the values are the 0x110000
        // of the range less the 0x800 of them.
        let scalars: Vec<(u32, char)> = (0..=0x0010_FFFF_u32)
            .filter_map(|code| char::from_u32(code).map(|c| (code, c)))
            .collect();
        assert_eq!(scalars.len(), 1_112_064);
        for (code, c) in scalars {
            let text = c.to_string();
            let name = escape_name(&text);
            let controls = escape_controls(&text);
            for out in [&name, &controls] {
                assert!(
                    !out.chars()
                        .any(|o| o.is_control() || o == '\u{2028}' || o == '\u{2029}'),
                    "U+{code:04X}: {out:?} holds a control character or a line separator"
                );
            }
            // The form of `escape_name` and the form of `escape_controls`.
            let (name_wanted, controls_wanted) = match c {
                '\\' => ("\\\\".to_owned(), "\\".to_owned()),
                '\n' => ("\\n".to_owned(), "\\n".to_owned()),
                '\r' => ("\\r".to_owned(), "\\r".to_owned()),
                c if c.is_control() => {
                    let form = format!("\\x{code:02x}");
                    (form.clone(), form)
                }
                '\u{2028}' => ("\\u{2028}".to_owned(), "\\u{2028}".to_owned()),
                '\u{2029}' => ("\\u{2029}".to_owned(), "\\u{2029}".to_owned()),
                other => (other.to_string(), other.to_string()),
            };
            assert_eq!(name, name_wanted, "escape_name of U+{code:04X}");
            assert_eq!(controls, controls_wanted, "escape_controls of U+{code:04X}");
        }
    }
}
