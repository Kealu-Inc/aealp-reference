//! D5: a second program, written apart from the first, gives the same verdict on every case.
//!
//! The first program is the checker, `aealp-check`. The second is another Rust crate (by default
//! `crates/aealp-second-check`, binary `aealp-second-check`) with the same command line:
//! `--exchange a|b|c|ack <file>`, the same printed lines and the same exit codes. D5 makes four readings of the second crate, each yes or no, and then runs both programs on
//! the cases of the corpus.
//!
//! The readings are static. Each is made on the files of the second crate and says what is in them:
//!
//! - Rust: the second directory has a `Cargo.toml` with a `[package]` that has a name, and at least
//!   one `.rs` file under it.
//! - Separate crate: its package name is not that of the first package or of the package of the
//!   repository checks (both read from their manifests below `crates/`), its manifest is not the
//!   first's, neither directory is inside the other, and the first crate does not reach into the
//!   second: no path of the manifest of the first crate (the `path` of its targets, `build` of its
//!   package and the `path` of each dependency) lies inside the second directory, no symbolic link
//!   under the first crate leads into it, and no `include!`, `include_str!`, `include_bytes!` or
//!   `path` attribute of a `.rs` file of the first crate has a string, or macro strings joined, that
//!   lies inside it. The first crate is not read for words: its text may mention the second.
//! - Manifest independent: no dependency of the second manifest or of any other `Cargo.toml` under
//!   the second directory is the first package or the package of the repository checks, by its key,
//!   by a `package` rename, or by a `path` that lies inside the directory of either, and none has a
//!   `path` that lies outside the second directory, since a crate there is not part of the second
//!   program. Every table that can hold a dependency is read: the three dependency tables (with the
//!   spelling that cargo accepts for each), the same under `target.<cfg>`, `workspace.dependencies`,
//!   every `patch.<source>` and `replace`. A dependency with `workspace = true` is the entry of the
//!   same key in `[workspace.dependencies]` of the manifest of the workspace, read as a dependency
//!   is.
//! - No source reference: no `.rs` file under the second directory names `aealp_check`,
//!   `aealp_checks`, `aealp-check` or `aealp-checks` as a whole word, whatever the case of its
//!   letters, in code, a comment or a string; none holds `include!`, `include_str!`, `include_bytes!`
//!   or a `path` attribute with a string that lies, resolved against the directory of the file (or
//!   of the second directory, for the macros), inside the directory of either package; for a macro the
//!   strings joined in order, with the argument of `env!(` left out, are read too, as `concat!`
//!   puts them together; and no symbolic link under the second directory leads into either. The
//!   `path` of `[lib]`, `[[bin]]`, `[[test]]`, `[[bench]]` and `[[example]]` and the `build` of the
//!   package, in every `Cargo.toml` under the second directory, lie inside neither package, and a
//!   `.rs` file among them outside the second directory is read as that one file, and its `mod`
//!   children are not read. A path
//!   into `schemas/`, `examples/` or the data files of `checks/` is allowed.
//!
//! Each reading states its first no in one `D5 fails:` line that names the file and, where the file
//! has one, the line and the key. A reading that holds is yes. They are readings of files, so they do
//! not show that the second program was written without reading the first.
//!
//! D5 then builds the second program (`cargo build` for its manifest, the executable that cargo
//! names, as D3 does for the first) unless `--second-bin` gives it, and the first as D3 does. It
//! builds nothing when the second crate is not Rust and `--second-bin` is not given. The
//! cases are those of D3 and D4, read with their measurement ([`crate::d3::measure_exchanges`] and
//! [`crate::d4::measure_reports`]): tasks and handoffs, and reports. They are also the cases of the
//! acknowledgement, which no other launcher reads ([`crate::d3::measure_acknowledgements`]).
//! Both programs are started on each case. The expectation of the case is the oracle, and the
//! first program is not: a case fails when the second program prints or exits otherwise than the
//! case expects, and when the two programs do not do the same, and its line says what each
//! printed.
//!
//! The program is unmeasured when a program cannot be built or started, when a case, a schema or a
//! manifest of the repository cannot be read, when a file of the second crate or a file or directory
//! of the first crate cannot be read, and when a `Cargo.toml` under the second directory other than
//! its own is not TOML. An unmeasured reason and no failure exits 2, and a pass is printed only when
//! neither was observed.
//!
//! Every name and text that a line holds is written with its control characters escaped, so that a
//! file name or an output of a program cannot make a line of its own.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use toml::de::{DeString, DeTable, DeValue};
use toml::Spanned;

pub use crate::corpus::Report;
use crate::corpus::{rel, Findings};
pub use crate::d3::Cli;
use crate::d3::{
    build_artifact, directories_exist, measure_acknowledgements, measure_exchanges, mismatch,
    observe, resolve_binary, Case, Tally,
};
use crate::d4::{dedupe, measure_reports};
use crate::{escape_controls, escape_name, show_path};

/// The directory of the first crate, the checker, below the root.
const FIRST_DIR: &str = "crates/aealp-check";

/// The directory of the crate of the repository checks, below the root.
const CHECKS_DIR: &str = "crates/aealp-checks";

/// The directory of the second crate below the root, when none is given.
pub const SECOND_DIR: &str = "crates/aealp-second-check";

/// How the lines of the reading of a separate crate begin.
const NOT_SEPARATE: &str = "the second program is not a separate crate";

/// How the lines begin that name a dependency of the second manifest on the first crate, and one on a
/// crate outside the second directory.
const DEPENDS_ON_FIRST: &str = "the second manifest depends on the first crate";
const DEPENDS_OUTSIDE: &str = "the second manifest depends on a crate outside its own directory";

/// The names that a source file of the second crate must not hold, besides the package names that
/// the manifests give: the two packages of this repository.
const NAMES: [&str; 2] = ["aealp-check", "aealp-checks"];

/// The tables of a manifest that hold dependencies, in the spellings that cargo accepts.
const DEPENDENCY_TABLES: [&str; 5] = [
    "dependencies",
    "dev-dependencies",
    "dev_dependencies",
    "build-dependencies",
    "build_dependencies",
];

/// What D5 is asked to run.
#[derive(Debug, Clone)]
pub struct Options {
    /// The first program, the checker.
    pub first: Cli,
    /// The directory of the second crate: below the root, unless the path is absolute.
    pub second: PathBuf,
    /// The second program as an executable, started as it is with no build. The readings of the
    /// second crate are made all the same.
    pub second_bin: Option<PathBuf>,
}

/// A package of this repository that the second program is not, does not depend on and does not
/// refer to.
struct Protected {
    name: String,
    dir: PathBuf,
    /// The path of its manifest as a line prints it, and the text of the manifest, which the reading
    /// of the first crate toward the second reads again.
    shown: String,
    text: String,
}

/// The first no of each reading of the second crate, as a line says it, or `None` for a yes.
#[derive(Default)]
struct Readings {
    rust: Option<String>,
    separate: Option<String>,
    manifest: Option<String>,
    source: Option<String>,
}

impl Readings {
    fn failures(&self) -> impl Iterator<Item = &String> {
        [&self.rust, &self.separate, &self.manifest, &self.source]
            .into_iter()
            .flatten()
    }
}

/// A manifest that was read and parsed. The spans of the parse say where each key is.
struct Manifest<'a> {
    /// The path as a line prints it.
    shown: String,
    /// The directory of the manifest, from which its paths are resolved.
    dir: PathBuf,
    text: &'a str,
    doc: DeTable<'a>,
}

impl Manifest<'_> {
    /// `<file>:<line>` of the byte `offset`.
    fn at(&self, offset: usize) -> String {
        format!("{}:{}", self.shown, line_of(self.text, offset))
    }
}

