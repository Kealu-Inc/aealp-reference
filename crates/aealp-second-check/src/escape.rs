//! A message written on one line.
//!
//! A name that the program prints comes from the command line or from the file system, and it can
//! hold a newline. A message that holds it as it is would start a line of its own, and a reader of
//! standard error would take that line for another message. So every control character of a message
//! is written out, and so are U+2028 and U+2029, which are not control characters but which a reader
//! that splits lines splits at too.

use std::fmt::Write;

/// `text` with a newline written `\n`, a carriage return `\r`, any other control character `\xNN`
/// (two lower-case hexadecimal digits) and U+2028 and U+2029 `\u{2028}` and `\u{2029}`. A backslash
/// stays as it is, because a message holds backslashes of its own.
pub fn on_one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                // Writing to a `String` cannot fail.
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
mod tests;
