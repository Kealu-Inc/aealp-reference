//! Tests of the `date-time` format, which is the one format that the schemas name.

use super::*;

fn accepted(text: &str) -> bool {
    Format::DateTime.accepts(text)
}

#[test]
fn the_format_is_found_by_the_name_that_a_schema_uses() {
    assert_eq!(Format::from_name("date-time"), Some(Format::DateTime));
    assert_eq!(Format::DateTime.name(), "date-time");
    assert_eq!(Format::from_name("date"), None);
}

#[test]
fn a_date_time_in_utc_is_accepted() {
    assert!(accepted("2026-11-19T10:00:00Z"));
    assert!(accepted("0000-01-01T00:00:00Z"));
    assert!(accepted("9999-12-31T23:59:59Z"));
}

#[test]
fn the_letters_may_be_lower_case() {
    assert!(accepted("2026-11-19t10:00:00z"));
}

#[test]
fn a_fraction_of_a_second_needs_digits() {
    assert!(accepted("2026-11-19T10:00:00.5Z"));
    assert!(accepted("2026-11-19T10:00:00.123456789Z"));
    assert!(!accepted("2026-11-19T10:00:00.Z"));
}

#[test]
fn a_numeric_offset_is_accepted_when_it_is_a_clock_offset() {
    assert!(accepted("2026-11-19T10:00:00+01:00"));
    assert!(accepted("2026-11-19T10:00:00-12:30"));
    assert!(accepted("2026-11-19T10:00:00+23:59"));
    assert!(!accepted("2026-11-19T10:00:00+24:00"));
    assert!(!accepted("2026-11-19T10:00:00+01:60"));
    assert!(!accepted("2026-11-19T10:00:00+0100"));
    assert!(!accepted("2026-11-19T10:00:00+01"));
}

#[test]
fn the_offset_is_required() {
    assert!(!accepted("2026-11-19T10:00:00"));
    assert!(!accepted("2026-11-19T10:00:00.5"));
}

#[test]
fn the_months_and_days_of_the_calendar_are_kept() {
    assert!(!accepted("2026-13-45T10:00:00Z"));
    assert!(!accepted("2026-00-10T10:00:00Z"));
    assert!(!accepted("2026-01-00T10:00:00Z"));
    assert!(accepted("2026-01-31T10:00:00Z"));
    assert!(!accepted("2026-04-31T10:00:00Z"));
    assert!(!accepted("2026-02-29T10:00:00Z"));
}

#[test]
fn a_leap_day_exists_in_a_leap_year_only() {
    assert!(accepted("2024-02-29T10:00:00Z"));
    assert!(accepted("2000-02-29T10:00:00Z"));
    assert!(!accepted("2100-02-29T10:00:00Z"));
    assert!(!accepted("2023-02-29T10:00:00Z"));
}

#[test]
fn the_clock_is_kept() {
    assert!(accepted("2026-11-19T23:59:59Z"));
    assert!(!accepted("2026-11-19T24:00:00Z"));
    assert!(!accepted("2026-11-19T10:60:00Z"));
    assert!(!accepted("2026-11-19T10:00:61Z"));
}

#[test]
fn a_leap_second_is_accepted_only_at_the_end_of_a_day_in_utc() {
    assert!(accepted("2016-12-31T23:59:60Z"));
    assert!(accepted("2017-01-01T00:59:60+01:00"));
    assert!(accepted("2016-12-31T15:59:60-08:00"));
    assert!(!accepted("2026-11-19T10:00:60Z"));
    assert!(!accepted("2016-12-31T23:58:60Z"));
    assert!(!accepted("2016-12-31T23:59:60+01:00"));
}

#[test]
fn the_separator_between_the_date_and_the_time_is_a_letter_t() {
    assert!(!accepted("2026-11-19 10:00:00Z"));
    assert!(!accepted("2026-11-19_10:00:00Z"));
}

#[test]
fn the_punctuation_of_the_date_and_the_clock_is_kept() {
    assert!(!accepted("2026/11/19T10:00:00Z"));
    assert!(!accepted("2026-11-19T10-00-00Z"));
    assert!(!accepted("2026-1119T10:00:00Z"));
}

#[test]
fn a_digit_of_another_script_is_not_a_digit() {
    assert!(!accepted("\u{FF12}026-11-19T10:00:00Z"));
    assert!(!accepted("2026-11-19T\u{0661}0:00:00Z"));
}

#[test]
fn text_that_is_cut_short_or_has_a_tail_is_refused() {
    assert!(!accepted(""));
    assert!(!accepted("2026-11-19"));
    assert!(!accepted("2026-11-19T"));
    assert!(!accepted("2026-11-19T10:00"));
    assert!(!accepted("2026-11-19T10:00:00Zx"));
    assert!(!accepted(" 2026-11-19T10:00:00Z"));
    assert!(!accepted("not a date"));
}