/// The files that the walk of the second directory found.
#[derive(Default)]
struct Tree {
    /// The `.rs` files, symbolic links to files among them, in the order of their paths.
    sources: Vec<PathBuf>,
    /// The symbolic links.
    links: Vec<PathBuf>,
    /// The files named `Cargo.toml`, symbolic links to files among them.
    manifests: Vec<PathBuf>,
    /// The `.rs` files that a manifest names outside the second directory. The walk did not find
    /// them, so they are read with `sources` and are no Rust under the second directory.
    named: Vec<PathBuf>,
    /// The `.rs` files that a manifest names outside the second directory and that could not be
    /// looked at. Each is said once as unmeasured, however the manifests spell its path.
    unlooked: Vec<PathBuf>,
    /// The walk could not look at something under the directory, and recorded why as unmeasured. A
    /// tree that holds no `.rs` file then does not show that there is none.
    incomplete: bool,
}

impl Tree {
    /// Records that the walk could not look at `path`: the reason is unmeasured, and the tree is
    /// incomplete.
    fn could_not_read(
        &mut self,
        found: &mut Findings,
        root: &Path,
        path: &Path,
        why: &std::io::Error,
    ) {
        found
            .unmeasured
            .push(format!("cannot read {}: {why}", under(root, path)));
        self.incomplete = true;
    }
}

/// Runs D5 on the repository at `root`.
#[must_use]
pub fn run(root: &Path, options: &Options) -> Report {
    let mut found = Findings::default();
    let second_dir = root.join(&options.second);
    let (readings, package) = read_second(root, &second_dir, &mut found);
    found.failures.extend(readings.failures().cloned());
    let programs = start_programs(
        options,
        &second_dir,
        &readings,
        package.as_deref(),
        &mut found,
    );
    let mut tallies_ac = BTreeMap::new();
    let mut tally_b = Tally::default();
    let mut tally_ack = Tally::default();
    let mut cases = Vec::new();
    if directories_exist(root, &mut found) {
        measure_exchanges(root, &mut found, &mut tallies_ac, &mut cases);
        measure_reports(root, &mut found, &mut tally_b, &mut cases);
        measure_acknowledgements(root, &mut found, &mut tally_ack, &mut cases);
    }
    if let Some((first, second)) = &programs {
        compare_programs(first, second, &cases, &mut found);
    }
    // `examples/` is read once for tasks and handoffs, once for reports and once for
    // acknowledgements, and a failure of the one is a failure of the others.
    dedupe(&mut found.failures);
    dedupe(&mut found.unmeasured);
    let mut lines: Vec<String> = found
        .failures
        .iter()
        .map(|reason| format!("D5 fails: {reason}"))
        .collect();
    lines.extend(
        found
            .unmeasured
            .iter()
            .map(|reason| format!("unmeasured: {reason}")),
    );
    let exit_code = if !found.failures.is_empty() {
        1
    } else if !found.unmeasured.is_empty() {
        2
    } else {
        lines.push(pass_line(&tallies_ac, &tally_b, &tally_ack));
        0
    };
    let lines = lines.iter().map(|line| escape_controls(line)).collect();
    Report { lines, exit_code }
}

/// The line of a pass: the cases that were run, counted as D3 and D4 count them, and the four
/// readings, which are all yes when nothing failed.
fn pass_line(
    tallies_ac: &BTreeMap<&'static str, Tally>,
    tally_b: &Tally,
    tally_ack: &Tally,
) -> String {
    let count = |tally: Option<&Tally>| tally.map_or(0, |t| t.accepted.saturating_add(t.refused));
    let tasks = count(tallies_ac.get("A"));
    let handoffs = count(tallies_ac.get("C"));
    let reports = count(Some(tally_b));
    let acknowledgements = count(Some(tally_ack));
    format!(
        "D5 passes: {} cases (tasks {tasks}, handoffs {handoffs}, reports {reports}, acknowledgements {acknowledgements}), 0 differences, Rust yes, separate crate yes, manifest independent yes, no source reference yes",
        tasks
            .saturating_add(handoffs)
            .saturating_add(reports)
            .saturating_add(acknowledgements)
    )
}

/// The two programs, the second built first. The second is the file `--second-bin` names, or is
/// built from its crate when the reading of Rust holds, and the first is built or named as D3 does.
/// Neither is built when there is nothing to compare it with.
fn start_programs(
    options: &Options,
    second_dir: &Path,
    readings: &Readings,
    package: Option<&str>,
    found: &mut Findings,
) -> Option<(PathBuf, PathBuf)> {
    let second = match (&options.second_bin, package) {
        (Some(path), _) => Some(path.clone()),
        (None, Some(package)) if readings.rust.is_none() => {
            build_second(second_dir, package, found)
        }
        (None, _) => None,
    };
    let second = second?;
    let first = resolve_binary(&options.first, found)?;
    Some((first, second))
}

/// Starts both programs on every case. A case fails when the second program does not do what the
/// case expects, and when the two programs do not do the same. A program that cannot be started is
/// one unmeasured reason, said once, and no further case is run.
fn compare_programs(first: &Path, second: &Path, cases: &[Case], found: &mut Findings) {
    for case in cases {
        let start = |binary: &Path, what: &str, found: &mut Findings| {
            observe(binary, case.exchange, &case.file)
                .map_err(|e| {
                    found
                        .unmeasured
                        .push(format!("cannot run {what} {}: {e}", show_path(binary)));
                })
                .ok()
        };
        let first_seen = start(first, "the checker", found);
        let second_seen = start(second, "the second program", found);
        let (Some(first_seen), Some(second_seen)) = (first_seen, second_seen) else {
            return;
        };
        if first_seen != second_seen || mismatch(&case.expected, &second_seen).is_some() {
            found.failures.push(format!(
                "case {}: expected {}, the first program got {}, the second program got {}",
                case.shown,
                case.expected.describe(),
                first_seen.describe(),
                second_seen.describe()
            ));
        }
    }
}

/// Builds the second program and returns its path: the `compiler-artifact` message of
/// `cargo build` names it. It is the binary that has the name of the package. The unmeasured reason
/// is recorded when it cannot be built.
fn build_second(dir: &Path, package: &str, found: &mut Findings) -> Option<PathBuf> {
    match build_binary(dir, package) {
        Ok(path) => Some(path),
        Err(why) => {
            found
                .unmeasured
                .push(format!("cannot build the second program: {why}"));
            None
        }
    }
}

fn build_binary(dir: &Path, package: &str) -> Result<PathBuf, String> {
    let manifest = dir.join("Cargo.toml");
    build_artifact(
        dir,
        &[OsStr::new("--manifest-path"), manifest.as_os_str()],
        package,
    )
}

// The readings of the second crate.

