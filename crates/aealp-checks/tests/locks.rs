//! The locks of the test files that start `cargo`. `cargo build` replaces the file of a program
//! under `target/` each time it runs, so a test that starts a program while another test of its
//! file builds it can print `cannot run the checker`. Each test file is a binary of its own and
//! orders only its own tests, so each file that builds needs a lock, and a file that has none fails
//! only when two of its tests meet.
//!
//! This test reads the sources of the test files of this crate, which are the files directly under
//! `crates/aealp-checks/tests/` and the `main.rs` of each folder there, and finds a file that
//! starts `cargo` by the words in `STARTS_CARGO`. One of the words is the prefix `CARGO_BIN_EXE_`,
//! which begins the path that cargo gives a test for each program of this crate, so a file that
//! starts any program of the crate counts as a file that starts `cargo`, whether or not that
//! program does, and `OTHER` gives the reason for each such file that takes no part in the lock.
//! The test also reads every `.rs` file under the `tests/` folder of each other crate of `crates/`,
//! module files such as `common/mod.rs` too, for those words alone and not that prefix, which in
//! another crate begins the path of a program of that crate, and fails when one holds a word, or
//! when the `tests/` folder of a crate holds no `.rs` file: a test of another crate that needs
//! `cargo` moves to `crates/aealp-checks/tests/`, where the lists below cover it. Both reads leave
//! out a name that begins with a dot, as cargo takes no such file as a test. A path that cannot be
//! looked up stops the test with its path. A folder named `main.rs` in a folder of this crate stops
//! it too, because cargo takes it for a test file and stops at a directory. The test asks four
//! things of the test files of this crate:
//!
//! - A file that starts `cargo` is in `LOCKED` or in `OTHER`. A new file that starts `cargo` and is
//!   in neither list fails, whether or not it takes `launcher_support`.
//! - A file in `LOCKED` takes `launcher_support`, and each part of it that starts a command or the
//!   build, a function or a type with its methods, holds the lock, gives the command a `PATH` of
//!   its own that holds a stand-in `cargo` or none, names a toolchain that is not installed so that
//!   `cargo` stops before it builds, or is in `EXEMPT` with the reason it needs none. `building()`
//!   holds the lock for the whole part, and the word counts as the guard unless it ends a longer
//!   name, so the name of a function such as `rebuilding()` is no guard.
//!   `run_building(&mut command)` holds it for the one command that it runs, so a part that runs
//!   one command through it and starts another with a word of `STARTS_COMMAND` is a fault, whether
//!   or not the other command builds, unless the part passes in one of the other ways above: a
//!   `PATH` of its own, a toolchain that is not installed, or `EXEMPT`. Such a part runs the other
//!   command through `run_building` too, or it takes `building()` and starts each of its commands
//!   itself. Two functions of `launcher_support` take
//!   the lock themselves: `run_building` on each call, and `first_program` on its first call in a
//!   test binary, when it builds the checker. A part that takes `building()` runs none through
//!   `run_building`, and gets the copy of the checker before it takes the guard, as
//!   `the_checker_that_the_tests_start_is_a_copy_and_not_the_built_file` of `skill.rs` does. A part
//!   that does otherwise waits for a lock that it holds, and its test hangs or panics: at each call
//!   of `run_building`, and at a call of `first_program` that is the first in the binary, or that
//!   comes while a test that holds no guard has made the first call and is still in it, because
//!   that call waits for the lock that the part holds. The tests of a binary run at the same time,
//!   so no part can count on its own call being a later one, and a part makes no call of
//!   `first_program` after it takes `building()`. A helper of the file that calls either function
//!   does the same for its caller, such as `run_launcher` of `launcher_d3.rs`, which runs its
//!   command through `run_building`, and `launcher_with_the_copy` of that file and `checker` of
//!   `skill.rs`, which call `first_program`.
//! - A file in `OTHER` starts `cargo`, or a program of this crate, and names the reason it needs no
//!   part in that lock, and where the file has a lock of its own, a word of that lock is still in
//!   its source. The word and the source are compared with their white space taken out, so a chain
//!   that rustfmt puts over several lines still holds the word. In a file that `EVERY_TEST` names,
//!   which is `lint.rs`, each test function holds the word: a test is a function under `#[test]`
//!   that opens at the first column, and the number of `#[test]` in the source must be the number
//!   of tests read, so that a test the reader cannot see is a fault and not a pass.
//! - Each part of a file in `READ_LOCKED`, which is `d5.rs`, that starts a command or the checker,
//!   by a word of `STARTS_CHECKER`, holds a word of `READ_GUARDS`, the read lock of the tests that
//!   start the checker or the write lock of the test that builds it, or is in `NO_READ_LOCK` with
//!   the reason it needs none, and each entry of `NO_READ_LOCK` names such a part. A word of
//!   `READ_GUARDS` that ends a longer name is no guard.
//!
//! The test reads words and not meaning. It does not find:
//!
//! - a start of `cargo` that no word of `STARTS_CARGO` names, such as a launcher path that is built
//!   from two pieces, or a function of the library that builds and that no word names;
//! - a test file that the manifest names with a `[[test]]` table, and the files that a test file
//!   takes with `mod`, such as `common/mod.rs` and `launcher_support/mod.rs`;
//! - a second command in a part that holds the lock with `building()` or names a `PATH` or a
//!   toolchain: the whole part counts as covered, so a lock that the part takes and lets go before
//!   its command, and a `PATH` that holds the real `cargo`, are not found;
//! - a part that takes `building()` and then runs a command through `run_building`, calls
//!   `first_program`, or calls a helper of the file that does either: the part counts as covered,
//!   and its test hangs or panics;
//! - whether each test of a file in `OTHER` that neither `EVERY_TEST` nor `READ_LOCKED` names takes
//!   the lock of its own file, and whether the function that `lint.rs` calls for its lock locks
//!   anything: a `serial()` that locks nothing passes;
//! - a start of the checker in a part of `d5.rs` by a word that `STARTS_CHECKER` does not name, such
//!   as another function of the library that runs it, and a part that takes a guard and lets it go
//!   before its command: the whole part counts as covered;
//! - a build of the checker in `d5.rs` through `build_cli(`: `real_cli` calls it once, before any
//!   test holds the path of the checker, and no word of `STARTS_CHECKER` names that build, so a
//!   second call of `build_cli(` in another part of `d5.rs` that holds no write lock passes;
//! - whether the reason of a file in `OTHER` that gives no word of a lock is still true.
//!   `arguments.rs`, `d2_cli.rs`, `d6_install.rs`, `d7.rs`, `locks.rs`, `pins.rs` and
//!   `rust_version.rs` give none, so a second test of `d6_install.rs` that starts the real
//!   `install.sh`, a start of `lint` in `arguments.rs` with an argument that is valid UTF-8, a
//!   program `d2` or `pins` that gains a start of a command, or a test of one of the other five
//!   that builds, is not found.
//!
//! The reader of the sources is plain text matching, and it reads some text wrongly:
//!
//! - A line inside a string over several lines that opens at the first column with a letter or `#`
//!   begins a part of its own. A function that holds such a string is read in pieces, and a piece
//!   that starts a command and has no hold word is a fault that names a line of the string, though
//!   the function as a whole holds the lock.
//! - A word in a block comment or in a string counts as it stands: a hold word there is a hold,
//!   and a start word there is a start. Only a line that begins with `//`, and the comment that
//!   follows code on a line, are cut.
//! - `code_of` takes the `'"'` of a character literal, as in `trim_matches('"')` in
//!   `second_crate.rs`, as the start of a string, so a comment after code on such a line stays in
//!   the code.
//! - `code_of` starts each line outside a string. On the line that closes a string over several
//!   lines it takes the closing `"` as the start of a string, so a comment after code on that line
//!   stays in the code, and a hold word in that comment is a hold. The next `"` on the line then
//!   ends that string, so a `//` inside a later string of the line is read as a comment and cuts
//!   the line there, and a start word after it is not read. A start in that part can pass unseen.
//! - A line that continues a string over several lines is read as code, so a `//` in it, such as
//!   one in a URL, cuts the line there, and a line of it that begins with `//` is dropped.
//!
//! The tests at the end take the sources, change one in memory in the way a fault would, and check
//! that the change is found, and that the faults the change adds are those and no others. Other
//! tests hold what the reader does today with the texts it reads wrongly and with the parts it does
//! not report, so that a change of the reader fails one of them and the text above changes with it.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

mod common;
use common::repo;

/// The test files that take `launcher_support` and hold its lock whenever they start the real
/// `cargo`, itself or through a launcher.
const LOCKED: [&str; 8] = [
    "launcher.rs",
    "launcher_d3.rs",
    "launcher_d4.rs",
    "launcher_d5.rs",
    "launcher_d6.rs",
    "launcher_d7.rs",
    "second_crate.rs",
    "skill.rs",
];

/// The test files that start `cargo`, or a program of this crate, whether or not that program starts
/// `cargo`, and take no part in that lock: the file, a word of its own lock that must stay in its
/// source (or nothing; the word and the source are compared with their white space taken out), and
/// why it needs no part.
const OTHER: [(&str, &str, &str); 13] = [
    (
        "arguments.rs",
        "",
        "every program it starts gets an argument that is not valid UTF-8 and ends at its arguments, or at a root that cannot be read, with `unmeasured:` lines and exit 2, as the tests read them whole; for `lint`, src/bin/lint.rs returns exit 2 from `arguments()` before it reaches `lint::run`, which starts the steps of the gate with `cargo`, so no step starts",
    ),
    (
        "d2_cli.rs",
        "",
        "it starts only the program d2, which reads the schemas and the examples through the library and starts no process, as no module that src/bin/d2.rs and src/d2.rs use holds a command, and its one other command is an sh that enters a removed directory and starts d2; no test builds",
    ),
    (
        "d3.rs",
        "checker_being_built(",
        "a read-write lock of its own: each test that starts the checker holds the read lock, and the test that builds it holds the write lock",
    ),
    (
        "d4.rs",
        "checker_being_built(",
        "a read-write lock of its own: each test that starts the checker holds the read lock, and the test that builds it holds the write lock",
    ),
    (
        "d5.rs",
        "checker_being_built(",
        "a read-write lock of its own: each test that starts the checker holds the read lock, and the test that builds it holds the write lock; the stand-in of the second program builds in a target directory of its own",
    ),
    (
        "d6_install.rs",
        "",
        "one test starts the real install.sh, so no two tests of the file build at the same time; the others give the program a stand-in install.sh",
    ),
    (
        "d6_trials.rs",
        "fn building(",
        "a lock of its own, held while the program builds the checker or runs the real installer",
    ),
    (
        "d7.rs",
        "",
        "its checks/d3 to checks/d6 are stand-in scripts in scratch repositories, and each start of the program d7, from a copy of it, has a scratch repository as its root, or stops at its arguments or at an empty root before it starts a check, so no test starts cargo",
    ),
    (
        "install_launcher.rs",
        "_guard = ONE_AT_A_TIME.lock()",
        "a lock of its own, held for each run of the real install.sh, which starts cargo run",
    ),
    (
        "lint.rs",
        "let _serial = serial();",
        "every start of the program or of the launcher gets a PATH of its own that holds stand-ins for cargo and shellcheck, so no test starts the real cargo or builds; the two starts without it stop at the launcher's own refusal, for a symbolic link to it and for a copy in a folder that holds no lint, before cargo; the tests also hold a lock of their own, one at a time, so that a script a test has just written is not refused as busy by a process that another test starts",
    ),
    (
        "locks.rs",
        "",
        "this file only reads the sources of the test files, and its words of cargo are text",
    ),
    (
        "pins.rs",
        "",
        "it starts only the program pins, which sweeps the cases and the schemas through the library and starts no process, as no module that src/bin/pins.rs and src/pins.rs use holds a command; the other tests call the library, and no test builds",
    ),
    (
        "rust_version.rs",
        "",
        "it runs cargo metadata with --locked and --offline, which builds nothing and replaces no file under target/",
    ),
];

