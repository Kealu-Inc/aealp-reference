//! `aealp-check --exchange a|b|c [--level light|detailed] <file>`
//!
//! Prints `accepted` and exits 0, or prints one line per refused item and exits 1. The line is
//! `refused: missing <item>`, `refused: missing <item> (empty)` or `refused: invalid <item>:
//! <reason>`, with the item named as the README says. A usage error, an unreadable file or a file
//! that is not JSON prints `error: ...` to standard error and exits 2: no judgement was made.
//!
//! `--level` applies to a report (exchange B), which is judged at the detailed level unless the
//! lighter level is asked for. With exchange a or c it is a usage error.

use std::process::ExitCode;

use aealp_check::{validate_at, Exchange, Level, Names};

const USAGE: &str = "usage: aealp-check --exchange a|b|c [--level light|detailed] <file>";

fn main() -> ExitCode {
    let args: Result<Vec<String>, String> = std::env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|arg| format!("an argument is not valid UTF-8: {arg:?}"))
        })
        .collect();
    match args.and_then(run) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}

/// A file name as an `error:` line shows it: as it is, or, when it holds a control character or
/// U+2028 or U+2029 (a reader that splits lines splits at those two too), in quotes with those
/// characters and the backslashes written out, so that the name cannot start a line of its own.
fn shown(name: &str) -> String {
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        format!("{name:?}")
    } else {
        name.to_owned()
    }
}

fn run(args: Vec<String>) -> Result<ExitCode, String> {
    let mut exchange = None;
    let mut level = None;
    let mut file = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            "--exchange" => {
                let value = args
                    .next()
                    .ok_or(format!("--exchange needs a value. {USAGE}"))?;
                exchange = Some(
                    Exchange::parse(&value)
                        .ok_or(format!("unknown exchange {value:?}, use a, b or c"))?,
                );
            }
            "--level" => {
                let value = args
                    .next()
                    .ok_or(format!("--level needs a value. {USAGE}"))?;
                level = Some(
                    Level::parse(&value)
                        .ok_or(format!("unknown level {value:?}, use light or detailed"))?,
                );
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {}. {USAGE}", shown(other)));
            }
            _ => {
                if file.replace(arg).is_some() {
                    return Err(format!("one file only. {USAGE}"));
                }
            }
        }
    }
    let exchange = exchange.ok_or(format!("--exchange is required. {USAGE}"))?;
    if level.is_some() && exchange != Exchange::B {
        return Err(format!(
            "--level applies to exchange b only, and exchange {} has one level. {USAGE}",
            exchange.letter().to_ascii_lowercase()
        ));
    }
    let file = file.ok_or(format!("a file is required. {USAGE}"))?;
    let shown = shown(&file);
    let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {shown}: {e}"))?;
    let record: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{shown} is not valid JSON: {e}"))?;
    match validate_at(exchange, level.unwrap_or_default(), &record) {
        Ok(()) => {
            println!("accepted");
            Ok(ExitCode::SUCCESS)
        }
        Err(violations) => {
            let names = Names::embedded()?;
            for violation in &violations {
                println!("{}", violation.item_line(exchange, names));
            }
            Ok(ExitCode::from(1))
        }
    }
}
