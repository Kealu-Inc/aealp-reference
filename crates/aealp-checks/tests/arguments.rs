//! Each program that takes arguments (`d2`, `d3`, `d4`, `d5`, `d7`, `lint`, `pins`, `d6-install`)
//! prints `unmeasured:` and exits 2 when an argument is not valid UTF-8, and does not panic. `d5`
//! and `d6-install` take the value of `--root` as a path, which on unix need not be UTF-8, so for
//! them a path of that kind is a root that cannot be read; the other six read every argument as
//! text.
//!
//! `d6` and `d6-sessions` take arguments too and are not started here: `LEFT_OUT` says why. A test
//! compares the programs of `PROGRAMS` and of `LEFT_OUT` with the `[[bin]]` tables of
//! `crates/aealp-checks/Cargo.toml`, so a program that the manifest gains, or loses, fails it until
//! the two lists say the same. It reads the main files of `crates/aealp-checks/src/bin/` too, because
//! the manifest has no `autobins = false` and cargo builds a file there that no table names: a file
//! with no table, or a table with no file, fails it as well, and so does a `src/main.rs`, which cargo
//! builds as one more program.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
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
const LEFT_OUT: [(&str, &str); 2] = [
    (
        "d6",
        "it reads the values of --root, --claude and --checker as paths (`trials::arguments`), so a value that is not UTF-8 is accepted and its run starts: the installer steps, then `claude auth status`, then the trials, and this file starts each program with no stand-in for claude; an argument in the place of an option, which stops it before any run, is held for it by the unit test of `trials::arguments` in src/trials.rs, and its runs are in d6_trials.rs, with a stand-in for claude",
    ),
    (
        "d6-sessions",
        "it reads the values of --root, --claude, --checker and --out as paths (`sessions::arguments`), so a value that is not UTF-8 is accepted and its run starts: the check of --out, the installer steps, then `claude auth status`, then the sessions, and this file starts each program with no stand-in for claude; an argument that is not valid UTF-8 in the place of an option, a missing --out and an argument in the place of an option stop it before any run, and the unit test of `sessions::arguments` in src/sessions.rs and a test in d6_sessions.rs hold them, and its runs are in d6_sessions.rs, with a stand-in for claude",
    ),
];

/// The manifest of this crate, whose `[[bin]]` tables are its programs.
const MANIFEST: &str = "crates/aealp-checks/Cargo.toml";

/// The folder of this crate where cargo finds the main files of programs, as the manifest has no
/// `autobins = false`.
const BIN_DIR: &str = "crates/aealp-checks/src/bin";

/// The one main file of this crate outside `src/bin`. Cargo builds a `src/main.rs` as one more
/// program of the crate, named as the package, beside the programs of the `[[bin]]` tables, and
/// `main_files_of` does not read it, so the crate holds none.
const CRATE_MAIN: &str = "crates/aealp-checks/src/main.rs";

/// The main files of the programs that cargo finds in `dir`, in the order of their names: a `.rs`
/// file by its name, and a folder that holds a `main.rs` by `folder/main.rs`. A name that begins
/// with a dot is left out, as cargo leaves it out. A name that is not UTF-8 is read with U+FFFD in
/// place of each part that is not, so no `[[bin]]` table names it, and `programs_of` finds its file
/// as one that no table names.
fn main_files_of(dir: &Path) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if path.join("main.rs").is_file() {
                files.push(format!("{name}/main.rs"));
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(name);
        }
    }
    files.sort_unstable();
    Ok(files)
}