/// The files of `OTHER` whose every test function holds the word of the lock of its own that `OTHER`
/// names for the file: the tests of `lint.rs` run one at a time, each with `let _serial = serial();`.
const EVERY_TEST: [&str; 1] = ["lint.rs"];

/// The functions of a file in `LOCKED` that start a command or the build with no lock, no `PATH`
/// of their own and no unknown toolchain: the file, the function and why none is needed.
const EXEMPT: [(&str, &str, &str); 2] = [
    (
        "launcher_d7.rs",
        "the_launcher_refuses_a_symbolic_link_to_itself",
        "the launcher stops at the link, before it starts cargo",
    ),
    (
        "skill.rs",
        "check_path",
        "it starts the copy of the checker, which no build replaces, and not cargo",
    ),
];

/// The files of `OTHER` with a read-write lock of their own whose every part that starts a command
/// or the checker holds one of the guards in `READ_GUARDS`: `d5.rs`, where each test that starts the
/// checker holds the read lock and the test that builds it holds the write lock.
const READ_LOCKED: [&str; 1] = ["d5.rs"];

/// The words that show a part of a file in `READ_LOCKED` holds the read lock or the write lock of its
/// file for its whole body, as a guard.
const READ_GUARDS: [&str; 2] = ["checker_in_use()", "checker_being_built()"];

/// The words that show a part of a file in `READ_LOCKED` starts a program, or the checker through
/// the library: the words of `STARTS_COMMAND` but `build_cli(`, which `real_cli` of `d5.rs` calls
/// once to build the checker before any test holds its path, and the two functions of the library
/// that run the checker.
const STARTS_CHECKER: [&str; 8] = [
    ".output()",
    ".status()",
    ".spawn()",
    "Command::output(",
    "Command::status(",
    "Command::spawn(",
    "d3::run(",
    "d4::run(",
];

/// The parts of a file in `READ_LOCKED` that start a command or the checker and hold neither guard:
/// the file, the function and why none is needed.
const NO_READ_LOCK: [(&str, &str, &str); 5] = [
    (
        "d5.rs",
        "stand_in_bin",
        "it builds the stand-in of the second program in a target directory of its own, and starts no checker",
    ),
    (
        "d5.rs",
        "a_first_program_that_cannot_be_started_is_unmeasured_once",
        "D5 stops at the first program that is not there, before it starts any program",
    ),
    (
        "d5.rs",
        "a_bad_argument_to_the_program_is_unmeasured",
        "D5 stops at an argument that it does not know, or at an option that has no value, before it starts any program",
    ),
    (
        "d5.rs",
        "an_option_without_its_value_says_which",
        "D5 stops at an option that has no value, before it starts any program",
    ),
    (
        "d5.rs",
        "an_argument_that_is_not_utf8_is_unmeasured",
        "D5 stops at an argument that is not valid UTF-8, before it starts any program",
    ),
];

/// The start of the path that cargo gives a test for each program of the crate that is built, such
/// as `CARGO_BIN_EXE_d6-install`. A file that holds it starts a program of this crate, and `d3` to
/// `d7`, `d6-install` and `lint` start `cargo` themselves, so the word counts for each program,
/// whichever it is and whether or not it starts `cargo`, and a program that the crate gains is read
/// with no change here. The test files of another crate hold it for the programs of that crate, so
/// the read of those files leaves it out (`words_of_any_crate`).
const BUILT_PROGRAM: &str = "CARGO_BIN_EXE_";

/// The words that show a test file starts `cargo`, outside its comment lines: the program, the
/// variable `CARGO`, the library function that builds the checker, a launcher, the installer, the
/// lint gate by its launcher, and the start of the path of any program of this crate
/// (`BUILT_PROGRAM`), because the programs that start `cargo` are among them.
const STARTS_CARGO: [&str; 7] = [
    "cargo",
    "\"CARGO\"",
    "build_cli(",
    "checks/d",
    "\"install.sh\"",
    "checks/lint",
    BUILT_PROGRAM,
];

/// The words of `STARTS_CARGO` that name a start of `cargo` in a test of any crate, which are all of
/// them but `BUILT_PROGRAM`: the programs of another crate are not the programs that `LOCKED` and
/// `OTHER` list, and no list here says what they start.
fn words_of_any_crate() -> Vec<&'static str> {
    STARTS_CARGO
        .into_iter()
        .filter(|word| *word != BUILT_PROGRAM)
        .collect()
}

/// The words that show a function runs a command or builds the checker.
const STARTS_COMMAND: [&str; 7] = [
    ".output()",
    ".status()",
    ".spawn()",
    "Command::output(",
    "Command::status(",
    "Command::spawn(",
    "build_cli(",
];

/// The word that shows a function holds the lock for its whole body, as a guard.
const GUARD: &str = "building()";

/// The words of a function that gives the command a `PATH` of its own, or a toolchain that is not
/// installed: the `cargo` that the command finds is a stand-in, none, or one that stops at once.
const NO_BUILD: [&str; 2] = ["\"PATH\"", "\"RUSTUP_TOOLCHAIN\""];

/// The test files of this crate, without their comment lines: each `.rs` file directly under
/// `tests/`, by its name, and each `main.rs` in a folder of `tests/`, which cargo takes as a test
/// file of its own, by `folder/main.rs`. A name that begins with a dot is left out, as cargo leaves
/// it out.
fn sources() -> BTreeMap<String, String> {
    sources_in(&repo().join("crates/aealp-checks/tests"))
}

/// Whether `path` is a folder, or a link to one. A path that cannot be looked up stops the test with
/// its path, where `Path::is_dir` reads it as no folder. A path that is not there, or a link to
/// nothing, is no folder.
fn is_folder(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(metadata) => metadata.is_dir(),
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => panic!("{} cannot be looked up: {error}", path.display()),
    }
}

fn sources_in(dir: &Path) -> BTreeMap<String, String> {
    let mut sources = BTreeMap::new();
    for path in entries(dir) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let (name, file) = if is_folder(&path) {
            // A folder with no `main.rs`, such as `common/`, is a module of the test files and not
            // a test file. A `main.rs` that is a folder is read as a file and stops the test, as
            // cargo takes it for a test file and stops at a directory.
            let main = path.join("main.rs");
            match main.try_exists() {
                Ok(true) => {}
                Ok(false) => continue,
                Err(error) => panic!("{} cannot be looked up: {error}", main.display()),
            }
            (format!("{name}/main.rs"), main)
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            (name, path)
        } else {
            continue;
        };
        let text = fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("{name} cannot be read as text: {error}"));
        sources.insert(name, without_comments(&text));
    }
    sources
}

fn without_comments(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(code_of)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A line without the comment that follows code on it: the line up to the first `//` that is
/// outside a string.
fn code_of(line: &str) -> &str {
    let (mut in_string, mut escaped, mut slash) = (false, false, false);
    for (index, c) in line.char_indices() {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
        } else if c == '/' {
            if slash {
                return &line[..index.saturating_sub(1)];
            }
            slash = true;
            continue;
        }
        slash = false;
    }
    line
}

/// The parts of a file, each from a line that opens at the first column with a letter or `#` up to
/// the next such line: a function, an attribute, a constant, a type and the `impl` of a type.
fn parts(code: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for line in code.lines() {
        if parts.is_empty() || line.starts_with(|c: char| c.is_alphabetic() || c == '#') {
            parts.push(String::new());
        }
        let part = parts.last_mut().unwrap();
        part.push_str(line);
        part.push('\n');
    }
    parts
}

/// The test functions of a file, each with its name and its part: a function that opens at the first
/// column under an attribute `#[test]` that opens there too, with other attributes between them or
/// none. A function that has no `#[test]` is no test, and a `#[test]` that is not at the first column
/// is not read; `tests_not_read` counts those.
fn tests_of(code: &str) -> Vec<(String, String)> {
    let mut tests = Vec::new();
    let mut marked = false;
    for part in parts(code) {
        if part.starts_with('#') {
            marked |= part.starts_with("#[test]");
            continue;
        }
        if marked {
            if let Some(name) = function_name(&part) {
                tests.push((name.to_owned(), part));
            }
        }
        marked = false;
    }
    tests
}

/// How many `#[test]` of `code` are not at the first column of a line, or are not followed by a
/// function: the number of them less the number of tests that `tests_of` reads.
fn tests_not_read(code: &str) -> usize {
    code.matches("#[test]")
        .count()
        .saturating_sub(tests_of(code).len())
}

/// The name of the function that a part declares, whatever comes before `fn` in its first line:
/// `pub`, `pub(crate)`, `async`, `const` or `unsafe`.
fn function_name(part: &str) -> Option<&str> {
    let mut words = part.lines().next()?.split_whitespace();
    words.find(|word| *word == "fn")?;
    let name = words.next()?;
    let end = name
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(name.len());
    Some(&name[..end])
}

/// What a part is called in a fault: its function, or its first line when it is another kind of
/// part, such as the `impl` of a type, whose methods are read as part of it.
fn label(part: &str) -> String {
    function_name(part).map_or_else(
        || part.lines().next().unwrap_or("").trim().to_owned(),
        str::to_owned,
    )
}

