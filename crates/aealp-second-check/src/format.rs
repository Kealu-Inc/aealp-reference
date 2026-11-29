//! The string formats that a schema can name with the `format` keyword, and the test of each.

/// A format that this program knows how to test.
///
/// The schemas use `date-time` only. A schema that names another format is refused when it is compiled, so that
/// a format is never silently left untested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    DateTime,
}

impl Format {
    pub fn from_name(name: &str) -> Option<Format> {
        match name {
            "date-time" => Some(Format::DateTime),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::DateTime => "date-time",
        }
    }

    pub fn accepts(self, text: &str) -> bool {
        match self {
            Format::DateTime => is_date_time(text),
        }
    }
}

/// Tests the `date-time` production of RFC 3339, including the calendar, the clock and the leap second.
///
/// The test is written on bytes because the production allows ASCII only, and a digit of another script must not
/// pass for one.
fn is_date_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    let Some((date, rest)) = split_at_separator(bytes) else {
        return false;
    };
    parse_date(date).is_some() && parse_time_and_offset(rest).is_some()
}

fn split_at_separator(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    match bytes.get(10) {
        Some(b'T' | b't') => Some((bytes.get(..10)?, bytes.get(11..)?)),
        _ => None,
    }
}

fn parse_date(date: &[u8]) -> Option<()> {
    let year = number(date, 0, 4)?;
    let month = number(date, 5, 2)?;
    let day = number(date, 8, 2)?;
    let separators_fit = date.get(4) == Some(&b'-') && date.get(7) == Some(&b'-');
    (separators_fit && (1..=days_in_month(year, month)?).contains(&day)).then_some(())
}

fn days_in_month(year: u32, month: u32) -> Option<u32> {
    let leap_year =
        (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 if leap_year => Some(29),
        2 => Some(28),
        _ => None,
    }
}

fn parse_time_and_offset(rest: &[u8]) -> Option<()> {
    let hour = number(rest, 0, 2)?;
    let minute = number(rest, 3, 2)?;
    let second = number(rest, 6, 2)?;
    if rest.get(2) != Some(&b':') || rest.get(5) != Some(&b':') {
        return None;
    }
    let after_seconds = skip_fraction(rest, 8)?;
    let offset_minutes = parse_offset(rest.get(after_seconds..)?)?;
    let clock_fits = hour < 24 && minute < 60 && second <= 60;
    (clock_fits && (second < 60 || ends_a_utc_day(hour, minute, offset_minutes)?)).then_some(())
}

/// Tells whether a local time falls on the last minute of a day in UTC, the only place where a leap second exists.
fn ends_a_utc_day(hour: u32, minute: u32, offset_minutes: i32) -> Option<bool> {
    let local_minutes = i32::try_from(hour.saturating_mul(60).saturating_add(minute)).ok()?;
    let utc_minutes = local_minutes
        .saturating_sub(offset_minutes)
        .rem_euclid(24 * 60);
    Some(utc_minutes == 23 * 60 + 59)
}

/// Skips an optional fraction of a second that starts at `position` and returns the position after it.
fn skip_fraction(bytes: &[u8], position: usize) -> Option<usize> {
    if bytes.get(position) != Some(&b'.') {
        return Some(position);
    }
    let digits = bytes
        .get(position.saturating_add(1)..)?
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    (digits > 0).then_some(position.saturating_add(1).saturating_add(digits))
}

/// Reads `Z`, `z` or a numeric offset and returns it in minutes east of UTC.
fn parse_offset(bytes: &[u8]) -> Option<i32> {
    match bytes {
        [b'Z' | b'z'] => Some(0),
        [sign @ (b'+' | b'-'), ..] if bytes.len() == 6 && bytes.get(3) == Some(&b':') => {
            let hours = number(bytes, 1, 2)?;
            let minutes = number(bytes, 4, 2)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            let total = i32::try_from(hours.saturating_mul(60).saturating_add(minutes)).ok()?;
            Some(if *sign == b'-' {
                total.saturating_neg()
            } else {
                total
            })
        }
        _ => None,
    }
}

/// Reads `count` ASCII digits that start at `start` as a number. Each call asks for two or four digits, so the
/// saturating forms of the arithmetic never reach their bounds.
fn number(bytes: &[u8], start: usize, count: usize) -> Option<u32> {
    let digits = bytes.get(start..start.saturating_add(count))?;
    digits.iter().try_fold(0u32, |value, byte| {
        let digit = char::from(*byte).to_digit(10)?;
        Some(value.saturating_mul(10).saturating_add(digit))
    })
}

#[cfg(test)]
mod tests;