/// Makes the four readings of the second crate at `dir`, and returns them with the name of its
/// package, which the build needs. The readings of manifests are made on every `Cargo.toml` under
/// `dir`, its own first.
fn read_second(root: &Path, dir: &Path, found: &mut Findings) -> (Readings, Option<String>) {
    let mut readings = Readings::default();
    let mut package = None;
    let Some(protected) = read_protected(root, found) else {
        return (readings, package);
    };
    // A directory that cannot be looked at is not a directory that is not there.
    match fs::metadata(dir) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            readings.rust = Some(missing_reading(root, dir, "is not a directory"));
            return (readings, package);
        }
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            readings.rust = Some(missing_reading(root, dir, "does not exist"));
            return (readings, package);
        }
        Err(e) => {
            found
                .unmeasured
                .push(format!("cannot read {}: {e}", under(root, dir)));
            return (readings, package);
        }
    }
    let mut tree = Tree::default();
    walk(dir, root, &mut tree, found, Some(&dir.join("target")));
    let path = dir.join("Cargo.toml");
    let file = under(root, &path);
    let text = match fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            readings.rust = Some(format!(
                "the second program is not Rust: {} has no Cargo.toml",
                under(root, dir)
            ));
            None
        }
        Err(e) => {
            found.unmeasured.push(format!("cannot read {file}: {e}"));
            None
        }
    };
    let own = match text.as_deref().map(|text| parse_manifest(&file, dir, text)) {
        Some(Ok(manifest)) => Some(manifest),
        Some(Err(why)) => {
            readings.rust = Some(format!("the second program is not Rust: {why}"));
            None
        }
        None => None,
    };
    let other_texts = read_other_manifests(root, &path, &tree, found);
    let others: Vec<Manifest<'_>> = other_texts
        .iter()
        .filter_map(|(shown, at, text)| {
            match parse_manifest(shown, at.parent().unwrap_or(dir), text) {
                Ok(manifest) => Some(manifest),
                Err(why) => {
                    found.unmeasured.push(why);
                    None
                }
            }
        })
        .collect();
    if let Some(own) = &own {
        add_named_sources(own, root, dir, &protected, &mut tree, found);
        readings.rust = rust_reading(own, root, dir, &tree);
        package = package_name(own).map(|(name, _)| name.to_owned());
    }
    for manifest in &others {
        add_named_sources(manifest, root, dir, &protected, &mut tree, found);
    }
    let manifests: Vec<&Manifest<'_>> = own.iter().chain(&others).collect();
    readings.manifest = manifest_reading(&manifests, root, dir, &protected, found);
    readings.separate = separate_reading(root, dir, own.as_ref(), &protected, found);
    readings.source = source_reading(root, dir, &tree, &protected, found).or_else(|| {
        manifests
            .iter()
            .find_map(|manifest| target_reading(manifest, dir, &protected))
    });
    (readings, package)
}

/// The manifests under the second directory other than its own, as the path a line prints, the path
/// and the text. An unmeasured reason is recorded for each that cannot be read.
fn read_other_manifests(
    root: &Path,
    own: &Path,
    tree: &Tree,
    found: &mut Findings,
) -> Vec<(String, PathBuf, String)> {
    let mut texts = Vec::new();
    for path in tree.manifests.iter().filter(|path| *path != own) {
        let shown = under(root, path);
        match fs::read_to_string(path) {
            Ok(text) => texts.push((shown, path.clone(), text)),
            Err(e) => found.unmeasured.push(format!("cannot read {shown}: {e}")),
        }
    }
    texts
}

/// The line for a second directory that is not a directory: `what` says whether it is a file or is
/// not there.
fn missing_reading(root: &Path, dir: &Path, what: &str) -> String {
    format!("the second crate is missing: {} {what}", under(root, dir))
}

/// Adds to `tree.named` the `.rs` files that the manifest names outside the second directory `dir`, so
/// that they are read with the files of the tree. A file that the walk found, or that another manifest
/// named, is not added again, however each spells its path, and neither is a file inside either
/// protected package: the reading of the targets names its path. A file that cannot be looked at is
/// not a file that is not there: the reason is unmeasured, said once for each file, and the tree is not marked
/// incomplete, because the file is not under the second directory, so that `no .rs file under` is
/// still said when the walk found none.
fn add_named_sources(
    manifest: &Manifest<'_>,
    root: &Path,
    dir: &Path,
    protected: &[Protected],
    tree: &mut Tree,
    found: &mut Findings,
) {
    let second = resolve(dir);
    for (_, _, text) in target_paths(manifest) {
        let path = manifest.dir.join(text);
        let is_rust = path.extension().is_some_and(|extension| extension == "rs");
        let real = resolve(&path);
        let same = |held: &PathBuf| resolve(held) == real;
        if is_rust
            && !real.starts_with(&second)
            && holding(protected, &path).is_none()
            && !tree.sources.iter().any(same)
            && !tree.named.iter().any(same)
            && !tree.unlooked.iter().any(same)
        {
            match fs::metadata(&path) {
                Ok(meta) if meta.is_file() => tree.named.push(path),
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
                Err(e) => {
                    found
                        .unmeasured
                        .push(format!("cannot read {}: {e}", under(root, &path)));
                    tree.unlooked.push(path);
                }
            }
        }
    }
}

/// The first package and the package of the repository checks, read from their manifests. An
/// unmeasured reason is recorded for each that cannot be read.
fn read_protected(root: &Path, found: &mut Findings) -> Option<Vec<Protected>> {
    let mut packages = Vec::new();
    for dir in [FIRST_DIR, CHECKS_DIR] {
        let dir = root.join(dir);
        let path = dir.join("Cargo.toml");
        let file = under(root, &path);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                found.unmeasured.push(format!("cannot read {file}: {e}"));
                continue;
            }
        };
        match parse_manifest(&file, &dir, &text) {
            Ok(manifest) => match package_name(&manifest) {
                Some((name, _)) => packages.push(Protected {
                    name: name.to_owned(),
                    shown: file,
                    text: text.clone(),
                    dir,
                }),
                None => found
                    .unmeasured
                    .push(format!("{file} has no [package] name")),
            },
            Err(why) => found.unmeasured.push(why),
        }
    }
    (packages.len() == 2).then_some(packages)
}

fn parse_manifest<'a>(shown: &str, dir: &Path, text: &'a str) -> Result<Manifest<'a>, String> {
    match DeTable::parse(text) {
        Ok(doc) => Ok(Manifest {
            shown: shown.to_owned(),
            dir: dir.to_path_buf(),
            text,
            doc: doc.into_inner(),
        }),
        Err(e) => {
            let line = e.span().map_or_else(String::new, |span| {
                format!(" (line {})", line_of(text, span.start))
            });
            Err(format!("{shown} is not valid TOML: {}{line}", e.message()))
        }
    }
}

/// The path of `path` under `root` as a line prints it, with `.` for the root itself.
fn under(root: &Path, path: &Path) -> String {
    let text = rel(root, path);
    if text.is_empty() {
        ".".to_owned()
    } else {
        text
    }
}

/// The line of the byte `offset` of `text`, counted from 1.
fn line_of(text: &str, offset: usize) -> usize {
    text.get(..offset)
        .map_or(0, |before| before.matches('\n').count())
        .saturating_add(1)
}

fn text_of<'x>(key: &'x Spanned<DeString<'_>>) -> &'x str {
    key.get_ref()
}

fn string_of<'x>(value: &'x Spanned<DeValue<'_>>) -> Option<&'x str> {
    value.get_ref().as_str()
}

fn sub_table<'x, 'a>(table: &'x DeTable<'a>, key: &str) -> Option<&'x DeTable<'a>> {
    table.get(key)?.get_ref().as_table()
}

/// The name of the package of a manifest and the offset of the name.
fn package_name<'x>(manifest: &'x Manifest<'_>) -> Option<(&'x str, usize)> {
    let name = sub_table(&manifest.doc, "package")?.get("name")?;
    Some((string_of(name)?, name.span().start))
}

/// Two package names are the same when they differ in the case of a letter, or in a hyphen where
/// the other has an underscore, which a registry does not tell apart.
fn same_name(a: &str, b: &str) -> bool {
    a.replace('-', "_")
        .eq_ignore_ascii_case(&b.replace('-', "_"))
}

/// The path with its `.` and `..` components folded by their text, with no look at the disk.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                // `/..` is `/`.
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => out.push(".."),
            },
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The path with its `.` and `..` components and the symbolic links on its way resolved as far as it
/// exists. What does not exist is resolved by its text.
fn resolve(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if let Ok(real) = out.canonicalize() {
                    out = real;
                }
                out.pop();
            }
            Component::Normal(name) => {
                out.push(name);
                if let Ok(real) = out.canonicalize() {
                    out = real;
                }
            }
            Component::Prefix(_) | Component::RootDir => out.push(part.as_os_str()),
        }
    }
    out
}