/// Whether `code` holds a word of `STARTS_CARGO`.
fn starts_cargo(code: &str) -> bool {
    STARTS_CARGO.iter().any(|word| code.contains(word))
}

fn starts_command(part: &str) -> bool {
    STARTS_COMMAND.iter().any(|word| part.contains(word))
}

/// Whether a part holds `word` where it does not end a longer name, so that the name of a function
/// such as `rebuilding()` does not hold `building()`.
fn holds_word(part: &str, word: &str) -> bool {
    part.match_indices(word)
        .any(|(at, _)| !part[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// Whether a part takes the guard: it holds `GUARD` where the word does not end a longer name, so
/// that the name of a function such as `rebuilding()` is not a guard.
fn holds_the_guard(part: &str) -> bool {
    holds_word(part, GUARD)
}

/// Whether a part starts a command or the build and holds no lock and keeps no cargo of the system
/// from the command.
fn starts_without_a_lock(part: &str) -> bool {
    starts_command(part)
        && !holds_the_guard(part)
        && !NO_BUILD.iter().any(|word| part.contains(word))
}

/// Whether a part of a file in `READ_LOCKED` takes the read lock or the write lock of its file, by
/// a word of `READ_GUARDS` that does not end a longer name.
fn holds_a_read_guard(part: &str) -> bool {
    READ_GUARDS.iter().any(|guard| holds_word(part, guard))
}

/// Whether a part of a file in `READ_LOCKED` starts a command or the checker and holds neither the
/// read lock nor the write lock of its file.
fn starts_without_a_read_lock(part: &str) -> bool {
    STARTS_CHECKER.iter().any(|word| part.contains(word)) && !holds_a_read_guard(part)
}

/// What is wrong with `sources`, one line for each fault; nothing when each file that starts
/// `cargo` holds the lock or says why it needs none.
fn faults(sources: &BTreeMap<String, String>) -> Vec<String> {
    faults_with(sources, &LOCKED, &OTHER)
}

/// `text` with its white space taken out, so that a word that stands on one line of a source is found
/// when rustfmt puts it over several.
fn without_white_space(text: &str) -> String {
    text.split_whitespace().collect()
}

/// `faults` for the lists `locked` and `other`, so that a test can hold a fault of the lists
/// themselves, which the constants cannot be changed to show.
fn faults_with(
    sources: &BTreeMap<String, String>,
    locked: &[&str],
    other: &[(&str, &str, &str)],
) -> Vec<String> {
    let mut faults = Vec::new();
    for (name, code) in sources {
        let listed = locked.contains(&name.as_str())
            || other.iter().any(|(file, _, _)| *file == name.as_str());
        if !listed && starts_cargo(code) {
            faults.push(format!(
                "{name} starts cargo and is in neither LOCKED nor OTHER: take launcher_support and hold its lock, or list it in OTHER with the reason it needs none"
            ));
        }
    }
    for &file in locked {
        let Some(code) = sources.get(file) else {
            faults.push(format!("{file} is in LOCKED and is not a test file"));
            continue;
        };
        if !code.contains("mod launcher_support;") {
            faults.push(format!("{file} is in LOCKED and takes no launcher_support"));
        }
        for part in parts(code) {
            let exempt = EXEMPT
                .iter()
                .any(|(f, name, _)| *f == file && function_name(&part) == Some(*name));
            if starts_without_a_lock(&part) && !exempt {
                faults.push(format!(
                    "{file}: {} starts a command or the build and does not hold the lock of launcher_support",
                    label(&part)
                ));
            }
        }
    }
    for &(file, own_lock, _) in other {
        let Some(code) = sources.get(file) else {
            faults.push(format!("{file} is in OTHER and is not a test file"));
            continue;
        };
        if !starts_cargo(code) {
            faults.push(format!("{file} is in OTHER and starts no cargo"));
        }
        if !own_lock.is_empty()
            && !without_white_space(code).contains(&without_white_space(own_lock))
        {
            faults.push(format!(
                "{file} is in OTHER for its own lock, and `{own_lock}` is not in it"
            ));
        }
        if locked.contains(&file) {
            faults.push(format!("{file} is in both LOCKED and OTHER"));
        }
    }
    faults.extend(faults_of_every_test(sources, other));
    faults.extend(faults_of_read_locks(sources));
    for (file, function, _) in EXEMPT {
        let needed = sources.get(file).is_some_and(|code| {
            parts(code)
                .iter()
                .any(|part| function_name(part) == Some(function) && starts_without_a_lock(part))
        });
        if !needed {
            faults.push(format!(
                "{file}: {function} is in EXEMPT and is not a function that starts a command with no lock"
            ));
        }
    }
    faults
}

/// The faults of the files that `EVERY_TEST` names, for the list `other`, one line for each: a file
/// that is no test file, one that `other` gives no word of a lock, one with no test, a test that
/// does not hold the word, and `#[test]` that the reader cannot see.
fn faults_of_every_test(
    sources: &BTreeMap<String, String>,
    other: &[(&str, &str, &str)],
) -> Vec<String> {
    let mut faults = Vec::new();
    for file in EVERY_TEST {
        let Some(code) = sources.get(file) else {
            faults.push(format!("{file} is in EVERY_TEST and is not a test file"));
            continue;
        };
        let own_lock = other
            .iter()
            .find(|(name, _, _)| *name == file)
            .map_or("", |(_, word, _)| *word);
        if own_lock.is_empty() {
            faults.push(format!(
                "{file} is in EVERY_TEST and gives no word of a lock in OTHER"
            ));
            continue;
        }
        let tests = tests_of(code);
        if tests.is_empty() {
            faults.push(format!("{file} is in EVERY_TEST and holds no test"));
        }
        for (name, part) in &tests {
            if !without_white_space(part).contains(&without_white_space(own_lock)) {
                faults.push(format!(
                    "{file}: {name} is a test and does not hold `{own_lock}`, the lock of its file"
                ));
            }
        }
        let unread = tests_not_read(code);
        if unread > 0 {
            faults.push(format!(
                "{file} has {unread} more `#[test]` than tests that the reader finds at the first column of a line"
            ));
        }
    }
    faults
}

/// The faults of the files that `READ_LOCKED` names, one line for each: a file that is no test file,
/// a part that starts a command or the checker and holds neither the read lock nor the write lock of
/// its file, and an entry of `NO_READ_LOCK` that names no such part, so that a reason that has
/// stopped being true does not stay.
fn faults_of_read_locks(sources: &BTreeMap<String, String>) -> Vec<String> {
    let mut faults = Vec::new();
    for file in READ_LOCKED {
        let Some(code) = sources.get(file) else {
            faults.push(format!("{file} is in READ_LOCKED and is not a test file"));
            continue;
        };
        for part in parts(code) {
            let exempt = NO_READ_LOCK
                .iter()
                .any(|(f, name, _)| *f == file && function_name(&part) == Some(*name));
            if starts_without_a_read_lock(&part) && !exempt {
                faults.push(format!(
                    "{file}: {} starts a command or the checker and holds neither the read lock nor the write lock of its file",
                    label(&part)
                ));
            }
        }
    }
    for (file, function, _) in NO_READ_LOCK {
        let needed = sources.get(file).is_some_and(|code| {
            parts(code).iter().any(|part| {
                function_name(part) == Some(function) && starts_without_a_read_lock(part)
            })
        });
        if !needed {
            faults.push(format!(
                "{file}: {function} is in NO_READ_LOCK and is not a function that starts a command or the checker with no guard"
            ));
        }
    }
    faults
}

/// The text of `file` in `sources`, with the file named in the failure when the sources hold none.
fn source_mut<'a>(sources: &'a mut BTreeMap<String, String>, file: &str) -> &'a mut String {
    sources
        .get_mut(file)
        .unwrap_or_else(|| panic!("{file} is not a test file, and this test changes it"))
}

/// `file` taken out of `sources`, with the file named in the failure when the sources hold none.
fn take_out_file(sources: &mut BTreeMap<String, String>, file: &str) {
    let removed = sources.remove(file);
    assert!(
        removed.is_some(),
        "{file} is not a test file, and this test takes it out"
    );
}

/// `old` in `file` replaced by `new`, the text being there once.
fn replace_once(sources: &mut BTreeMap<String, String>, file: &str, old: &str, new: &str) {
    let code = source_mut(sources, file);
    assert_eq!(
        code.matches(old).count(),
        1,
        "{file} does not hold {old:?} once, and this test changes that text"
    );
    *code = code.replace(old, new);
}

/// The faults that `change` of `base` adds to the faults that `base` has, so that a test of the
/// change does not depend on `base` being free of faults. A test that tries the change more than
/// once reads the sources once and gives them here as `base` on each turn.
fn added_to(
    base: &BTreeMap<String, String>,
    change: impl FnOnce(&mut BTreeMap<String, String>),
) -> Vec<String> {
    let before = faults(base);
    let mut sources = base.clone();
    change(&mut sources);
    new_faults(&before, faults(&sources))
}

/// The faults of `after` that `before` does not have.
fn new_faults(before: &[String], after: Vec<String>) -> Vec<String> {
    after
        .into_iter()
        .filter(|fault| !before.contains(fault))
        .collect()
}

/// `added_to` for a change of the real sources.
fn added_by(change: impl FnOnce(&mut BTreeMap<String, String>)) -> Vec<String> {
    added_to(&sources(), change)
}

/// `code` added to `sources` as the file `name`, which they do not hold, so that a fixture never
/// replaces a real file or another fixture without a word.
fn add_file(sources: &mut BTreeMap<String, String>, name: &str, code: &str) {
    let replaced = sources.insert(name.to_owned(), code.to_owned());
    assert!(
        replaced.is_none(),
        "{name} is a file of the sources already, and this test adds it"
    );
}

/// The part of the real source `file` that declares `function`.
fn part_of(file: &str, function: &str) -> String {
    let code = sources()
        .remove(file)
        .unwrap_or_else(|| panic!("{file} is not a test file"));
    parts(&code)
        .into_iter()
        .find(|part| function_name(part) == Some(function))
        .unwrap_or_else(|| panic!("{file} has no function {function}"))
}

/// What the tests that change `run_launcher` of `launcher_d3.rs` rest on: the function holds no word
/// of `STARTS_COMMAND`, because it runs its command through `run_building`. The word that a test
/// puts in its place is then the one start of the part, and the fault that the test expects is the
/// only one.
fn assert_run_launcher_of_d3_holds_no_start() {
    let part = part_of("launcher_d3.rs", "run_launcher");
    let held: Vec<&str> = STARTS_COMMAND
        .into_iter()
        .filter(|word| part.contains(word))
        .collect();
    assert!(
        held.is_empty(),
        "run_launcher of launcher_d3.rs holds {held:?}, and the tests that change it rest on its holding none"
    );
}

/// The files under `dir` that hold a word of `words` outside their comment lines, and the number of
/// files read, folders included. A file that cannot be read stops the test with its path.
fn files_that_start_cargo(dir: &Path, words: &[&str]) -> (Vec<String>, usize) {
    let mut found = Vec::new();
    let files = rs_files(dir);
    for file in &files {
        let text = fs::read_to_string(file)
            .unwrap_or_else(|error| panic!("{} cannot be read as text: {error}", file.display()));
        let code = without_comments(&text);
        if words.iter().any(|word| code.contains(word)) {
            found.push(file.display().to_string());
        }
    }
    (found, files.len())
}

/// The `tests/` folder of each crate in the folder `crates` other than this one, for the crates that
/// have one, in the order of their names.
fn other_crates_tests(crates: &Path) -> Vec<PathBuf> {
    entries(crates)
        .into_iter()
        .filter(|krate| is_folder(krate) && krate.file_name().unwrap() != "aealp-checks")
        .map(|krate| krate.join("tests"))
        .filter(|tests| is_folder(tests))
        .collect()
}

/// What is wrong with the test files of the crates in the folder `crates` other than this one: a
/// `.rs` file that holds a word of `STARTS_CARGO` other than `BUILT_PROGRAM`, and a `tests/` folder
/// that holds no `.rs` file, where nothing is read. The faults come in the order of the crates. A
/// folder with no `.rs` file has no file that holds a word, so a crate gives the fault of its
/// folder or the faults of its files, and never both.
fn faults_of_other_crates(crates: &Path) -> Vec<String> {
    let mut faults = Vec::new();
    let words = words_of_any_crate();
    for folder in other_crates_tests(crates) {
        let (found, count) = files_that_start_cargo(&folder, &words);
        if count == 0 {
            faults.push(format!("{} holds no .rs file", folder.display()));
        }
        faults.extend(
            found
                .into_iter()
                .map(|file| format!("{file} holds a word of STARTS_CARGO")),
        );
    }
    faults
}

/// The entries of `dir` whose names do not begin with a dot, in order, with the folder named in the
/// failure when it cannot be listed. Cargo takes no entry with such a name as a test file.
fn entries(dir: &Path) -> Vec<PathBuf> {
    let failure = |error: std::io::Error| format!("{} cannot be listed: {error}", dir.display());
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{}", failure(error)))
        .map(|entry| {
            entry
                .unwrap_or_else(|error| panic!("{}", failure(error)))
                .path()
        })
        .filter(|path| !path.file_name().unwrap().to_string_lossy().starts_with('.'))
        .collect();
    paths.sort();
    paths
}

/// Each `.rs` file under `dir`, in its folders too.
fn rs_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in entries(dir) {
        if is_folder(&path) {
            files.extend(rs_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

const UNLOCKED: &str =
    "starts a command or the build and does not hold the lock of launcher_support";

#[test]
fn each_test_file_that_starts_cargo_holds_the_lock_or_says_why_it_needs_none() {
    assert_eq!(faults(&sources()), Vec::<String>::new());
}

#[test]
fn the_lists_name_each_file_once_and_each_exemption_a_reason() {
    let sources = sources();
    let mut names: Vec<&str> = LOCKED.to_vec();
    names.extend(OTHER.iter().map(|(file, _, _)| *file));
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count, "a file is listed twice");
    for name in &names {
        assert!(sources.contains_key(*name), "{name} is not a test file");
    }
    // `faults_of_read_locks` reads `READ_LOCKED` and `NO_READ_LOCK` only for the files they name,
    // so an entry of `NO_READ_LOCK` for a file that `READ_LOCKED` does not name would check nothing,
    // and a file of `READ_LOCKED` that `OTHER` does not name would stand outside the lists above.
    for file in READ_LOCKED {
        assert!(
            OTHER.iter().any(|(other, _, _)| *other == file),
            "{file} is in READ_LOCKED and not in OTHER"
        );
    }
    for (file, function, _) in NO_READ_LOCK {
        assert!(
            READ_LOCKED.contains(&file),
            "{file}: {function} is in NO_READ_LOCK and its file is not in READ_LOCKED"
        );
    }
    let reasons = OTHER
        .iter()
        .map(|(_, _, reason)| reason)
        .chain(EXEMPT.iter().map(|(_, _, reason)| reason))
        .chain(NO_READ_LOCK.iter().map(|(_, _, reason)| reason));
    for reason in reasons {
        assert!(
            reason.split_whitespace().count() >= 6,
            "a reason of fewer than six words: {reason:?}"
        );
    }
}

#[test]
fn the_files_of_other_that_give_no_word_of_a_lock_are_the_seven_the_head_names() {
    // The head of the file says that the reason of each of these files is not read against its
    // source. An eighth file, or one that gains a lock word, changes that sentence.
    let mut files: Vec<&str> = OTHER
        .iter()
        .filter(|(_, own_lock, _)| own_lock.is_empty())
        .map(|(file, _, _)| *file)
        .collect();
    files.sort_unstable();
    assert_eq!(
        files,
        [
            "arguments.rs",
            "d2_cli.rs",
            "d6_install.rs",
            "d7.rs",
            "locks.rs",
            "pins.rs",
            "rust_version.rs"
        ]
    );
}

#[test]
fn a_hold_taken_out_of_a_helper_is_found() {
    // The helper of `checks/d3` runs the launcher through the lock; the same helper that runs it
    // itself starts the real cargo with no lock.
    let found = added_by(|sources| {
        replace_once(
            sources,
            "launcher_d3.rs",
            "run_building(&mut command)",
            "command.output().unwrap()",
        );
    });
    assert_eq!(
        found,
        vec![format!("launcher_d3.rs: run_launcher {UNLOCKED}")]
    );
}

#[test]
fn a_second_command_beside_run_building_is_found() {
    // `run_building` holds the lock for the one command that it runs and not for the part. The
    // second command is a fault though it starts no `cargo`, because the reader sees words only.
    // This test fails when `run_building(` is read as a hold word, as it would be if `GUARD` were
    // `building(`. `a_hold_taken_out_of_a_helper_is_found` does not fail then: it takes
    // `run_building(` out of the part, so the part holds no hold word whichever way it is read.
    assert_run_launcher_of_d3_holds_no_start();
    let found = added_by(|sources| {
        replace_once(
            sources,
            "launcher_d3.rs",
            "run_building(&mut command)",
            "run_building(&mut command);\n    Command::new(\"sh\").output().unwrap()",
        );
    });
    assert_eq!(
        found,
        vec![format!("launcher_d3.rs: run_launcher {UNLOCKED}")]
    );
}

#[test]
fn a_guard_above_a_locked_call_hides_the_part_and_the_same_part_without_it_is_a_fault() {
    // The head of the file says that the reader does not find a part that takes `building()` and
    // then calls a function that takes the lock itself, though its test hangs or panics. Each part
    // below does that, and each ends with a command that starts with `.output()`. This test holds
    // the empty result, so that it fails on the day the reader reports such a part, and the head of
    // the file changes with it. The same part without its guard is a fault, for each of the three,
    // so the empty result is not a reader that sees nothing.
    let base = sources();
    let part = |name: &str, lines: &str, guard: bool| {
        let guard = if guard {
            "    let _building = building();\n"
        } else {
            ""
        };
        format!("\nfn {name}() {{\n{guard}{lines}}}\n")
    };
    for (name, lines) in [
        (
            "through_the_locked_run",
            "    run_building(&mut command);\n    command.output().unwrap();\n",
        ),
        (
            "through_first_program",
            "    let program = first_program(\"skill\");\n    Command::new(program).output().unwrap();\n",
        ),
        (
            "through_a_helper_and_two_commands",
            "    launcher_with_the_copy(&repo()).output().unwrap();\n    Command::new(\"sh\").output().unwrap();\n",
        ),
    ] {
        let guarded = added_to(&base, |sources| {
            source_mut(sources, "launcher_d3.rs").push_str(&part(name, lines, true));
        });
        assert_eq!(guarded, Vec::<String>::new(), "{name} with the guard");
        let unguarded = added_to(&base, |sources| {
            source_mut(sources, "launcher_d3.rs").push_str(&part(name, lines, false));
        });
        assert_eq!(
            unguarded,
            vec![format!("launcher_d3.rs: {name} {UNLOCKED}")],
            "{name} without the guard"
        );
    }
}

#[test]
fn a_hold_taken_out_of_a_test_is_found() {
    let found = added_by(|sources| {
        replace_once(
            sources,
            "launcher_d3.rs",
            "run_building(launcher_with_the_copy(&repo()).current_dir(std::env::temp_dir()))",
            "launcher_with_the_copy(&repo()).current_dir(std::env::temp_dir()).output().unwrap()",
        );
    });
    assert_eq!(
        found,
        vec![format!(
            "launcher_d3.rs: the_launcher_runs_from_any_current_directory {UNLOCKED}"
        )]
    );
}

#[test]
fn a_guard_taken_out_of_a_test_is_found() {
    let found = added_by(|sources| {
        replace_once(
            sources,
            "skill.rs",
            "    let _building = building();\n    let built = build_cli(&repo())",
            "    let built = build_cli(&repo())",
        );
    });
    assert_eq!(
        found,
        vec![format!(
            "skill.rs: the_checker_that_the_tests_start_is_a_copy_and_not_the_built_file {UNLOCKED}"
        )]
    );
}

#[test]
fn a_function_declared_in_another_way_is_read() {
    // The first fault again, in a function that is `pub(crate)`, `async`, `const` or `unsafe`.
    let base = sources();
    for declaration in ["pub(crate) fn", "async fn", "const fn", "unsafe fn"] {
        let found = added_to(&base, |sources| {
            replace_once(
                sources,
                "launcher.rs",
                "fn run_launcher(root: &Path) -> Output {",
                &format!("{declaration} run_launcher(root: &Path) -> Output {{"),
            );
            replace_once(
                sources,
                "launcher.rs",
                "run_building(&mut command)",
                "command.output().unwrap()",
            );
        });
        assert_eq!(
            found,
            vec![format!("launcher.rs: run_launcher {UNLOCKED}")],
            "{declaration}"
        );
    }
}

#[test]
fn a_method_in_an_impl_is_read() {
    let found = added_by(|sources| {
        source_mut(sources, "launcher_d3.rs").push_str(
            "\nstruct FixtureStarter;\n\nimpl FixtureStarter {\n    fn run(&self) -> Output {\n        Command::new(repo().join(\"checks/d3\")).env(\"CARGO_TARGET_DIR\", target_dir()).output().unwrap()\n    }\n}\n",
        );
    });
    assert_eq!(
        found,
        vec![format!("launcher_d3.rs: impl FixtureStarter {{ {UNLOCKED}")]
    );
}

#[test]
fn a_test_file_that_takes_no_launcher_support_is_found() {
    let found = added_by(|sources| {
        replace_once(
            sources,
            "launcher_d4.rs",
            "mod launcher_support;",
            "mod something_else;",
        );
    });
    assert_eq!(
        found,
        vec!["launcher_d4.rs is in LOCKED and takes no launcher_support"]
    );
}

#[test]
fn a_file_in_locked_that_is_not_a_test_file_is_found() {
    let found = added_by(|sources| {
        take_out_file(sources, "launcher_d4.rs");
    });
    assert_eq!(
        found,
        vec!["launcher_d4.rs is in LOCKED and is not a test file"]
    );
}

#[test]
fn a_file_in_other_that_is_not_a_test_file_is_found() {
    let found = added_by(|sources| {
        take_out_file(sources, "d3.rs");
    });
    assert_eq!(found, vec!["d3.rs is in OTHER and is not a test file"]);
}

#[test]
fn a_file_in_both_lists_is_found() {
    // The constants cannot be changed in memory, so this takes `faults_with` and the two lists with
    // one fixture added to each. The fixture takes `launcher_support`, holds a word of
    // `STARTS_CARGO` and starts no command, so the list fault is the only one.
    let mut sources = sources();
    let before = faults(&sources);
    add_file(
        &mut sources,
        "fixture_both.rs",
        "mod launcher_support;\n\nfn fixture() {\n    let program = \"cargo\";\n}\n",
    );
    let mut locked = LOCKED.to_vec();
    locked.push("fixture_both.rs");
    let mut other = OTHER.to_vec();
    other.push((
        "fixture_both.rs",
        "",
        "listed in both lists for this test alone",
    ));
    let found = new_faults(&before, faults_with(&sources, &locked, &other));
    assert_eq!(found, vec!["fixture_both.rs is in both LOCKED and OTHER"]);
}

const NEW_FILE_FAULT: &str = "starts cargo and is in neither LOCKED nor OTHER: take launcher_support and hold its lock, or list it in OTHER with the reason it needs none";

#[test]
fn a_new_test_file_that_starts_cargo_with_no_lock_is_found() {
    // A file that takes no `launcher_support`, whose helper runs the real launcher in the target
    // directory of the workspace.
    let found = added_by(|sources| {
        add_file(
            sources,
            "fixture_without_lock.rs",
            "mod common;\nuse common::repo;\n\nfn run_launcher() -> std::process::Output {\n    let mut command = Command::new(repo().join(\"checks/d8\"));\n    command.env(\"CARGO_TARGET_DIR\", repo().join(\"target\"));\n    command.output().unwrap()\n}\n",
        );
    });
    assert_eq!(
        found,
        vec![format!("fixture_without_lock.rs {NEW_FILE_FAULT}")]
    );
}

#[test]
fn a_new_test_file_that_starts_cargo_in_a_longer_text_is_found() {
    let found = added_by(|sources| {
        add_file(
            sources,
            "fixture_longer_text.rs",
            "fn build() {\n    Command::new(\"sh\").arg(\"-c\").arg(\"cargo build -p aealp-check\").output().unwrap();\n}\n",
        );
    });
    assert_eq!(
        found,
        vec![format!("fixture_longer_text.rs {NEW_FILE_FAULT}")]
    );
}

#[test]
fn a_new_test_file_that_starts_cargo_by_its_variable_the_installer_or_the_library_is_found() {
    // Each file holds one word of `STARTS_CARGO` and no other: `"CARGO"` is the variable that cargo
    // sets to its own path, `"install.sh"` is the installer, which starts `cargo run`, and
    // `build_cli(` is the function of the library that builds the checker.
    let base = sources();
    for (name, code) in [
        (
            "fixture_cargo_variable.rs",
            "fn build() {\n    Command::new(std::env::var_os(\"CARGO\").unwrap()).arg(\"build\").output().unwrap();\n}\n",
        ),
        (
            "fixture_installer.rs",
            "fn install() {\n    Command::new(repo().join(\"install.sh\")).output().unwrap();\n}\n",
        ),
        (
            "fixture_library_build.rs",
            "fn build() {\n    let built = build_cli(&repo());\n}\n",
        ),
    ] {
        let found = added_to(&base, |sources| add_file(sources, name, code));
        assert_eq!(found, vec![format!("{name} {NEW_FILE_FAULT}")], "{name}");
    }
}

#[test]
fn a_new_test_file_that_starts_a_program_of_the_crate_is_found_until_it_is_listed() {
    // The one word of each file is the start of the path of a program of this crate: `d6-install`,
    // which starts `cargo` through `install.sh`, and `d2` and `pins`, which start nothing. The
    // word stands for every program, so each file is in neither list and is a fault, and with an
    // entry in `OTHER` for it, which the constants cannot be changed to hold, the fault is gone.
    let base = sources();
    let before = faults(&base);
    for program in ["d6-install", "d2", "pins"] {
        let name = format!("fixture_{program}.rs");
        let code =
            format!("fn start() {{\n    let path = env!(\"CARGO_BIN_EXE_{program}\");\n}}\n");
        let found = added_to(&base, |sources| add_file(sources, &name, &code));
        assert_eq!(found, vec![format!("{name} {NEW_FILE_FAULT}")], "{program}");
        let mut sources = base.clone();
        add_file(&mut sources, &name, &code);
        let mut other: Vec<(&str, &str, &str)> = OTHER.to_vec();
        other.push((&name, "", "listed in OTHER for this test alone"));
        assert_eq!(
            new_faults(&before, faults_with(&sources, &LOCKED, &other)),
            Vec::<String>::new(),
            "{program} listed"
        );
    }
}

#[test]
fn a_test_of_another_crate_that_starts_a_program_of_its_own_is_no_start_of_cargo() {
    // `BUILT_PROGRAM` begins the path of a program of any crate, and `LOCKED` and `OTHER` list the
    // programs of this crate alone, so the read of the other crates leaves that word out and keeps
    // the others. The read of this crate holds it.
    let dir = tempfile::tempdir().unwrap();
    for (path, code) in [
        (
            "alpha/tests/own.rs",
            "fn start() { let path = env!(\"CARGO_BIN_EXE_alpha\"); }\n",
        ),
        ("beta/tests/own.rs", "fn build() { let p = \"cargo\"; }\n"),
    ] {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, code).unwrap();
    }
    // The words of any crate are the seven of `STARTS_CARGO` but `BUILT_PROGRAM`, each one in turn.
    let words = words_of_any_crate();
    for word in STARTS_CARGO {
        assert_eq!(
            words.contains(&word),
            word != BUILT_PROGRAM,
            "{word} is in the words of any crate only when it is no `BUILT_PROGRAM`"
        );
    }
    assert_eq!(words.len(), STARTS_CARGO.len() - 1, "{words:?}");
    assert_eq!(
        faults_of_other_crates(dir.path()),
        [format!(
            "{} holds a word of STARTS_CARGO",
            dir.path().join("beta/tests/own.rs").display()
        )]
    );
    let (found, read) = files_that_start_cargo(&dir.path().join("alpha/tests"), &STARTS_CARGO);
    assert_eq!((found.len(), read), (1, 1), "{found:?}");
}

/// One file for each word of `STARTS_CARGO`, holding that word and no other word of the list.
const CARGO_FILES: [(&str, &str); 7] = [
    (
        "cargo",
        "fn build() {\n    let program = \"cargo build\";\n}\n",
    ),
    (
        "\"CARGO\"",
        "fn build() {\n    let program = std::env::var_os(\"CARGO\");\n}\n",
    ),
    (
        "build_cli(",
        "fn build() {\n    let built = build_cli(&repo());\n}\n",
    ),
    (
        "checks/d",
        "fn build() {\n    let launcher = repo().join(\"checks/d8\");\n}\n",
    ),
    (
        "\"install.sh\"",
        "fn build() {\n    let installer = repo().join(\"install.sh\");\n}\n",
    ),
    (
        "checks/lint",
        "fn build() {\n    let launcher = repo().join(\"checks/lint\");\n}\n",
    ),
    (
        "CARGO_BIN_EXE_",
        "fn build() {\n    let program = env!(\"CARGO_BIN_EXE_d6-install\");\n}\n",
    ),
];

#[test]
fn each_word_of_starts_cargo_alone_in_a_file_is_found() {
    // A word added to `STARTS_CARGO` fails here until it has a file in `CARGO_FILES`, and a word
    // taken out of the list fails here because its file is no longer found.
    for word in STARTS_CARGO {
        assert!(
            CARGO_FILES.iter().any(|(held, _)| *held == word),
            "{word} has no file in CARGO_FILES"
        );
    }
    let base = sources();
    for (word, code) in CARGO_FILES {
        for (other, _) in CARGO_FILES {
            assert!(
                other == word || !code.contains(other),
                "the file of {word} holds {other}"
            );
        }
        let found = added_to(&base, |sources| {
            add_file(sources, "fixture_one_word.rs", code);
        });
        assert_eq!(
            found,
            vec![format!("fixture_one_word.rs {NEW_FILE_FAULT}")],
            "{word}"
        );
    }
}

#[test]
fn a_test_file_in_a_folder_is_read() {
    // Cargo takes `tests/extra/main.rs` as a test file of its own.
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("extra")).unwrap();
    fs::write(
        dir.path().join("extra/main.rs"),
        "// a comment\nfn build() { Command::new(\"cargo\").output().unwrap(); }\n",
    )
    .unwrap();
    fs::create_dir(dir.path().join("module")).unwrap();
    fs::write(dir.path().join("module/mod.rs"), "fn other() {}\n").unwrap();
    fs::write(dir.path().join("top.rs"), "fn top() {}\n").unwrap();
    fs::write(dir.path().join("notes.txt"), "text\n").unwrap();
    let sources = sources_in(dir.path());
    let names: Vec<&str> = sources.keys().map(String::as_str).collect();
    assert_eq!(names, ["extra/main.rs", "top.rs"]);
    assert!(!sources["extra/main.rs"].contains("a comment"));
    assert!(faults(&sources).contains(&format!("extra/main.rs {NEW_FILE_FAULT}")));
}

#[test]
#[should_panic(expected = "bad.rs cannot be read as text")]
fn a_test_file_that_cannot_be_read_stops_the_test() {
    // A file that is not text, such as one saved in another encoding, would be left out of the
    // sources, and a start of `cargo` in it would pass unread.
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("bad.rs"), [0xff, 0xfe, 0xfd]).unwrap();
    sources_in(dir.path());
}