/// The names of the `[[bin]]` tables of a manifest, in file order, when they match `files`, the main
/// files of the programs in `src/bin/` (as `main_files_of` gives them). A table names its file with
/// `path`, or by `<name>.rs` or `<name>/main.rs` when it has none, and each table names one of the
/// files and each file is named by a table: a file that no table names is a program that cargo
/// builds and the lists do not see, whatever `autobins` says. `Err` holds one line for each cause
/// that the manifest cannot be read as a list of programs, which stops at the first: it is not
/// TOML, it has no `[[bin]]` table, an entry of `bin` is not a table, a table has no name or a path
/// that is not text. Otherwise it holds one line for each table with no file, in file order, and
/// then one for each file with no table.
fn programs_of(manifest: &str, files: &[String]) -> Result<Vec<String>, Vec<String>> {
    let doc = DeTable::parse(manifest)
        .map_err(|error| vec![format!("{MANIFEST} is not TOML: {error}")])?
        .into_inner();
    let bins = doc
        .get("bin")
        .and_then(|bin| bin.get_ref().as_array())
        .filter(|bins| !bins.is_empty())
        .ok_or_else(|| vec![format!("{MANIFEST} has no [[bin]] table")])?;
    let (mut programs, mut named, mut faults) = (Vec::new(), Vec::new(), Vec::new());
    for bin in bins {
        let Some(table) = bin.get_ref().as_table() else {
            return Err(vec![format!(
                "an entry of `bin` in {MANIFEST} is not a table"
            )]);
        };
        let Some(name) = table.get("name").and_then(|name| name.get_ref().as_str()) else {
            return Err(vec![format!("a [[bin]] table of {MANIFEST} has no name")]);
        };
        let paths = match table.get("path").map(|path| path.get_ref().as_str()) {
            None => vec![
                format!("src/bin/{name}.rs"),
                format!("src/bin/{name}/main.rs"),
            ],
            Some(Some(path)) => vec![path.to_owned()],
            Some(None) => {
                return Err(vec![format!(
                    "the [[bin]] table of {name} in {MANIFEST} has a path that is not text"
                )]);
            }
        };
        let file = paths
            .iter()
            .filter_map(|path| path.strip_prefix("src/bin/"))
            .find(|file| files.iter().any(|found| found == file));
        match file {
            Some(file) => named.push(file.to_owned()),
            None => faults.push(format!(
                "the [[bin]] table of {name} in {MANIFEST} names {}, which is no main file in src/bin",
                paths.join(" or ")
            )),
        }
        programs.push(name.to_owned());
    }
    for file in files {
        if !named.contains(file) {
            faults.push(format!(
                "src/bin/{file} is a main file of a program that the crate builds, and no [[bin]] table of {MANIFEST} names it"
            ));
        }
    }
    if faults.is_empty() {
        Ok(programs)
    } else {
        Err(faults)
    }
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
                // `d6-install` cannot read the source of the skill in the root. Where the root is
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
                        "unmeasured: cannot read \u{FFFD}/skill/aealp: ",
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
    let files = main_files_of(&repo().join(BIN_DIR)).expect("the folder src/bin can be read");
    assert!(
        matches!(
            fs::metadata(repo().join(CRATE_MAIN)),
            Err(error) if error.kind() == io::ErrorKind::NotFound
        ),
        "{CRATE_MAIN} stands, or cannot be looked up: the build takes it as one more program of the crate that no [[bin]] table names, and the lists do not see it"
    );
    let programs = programs_of(&manifest, &files).unwrap_or_else(|faults| {
        panic!("the [[bin]] tables of {MANIFEST} and the files of {BIN_DIR} differ: {faults:#?}")
    });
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

/// A list of owned names: the main files that `main_files_of` gives, or the programs that
/// `programs_of` gives.
fn files(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// A manifest with one `[[bin]]` table for each of `names`, in order, each with its `path` in
/// `src/bin`.
fn manifest_with_tables(names: &[&str]) -> String {
    let mut manifest = "[package]\nname = \"x\"\n".to_owned();
    for name in names {
        // `write!` to a `String` cannot fail.
        let _ = write!(
            manifest,
            "\n[[bin]]\nname = \"{name}\"\npath = \"src/bin/{name}.rs\"\n"
        );
    }
    manifest
}

#[test]
fn the_programs_of_a_manifest_are_the_names_of_its_bin_tables() {
    let manifest = manifest_with_tables(&["b", "a"]);
    assert_eq!(
        programs_of(&manifest, &files(&["a.rs", "b.rs"])),
        Ok(vec!["b".to_owned(), "a".to_owned()])
    );
}

#[test]
fn each_cause_that_a_manifest_has_no_programs_has_a_message_of_its_own() {
    let found = |manifest: &str| programs_of(manifest, &files(&["b.rs"]));
    let Err(not_toml) = found("not toml [") else {
        panic!("a manifest that is not TOML gave programs");
    };
    assert_eq!(not_toml.len(), 1, "{not_toml:?}");
    assert!(
        not_toml[0].starts_with(&format!("{MANIFEST} is not TOML: ")),
        "{not_toml:?}"
    );
    // No `[[bin]]` table: no `bin` at all, an empty array, and a `bin` that is no array.
    for manifest in [
        "[package]\nname = \"x\"\n",
        "bin = []\n",
        "[bin]\nname = \"b\"\npath = \"src/bin/b.rs\"\n",
    ] {
        assert_eq!(
            found(manifest),
            Err(vec![format!("{MANIFEST} has no [[bin]] table")]),
            "{manifest:?}"
        );
    }
    assert_eq!(
        found("bin = [1]\n"),
        Err(vec![format!(
            "an entry of `bin` in {MANIFEST} is not a table"
        )])
    );
    // A name that is no text is no name.
    for manifest in [
        "[[bin]]\npath = \"src/bin/b.rs\"\n",
        "[[bin]]\nname = 1\npath = \"src/bin/b.rs\"\n",
    ] {
        assert_eq!(
            found(manifest),
            Err(vec![format!("a [[bin]] table of {MANIFEST} has no name")]),
            "{manifest:?}"
        );
    }
    assert_eq!(
        found("[[bin]]\nname = \"b\"\npath = 1\n"),
        Err(vec![format!(
            "the [[bin]] table of b in {MANIFEST} has a path that is not text"
        )])
    );
}

/// The line for a main file that no table names.
fn no_table(file: &str) -> String {
    format!(
        "src/bin/{file} is a main file of a program that the crate builds, and no [[bin]] table of {MANIFEST} names it"
    )
}

/// The line for a table whose file, at one of `paths`, is no main file in `src/bin`.
fn no_file(name: &str, paths: &str) -> String {
    format!(
        "the [[bin]] table of {name} in {MANIFEST} names {paths}, which is no main file in src/bin"
    )
}

#[test]
fn a_file_of_src_bin_that_no_table_names_is_found() {
    // The probe is no file of src/bin: the function takes the names of the files, and the fixture
    // names one that the manifest has no table for, which cargo would build as a program of its own.
    let manifest = manifest_with_tables(&["a", "b"]);
    assert_eq!(
        programs_of(&manifest, &files(&["a.rs", "b.rs", "zz_probe.rs"])),
        Err(vec![no_table("zz_probe.rs")])
    );
    // A file that sorts before the tables, and a folder and a file after them, in the order of the
    // files.
    assert_eq!(
        programs_of(&manifest, &files(&["0.rs", "a.rs", "b.rs"])),
        Err(vec![no_table("0.rs")])
    );
    assert_eq!(
        programs_of(
            &manifest,
            &files(&["a.rs", "b.rs", "probe/main.rs", "z.rs"])
        ),
        Err(vec![no_table("probe/main.rs"), no_table("z.rs")])
    );
}

#[test]
fn a_table_whose_file_is_not_in_src_bin_is_found() {
    let manifest = manifest_with_tables(&["a", "b", "c"]);
    assert_eq!(
        programs_of(&manifest, &files(&["b.rs", "c.rs"])),
        Err(vec![no_file("a", "src/bin/a.rs")])
    );
    assert_eq!(
        programs_of(&manifest, &files(&["a.rs", "b.rs"])),
        Err(vec![no_file("c", "src/bin/c.rs")])
    );
    // A table and a file that differ in one letter are two faults, the table's first.
    assert_eq!(
        programs_of(&manifest, &files(&["a.rs", "b.rs", "cc.rs"])),
        Err(vec![no_file("c", "src/bin/c.rs"), no_table("cc.rs")])
    );
    // A path outside src/bin names no main file there, and a table with no path looks for two.
    assert_eq!(
        programs_of(
            "[[bin]]\nname = \"a\"\npath = \"src/main.rs\"\n\n[[bin]]\nname = \"b\"\n",
            &files(&["a.rs"])
        ),
        Err(vec![
            no_file("a", "src/main.rs"),
            no_file("b", "src/bin/b.rs or src/bin/b/main.rs"),
            no_table("a.rs"),
        ])
    );
}

#[test]
fn a_table_with_no_path_names_its_file_by_the_name_and_a_folder_is_read() {
    let tables = "[[bin]]\nname = \"a\"\n\n[[bin]]\nname = \"b\"\n\n[[bin]]\nname = \"c\"\npath = \"src/bin/c/main.rs\"\n";
    assert_eq!(
        programs_of(tables, &files(&["a.rs", "b/main.rs", "c/main.rs"])),
        Ok(files(&["a", "b", "c"]))
    );
}

#[test]
fn the_main_files_of_a_folder_are_the_rs_files_and_the_folders_with_a_main_rs() {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str| {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "fn main() {}\n").unwrap();
    };
    for path in [
        "b.rs",
        "a.rs",
        "notes.txt",
        ".hidden.rs",
        "folder/main.rs",
        "no_main/lib.rs",
        ".hidden_folder/main.rs",
    ] {
        write(path);
    }
    assert_eq!(
        main_files_of(dir.path()).unwrap(),
        files(&["a.rs", "b.rs", "folder/main.rs"])
    );
    // A folder that is not there is the error of the file system for it, and not an empty list.
    let error = main_files_of(&dir.path().join("no_such_folder")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound, "{error}");
}