/// The package of `protected` whose directory holds `path`.
fn holding<'p>(protected: &'p [Protected], path: &Path) -> Option<&'p Protected> {
    let path = resolve(path);
    protected
        .iter()
        .find(|package| path.starts_with(resolve(&package.dir)))
}

/// Every file of the tree of `dir`: the `.rs` files, the files named `Cargo.toml` and the symbolic
/// links, in the order of their paths. A symbolic link to a directory is not followed. The directory
/// `skip`, when there is one, is not entered: the second crate is built where it stands, so its build
/// output is the `target` directly under it, and a dependency's build script writes `.rs` files there.
fn walk(dir: &Path, root: &Path, tree: &mut Tree, found: &mut Findings, skip: Option<&Path>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            tree.could_not_read(found, root, dir, &e);
            return;
        }
    };
    let mut paths = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => paths.push(entry.path()),
            // No test makes the system fail on one entry of a directory that it lists.
            Err(e) => tree.could_not_read(found, root, dir, &e),
        }
    }
    paths.sort();
    for path in paths {
        let kind = match fs::symlink_metadata(&path) {
            Ok(meta) => meta.file_type(),
            // A directory that can be listed and not searched, mode 444, fails here for each of its
            // entries.
            Err(e) => {
                tree.could_not_read(found, root, &path, &e);
                continue;
            }
        };
        let is_rust = path.extension().is_some_and(|extension| extension == "rs");
        let is_manifest = path.file_name().is_some_and(|name| name == "Cargo.toml");
        if kind.is_symlink() {
            tree.links.push(path.clone());
            // A link to nothing names no file. A link that cannot be followed for another reason,
            // such as a directory on its way that cannot be entered, may name one.
            let is_file = match fs::metadata(&path) {
                Ok(meta) => meta.is_file(),
                Err(e) if e.kind() == ErrorKind::NotFound => false,
                Err(e) => {
                    tree.could_not_read(found, root, &path, &e);
                    false
                }
            };
            if is_manifest && is_file {
                tree.manifests.push(path.clone());
            }
            if is_rust && is_file {
                tree.sources.push(path);
            }
        } else if kind.is_dir() {
            if skip != Some(path.as_path()) {
                walk(&path, root, tree, found, skip);
            }
        } else if kind.is_file() {
            if is_manifest {
                tree.manifests.push(path.clone());
            }
            if is_rust {
                tree.sources.push(path);
            }
        }
    }
}

fn rust_reading(manifest: &Manifest<'_>, root: &Path, dir: &Path, tree: &Tree) -> Option<String> {
    if package_name(manifest).is_none() {
        let what = if sub_table(&manifest.doc, "package").is_some() {
            "has no [package] name"
        } else {
            "has no [package]"
        };
        return Some(format!(
            "the second program is not Rust: {} {what}",
            manifest.shown
        ));
    }
    // Only the files that the walk found count: a file that a target names outside `dir` is in
    // `tree.named`, however its path is spelled, with `..` segments or through a symbolic link to a
    // directory. An empty tree shows that no `.rs` file is there only when the walk could look
    // everywhere: it has recorded what it could not read, and that is not a failure that was observed.
    if tree.sources.is_empty() && !tree.incomplete {
        return Some(format!(
            "the second program is not Rust: no .rs file under {}",
            under(root, dir)
        ));
    }
    None
}

fn separate_reading(
    root: &Path,
    dir: &Path,
    manifest: Option<&Manifest<'_>>,
    protected: &[Protected],
    found: &mut Findings,
) -> Option<String> {
    let [first, ..] = protected else {
        return None;
    };
    let phrase = NOT_SEPARATE;
    let own = dir.join("Cargo.toml");
    if resolve(&own) == resolve(&first.dir.join("Cargo.toml")) {
        return Some(format!(
            "{phrase}: {} is the manifest of the first crate",
            under(root, &own)
        ));
    }
    if let Some((manifest, (name, offset))) =
        manifest.and_then(|manifest| Some((manifest, package_name(manifest)?)))
    {
        if let Some(package) = protected.iter().find(|p| same_name(name, &p.name)) {
            return Some(format!(
                "{phrase}: {}: the package name {name} is the name of the package {} of this repository",
                manifest.at(offset),
                package.name
            ));
        }
    }
    let (second, first_dir) = (resolve(dir), resolve(&first.dir));
    if second.starts_with(&first_dir) {
        return Some(format!(
            "{phrase}: {} is inside the first crate {}",
            under(root, dir),
            under(root, &first.dir)
        ));
    }
    if first_dir.starts_with(&second) {
        return Some(format!(
            "{phrase}: the first crate {} is inside {}",
            under(root, &first.dir),
            under(root, dir)
        ));
    }
    first_toward_second(root, dir, first, found)
}

/// The first no of the reading of the first crate toward the second: a path of the manifest of the
/// first crate that lies inside the second directory, the manifest first, then a symbolic link under
/// the first crate that leads into the second directory, then an include or a `path` attribute of a
/// `.rs` file of the first crate whose string lies inside it. No word is looked for: the first
/// crate may mention the second.
fn first_toward_second(
    root: &Path,
    second: &Path,
    first: &Protected,
    found: &mut Findings,
) -> Option<String> {
    let shown = under(root, second);
    let second = resolve(second);
    let inside = |path: &Path| resolve(path).starts_with(&second);
    if let Ok(manifest) = parse_manifest(&first.shown, &first.dir, &first.text) {
        let mut hits: Vec<Hit> = target_paths(&manifest)
            .into_iter()
            .filter(|(_, _, text)| inside(&manifest.dir.join(text)))
            .map(|(label, value, text)| Hit {
                offset: value.span().start,
                start: NOT_SEPARATE,
                text: format!(
                    "{}: {label} \"{}\" is inside the second crate {shown}",
                    manifest.at(value.span().start),
                    escape_name(text)
                ),
            })
            .collect();
        let judge = |entry: &Entry<'_, '_>, manifest: &Manifest<'_>| {
            let path = entry.value.get_ref().as_table()?.get("path")?;
            let text = string_of(path)?;
            inside(&manifest.dir.join(text)).then(|| Hit {
                offset: path.span().start,
                start: NOT_SEPARATE,
                text: format!(
                    "{}: [{}] key {} path \"{}\" is inside the second crate {shown}",
                    manifest.at(path.span().start),
                    entry.label,
                    escape_name(text_of(entry.key)),
                    escape_name(text)
                ),
            })
        };
        hits.extend(dependency_hits(&manifest, root, found, &judge));
        if let Some(hit) = hits.into_iter().min_by_key(|hit| hit.offset) {
            return Some(format!("{}: {}", hit.start, hit.text));
        }
    }
    let mut tree = Tree::default();
    walk(&first.dir, root, &mut tree, found, None);
    for link in &tree.links {
        if inside(link) {
            return Some(format!(
                "{NOT_SEPARATE}: {} is a symbolic link into the second crate {shown}",
                under(root, link)
            ));
        }
    }
    let reaches = |path: &Path| inside(path).then(|| format!("the second crate {shown}"));
    for file in &tree.sources {
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) => {
                found
                    .unmeasured
                    .push(format!("cannot read {}: {e}", under(root, file)));
                continue;
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        let at = file.parent().unwrap_or(&first.dir);
        if let Some((offset, what)) = include_reference(&text, at, &first.dir, &reaches) {
            return Some(format!(
                "{NOT_SEPARATE}: {}:{}: {what}",
                under(root, file),
                line_of(&text, offset)
            ));
        }
    }
    None
}