#[test]
fn a_file_in_other_that_loses_its_own_lock_is_found() {
    let found = added_by(|sources| {
        replace_once(
            sources,
            "d6_trials.rs",
            "fn building() -> MutexGuard<'static, ()> {",
            "fn something_else() -> MutexGuard<'static, ()> {",
        );
    });
    assert_eq!(
        found,
        vec!["d6_trials.rs is in OTHER for its own lock, and `fn building(` is not in it"]
    );
}

#[test]
fn a_statement_of_install_launcher_that_keeps_the_binding_and_takes_no_lock_is_found() {
    // Each copy changes the statement of the lock so that it takes no lock: the statement without
    // the call, `let _` for `let _guard`, a read of the poison in place of the call, and a try whose
    // result is dropped.
    let base = sources();
    for (what, old, new) in [
        (
            "the lock taken out",
            "let _guard = ONE_AT_A_TIME",
            "let _guard = ()",
        ),
        (
            "no guard bound",
            "let _guard = ONE_AT_A_TIME",
            "let _ = ONE_AT_A_TIME",
        ),
        ("a read of the poison", ".lock()", ".is_poisoned()"),
        ("a try that drops its result", ".lock()", ".try_lock().ok()"),
    ] {
        let found = added_to(&base, |sources| {
            replace_once(sources, "install_launcher.rs", old, new);
        });
        assert_eq!(
            found,
            vec![
                "install_launcher.rs is in OTHER for its own lock, and `_guard = ONE_AT_A_TIME.lock()` is not in it"
            ],
            "{what}"
        );
    }
}

