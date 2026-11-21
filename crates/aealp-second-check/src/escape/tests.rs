use super::on_one_line;

#[test]
fn a_newline_and_a_carriage_return_are_written_out() {
    assert_eq!(on_one_line("a\nb\rc"), "a\\nb\\rc");
}

#[test]
fn every_other_control_character_is_written_with_two_hexadecimal_digits() {
    assert_eq!(
        on_one_line("a\u{0}b\tc\u{1b}d\u{7f}e\u{85}f"),
        "a\\x00b\\x09c\\x1bd\\x7fe\\x85f"
    );
}

#[test]
fn the_line_and_paragraph_separators_are_written_out() {
    assert_eq!(on_one_line("a\u{2028}b\u{2029}c"), "a\\u{2028}b\\u{2029}c");
}

#[test]
fn text_without_them_is_left_as_it_is_and_a_backslash_stays() {
    for text in [
        "",
        "The option -x is not known.",
        "ü/日本 a\\b",
        "a\u{2027}b\u{202a}c",
    ] {
        assert_eq!(on_one_line(text), text);
    }
}