/// A table of a manifest that holds dependencies.
struct DependencyTable<'m, 'a> {
    /// The name of the table as a line prints it, such as `target.'cfg(unix)'.dependencies`.
    label: String,
    table: &'m DeTable<'a>,
    /// A `replace` table, whose keys are package specifications such as `name:1.0.0`.
    replace: bool,
}

/// A key as a name in a table header: bare when it can be, quoted otherwise.
fn header_key(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if bare {
        key.to_owned()
    } else {
        format!("'{key}'")
    }
}

/// Every table of `doc` that can hold a dependency.
fn dependency_tables<'m, 'a>(doc: &'m DeTable<'a>) -> Vec<DependencyTable<'m, 'a>> {
    let mut tables = Vec::new();
    let mut add = |label: String, table: Option<&'m DeTable<'a>>, replace: bool| {
        if let Some(table) = table {
            tables.push(DependencyTable {
                label,
                table,
                replace,
            });
        }
    };
    for key in DEPENDENCY_TABLES {
        add(key.to_owned(), sub_table(doc, key), false);
    }
    if let Some(targets) = sub_table(doc, "target") {
        for (cfg, value) in targets {
            let Some(target) = value.get_ref().as_table() else {
                continue;
            };
            for key in DEPENDENCY_TABLES {
                let label = format!("target.{}.{key}", header_key(text_of(cfg)));
                add(label, sub_table(target, key), false);
            }
        }
    }
    let workspace = sub_table(doc, "workspace");
    add(
        "workspace.dependencies".to_owned(),
        workspace.and_then(|workspace| sub_table(workspace, "dependencies")),
        false,
    );
    if let Some(patches) = sub_table(doc, "patch") {
        for (source, value) in patches {
            let label = format!("patch.{}", header_key(text_of(source)));
            add(label, value.get_ref().as_table(), false);
        }
    }
    add("replace".to_owned(), sub_table(doc, "replace"), true);
    tables
}

/// The package of `protected` that a key of a dependency table names. A key of `replace` is a
/// package specification, `name`, `name:version` or a URL that ends in the name, so any part of it
/// may be the name.
fn named<'p>(protected: &'p [Protected], key: &str, replace: bool) -> Option<&'p Protected> {
    protected.iter().find(|package| {
        if replace {
            key.split([':', '#', '/', '@'])
                .any(|part| same_name(part, &package.name))
        } else {
            same_name(key, &package.name)
        }
    })
}

/// What a reading found at one place of a manifest.
struct Hit {
    /// The offset in the manifest, which puts the hits of one file in order.
    offset: usize,
    /// How the line begins, up to the colon.
    start: &'static str,
    /// The rest of the line.
    text: String,
}

/// One entry of a dependency table: the key, the value and the table it is in, as a header names it.
struct Entry<'x, 'a> {
    label: &'x str,
    key: &'x Spanned<DeString<'a>>,
    value: &'x Spanned<DeValue<'a>>,
    /// An entry of `replace`, whose key is a package specification.
    replace: bool,
}

/// The first no of the reading of the manifests: the dependency of one of them on the first package
/// or on the package of the repository checks, or on a crate outside the second directory, that
/// stands first in the first manifest that has one. The manifests are the second manifest and every
/// other `Cargo.toml` under the second directory, in that order. A dependency that a manifest takes
/// over from the workspace with `workspace = true` is the entry of the same key in
/// `[workspace.dependencies]` of the manifest of the workspace.
fn manifest_reading(
    manifests: &[&Manifest<'_>],
    root: &Path,
    second: &Path,
    protected: &[Protected],
    found: &mut Findings,
) -> Option<String> {
    let judge = |entry: &Entry<'_, '_>, manifest: &Manifest<'_>| {
        dependency_hit(entry, manifest, root, second, protected)
    };
    for manifest in manifests {
        let hits = dependency_hits(manifest, root, found, &judge);
        if let Some(hit) = hits.into_iter().min_by_key(|hit| hit.offset) {
            return Some(format!("{}: {}", hit.start, hit.text));
        }
    }
    None
}