/// The fault that a test of `lint.rs` named `name` gives when it lacks the lock of its file.
fn lint_rs_lacks_the_lock(name: &str) -> String {
    format!(
        "lint.rs: {name} is a test and does not hold `let _serial = serial();`, the lock of its file"
    )
}

/// A stand-in for `lint.rs`, so that the tests of the reader of its tests do not depend on the
/// tests of the real file: a helper, then one test for each of `names`, each with the lock of
/// `OTHER` and a start of `cargo` in a string, except the test named `without`, which has no lock.
fn lint_rs_stand_in(names: &[&str], without: &str) -> String {
    let tests: String = names
        .iter()
        .map(|name| {
            let lock = if *name == without {
                ""
            } else {
                "    let _serial = serial();\n"
            };
            [
                "\n#[test]\nfn ",
                name,
                "() {\n    let program = \"cargo\";\n",
                lock,
                "}\n",
            ]
            .concat()
        })
        .collect();
    ["fn serial() {}\n", &tests].concat()
}

/// The faults that `code` adds to the sources when it takes the place of `lint.rs`.
fn added_by_lint_rs(code: &str) -> Vec<String> {
    added_by(|sources| code.clone_into(source_mut(sources, "lint.rs")))
}

#[test]
fn a_test_of_lint_rs_that_lacks_the_lock_is_found() {
    // The lock taken out of one test at a time, each in its turn: the first, the middle one and the
    // last. The word stays in the others, so a look for the word in the whole file sees nothing, and
    // the fault is that one test.
    let names = ["first", "second", "third"];
    assert_eq!(
        added_by_lint_rs(&lint_rs_stand_in(&names, "")),
        Vec::<String>::new()
    );
    for name in names {
        assert_eq!(
            added_by_lint_rs(&lint_rs_stand_in(&names, name)),
            vec![lint_rs_lacks_the_lock(name)],
            "{name}"
        );
    }
}

