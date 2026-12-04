//! Each program that takes arguments (`d2`, `d3`, `d4`, `d5`, `d7`, `lint`, `pins`, `d6-install`)
//! prints `unmeasured:` and exits 2 when an argument is not valid UTF-8, and does not panic. `d5`
//! and `d6-install` take the value of `--root` as a path, which on unix need not be UTF-8, so for
//! them a path of that kind is a root that cannot be read; the other six read every argument as
//! text.
//! The launchers pass their arguments on, so what a program takes is what its launcher takes.
//!
//! `d6` takes arguments too and is not started here: `LEFT_OUT` says why. A test compares the programs
//! of `PROGRAMS` and of `LEFT_OUT` with the `[[bin]]` tables of `crates/aealp-checks/Cargo.toml`, so
//! a program that the manifest gains, or loses, fails it until the two lists say the same.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output};

use toml::de::DeTable;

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

/// The programs of the crate that this file does not start, and why each stays out. A program of the
/// manifest is in `PROGRAMS` or here.
const LEFT_OUT: [(&str, &str); 1] = [(
    "d6",
    "it reads the values of --root, --claude and --checker as paths (`trials::arguments`), so a value that is not UTF-8 is accepted and its run starts: the installer steps, then `claude auth status`, then the trials, and this file starts each program with no stand-in for claude; an argument in the place of an option, which stops it before any run, is held for it by the unit test of `trials::arguments` in src/trials.rs, and its runs are in d6_trials.rs, with a stand-in for claude",
)];

/// The manifest of this crate, whose `[[bin]]` tables are its programs.
const MANIFEST: &str = "crates/aealp-checks/Cargo.toml";

/// The names of the `[[bin]]` tables of a manifest, in file order. `None` when it is not TOML, has no
/// `[[bin]]` table, or has one without a name.
fn programs_of(manifest: &str) -> Option<Vec<String>> {
    let doc = DeTable::parse(manifest).ok()?.into_inner();
    let bins = doc.get("bin")?.get_ref().as_array()?;
    if bins.is_empty() {
        return None;
    }
    bins.iter()
        .map(|bin| {
            let table = bin.get_ref().as_table()?;
            let name = table.get("name")?.get_ref().as_str()?;
            Some(name.to_owned())
        })
        .collect()
}

/// What is wrong with the lists `listed` and `left_out` against the programs of the manifest, one line
/// for each fault: a program in neither list, a program in both, and a name in a list that is no
/// program of the manifest.
fn faults_of_the_lists(
    programs: &[String],
    listed: &[&str],
    left_out: &[(&str, &str)],
) -> Vec<String> {
    let mut faults = Vec::new();
    for program in programs {
        let in_programs = listed.contains(&program.as_str());
        let in_left_out = left_out.iter().any(|(name, _)| *name == program.as_str());
        if !in_programs && !in_left_out {
            faults.push(format!(
                "{program} is a program of {MANIFEST} and is in neither PROGRAMS nor LEFT_OUT: add it to PROGRAMS, or to LEFT_OUT with the reason"
            ));
        }
        if in_programs && in_left_out {
            faults.push(format!("{program} is in both PROGRAMS and LEFT_OUT"));
        }
    }
    let named = listed
        .iter()
        .map(|name| ("PROGRAMS", *name))
        .chain(left_out.iter().map(|(name, _)| ("LEFT_OUT", *name)));
    for (list, name) in named {
        if !programs.iter().any(|program| program == name) {
            faults.push(format!(
                "{name} is in {list} and is not a program of {MANIFEST}"
            ));
        }
    }
    faults
}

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

#[test]
fn each_program_of_the_crate_is_in_the_list_or_left_out_with_a_reason() {
    let manifest =
        fs::read_to_string(repo().join(MANIFEST)).expect("the manifest of this crate can be read");
    let programs = programs_of(&manifest)
        .expect("the manifest of this crate has [[bin]] tables, each with a name");
    let listed: Vec<&str> = PROGRAMS.iter().map(|(name, _, _)| *name).collect();
    assert_eq!(
        faults_of_the_lists(&programs, &listed, &LEFT_OUT),
        Vec::<String>::new()
    );
    for (name, reason) in LEFT_OUT {
        assert!(
            reason.split_whitespace().count() >= 6,
            "{name}: a reason of fewer than six words: {reason:?}"
        );
    }
}

// The three tests that follow read lists of their own and not `PROGRAMS`, so that each fails for its
// own change of the reader alone, whatever state the real lists are in.

/// The programs `a`, `b` and `c` of a manifest of the tests below.
fn fixture_programs() -> Vec<String> {
    ["a", "b", "c"].map(str::to_owned).to_vec()
}

#[test]
fn a_program_that_is_in_no_list_is_found() {
    let reason = "a reason that is not read here";
    let found = |listed: &[&str], left_out: &[(&str, &str)]| {
        faults_of_the_lists(&fixture_programs(), listed, left_out)
    };
    let in_neither = |name: &str| {
        format!(
            "{name} is a program of {MANIFEST} and is in neither PROGRAMS nor LEFT_OUT: add it to PROGRAMS, or to LEFT_OUT with the reason"
        )
    };
    assert_eq!(found(&["a", "c"], &[("b", reason)]), Vec::<String>::new());
    // Each program taken out of the lists in turn, the first, the middle one and the last.
    assert_eq!(found(&["b", "c"], &[]), [in_neither("a")]);
    assert_eq!(found(&["a", "c"], &[]), [in_neither("b")]);
    assert_eq!(found(&["a", "b"], &[]), [in_neither("c")]);
    assert_eq!(found(&["a"], &[]), [in_neither("b"), in_neither("c")]);
}

#[test]
fn a_name_that_is_no_program_is_found_in_each_list() {
    let reason = "a reason that is not read here";
    let programs = fixture_programs();
    assert_eq!(
        faults_of_the_lists(&programs, &["a", "b", "z"], &[("c", reason)]),
        [format!(
            "z is in PROGRAMS and is not a program of {MANIFEST}"
        )]
    );
    assert_eq!(
        faults_of_the_lists(&programs, &["a", "b"], &[("c", reason), ("y", reason)]),
        [format!(
            "y is in LEFT_OUT and is not a program of {MANIFEST}"
        )]
    );
}

#[test]
fn a_program_that_is_in_both_lists_is_found() {
    let programs = fixture_programs();
    assert_eq!(
        faults_of_the_lists(&programs, &["a", "b", "c"], &[("c", "a reason")]),
        ["c is in both PROGRAMS and LEFT_OUT"]
    );
}

#[test]
fn the_programs_of_a_manifest_are_the_names_of_its_bin_tables() {
    let manifest = "[package]\nname = \"x\"\n\n[[bin]]\nname = \"b\"\npath = \"src/b.rs\"\n\n[[bin]]\nname = \"a\"\npath = \"src/a.rs\"\n";
    assert_eq!(
        programs_of(manifest),
        Some(vec!["b".to_owned(), "a".to_owned()])
    );
    assert_eq!(programs_of("[package]\nname = \"x\"\n"), None);
    assert_eq!(programs_of("not toml ["), None);
    assert_eq!(programs_of("[[bin]]\npath = \"src/b.rs\"\n"), None);
}
