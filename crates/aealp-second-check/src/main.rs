//! The command line of the second checker of AEALP records.
//!
//! It reads one JSON file, judges it against the rules of the exchange that the arguments name, and prints the
//! verdict. The rules are read from the schemas of the repository by an interpreter of this crate, which shares
//! no code with any other checker.

mod check;
mod cli;
mod escape;
mod exchange;
mod format;
mod interpret;
mod names;
mod report;
mod schema;
mod violation;

use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

use serde_json::Value;

use check::Verdict;
use cli::Command;

/// What the program prints on standard output, and the code that it exits with.
struct Finished {
    text: String,
    exit_code: u8,
}

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1)) {
        Ok(finished) => print_result(&finished),
        Err(message) => fail(&message),
    }
}

fn run(args: impl IntoIterator<Item = OsString>) -> Result<Finished, String> {
    let request = match cli::parse(args).map_err(|problem| problem.to_string())? {
        Command::Help => {
            return Ok(Finished {
                text: cli::USAGE.to_string(),
                exit_code: 0,
            });
        }
        Command::Check(request) => request,
    };
    let shown = request.file.display();
    let bytes = std::fs::read(&request.file)
        .map_err(|problem| format!("The file {shown} cannot be read: {problem}."))?;
    let record: Value = serde_json::from_slice(&bytes)
        .map_err(|problem| format!("The file {shown} is not JSON: {problem}."))?;
    let verdict = check::judge(&record, request.exchange).map_err(|problem| problem.to_string())?;
    Ok(match verdict {
        Verdict::Accepted => Finished {
            text: "accepted\n".to_string(),
            exit_code: 0,
        },
        Verdict::Refused(lines) => Finished {
            text: lines
                .iter()
                .flat_map(|line| [line.as_str(), "\n"])
                .collect(),
            exit_code: 1,
        },
    })
}

fn print_result(finished: &Finished) -> ExitCode {
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(finished.text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => ExitCode::from(finished.exit_code),
        Err(problem) => fail(&format!("The result cannot be written: {problem}.")),
    }
}

/// Reports a failure on standard error and leaves standard output empty, as the specification requires.
/// The message is one line, whatever name it holds.
fn fail(message: &str) -> ExitCode {
    // When standard error is closed there is nowhere left to report, and the exit code still says what happened.
    let _ = writeln!(std::io::stderr(), "error: {}", escape::on_one_line(message));
    ExitCode::from(2)
}