#[test]
fn a_file_in_every_test_that_holds_no_test_is_found() {
    // The file starts `cargo` and holds the word of its lock, so the one fault is that it holds no
    // `#[test]`: a file that `EVERY_TEST` names and that loses all its tests is not read as clean.
    let code =
        "fn serial() {}\n\nfn helper() {\n    let _serial = serial();\n    let program = \"cargo\";\n}\n";
    assert_eq!(
        added_by_lint_rs(code),
        vec!["lint.rs is in EVERY_TEST and holds no test"]
    );
}

#[test]
fn a_test_with_an_attribute_between_is_read_and_a_helper_is_not() {
    // A function with no `#[test]` is no test and needs no lock, and a test with another attribute
    // between `#[test]` and its function is read.
    let mut code = lint_rs_stand_in(&["first"], "");
    code.push_str("\nfn helper() {}\n\n#[test]\n#[should_panic]\nfn second() {}\n");
    assert_eq!(
        added_by_lint_rs(&code),
        vec![lint_rs_lacks_the_lock("second")]
    );
}

#[test]
fn a_test_of_lint_rs_that_the_reader_cannot_see_is_a_fault() {
    // A `#[test]` that does not open at the first column, as in a module, is not read as a test, so
    // the count of the words `#[test]` is the one more.
    let mut code = lint_rs_stand_in(&["first"], "");
    code.push_str("\nmod nested {\n    #[test]\n    fn hidden() {}\n}\n");
    assert_eq!(
        added_by_lint_rs(&code),
        vec!["lint.rs has 1 more `#[test]` than tests that the reader finds at the first column of a line"]
    );
}

#[test]
fn lint_rs_in_every_test_but_not_a_test_file_or_with_no_word_is_found() {
    let found = added_by(|sources| {
        take_out_file(sources, "lint.rs");
    });
    assert_eq!(
        found,
        vec![
            "lint.rs is in OTHER and is not a test file",
            "lint.rs is in EVERY_TEST and is not a test file"
        ]
    );
    // The constants cannot be changed in memory, so this takes `faults_with` and a list `OTHER`
    // that gives `lint.rs` no word of a lock.
    let sources = sources();
    let before = faults(&sources);
    let other: Vec<(&str, &str, &str)> = OTHER
        .iter()
        .map(|&(file, word, reason)| (file, if file == "lint.rs" { "" } else { word }, reason))
        .collect();
    let found = new_faults(&before, faults_with(&sources, &LOCKED, &other));
    assert_eq!(
        found,
        vec!["lint.rs is in EVERY_TEST and gives no word of a lock in OTHER"]
    );
}

#[test]
fn arguments_rs_is_in_other_for_its_starts_of_the_programs_of_the_crate() {
    // The file holds `BUILT_PROGRAM`, in the path of each program it starts, and no other word of
    // `STARTS_CARGO`, so it is found as a file that starts `cargo` and is in neither list when
    // `OTHER` does not name it, and `OTHER` refuses its entry when the file holds no word.
    let sources = sources();
    let before = faults(&sources);
    let other: Vec<(&str, &str, &str)> = OTHER
        .iter()
        .copied()
        .filter(|(file, _, _)| *file != "arguments.rs")
        .collect();
    let found = new_faults(&before, faults_with(&sources, &LOCKED, &other));
    assert_eq!(found, vec![format!("arguments.rs {NEW_FILE_FAULT}")]);
    let found = added_by(|sources| {
        let code = source_mut(sources, "arguments.rs");
        assert!(
            code.contains(BUILT_PROGRAM),
            "arguments.rs is in OTHER for this word"
        );
        *code = code.replace(BUILT_PROGRAM, "CARGO_BIN_EXE");
    });
    assert_eq!(found, vec!["arguments.rs is in OTHER and starts no cargo"]);
}

#[test]
fn a_file_in_other_that_starts_no_cargo_is_found() {
    let found = added_by(|sources| {
        let code = source_mut(sources, "d7.rs");
        assert!(
            code.contains("checks/d") && code.contains(BUILT_PROGRAM),
            "d7.rs is in OTHER for these words"
        );
        *code = code.replace("checks/d", "checks/x");
        *code = code.replace(BUILT_PROGRAM, "CARGO_BIN_EXE");
    });
    assert_eq!(found, vec!["d7.rs is in OTHER and starts no cargo"]);
}

#[test]
fn an_exemption_for_a_function_that_holds_the_lock_is_found() {
    // The function of `skill.rs` that is exempt takes a `PATH` of its own: it is no longer one
    // that starts a command with no lock, and the exemption is out of date.
    let found = added_by(|sources| {
        replace_once(
            sources,
            "skill.rs",
            "    let output = Command::new(checker())\n        .args([\"--exchange\", exchange])",
            "    let output = Command::new(checker())\n        .env(\"PATH\", \"\")\n        .args([\"--exchange\", exchange])",
        );
    });
    assert_eq!(
        found,
        vec!["skill.rs: check_path is in EXEMPT and is not a function that starts a command with no lock"]
    );
}

/// What `faults_of_read_locks` says of a part of `d5.rs` that starts a command or the checker and
/// holds no guard, after the name of the part.
const NO_READ_LOCK_FAULT: &str =
    "starts a command or the checker and holds neither the read lock nor the write lock of its file";

#[test]
fn a_read_lock_taken_out_of_a_function_of_d5_is_found() {
    // `run_with` runs D5 with the read lock held; the same function without it starts the checker
    // while a test may be building it.
    let found = added_by(|sources| {
        replace_once(
            sources,
            "d5.rs",
            "    let _in_use = checker_in_use();\n    read_run(&d5_command(root, second, more).output().unwrap())",
            "    read_run(&d5_command(root, second, more).output().unwrap())",
        );
    });
    assert_eq!(found, vec![format!("d5.rs: run_with {NO_READ_LOCK_FAULT}")]);
}

#[test]
fn a_file_in_read_locked_that_is_not_a_test_file_is_found() {
    // `d5.rs` is in `OTHER` too, and each entry of `NO_READ_LOCK` names a part of it, so the fault
    // of `OTHER` and one fault for each entry stand beside the one of `READ_LOCKED`.
    let found = added_by(|sources| {
        take_out_file(sources, "d5.rs");
    });
    let mut expected = vec![
        "d5.rs is in OTHER and is not a test file".to_owned(),
        "d5.rs is in READ_LOCKED and is not a test file".to_owned(),
    ];
    expected.extend(NO_READ_LOCK.iter().map(|(file, function, _)| {
        format!(
            "{file}: {function} is in NO_READ_LOCK and is not a function that starts a command or the checker with no guard"
        )
    }));
    assert_eq!(found, expected);
}

#[test]
fn a_test_of_d5_that_is_renamed_is_read_by_its_new_name_and_its_entry_is_out_of_date() {
    // `an_argument_that_is_not_utf8_is_unmeasured` is in `NO_READ_LOCK`. Under another name it is a
    // part that starts a command and holds no guard, and the entry names no such part.
    let found = added_by(|sources| {
        replace_once(
            sources,
            "d5.rs",
            "fn an_argument_that_is_not_utf8_is_unmeasured() {",
            "fn an_argument_that_is_not_utf8_is_unmeasured_now() {",
        );
    });
    assert_eq!(
        found,
        vec![
            format!("d5.rs: an_argument_that_is_not_utf8_is_unmeasured_now {NO_READ_LOCK_FAULT}"),
            "d5.rs: an_argument_that_is_not_utf8_is_unmeasured is in NO_READ_LOCK and is not a function that starts a command or the checker with no guard".to_owned(),
        ]
    );
}

