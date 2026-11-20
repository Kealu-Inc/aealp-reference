//! Tests of the reading of the arguments.

use super::*;

fn parse_words(words: &[&str]) -> Result<Command, UsageError> {
    parse(words.iter().map(OsString::from))
}

fn request(exchange: Exchange, level: Level, file: &str) -> Command {
    Command::Check(Request {
        exchange,
        level,
        file: PathBuf::from(file),
    })
}

fn message_of(words: &[&str]) -> String {
    match parse_words(words) {
        Ok(command) => panic!("{words:?} should not be taken, and gave {command:?}"),
        Err(problem) => problem.to_string(),
    }
}

#[test]
fn an_exchange_and_a_file_are_enough() {
    assert_eq!(
        parse_words(&["--exchange", "a", "task.json"]),
        Ok(request(Exchange::A, Level::Detailed, "task.json"))
    );
    assert_eq!(
        parse_words(&["--exchange", "c", "handoff.json"]),
        Ok(request(Exchange::C, Level::Detailed, "handoff.json"))
    );
}

#[test]
fn a_report_is_checked_at_the_detailed_level_unless_told_otherwise() {
    assert_eq!(
        parse_words(&["--exchange", "b", "report.json"]),
        Ok(request(Exchange::B, Level::Detailed, "report.json"))
    );
    assert_eq!(
        parse_words(&["--exchange", "b", "--level", "light", "report.json"]),
        Ok(request(Exchange::B, Level::Light, "report.json"))
    );
    assert_eq!(
        parse_words(&["--exchange", "b", "--level", "detailed", "report.json"]),
        Ok(request(Exchange::B, Level::Detailed, "report.json"))
    );
}

#[test]
fn the_options_and_the_file_may_come_in_any_order() {
    let expected = Ok(request(Exchange::B, Level::Light, "r.json"));
    assert_eq!(
        parse_words(&["r.json", "--level", "light", "--exchange", "b"]),
        expected
    );
    assert_eq!(
        parse_words(&["--level", "light", "r.json", "--exchange", "b"]),
        expected
    );
}

#[test]
fn a_level_that_is_given_twice_is_the_last_one() {
    assert_eq!(
        parse_words(&[
            "--exchange",
            "b",
            "--level",
            "light",
            "--level",
            "detailed",
            "r.json"
        ]),
        Ok(request(Exchange::B, Level::Detailed, "r.json"))
    );
    assert_eq!(
        parse_words(&[
            "--exchange",
            "b",
            "--level",
            "detailed",
            "--level",
            "light",
            "r.json"
        ]),
        Ok(request(Exchange::B, Level::Light, "r.json"))
    );
}

#[test]
fn help_ends_the_reading_with_the_usage() {
    assert_eq!(parse_words(&["--help"]), Ok(Command::Help));
    assert_eq!(
        parse_words(&["--exchange", "a", "--help"]),
        Ok(Command::Help)
    );
    assert_eq!(parse_words(&["--help", "--bogus"]), Ok(Command::Help));
}

#[test]
fn an_argument_that_precedes_help_is_still_judged() {
    assert!(message_of(&["--bogus", "--help"]).contains("--bogus"));
}

#[test]
fn no_arguments_is_a_usage_error() {
    assert!(message_of(&[]).contains("--exchange is required"));
}

#[test]
fn a_missing_exchange_is_a_usage_error() {
    assert!(message_of(&["task.json"]).contains("--exchange is required"));
}

#[test]
fn an_exchange_without_its_value_is_a_usage_error() {
    assert!(message_of(&["--exchange"]).contains("--exchange needs a value"));
    assert!(message_of(&["task.json", "--exchange"]).contains("--exchange needs a value"));
}

#[test]
fn an_exchange_that_is_not_a_b_or_c_is_a_usage_error() {
    for value in ["d", "A", "ab", "", "exchange-a"] {
        let message = message_of(&["--exchange", value, "task.json"]);
        assert!(message.contains("is not known"), "{value}: {message}");
    }
}

#[test]
fn an_exchange_that_is_given_twice_is_a_usage_error() {
    assert!(message_of(&["--exchange", "a", "--exchange", "a", "t.json"]).contains("given twice"));
    assert!(message_of(&["--exchange", "a", "--exchange", "b", "t.json"]).contains("given twice"));
}

#[test]
fn a_level_without_its_value_is_a_usage_error() {
    assert!(message_of(&["--exchange", "b", "r.json", "--level"]).contains("--level needs a value"));
}

#[test]
fn a_level_that_is_neither_light_nor_detailed_is_a_usage_error() {
    for value in ["medium", "Light", "", "detail"] {
        let message = message_of(&["--exchange", "b", "--level", value, "r.json"]);
        assert!(message.contains("is not known"), "{value}: {message}");
    }
}

#[test]
fn a_level_with_exchange_a_or_c_is_a_usage_error_even_when_it_is_the_default() {
    for exchange in ["a", "c"] {
        for level in ["light", "detailed"] {
            let message = message_of(&["--exchange", exchange, "--level", level, "f.json"]);
            assert!(
                message.contains("applies to exchange b only"),
                "{exchange} {level}: {message}"
            );
        }
    }
}

#[test]
fn a_level_that_comes_before_the_exchange_is_judged_against_it() {
    assert!(
        message_of(&["--level", "light", "--exchange", "a", "f.json"]).contains("exchange b only")
    );
}

#[test]
fn a_missing_file_is_a_usage_error() {
    assert!(message_of(&["--exchange", "a"]).contains("file to check is required"));
}

#[test]
fn two_files_are_a_usage_error() {
    assert!(message_of(&["--exchange", "a", "one.json", "two.json"]).contains("Only one file"));
}

#[test]
fn an_option_that_is_not_known_is_a_usage_error() {
    for option in ["--bogus", "-h", "-x", "--exchange=a", "--"] {
        let message = message_of(&["--exchange", "a", option, "f.json"]);
        assert!(message.contains(option), "{option}: {message}");
    }
}

#[test]
fn a_single_dash_is_a_file_name() {
    assert_eq!(
        parse_words(&["--exchange", "a", "-"]),
        Ok(request(Exchange::A, Level::Detailed, "-"))
    );
}

#[test]
fn an_argument_that_is_not_utf_8_is_a_usage_error() {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let broken = OsString::from_vec(vec![0x66, 0xff, 0x66]);
        let result = parse([OsString::from("--exchange"), OsString::from("a"), broken]);
        let message = result.expect_err("the argument is not UTF-8").to_string();
        assert!(message.contains("not valid UTF-8"), "{message}");
    }
}

#[test]
fn every_message_is_a_sentence_that_points_to_the_usage() {
    let message = message_of(&[]);
    assert!(
        message.ends_with("Run with --help for the usage."),
        "{message}"
    );
}

#[test]
fn the_usage_names_every_option() {
    for word in [
        "--exchange",
        "--level",
        "--help",
        "light",
        "detailed",
        "exit",
    ] {
        assert!(USAGE.contains(word), "the usage does not mention {word}");
    }
}
