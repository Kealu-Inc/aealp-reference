//! Each program that takes arguments (`d2`, `d3`, `d4`, `d5`, `d7`, `lint`, `pins`, `d6-install`)
//! prints `unmeasured:` and exits 2 when an argument is not valid UTF-8, and does not panic. `d5`
//! and `d6-install` take the value of `--root` as a path, which on unix need not be UTF-8, so for
//! them a path of that kind is a root that cannot be read; the other six read every argument as
//! text.
//! The launchers pass their arguments on, so what a program takes is what its launcher takes.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output};

mod common;
use common::repo;

/// The program, its path, and whether it reads the value of `--root` as text.
const PROGRAMS: [(&str, &str, bool); 8] = [
    ("d2", env!("CARGO_BIN_EXE_d2"), true),
    ("d3", env!("CARGO_BIN_EXE_d3"), true),
    ("d4", env!("CARGO_BIN_EXE_d4"), true),
    ("d7", env!("CARGO_BIN_EXE_d7"), true),
    ("lint", env!("CARGO_BIN_EXE_lint"), true),
    ("pins", env!("CARGO_BIN_EXE_pins"), true),
    ("d5", env!("CARGO_BIN_EXE_d5"), false),
    ("d6-install", env!("CARGO_BIN_EXE_d6-install"), false),
];

/// A line that `d5` or `d6-install` prints for a root that is not UTF-8, as the test expects it:
/// the whole line, or its start where the rest is the message of the operating system.
#[derive(Debug)]
enum Expected {
    Whole(&'static str),
    Start(&'static str),
}

fn run(program: &str, args: &[&OsStr]) -> Output {
    Command::new(program)
        .args(args)
        .current_dir(repo())
        .output()
        .unwrap()
}

/// The standard output as lines after the date line, with the exit code checked to be 2 and
/// nothing on standard error.
fn unmeasured_lines(name: &str, args: &[&OsStr], output: &Output) -> Vec<String> {
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{name} {args:?}: {out}{err}");
    assert_eq!(err, "", "{name} {args:?}");
    let mut lines: Vec<String> = out.lines().map(str::to_owned).collect();
    assert!(lines.len() >= 2, "{name} {args:?}: {out}");
    lines.remove(0);
    for line in &lines {
        assert!(line.starts_with("unmeasured: "), "{name} {args:?}: {out}");
    }
    lines
}

#[test]
fn an_option_that_is_not_utf_8_is_unmeasured_for_each_program() {
    let bad = OsStr::from_bytes(b"\xff");
    for (name, program, text) in PROGRAMS {
        let args = [bad];
        let lines = unmeasured_lines(name, &args, &run(program, &args));
        // The six programs that read every argument as text print the argument after the reason;
        // `d5` and `d6-install` do not.
        let expected = if text {
            "unmeasured: an argument is not valid UTF-8: \"\\xFF\""
        } else {
            "unmeasured: an argument is not valid UTF-8"
        };
        assert_eq!(lines, [expected], "{name}");
    }
}

#[test]
fn a_value_that_is_not_utf_8_is_unmeasured_for_each_program() {
    let bad = OsStr::from_bytes(b"\xff");
    for (name, program, text) in PROGRAMS {
        for args in [
            vec![OsStr::new("--root"), bad],
            vec![OsStr::new("--root"), OsStr::new("x"), bad],
        ] {
            let lines = unmeasured_lines(name, &args, &run(program, &args));
            if text {
                assert_eq!(
                    lines,
                    ["unmeasured: an argument is not valid UTF-8: \"\\xFF\""],
                    "{name} {args:?}"
                );
            } else if args.len() == 2 {
                // The value of `--root` is a path, and a path of that kind is a root that cannot
                // be read. `d5` first cannot read the two manifests of the crates, which it seeks
                // under the root and prints without it, and then the two directories of the root;
                // `d6-install` cannot read the file of the installer in the root. Where the root is
                // printed, it shows U+FFFD for the byte that is not UTF-8.
                let expected: &[Expected] = match name {
                    "d5" => &[
                        Expected::Start("unmeasured: cannot read crates/aealp-check/Cargo.toml: "),
                        Expected::Start("unmeasured: cannot read crates/aealp-checks/Cargo.toml: "),
                        Expected::Whole(
                            "unmeasured: cannot read \u{FFFD}/schemas: no such directory",
                        ),
                        Expected::Whole(
                            "unmeasured: cannot read \u{FFFD}/examples: no such directory",
                        ),
                    ],
                    "d6-install" => &[Expected::Start(
                        "unmeasured: cannot read \u{FFFD}/install.sh: ",
                    )],
                    other => panic!("{other} has no line for a root that is not UTF-8"),
                };
                assert_eq!(lines.len(), expected.len(), "{name} {args:?}: {lines:?}");
                for (index, (line, expected)) in lines.iter().zip(expected).enumerate() {
                    let matches = match expected {
                        Expected::Whole(text) => line.as_str() == *text,
                        Expected::Start(text) => line.starts_with(text),
                    };
                    assert!(
                        matches,
                        "{name} {args:?}: line {index} is {line:?}, and the test expected {expected:?}; all the lines: {lines:?}"
                    );
                }
            } else {
                // An argument after the root is read as text, and these two programs do not print
                // the argument where the six others do.
                assert_eq!(args.len(), 3, "{name} {args:?}");
                assert_eq!(
                    lines,
                    ["unmeasured: an argument is not valid UTF-8"],
                    "{name} {args:?}"
                );
            }
        }
    }
}