#[test]
fn an_entry_of_no_read_lock_for_a_part_that_holds_a_guard_is_found() {
    // The part takes the read lock: it is no longer one that starts a command with no guard, and
    // the entry is out of date.
    let found = added_by(|sources| {
        replace_once(
            sources,
            "d5.rs",
            "fn an_option_without_its_value_says_which() {\n",
            "fn an_option_without_its_value_says_which() {\n    let _in_use = checker_in_use();\n",
        );
    });
    assert_eq!(
        found,
        vec!["d5.rs: an_option_without_its_value_says_which is in NO_READ_LOCK and is not a function that starts a command or the checker with no guard"]
    );
}

/// One part for each word of `STARTS_CHECKER`, holding that word and no other word of the list.
const CHECKER_START_PARTS: [(&str, &str); 8] = [
    (".output()", "command.output().unwrap()"),
    (".status()", "command.status().unwrap()"),
    (".spawn()", "command.spawn().unwrap()"),
    ("Command::output(", "Command::output(&mut command).unwrap()"),
    ("Command::status(", "Command::status(&mut command).unwrap()"),
    ("Command::spawn(", "Command::spawn(&mut command).unwrap()"),
    ("d3::run(", "d3::run(&repo(), &first)"),
    ("d4::run(", "d4::run(&repo(), &first)"),
];

#[test]
fn each_word_of_starts_checker_alone_in_a_part_of_d5_is_a_start_and_each_guard_covers_it() {
    // The part is added to `d5.rs`. With no guard it is a fault, and with either word of
    // `READ_GUARDS` in it it is none. A word of `STARTS_CHECKER` that the table lacks, or that a
    // part of the table holds with another word, fails here.
    let base = sources();
    assert_eq!(
        CHECKER_START_PARTS.map(|(word, _)| word),
        STARTS_CHECKER,
        "the table holds one part for each word of STARTS_CHECKER, in its order"
    );
    for (word, start) in CHECKER_START_PARTS {
        let others: Vec<&str> = STARTS_CHECKER
            .into_iter()
            .filter(|other| *other != word && start.contains(other))
            .collect();
        assert!(others.is_empty(), "the part of {word} holds {others:?} too");
        let without = added_to(&base, |sources| {
            let code = source_mut(sources, "d5.rs");
            code.push_str("\nfn fixture_start() {\n    let _ = ");
            code.push_str(start);
            code.push_str(";\n}\n");
        });
        assert_eq!(
            without,
            vec![format!("d5.rs: fixture_start {NO_READ_LOCK_FAULT}")],
            "{word}"
        );
        for guard in READ_GUARDS {
            let with = added_to(&base, |sources| {
                let code = source_mut(sources, "d5.rs");
                code.push_str("\nfn fixture_start() {\n    let _held = ");
                code.push_str(guard);
                code.push_str(";\n    let _ = ");
                code.push_str(start);
                code.push_str(";\n}\n");
            });
            assert_eq!(with, Vec::<String>::new(), "{word} with {guard}");
        }
    }
}

#[test]
fn a_name_that_ends_in_a_guard_is_no_guard_in_d5() {
    // `not_checker_in_use()` ends in the word of the read lock and `not_checker_being_built()` in
    // the word of the write lock, and a call of either holds no lock.
    for name in ["not_checker_in_use()", "not_checker_being_built()"] {
        let part = format!(
            "\nfn fixture_start() {{\n    let _ = {name};\n    let _ = command.output().unwrap();\n}}\n"
        );
        let found = added_by(|sources| {
            source_mut(sources, "d5.rs").push_str(&part);
        });
        assert_eq!(
            found,
            vec![format!("d5.rs: fixture_start {NO_READ_LOCK_FAULT}")],
            "{name}"
        );
    }
}

/// One part for each word of `STARTS_COMMAND`, holding that word and no other word of the list.
const START_PARTS: [(&str, &str); 7] = [
    (".output()", "command.output().unwrap()"),
    (".status()", "command.status().unwrap()"),
    (".spawn()", "command.spawn().unwrap()"),
    ("Command::output(", "Command::output(&mut command).unwrap()"),
    ("Command::status(", "Command::status(&mut command).unwrap()"),
    ("Command::spawn(", "Command::spawn(&mut command).unwrap()"),
    ("build_cli(", "build_cli(&repo())"),
];

#[test]
fn each_word_of_starts_command_alone_in_a_part_is_a_start() {
    // The part is added to `launcher_d4.rs`, which takes `launcher_support`. A word added to
    // `STARTS_COMMAND` fails here until it has a part in `START_PARTS`, and a word taken out of the
    // list fails here because its part is no longer a start.
    for word in STARTS_COMMAND {
        assert!(
            START_PARTS.iter().any(|(held, _)| *held == word),
            "{word} has no part in START_PARTS"
        );
    }
    let base = sources();
    for (word, code) in START_PARTS {
        for (other, _) in START_PARTS {
            assert!(
                other == word || !code.contains(other),
                "the part of {word} holds {other}"
            );
        }
        let found = added_to(&base, |sources| {
            source_mut(sources, "launcher_d4.rs").extend([
                "\nfn fixture_start() {\n    ",
                code,
                "\n}\n",
            ]);
        });
        assert_eq!(
            found,
            vec![format!("launcher_d4.rs: fixture_start {UNLOCKED}")],
            "{word}"
        );
    }
}

#[test]
fn a_command_started_with_status_or_spawn_is_found() {
    // The helper of `checks/d3` again, with the start written as `.status()` and as `.spawn()`.
    // The helper holds no other word of `STARTS_COMMAND`, so the word of the form is the one that
    // finds it.
    assert_run_launcher_of_d3_holds_no_start();
    let base = sources();
    for start in [
        "command.status().unwrap()",
        "command.spawn().unwrap().wait_with_output().unwrap()",
    ] {
        let found = added_to(&base, |sources| {
            replace_once(
                sources,
                "launcher_d3.rs",
                "run_building(&mut command)",
                start,
            );
        });
        assert_eq!(
            found,
            vec![format!("launcher_d3.rs: run_launcher {UNLOCKED}")],
            "{start}"
        );
    }
}

#[test]
fn a_word_in_a_comment_after_code_is_not_a_hold() {
    let code = without_comments(
        "fn run() {\n    command.output().unwrap() // building()\n    let url = \"http://example.test\"; // PATH\n}\n",
    );
    assert!(starts_without_a_lock(&code), "{code}");
    assert!(code.contains("http://example.test"), "{code}");
    assert!(
        !code.contains("building()") && !code.contains("PATH"),
        "{code}"
    );
}

// The tests that follow hold what the reader does today with the texts that the head of the file
// says it reads wrongly, one test for each text.

#[test]
fn a_line_inside_a_string_that_opens_at_the_first_column_begins_a_part() {
    // The string runs over two lines and its second line opens with a letter. The function that
    // takes the guard is read in two pieces, and the second piece starts a command with no guard.
    let code = without_comments(
        "fn run() {\n    let _building = building();\n    let text = \"one\ntwo\";\n    command.output().unwrap();\n}\n",
    );
    let pieces = parts(&code);
    assert_eq!(pieces.len(), 2, "{code}");
    assert!(!starts_without_a_lock(&pieces[0]), "{}", pieces[0]);
    assert!(starts_without_a_lock(&pieces[1]), "{}", pieces[1]);
    assert_eq!(label(&pieces[1]), "two\";");
}

#[test]
fn a_word_in_a_block_comment_or_a_string_counts_as_it_stands() {
    for hold in ["    /* building() */", "    let text = \"building()\";"] {
        let code = without_comments(&format!(
            "fn run() {{\n{hold}\n    command.output().unwrap()\n}}\n"
        ));
        assert!(!starts_without_a_lock(&code), "a hold: {hold}");
    }
    for start in [
        "    /* command.output() */",
        "    let text = \"command.output()\";",
    ] {
        let code = without_comments(&format!("fn run() {{\n{start}\n}}\n"));
        assert!(starts_without_a_lock(&code), "a start: {start}");
    }
}

#[test]
fn a_quote_in_a_character_literal_starts_a_string_for_code_of() {
    let line = "    let name = text.trim_matches('\"'); // building()";
    assert_eq!(code_of(line), line);
    let code = without_comments(&format!(
        "fn run() {{\n{line}\n    command.output().unwrap()\n}}\n"
    ));
    assert!(!starts_without_a_lock(&code), "{code}");
}

#[test]
fn the_line_that_closes_a_string_over_several_lines_is_read_from_a_wrong_start() {
    // `code_of` starts each line outside a string, so the closing quote opens one, and a comment
    // after it stays in the code.
    let closing = "end\"; // building()";
    assert_eq!(code_of(closing), closing);
    // The next quote ends that string, so the `//` of a later string cuts the line there, and the
    // start after it is not read.
    let later = "end\"; let url = \"http://example.test\"; command.output().unwrap();";
    assert_eq!(code_of(later), "end\"; let url = \"http:");
    let code = without_comments(&format!("fn run() {{\n    let text = \"one\n{later}\n}}\n"));
    assert!(!code.contains(".output()"), "{code}");
    assert!(!starts_without_a_lock(&code), "{code}");
}

#[test]
fn a_line_that_continues_a_string_is_read_as_code() {
    let code = without_comments(
        "fn run() {\n    let text = \"see\n http://example.test and command.output()\n// a line of the string\n end\";\n}\n",
    );
    // The `//` of the URL cuts its line, and the line that begins with `//` is dropped whole, so
    // that no empty line stays in its place.
    assert_eq!(code, "fn run() {\n    let text = \"see\n http:\n end\";\n}");
}

