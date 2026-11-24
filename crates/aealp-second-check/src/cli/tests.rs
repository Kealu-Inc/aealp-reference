//! Tests of the reading of the arguments.

use super::*;

fn parse_words(words: &[&str]) -> Result<Command, UsageError> {
    parse(words.iter().map(OsString::from))
}

/// The word that an option of an earlier version of this program began with. The program takes no such option.
const REMOVED_OPTION: &str = "--level";

fn request(exchange: Exchange, file: &str) -> Command {
    Command::Check(Request {
        exchange,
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
        Ok(request(Exchange::A, "task.json"))
    );
    assert_eq!(
        parse_words(&["--exchange", "c", "handoff.json"]),
        Ok(request(Exchange::C, "handoff.json"))
    );
}

#[test]
fn a_report_is_checked_against_its_exchange() {
    assert_eq!(
        parse_words(&["--exchange", "b", "report.json"]),
        Ok(request(Exchange::B, "report.json"))
    );
}

#[test]
fn the_options_and_the_file_may_come_in_any_order() {
    let expected = Ok(request(Exchange::B, "r.json"));
    assert_eq!(parse_words(&["r.json", "--exchange", "b"]), expected);
    assert_eq!(parse_words(&["--exchange", "b", "r.json"]), expected);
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
fn an_exchange_that_is_not_a_b_c_or_ack_is_a_usage_error() {
    for value in [
        "d",
        "A",
        "ab",
        "",
        "exchange-a",
        "Ack",
        "ACK",
        "acknowledgement",
        "ack ",
    ] {
        let message = message_of(&["--exchange", value, "task.json"]);
        assert!(message.contains("is not known"), "{value}: {message}");
        assert!(
            message.contains("use a, b, c or ack."),
            "{value}: {message}"
        );
    }
}

#[test]
fn an_acknowledgement_is_named_ack_in_lower_case() {
    assert_eq!(
        parse_words(&["--exchange", "ack", "acknowledgement.json"]),
        Ok(request(Exchange::Ack, "acknowledgement.json"))
    );
}

#[test]
fn an_exchange_that_is_given_twice_is_a_usage_error() {
    assert!(message_of(&["--exchange", "a", "--exchange", "a", "t.json"]).contains("given twice"));
    assert!(message_of(&["--exchange", "a", "--exchange", "b", "t.json"]).contains("given twice"));
}

#[test]
fn an_option_of_the_removed_kind_is_not_known_with_any_exchange_and_in_any_place() {
    for exchange in ["a", "b", "c", "ack"] {
        for value in ["detailed", "x", ""] {
            let words = ["--exchange", exchange, REMOVED_OPTION, value, "f.json"];
            let message = message_of(&words);
            assert!(
                message.contains(&format!("The option {REMOVED_OPTION} is not known.")),
                "{words:?}: {message}"
            );
        }
        // Without a value, before the exchange, and after the file.
        for words in [
            vec!["--exchange", exchange, "f.json", REMOVED_OPTION],
            vec![REMOVED_OPTION, "--exchange", exchange, "f.json"],
            vec![REMOVED_OPTION, "detailed", "--exchange", exchange, "f.json"],
        ] {
            let message = message_of(&words);
            assert!(
                message.contains(&format!("The option {REMOVED_OPTION} is not known.")),
                "{words:?}: {message}"
            );
        }
    }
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
        Ok(request(Exchange::A, "-"))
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
    for word in ["--exchange", "--help", "exit"] {
        assert!(USAGE.contains(word), "the usage does not mention {word}");
    }
    assert!(
        !USAGE.contains(REMOVED_OPTION),
        "the usage names an option that the program does not take"
    );
}