/// The dependencies of `manifest` that `judge` has something to say about, in every table that can
/// hold one, and those that the manifest takes over from the workspace.
fn dependency_hits(
    manifest: &Manifest<'_>,
    root: &Path,
    found: &mut Findings,
    judge: &dyn Fn(&Entry<'_, '_>, &Manifest<'_>) -> Option<Hit>,
) -> Vec<Hit> {
    let mut hits: Vec<Hit> = Vec::new();
    let mut inheriting = Vec::new();
    for DependencyTable {
        label,
        table,
        replace,
    } in dependency_tables(&manifest.doc)
    {
        for (key, value) in table {
            let entry = Entry {
                label: &label,
                key,
                value,
                replace,
            };
            hits.extend(judge(&entry, manifest));
            let inherits = value
                .get_ref()
                .as_table()
                .and_then(|entry| entry.get("workspace"))
                .and_then(|flag| flag.get_ref().as_bool());
            if inherits == Some(true) && !replace {
                inheriting.push((label.clone(), key));
            }
        }
    }
    if !inheriting.is_empty() {
        hits.extend(inherited_hits(&inheriting, manifest, root, found, judge));
    }
    hits
}

/// The manifest of the workspace of a manifest and its text: the directory that `workspace` of the
/// package names, or the first manifest with a `[workspace]` in the directories above the manifest,
/// up to the root. A manifest that cannot be parsed counts as one, so that it is
/// reported. A second manifest with a `[workspace]` of its own is the root of
/// its workspace, and its `[workspace.dependencies]` is read with the rest of it.
fn workspace_manifest(
    manifest: &Manifest<'_>,
    root: &Path,
    found: &mut Findings,
) -> Option<(PathBuf, String)> {
    let dir = manifest.dir.as_path();
    if sub_table(&manifest.doc, "workspace").is_some() {
        return None;
    }
    let explicit = sub_table(&manifest.doc, "package")
        .and_then(|package| package.get("workspace"))
        .and_then(string_of);
    let candidates: Vec<PathBuf> = if let Some(text) = explicit {
        // The directory that `workspace` names, with its `..` folded by the text of the key and no
        // look at the disk: the line of a failure then names the file as the key spells it.
        vec![lexical(&dir.join(text)).join("Cargo.toml")]
    } else {
        let top = resolve(root);
        let mut list = Vec::new();
        for ancestor in dir.ancestors().skip(1) {
            list.push(ancestor.join("Cargo.toml"));
            if resolve(ancestor) == top {
                break;
            }
        }
        list
    };
    for path in candidates {
        match fs::read_to_string(&path) {
            Ok(text) => {
                let is_workspace = explicit.is_some()
                    || DeTable::parse(&text)
                        .map_or(true, |doc| doc.get_ref().get("workspace").is_some());
                if is_workspace {
                    return Some((path, text));
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => found
                .unmeasured
                .push(format!("cannot read {}: {e}", under(root, &path))),
        }
    }
    None
}

/// The dependencies of `inheriting`, a table label and a key each, whose entry of the same key in
/// `[workspace.dependencies]` of the manifest of the workspace `judge` has something to say about,
/// with the offset of the key in `manifest`.
fn inherited_hits(
    inheriting: &[(String, &Spanned<DeString<'_>>)],
    manifest: &Manifest<'_>,
    root: &Path,
    found: &mut Findings,
    judge: &dyn Fn(&Entry<'_, '_>, &Manifest<'_>) -> Option<Hit>,
) -> Vec<Hit> {
    let Some((path, text)) = workspace_manifest(manifest, root, found) else {
        return Vec::new();
    };
    let dir = path.parent().unwrap_or(&manifest.dir);
    let workspace = match parse_manifest(&under(root, &path), dir, &text) {
        Ok(workspace) => workspace,
        Err(why) => {
            found.unmeasured.push(why);
            return Vec::new();
        }
    };
    workspace_hits(inheriting, manifest, &workspace, judge)
}

/// The hits of `inherited_hits` once the manifest of the workspace is read.
fn workspace_hits(
    inheriting: &[(String, &Spanned<DeString<'_>>)],
    manifest: &Manifest<'_>,
    workspace: &Manifest<'_>,
    judge: &dyn Fn(&Entry<'_, '_>, &Manifest<'_>) -> Option<Hit>,
) -> Vec<Hit> {
    let Some(table) = sub_table(&workspace.doc, "workspace")
        .and_then(|section| sub_table(section, "dependencies"))
    else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    for (label, key) in inheriting {
        for (entry_key, value) in table {
            if text_of(entry_key) != text_of(key) {
                continue;
            }
            let entry = Entry {
                label: "workspace.dependencies",
                key: entry_key,
                value,
                replace: false,
            };
            if let Some(hit) = judge(&entry, workspace) {
                let offset = key.span().start;
                hits.push(Hit {
                    offset,
                    start: hit.start,
                    text: format!(
                        "{}: [{label}] key {} takes the entry of the workspace: {}",
                        manifest.at(offset),
                        escape_name(text_of(key)),
                        hit.text
                    ),
                });
            }
        }
    }
    hits
}

/// The files that the manifest names with a `path` or `build`: for each, the key as a line says it,
/// its value and its text. The `path` of the library, of a binary, a test, a benchmark and an
/// example, and `build` of the package.
fn target_paths<'m, 'a>(
    manifest: &'m Manifest<'a>,
) -> Vec<(String, &'m Spanned<DeValue<'a>>, &'m str)> {
    let mut named = Vec::new();
    let mut add = |label: String, value: Option<&'m Spanned<DeValue<'a>>>| {
        if let Some((value, text)) = value.and_then(|value| Some((value, string_of(value)?))) {
            named.push((label, value, text));
        }
    };
    add(
        "[package] build".to_owned(),
        sub_table(&manifest.doc, "package").and_then(|package| package.get("build")),
    );
    add(
        "[lib] path".to_owned(),
        sub_table(&manifest.doc, "lib").and_then(|lib| lib.get("path")),
    );
    for kind in ["bin", "test", "bench", "example"] {
        let entries = manifest
            .doc
            .get(kind)
            .and_then(|value| value.get_ref().as_array());
        for entry in entries.into_iter().flatten() {
            let path = entry
                .get_ref()
                .as_table()
                .and_then(|table| table.get("path"));
            add(format!("[[{kind}]] path"), path);
        }
    }
    named
}

/// The first no of the reading of the files that the manifest names: the one of `target_paths` that
/// lies, with its symbolic links resolved, inside the directory of the first package or of the
/// package of the repository checks. A path that resolves to a place under the second directory
/// `second` is not read: the walk of that directory reads what is there.
fn target_reading(
    manifest: &Manifest<'_>,
    second: &Path,
    protected: &[Protected],
) -> Option<String> {
    let second = resolve(second);
    let mut hits: Vec<(usize, String)> = Vec::new();
    for (label, value, text) in target_paths(manifest) {
        let path = manifest.dir.join(text);
        if resolve(&path).starts_with(&second) {
            continue;
        }
        if let Some(package) = holding(protected, &path) {
            let offset = value.span().start;
            hits.push((
                offset,
                format!(
                    "{}: {label} \"{}\" is inside the package {}",
                    manifest.at(offset),
                    escape_name(text),
                    package.name
                ),
            ));
        }
    }
    hits.into_iter()
        .min_by_key(|(offset, _)| *offset)
        .map(|(_, hit)| {
            format!("the second program refers to the source of the first crate: {hit}")
        })
}

/// What is wrong with one dependency of the second crate, with the offset of the key, the rename or
/// the path that says it: the key names a package of this repository, `package` renames one, `path`
/// lies inside the directory of one, or `path` lies outside the second directory `second`. The path
/// is resolved from the directory of the manifest that holds the entry.
fn dependency_hit(
    entry: &Entry<'_, '_>,
    manifest: &Manifest<'_>,
    root: &Path,
    second: &Path,
    protected: &[Protected],
) -> Option<Hit> {
    let Entry {
        label,
        key,
        value,
        replace,
    } = entry;
    let name = text_of(key);
    let first = |offset: usize, text: String| Hit {
        offset,
        start: DEPENDS_ON_FIRST,
        text,
    };
    if let Some(package) = named(protected, name, *replace) {
        return Some(first(
            key.span().start,
            format!(
                "{}: [{label}] key {} names the package {}",
                manifest.at(key.span().start),
                escape_name(name),
                package.name
            ),
        ));
    }
    let table = value.get_ref().as_table()?;
    if let Some(renamed) = table.get("package") {
        let package = string_of(renamed).and_then(|text| named(protected, text, false));
        if let Some(package) = package {
            return Some(first(
                renamed.span().start,
                format!(
                    "{}: [{label}] key {} renames the package {} (package = \"{}\")",
                    manifest.at(renamed.span().start),
                    escape_name(name),
                    package.name,
                    escape_name(string_of(renamed).unwrap_or_default())
                ),
            ));
        }
    }
    let path = table.get("path")?;
    let text = string_of(path)?;
    let target = manifest.dir.join(text);
    if let Some(package) = holding(protected, &target) {
        return Some(first(
            path.span().start,
            format!(
                "{}: [{label}] key {} has the path \"{}\", which is inside the package {}",
                manifest.at(path.span().start),
                escape_name(name),
                escape_name(text),
                package.name
            ),
        ));
    }
    (!resolve(&target).starts_with(resolve(second))).then(|| Hit {
        offset: path.span().start,
        start: DEPENDS_OUTSIDE,
        text: format!(
            "{}: [{label}] key {} has the path \"{}\", which is outside {}",
            manifest.at(path.span().start),
            escape_name(name),
            escape_name(text),
            under(root, second)
        ),
    })
}

// The reading of the source files.

fn source_reading(
    root: &Path,
    dir: &Path,
    tree: &Tree,
    protected: &[Protected],
    found: &mut Findings,
) -> Option<String> {
    let phrase = "the second program refers to the source of the first crate";
    for link in &tree.links {
        if let Some(package) = holding(protected, link) {
            return Some(format!(
                "{phrase}: {} is a symbolic link into the package {}",
                under(root, link),
                package.name
            ));
        }
    }
    let mut words: Vec<String> = Vec::new();
    for name in NAMES
        .into_iter()
        .chain(protected.iter().map(|p| p.name.as_str()))
    {
        for word in [name.to_owned(), name.replace('-', "_")] {
            let word = word.to_ascii_lowercase();
            if !words.contains(&word) {
                words.push(word);
            }
        }
    }
    for file in tree.sources.iter().chain(&tree.named) {
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) => {
                found
                    .unmeasured
                    .push(format!("cannot read {}: {e}", under(root, file)));
                continue;
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        let at = file.parent().unwrap_or(dir);
        if let Some((offset, what)) = reference_in(&text, at, dir, &words, protected) {
            return Some(format!(
                "{phrase}: {}:{}: {what}",
                under(root, file),
                line_of(&text, offset)
            ));
        }
    }
    None
}

/// The first reference to the first crate in the source `text` of a file in the directory `at`:
/// the offset and what it says. A word and an include at one place are told as the include.
fn reference_in(
    text: &str,
    at: &Path,
    manifest_dir: &Path,
    words: &[String],
    protected: &[Protected],
) -> Option<(usize, String)> {
    let word = first_word(text, words).map(|(offset, word)| (offset, format!("names {word}")));
    let reaches = |path: &Path| holding(protected, path).map(|p| format!("the package {}", p.name));
    let include = include_reference(text, at, manifest_dir, &reaches);
    match (include, word) {
        (Some(include), Some(word)) => Some(if word.0 < include.0 { word } else { include }),
        (include, word) => include.or(word),
    }
}

/// The first include or `path` attribute of the source `text` of a file in the directory `at` that
/// reaches a place `reaches` names: the offset and what it says. A macro has each of its strings
/// resolved against `at` and against `manifest_dir`, and then the strings joined, which is what
/// `concat!` makes of them: `reaches` is asked about each path that results.
fn include_reference(
    text: &str,
    at: &Path,
    manifest_dir: &Path,
    reaches: &dyn Fn(&Path) -> Option<String>,
) -> Option<(usize, String)> {
    includes(text).into_iter().find_map(|include| {
        let strings = include.literals.iter().chain(&include.joined);
        let hit = strings.into_iter().find_map(|string| {
            let relative = Path::new(string.trim_start_matches('/'));
            let against_manifest = include.is_macro.then(|| manifest_dir.join(relative));
            [Some(at.join(string)), against_manifest]
                .into_iter()
                .flatten()
                .find_map(|path| reaches(&path).map(|place| (string, place)))
        });
        hit.map(|(string, place)| {
            (
                include.offset,
                format!(
                    "{} of \"{}\" reaches {place}",
                    include.form,
                    escape_name(string)
                ),
            )
        })
    })
}

/// The first whole-word occurrence in `text` of one of `words`, which are in lower case: its offset
/// and the word. The case of an ASCII letter does not matter, as it does not for `same_name`. A word
/// stands whole where the characters on both sides of it are not letters, digits or underscores.
fn first_word<'w>(text: &str, words: &'w [String]) -> Option<(usize, &'w str)> {
    let in_word = |c: char| c.is_alphanumeric() || c == '_';
    // Lowering the ASCII letters keeps every byte offset.
    let lower = text.to_ascii_lowercase();
    let text = lower.as_str();
    let mut first: Option<(usize, &str)> = None;
    for word in words {
        let mut from = 0;
        while let Some(at) = text.get(from..).and_then(|rest| rest.find(word.as_str())) {
            let start = from.saturating_add(at);
            let end = start.saturating_add(word.len());
            let before = text.get(..start).and_then(|head| head.chars().next_back());
            let after = text.get(end..).and_then(|tail| tail.chars().next());
            let whole = !before.is_some_and(in_word) && !after.is_some_and(in_word);
            if whole {
                if first.is_none_or(|(offset, _)| start < offset) {
                    first = Some((start, word));
                }
                break;
            }
            from = start.saturating_add(1);
        }
    }
    first
}

/// An `include!`, `include_str!`, `include_bytes!` or `path` attribute of a source file.
struct Include {
    offset: usize,
    /// How a line says it: `include_str!`, `#[path]`.
    form: &'static str,
    /// The string literals in its arguments.
    literals: Vec<String>,
    /// For a macro, the literals joined in order with the argument of `env!(` left out, as
    /// `concat!` puts them together, when that is more than one of them.
    joined: Option<String>,
    /// A macro, whose arguments can be built from the directory of the manifest, and not an
    /// attribute.
    is_macro: bool,
}

/// The names of the macros that read a file, with the form that a line says them in.
const INCLUDES: [(&str, &str); 3] = [
    ("include", "include!"),
    ("include_str", "include_str!"),
    ("include_bytes", "include_bytes!"),
];

/// The includes and the `path` attributes of `text`, in the order of their offsets.
fn includes(text: &str) -> Vec<Include> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let names = INCLUDES
        .iter()
        .map(|(name, form)| (*name, *form, true))
        .chain([("path", "#[path]", false)]);
    for (name, form, is_macro) in names {
        for (offset, _) in text.match_indices(name) {
            let before = offset.checked_sub(1).and_then(|i| bytes.get(i));
            if before.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_') {
                continue;
            }
            // An attribute stands after `#[` or after the `,` or `(` of a `cfg_attr`.
            if !is_macro && !text[..offset].trim_end().ends_with(['[', ',', '(']) {
                continue;
            }
            let mut at = skip_space(text, offset.saturating_add(name.len()));
            let (literals, joined) = if is_macro {
                if bytes.get(at) != Some(&b'!') {
                    continue;
                }
                at = skip_space(text, at.saturating_add(1));
                if !matches!(bytes.get(at), Some(b'(' | b'[' | b'{')) {
                    continue;
                }
                let found = group_literals(text, at);
                let parts: Vec<&str> = found
                    .iter()
                    .filter(|(_, is_env)| !is_env)
                    .map(|(literal, _)| literal.as_str())
                    .collect();
                let joined = (parts.len() > 1).then(|| parts.concat());
                (
                    found.into_iter().map(|(literal, _)| literal).collect(),
                    joined,
                )
            } else {
                if bytes.get(at) != Some(&b'=') {
                    continue;
                }
                at = skip_space(text, at.saturating_add(1));
                let literals = string_literal(text, at)
                    .map(|(literal, _)| literal)
                    .into_iter()
                    .collect();
                (literals, None)
            };
            found.push(Include {
                offset,
                form,
                literals,
                joined,
                is_macro,
            });
        }
    }
    found.sort_by_key(|include| include.offset);
    found
}

fn skip_space(text: &str, from: usize) -> usize {
    let rest = text.get(from..).unwrap_or_default();
    from.saturating_add(rest.len().saturating_sub(rest.trim_start().len()))
}

/// The string literals inside the group that opens at `open`, up to its closing delimiter, each
/// with whether it is the argument of `env!(`.
fn group_literals(text: &str, open: usize) -> Vec<(String, bool)> {
    let bytes = text.as_bytes();
    let mut literals = Vec::new();
    let mut depth = 0usize;
    let mut at = open;
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'(' | b'[' | b'{' => depth = depth.saturating_add(1),
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            b'"' | b'r' => {
                if let Some((literal, end)) = string_literal(text, at) {
                    literals.push((literal, is_env_argument(text, at)));
                    at = end;
                    continue;
                }
            }
            _ => {}
        }
        at = at.saturating_add(1);
    }
    literals
}

/// True when the string literal that starts at `start` is the argument of `env!(`: the text before
/// it is `env`, `!` and `(`, with space between them, and `env` is a word of its own.
fn is_env_argument(text: &str, start: usize) -> bool {
    let before = text.get(..start).unwrap_or_default().trim_end();
    let Some(before) = before.strip_suffix('(') else {
        return false;
    };
    let Some(before) = before.trim_end().strip_suffix('!') else {
        return false;
    };
    let Some(before) = before.trim_end().strip_suffix("env") else {
        return false;
    };
    !before.ends_with(|c: char| c.is_alphanumeric() || c == '_')
}

/// The string literal that starts at `start`, `"..."` or a raw string `r#"..."#`: its text and the
/// offset after it. In an ordinary string an escaped quote or backslash is the character it
/// escapes, and any other escape is left as written.
fn string_literal(text: &str, start: usize) -> Option<(String, usize)> {
    let rest = text.get(start..)?;
    if let Some(body) = rest.strip_prefix('"') {
        let mut literal = String::new();
        let mut chars = body.char_indices();
        while let Some((index, c)) = chars.next() {
            match c {
                '"' => return Some((literal, start.saturating_add(index).saturating_add(2))),
                '\\' => match chars.next() {
                    Some((_, escaped @ ('"' | '\\'))) => literal.push(escaped),
                    Some((_, other)) => {
                        literal.push('\\');
                        literal.push(other);
                    }
                    None => return None,
                },
                c => literal.push(c),
            }
        }
        return None;
    }
    let raw = rest.strip_prefix('r')?;
    let hashes = raw.len().saturating_sub(raw.trim_start_matches('#').len());
    let body = raw.get(hashes..)?.strip_prefix('"')?;
    let end = format!("\"{}", "#".repeat(hashes));
    let length = body.find(&end)?;
    let consumed = hashes
        .saturating_add(length)
        .saturating_add(end.len())
        .saturating_add(2);
    Some((body[..length].to_owned(), start.saturating_add(consumed)))
}

#[cfg(test)]
mod tests {
    use super::{
        first_word, header_key, includes, is_env_argument, lexical, line_of, resolve, same_name,
        string_literal,
    };
    use std::path::Path;

    fn words() -> Vec<String> {
        ["aealp-check", "aealp_check", "aealp-checks", "aealp_checks"]
            .map(str::to_owned)
            .to_vec()
    }

    #[test]
    fn a_letter_that_is_not_ascii_makes_the_word_another_word() {
        let words = words();
        for text in [
            "éaealp_check",
            "aealp_checké",
            "中aealp_check",
            "aealp-check中",
        ] {
            assert_eq!(first_word(text, &words), None, "{text}");
        }
        assert_eq!(
            first_word("é aealp_check", &words),
            Some(("é ".len(), "aealp_check"))
        );
    }

    #[test]
    fn a_path_is_folded_by_its_text_and_never_above_where_it_starts() {
        for (path, expected) in [
            ("a/b/../c", "a/c"),
            ("a/./b/", "a/b"),
            ("../..", "../.."),
            ("a/../../..", "../.."),
            ("../a/..", ".."),
            ("/a/../..", "/"),
            ("/x/y/../../z", "/z"),
        ] {
            assert_eq!(lexical(Path::new(path)), Path::new(expected), "{path}");
        }
    }

    #[test]
    fn a_word_is_found_whole_in_code_comments_and_strings() {
        let words = words();
        for (text, expected) in [
            ("use aealp_check::validate;", Some((4, "aealp_check"))),
            ("// see aealp-check", Some((7, "aealp-check"))),
            ("let s = \"aealp-checks\";", Some((9, "aealp-checks"))),
            ("extern crate aealp_checks;", Some((13, "aealp_checks"))),
            ("x-aealp-check-y", Some((2, "aealp-check"))),
            // A longer word is another word, and so is a word that goes on.
            ("aealp_check2 aealp_checker _aealp_check", None),
            ("aealp-second-check", None),
            ("", None),
            // The case of a letter does not matter.
            ("// AEALP-CHECK", Some((3, "aealp-check"))),
            ("use Aealp_Checks::x;", Some((4, "aealp_checks"))),
        ] {
            assert_eq!(first_word(text, &words), expected, "{text}");
        }
        // The earliest of the words stands, whichever stands first in the list.
        assert_eq!(
            first_word("a aealp_checks b aealp-check", &words),
            Some((2, "aealp_checks"))
        );
    }

    #[test]
    fn a_line_is_counted_from_one() {
        assert_eq!(line_of("a\nb\nc", 0), 1);
        assert_eq!(line_of("a\nb\nc", 2), 2);
        assert_eq!(line_of("a\nb\nc", 4), 3);
        assert_eq!(line_of("a", 99), 1);
    }

    #[test]
    fn string_literals_are_read_plain_and_raw() {
        assert_eq!(
            string_literal("\"../a\\\\b\\\"c\" x", 0),
            Some(("../a\\b\"c".to_owned(), 12))
        );
        assert_eq!(
            string_literal("r#\"a\"b\"# x", 0),
            Some(("a\"b".to_owned(), 8))
        );
        assert_eq!(string_literal("r\"x\"", 0), Some(("x".to_owned(), 4)));
        assert_eq!(string_literal("\"open", 0), None);
        assert_eq!(string_literal("rx", 0), None);
        assert_eq!(string_literal("x", 0), None);
    }

    #[test]
    fn includes_and_path_attributes_are_found_with_their_strings() {
        let text = concat!(
            "include!(\"a.rs\");\n",
            "const S: &str = include_str! { concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/b\") };\n",
            "#[path = \"c.rs\"] mod c;\n",
            "let included = 1; let path = \"d\"; my_include!(\"e\");\n",
            "include_bytes!(r#\"f\"#)\n",
        );
        let found: Vec<(&str, Vec<String>)> = includes(text)
            .into_iter()
            .map(|include| (include.form, include.literals))
            .collect();
        let strings = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            found,
            [
                ("include!", strings(&["a.rs"])),
                ("include_str!", strings(&["CARGO_MANIFEST_DIR", "/b"])),
                ("#[path]", strings(&["c.rs"])),
                ("include_bytes!", strings(&["f"])),
            ]
        );
    }

    #[test]
    fn the_strings_of_a_macro_are_joined_without_the_argument_of_env() {
        let text = concat!(
            "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../aealp-\", \"check/src/lib.rs\"));\n",
            "include_str!(\"a\");\n",
            "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/a\"));\n",
            "include!(concat!(\"a\", \"b\", option_env!(\"X\").unwrap_or(\"c\")));\n",
            "include_bytes!(concat!( std::env ! ( \"X\" ), r#\"p\"#, \"q\"));\n",
            "#[path = \"c.rs\"] mod c;\n",
        );
        let found = includes(text);
        let joined: Vec<Option<&str>> = found
            .iter()
            .map(|include| include.joined.as_deref())
            .collect();
        assert_eq!(
            joined,
            [
                Some("/../aealp-check/src/lib.rs"),
                None,
                None,
                Some("abXc"),
                Some("pq"),
                None
            ]
        );
        // Each string alone stays in the list, the argument of `env!(` among them.
        assert_eq!(found[2].literals, ["CARGO_MANIFEST_DIR", "/a"]);
    }

    #[test]
    fn a_string_is_the_argument_of_env_when_env_and_a_parenthesis_stand_before_it() {
        for (text, expected) in [
            ("env!(\"A\")", true),
            ("env ! ( \"A\")", true),
            ("std::env!(\"A\")", true),
            ("env!(\n    \"A\")", true),
            ("option_env!(\"A\")", false),
            ("my_env!(\"A\")", false),
            ("env(\"A\")", false),
            ("env!(x, \"A\")", false),
            ("concat!(\"A\")", false),
            ("\"A\"", false),
        ] {
            let start = text.find('"').unwrap();
            assert_eq!(is_env_argument(text, start), expected, "{text}");
        }
    }

    #[test]
    fn package_names_are_the_same_up_to_hyphens_and_case() {
        assert!(same_name("aealp-check", "aealp_check"));
        assert!(same_name("AEALP-Check", "aealp-check"));
        assert!(!same_name("aealp-check", "aealp-checks"));
        assert!(!same_name("aealp-second-check", "aealp-check"));
    }

    #[test]
    fn a_key_is_quoted_in_a_header_when_it_must_be() {
        assert_eq!(header_key("crates-io"), "crates-io");
        assert_eq!(header_key("cfg(unix)"), "'cfg(unix)'");
        assert_eq!(header_key(""), "''");
    }

    #[test]
    fn a_path_is_resolved_by_its_text_where_it_does_not_exist() {
        let base = Path::new("/no-such-directory-for-d5/a/b");
        assert_eq!(
            resolve(&base.join("../c/./d")),
            Path::new("/no-such-directory-for-d5/a/c/d")
        );
        assert_eq!(resolve(&base.join("../../..")), Path::new("/"));
    }
}