#[test]
fn the_test_files_of_the_other_crates_start_no_cargo() {
    // The head of the file and `docs/development.md` say that no `.rs` file under `tests/` of
    // another crate holds a word of `STARTS_CARGO` but `BUILT_PROGRAM`, and that each `tests/`
    // folder holds a file. The crates are the folders of `crates/` that have a `tests/` folder, and
    // `each_other_crate_is_listed_and_read_one_by_one` holds that each is read. The same read of
    // the tests of this crate, with every word, finds some, and a file in a folder is read, as
    // `a_test_file_in_a_folder_of_another_crate_is_read` holds, so an empty result is not a reader
    // that sees nothing.
    let crates = repo().join("crates");
    assert!(
        !other_crates_tests(&crates).is_empty(),
        "no other crate has a tests folder"
    );
    assert_eq!(
        faults_of_other_crates(&crates),
        Vec::<String>::new(),
        "a test file of another crate holds a word of STARTS_CARGO: move the test to crates/aealp-checks/tests, where LOCKED and OTHER cover it; a tests folder that holds no .rs file reads nothing"
    );
    let (found, count) =
        files_that_start_cargo(&repo().join("crates/aealp-checks/tests"), &STARTS_CARGO);
    assert!(count > 0, "no .rs file under crates/aealp-checks/tests");
    assert!(!found.is_empty(), "the control found no file in {count}");
}

#[test]
fn a_test_file_in_a_folder_of_another_crate_is_read() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("common")).unwrap();
    fs::write(
        dir.path().join("common/mod.rs"),
        "fn build() {\n    let program = \"cargo\";\n}\n",
    )
    .unwrap();
    fs::write(dir.path().join("top.rs"), "fn top() {}\n").unwrap();
    let (found, read) = files_that_start_cargo(dir.path(), &STARTS_CARGO);
    assert_eq!(read, 2, "{found:?}");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].ends_with("common/mod.rs"), "{found:?}");
}

#[test]
#[should_panic(expected = "sub/bad.rs cannot be read as text")]
fn a_file_of_another_crate_that_cannot_be_read_is_named_by_its_path() {
    // The file stands in a folder, so that its path and its name read differently: the test of the
    // sources of this crate, `a_test_file_that_cannot_be_read_stops_the_test`, names `bad.rs` alone.
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("sub/bad.rs"), [0xff, 0xfe, 0xfd]).unwrap();
    files_that_start_cargo(dir.path(), &STARTS_CARGO);
}

#[test]
fn a_word_in_a_comment_line_of_a_file_of_another_crate_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("top.rs"), "// cargo build\nfn top() {}\n").unwrap();
    let (found, read) = files_that_start_cargo(dir.path(), &STARTS_CARGO);
    assert_eq!((found.len(), read), (0, 1), "{found:?}");
}

#[test]
fn each_other_crate_is_listed_and_read_one_by_one() {
    // The folder `crates` of a fixture: this crate, whose tests start cargo and are left out; `alpha`
    // with a clean test; `beta` with an empty `tests/` folder; `gamma` with a word of `STARTS_CARGO`
    // in a module file; `delta` with no `tests/` folder; a file; and a name that begins with a dot.
    // A list that holds the first folder alone, or the crates that this repository has, fails the
    // first assertion, and a read that asks `read > 0` of the sum over the crates instead of each
    // crate fails the second.
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    write(
        "aealp-checks/tests/own.rs",
        "fn build() { let p = \"cargo\"; }\n",
    );
    write("alpha/tests/top.rs", "fn top() {}\n");
    fs::create_dir_all(dir.path().join("beta/tests")).unwrap();
    write(
        "gamma/tests/common/mod.rs",
        "fn build() { let p = \"cargo\"; }\n",
    );
    write("delta/src/lib.rs", "fn lib() {}\n");
    write("notes.txt", "text\n");
    write(".hidden/tests/x.rs", "fn build() { let p = \"cargo\"; }\n");
    let at = |path: &str| dir.path().join(path);
    assert_eq!(
        other_crates_tests(dir.path()),
        [at("alpha/tests"), at("beta/tests"), at("gamma/tests")]
    );
    assert_eq!(
        faults_of_other_crates(dir.path()),
        [
            format!("{} holds no .rs file", at("beta/tests").display()),
            format!(
                "{} holds a word of STARTS_CARGO",
                at("gamma/tests/common/mod.rs").display()
            ),
        ]
    );
}

#[test]
fn entries_come_in_the_order_of_their_names() {
    // Created in the reverse of their order, with more names than a listing is likely to give in
    // order by itself. A copy that reverses the order fails. A copy that leaves out the sort fails
    // only where the file system lists these names out of order, which this test does not make it
    // do.
    let dir = tempfile::tempdir().unwrap();
    for number in (0..16).rev() {
        fs::write(dir.path().join(format!("f{number:02}.rs")), "fn f() {}\n").unwrap();
    }
    let names: Vec<String> = entries(dir.path())
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let wanted: Vec<String> = (0..16).map(|number| format!("f{number:02}.rs")).collect();
    assert_eq!(names, wanted);
}

#[test]
fn a_folder_that_cannot_be_listed_is_named_by_its_path() {
    // The message starts with the whole path of the folder, so a message that gives the last part
    // of the path alone, or the last two, does not meet it.
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no_such_folder");
    let panic = std::panic::catch_unwind(|| entries(&missing)).unwrap_err();
    let message = panic.downcast_ref::<String>().unwrap();
    assert!(
        message.starts_with(&format!("{} cannot be listed", missing.display())),
        "{message}"
    );
}

#[test]
fn the_faults_that_the_base_has_are_not_added() {
    // `before` is empty in each call that works on the real sources, so only a call with a fault in
    // `before` reaches the filter.
    let fault = |text: &str| text.to_owned();
    assert_eq!(
        new_faults(&[fault("a"), fault("c")], vec![fault("a"), fault("b")]),
        [fault("b")]
    );
    assert!(new_faults(&[fault("a")], vec![fault("a")]).is_empty());
    assert_eq!(new_faults(&[], vec![fault("a")]), [fault("a")]);
}

#[test]
fn a_function_whose_name_ends_in_building_is_no_guard() {
    // `fn rebuilding()` holds `building()`, as a word, and starts a command: the reader reports it.
    // The guard in a body, and the guard by its path, are guards.
    // The word follows a letter in `rebuilding`, an underscore in `through_run_building` and a
    // digit in `phase2building`. A reader that leaves out the underscore, or the digit, takes the
    // second or the third for a guard.
    let base = sources();
    let part = |head: &str, guard: &str| {
        format!("\nfn {head} {{\n{guard}    command.output().unwrap();\n}}\n")
    };
    for name in ["rebuilding", "through_run_building", "phase2building"] {
        let longer = added_to(&base, |sources| {
            source_mut(sources, "launcher_d4.rs").push_str(&part(&format!("{name}()"), ""));
        });
        assert_eq!(
            longer,
            vec![format!("launcher_d4.rs: {name} {UNLOCKED}")],
            "{name}"
        );
    }
    for guard in [
        "    let _building = building();\n",
        "    let _building = launcher_support::building();\n",
    ] {
        let guarded = added_to(&base, |sources| {
            source_mut(sources, "launcher_d4.rs").push_str(&part("guarded()", guard));
        });
        assert_eq!(guarded, Vec::<String>::new(), "{guard}");
    }
}

#[test]
#[should_panic(expected = "extra/main.rs cannot be read as text")]
fn a_folder_named_main_rs_stops_the_test() {
    // Cargo takes `tests/extra/main.rs` as a test file whatever it is, and stops at a directory, so
    // the test stops at it too.
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("extra/main.rs")).unwrap();
    sources_in(dir.path());
}

#[cfg(unix)]
#[test]
#[should_panic(expected = "/extra/main.rs cannot be looked up")]
fn a_main_rs_that_cannot_be_looked_up_is_named_by_its_path() {
    // `extra` is a link to a folder whose `main.rs` is a link to itself, which no lookup resolves.
    // The expectation starts with a slash, so a message that gives the name of the folder alone
    // does not meet it: the message holds the whole path.
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("real")).unwrap();
    std::os::unix::fs::symlink("main.rs", dir.path().join("real/main.rs")).unwrap();
    std::os::unix::fs::symlink("real", dir.path().join("extra")).unwrap();
    sources_in(dir.path());
}

#[cfg(unix)]
#[test]
#[should_panic(expected = "/loop cannot be looked up")]
fn a_folder_that_cannot_be_looked_up_is_not_read_as_no_folder() {
    // A link to itself has no target to look up. `Path::is_dir` says no for it, and the folder
    // would be left out without a word.
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink("loop", dir.path().join("loop")).unwrap();
    rs_files(dir.path());
}

#[test]
fn a_name_that_begins_with_a_dot_is_not_read() {
    // Cargo takes no such file as a test. An editor leaves `.#file.rs`, a link to a file that is
    // not there, beside a file with unsaved changes.
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".hidden.rs"), [0xff, 0xfe, 0xfd]).unwrap();
    fs::create_dir(dir.path().join(".hidden")).unwrap();
    fs::write(
        dir.path().join(".hidden/main.rs"),
        "fn build() { Command::new(\"cargo\"); }\n",
    )
    .unwrap();
    fs::write(dir.path().join("top.rs"), "fn top() {}\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("missing.rs", dir.path().join(".#editor.rs")).unwrap();
    let names: Vec<String> = sources_in(dir.path()).into_keys().collect();
    assert_eq!(names, ["top.rs"]);
    let (found, read) = files_that_start_cargo(dir.path(), &STARTS_CARGO);
    assert_eq!((found.len(), read), (0, 1), "{found:?}");
}

#[test]
fn code_of_cuts_a_line_at_two_slashes_and_reads_the_shortest_lines_whole() {
    assert_eq!(code_of(""), "");
    assert_eq!(code_of("\""), "\"");
    assert_eq!(code_of("/"), "/");
    assert_eq!(code_of("a/b"), "a/b");
    assert_eq!(code_of("//"), "");
}

#[test]
fn code_of_reads_a_quote_after_a_backslash_as_part_of_the_string() {
    // The quote after the backslash does not end the string, so the two slashes after it are text
    // and the comment is the one after the string. Without the arm for the backslash the string
    // ends at that quote, and the line is cut at the slashes inside it.
    let line = "let a = \"x\\\"y // z\"; // c";
    assert_eq!(code_of(line), "let a = \"x\\\"y // z\"; ");
}

#[test]
#[should_panic(expected = "fixture_missing.rs is not a test file, and this test changes it")]
fn a_change_of_a_file_that_is_not_there_names_the_file() {
    replace_once(&mut sources(), "fixture_missing.rs", "a", "b");
}

#[test]
#[should_panic(expected = "fixture_missing.rs is not a test file, and this test takes it out")]
fn a_file_taken_out_that_is_not_there_names_the_file() {
    take_out_file(&mut sources(), "fixture_missing.rs");
}

#[test]
#[should_panic(expected = "skill.rs is a file of the sources already")]
fn a_fixture_that_takes_the_name_of_a_file_is_refused() {
    add_file(&mut sources(), "skill.rs", "fn fixture() {}\n");
}
