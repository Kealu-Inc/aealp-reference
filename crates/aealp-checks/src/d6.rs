//! D6 install: the four steps of the installer of the AEALP skill, run by `install.sh` under an empty
//! `HOME` and an empty `CLAUDE_CONFIG_DIR`.
//!
//! The check creates three temporary directories, for `HOME`, `CLAUDE_CONFIG_DIR` and `XDG_DATA_HOME`,
//! and starts `<root>/install.sh` with those three set. It touches no real home, and removes the
//! directories when it ends. The steps run in this order, and the run stops at the first that fails:
//!
//! 1. The first run prints `installed` for the Claude path and for the Cursor path, in that order;
//!    each path then holds the files of `skill/aealp/` byte for byte, and the list file holds both
//!    paths.
//! 2. The second run prints `unchanged` for both, and the kind, mode, size, SHA-256 and modification
//!    time of every entry under both skill paths, and the bytes of the list, are as they were.
//! 3. After the check appends to one file of the Claude path, a run prints `updated` for that path
//!    and `unchanged` for the other, the edited file has the bytes of the source again, and the other
//!    path is as it was.
//! 4. After the check places a file beside each skill path, in the skills directory, `--uninstall`
//!    prints `removed` for both, both skill paths are absent, the list file is gone, and the two
//!    files stand as they were.
//!
//! Every line that the check prints for a step begins `D6 install step <n> passes:` or
//! `D6 install step <n> fails:`. Exit 0: all four pass. Exit 1: a step failed. Exit 2: the check
//! cannot measure, as when `install.sh` cannot be started or the source cannot be read; no failure
//! was observed.
//!
//! Every file name and path that a line holds is written with its control characters escaped
//! ([`crate::escape_name`]), and so is any other control character in a line, such as one in what
//! the installer printed ([`crate::escape_controls`]), so that nothing the installer prints can make
//! a line of its own.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use crate::sha256;
use crate::{escape_controls, show_path};

/// What the check prints after the date line, and how it exits.
#[derive(Debug)]
pub struct Report {
    pub lines: Vec<String>,
    /// 0 passes, 1 fails, 2 unmeasured.
    pub exit_code: u8,
}

/// The repository root: the directory given with `--root`, or the current directory. The launcher
/// that the trials card adds starts the program in the repository root.
///
/// # Errors
///
/// Returns the reason, ready for an `unmeasured:` line, when `--root` has no directory after it,
/// when an argument is not valid UTF-8 or is not `--root`, or when no `--root` is given and the
/// current directory cannot be read.
pub fn root_from_args(args: Vec<OsString>) -> Result<PathBuf, String> {
    let mut root = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--root") => {
                let dir = args.next().ok_or("--root needs a directory")?;
                root = Some(PathBuf::from(dir));
            }
            Some(other) => {
                return Err(format!(
                    "unknown argument {other:?}; the only option is --root <dir>"
                ))
            }
            None => return Err("an argument is not valid UTF-8".to_owned()),
        }
    }
    match root {
        Some(root) => Ok(root),
        None => {
            std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"))
        }
    }
}

/// The kind of an entry of a skill path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Dir,
    File,
    Link,
    Other,
}

/// What a comparison of two runs needs of an entry. A link holds the hash of its target's name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    kind: Kind,
    mode: u32,
    len: u64,
    sha256: String,
    mtime: Option<SystemTime>,
}

/// Every entry of a tree by path relative to its root, the root as `.`.
type Snapshot = BTreeMap<PathBuf, Entry>;

fn entry_of(path: &Path) -> io::Result<Entry> {
    let meta = fs::symlink_metadata(path)?;
    let file_type = meta.file_type();
    let (kind, sha256) = if file_type.is_symlink() {
        let target = fs::read_link(path)?;
        (Kind::Link, sha256::hex(target.as_os_str().as_bytes()))
    } else if file_type.is_dir() {
        (Kind::Dir, String::new())
    } else if file_type.is_file() {
        (Kind::File, sha256::hex(&fs::read(path)?))
    } else {
        (Kind::Other, String::new())
    };
    Ok(Entry {
        kind,
        mode: meta.mode() & 0o7777,
        len: meta.len(),
        sha256,
        mtime: meta.modified().ok(),
    })
}

/// The snapshot of the tree at `root`. A symbolic link is an entry and is not followed.
fn snapshot(root: &Path) -> io::Result<Snapshot> {
    fn walk(base: &Path, path: &Path, out: &mut Snapshot) -> io::Result<()> {
        let entry = entry_of(path)?;
        let is_dir = entry.kind == Kind::Dir;
        let relative = path.strip_prefix(base).unwrap_or(path);
        let relative = if relative.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            relative.to_path_buf()
        };
        out.insert(relative, entry);
        if is_dir {
            let mut names = Vec::new();
            for child in fs::read_dir(path)? {
                names.push(child?.file_name());
            }
            names.sort();
            for name in names {
                walk(base, &path.join(name), out)?;
            }
        }
        Ok(())
    }
    let mut out = Snapshot::new();
    walk(root, root, &mut out)?;
    Ok(out)
}

/// The first difference between a tree that was installed and the source, or `None`. The kind, the
/// bytes and whether a file is executable count; the modification times and the mode of a
/// directory do not.
fn content_difference(source: &Snapshot, found: &Snapshot) -> Option<String> {
    for (path, want) in source {
        let Some(have) = found.get(path) else {
            return Some(format!("{} is missing", show_path(path)));
        };
        if have.kind != want.kind {
            return Some(format!(
                "{} is a {:?}, not a {:?}",
                show_path(path),
                have.kind,
                want.kind
            ));
        }
        if want.kind == Kind::File {
            if have.sha256 != want.sha256 {
                return Some(format!(
                    "{} has other bytes than the source",
                    show_path(path)
                ));
            }
            if (have.mode & 0o111 != 0) != (want.mode & 0o111 != 0) {
                return Some(format!(
                    "{} is {}executable and the source is not",
                    show_path(path),
                    if want.mode & 0o111 != 0 { "not " } else { "" }
                ));
            }
        }
    }
    found
        .keys()
        .find(|path| !source.contains_key(*path))
        .map(|path| format!("{} is not in the source", show_path(path)))
}

/// The first difference between two snapshots of one tree, or `None`: an entry that is new or gone,
/// or whose kind, mode, size, hash or modification time changed.
fn exact_difference(before: &Snapshot, after: &Snapshot) -> Option<String> {
    // An entry that is gone or new is named before a change of attribute, so that the directory
    // that held it, whose modification time moved with it, is not the one reported.
    if let Some(path) = before.keys().find(|path| !after.contains_key(*path)) {
        return Some(format!("{} is gone", show_path(path)));
    }
    if let Some(path) = after.keys().find(|path| !before.contains_key(*path)) {
        return Some(format!("{} is new", show_path(path)));
    }
    for (path, was) in before {
        let is = &after[path];
        let what = if is.kind != was.kind {
            "its kind"
        } else if is.mode != was.mode {
            "its mode"
        } else if is.len != was.len || is.sha256 != was.sha256 {
            "its bytes"
        } else if is.mtime != was.mtime {
            "its modification time"
        } else {
            continue;
        };
        return Some(format!("{} changed: {what}", show_path(path)));
    }
    None
}

/// A directory below the temporary directory of the system, created new with mode 700 and removed,
/// with what it holds, when it is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Scratch, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = plain(&std::env::temp_dir())?;
        let mut last = None;
        for _ in 0..100 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("d6-install.{}.{n}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Scratch(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => {
                    return Err(format!(
                        "cannot create a temporary directory in {}: {e}",
                        show_path(&base)
                    ))
                }
            }
        }
        Err(format!(
            "cannot create a temporary directory in {}: {}",
            show_path(&base),
            last.map(|e| e.to_string()).unwrap_or_default()
        ))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // A directory that cannot be removed is left in the temporary directory: nothing is left to
        // report to, since the result of the check is already decided.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `path` as an absolute path in its plain form, which is how the installer writes a path that it
/// reads from the environment: no `.` and no empty component.
fn plain(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("cannot read the current directory: {e}"))?
            .join(path)
    };
    Ok(absolute
        .components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect())
}

/// What the run reports of a step that did not hold, or could not be measured.
enum Outcome {
    Fail(String),
    Unmeasured(String),
}

fn fail<T>(reason: impl Into<String>) -> Result<T, Outcome> {
    Err(Outcome::Fail(reason.into()))
}

fn unmeasured<T>(reason: impl Into<String>) -> Result<T, Outcome> {
    Err(Outcome::Unmeasured(reason.into()))
}

/// The variables that a cargo needs to find its toolchain and its cache when HOME is not the home it
/// was installed under: `CARGO_HOME` and `RUSTUP_HOME` of the check's own environment, or the
/// directories below the real HOME that they default to. A variable that the check's environment
/// sets is left as it is, and a real HOME that is missing or empty gives none.
#[must_use]
pub fn toolchain_env(
    real_home: Option<&OsStr>,
    cargo_home: Option<&OsStr>,
    rustup_home: Option<&OsStr>,
) -> Vec<(&'static str, OsString)> {
    let mut out = Vec::new();
    let wanted = [
        ("CARGO_HOME", cargo_home, ".cargo"),
        ("RUSTUP_HOME", rustup_home, ".rustup"),
    ];
    for (variable, set, default) in wanted {
        if set.is_some_and(|v| !v.is_empty()) {
            continue;
        }
        if let Some(home) = real_home.filter(|h| !h.is_empty()) {
            out.push((variable, Path::new(home).join(default).into_os_string()));
        }
    }
    out
}

/// The file of the source that step 3 edits: the first regular file in path order.
fn file_to_edit(source: &Snapshot, source_dir: &Path) -> Result<PathBuf, String> {
    source
        .iter()
        .find(|(_, entry)| entry.kind == Kind::File)
        .map(|(path, _)| path.clone())
        .ok_or_else(|| {
            format!(
                "{} holds no regular file, so there is no file for step 3 to edit",
                show_path(source_dir)
            )
        })
}

/// The environment that the installer is started with: the three directories that it writes to, and
/// the toolchain of the check's own environment.
fn installer_env(home: &Path, claude_config: &Path, xdg: &Path) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = vec![
        ("HOME".into(), home.as_os_str().to_owned()),
        (
            "CLAUDE_CONFIG_DIR".into(),
            claude_config.as_os_str().to_owned(),
        ),
        ("XDG_DATA_HOME".into(), xdg.as_os_str().to_owned()),
    ];
    let var = |key: &str| std::env::var_os(key);
    for (variable, value) in toolchain_env(
        var("HOME").as_deref(),
        var("CARGO_HOME").as_deref(),
        var("RUSTUP_HOME").as_deref(),
    ) {
        env.push((variable.into(), value));
    }
    env
}

/// Everything the four steps share.
struct Setup {
    root: PathBuf,
    launcher: PathBuf,
    source: Snapshot,
    /// The file of the source that step 3 edits: the first regular file in path order.
    edit: PathBuf,
    claude_config: PathBuf,
    home: PathBuf,
    claude: PathBuf,
    cursor: PathBuf,
    list: PathBuf,
    env: Vec<(OsString, OsString)>,
    // Last, so that the directories are removed after everything that names them is gone.
    _scratch: Scratch,
}

impl Setup {
    fn new(root: &Path) -> Result<Setup, String> {
        let launcher = root.join("install.sh");
        fs::metadata(&launcher)
            .map_err(|e| format!("cannot read {}: {e}", show_path(&launcher)))?;
        let source_dir = root.join("skill").join("aealp");
        let source = snapshot(&source_dir)
            .map_err(|e| format!("cannot read {}: {e}", show_path(&source_dir)))?;
        let edit = file_to_edit(&source, &source_dir)?;
        let scratch = Scratch::new()?;
        if scratch.0.as_os_str().as_bytes().contains(&b'\n') {
            return Err(format!(
                "the temporary directory {} has a newline in its name, and the installer records one path to a line",
                show_path(&scratch.0)
            ));
        }
        let home = scratch.0.join("home");
        let claude_config = scratch.0.join("claude");
        let xdg = scratch.0.join("data");
        for dir in [&home, &claude_config, &xdg] {
            fs::create_dir(dir).map_err(|e| format!("cannot create {}: {e}", show_path(dir)))?;
        }
        let env = installer_env(&home, &claude_config, &xdg);
        Ok(Setup {
            root: root.to_path_buf(),
            launcher,
            source,
            edit,
            claude: claude_config.join("skills").join("aealp"),
            cursor: home.join(".cursor").join("skills").join("aealp"),
            list: xdg.join("aealp").join("installed"),
            claude_config,
            home,
            env,
            _scratch: scratch,
        })
    }

    fn claude_skills(&self) -> PathBuf {
        self.claude_config.join("skills")
    }

    fn cursor_skills(&self) -> PathBuf {
        self.home.join(".cursor").join("skills")
    }
}

/// What the installer did in one run.
struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Starts `install.sh` in the repository root with the three variables of the scratch directories.
fn start(setup: &Setup, args: &[&str]) -> Result<Run, Outcome> {
    let mut command = Command::new(&setup.launcher);
    command.args(args).current_dir(&setup.root);
    for (variable, value) in &setup.env {
        command.env(variable, value);
    }
    let output = command.output().map_err(|e| {
        Outcome::Unmeasured(format!("cannot start {}: {e}", show_path(&setup.launcher)))
    })?;
    let Some(code) = output.status.code() else {
        return fail("the installer was ended by a signal");
    };
    Ok(Run {
        code,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// The line that the installer prints for a path: the word padded to nine characters, a space and
/// the path.
fn status_line(word: &str, path: &Path) -> String {
    format!("{word:<9} {}", show_path(path))
}

fn quote(lines: &[&str]) -> String {
    format!("[{}]", lines.join(" | "))
}

/// The run exited 0 and printed exactly `expected`, one line each.
fn expect_output(run: &Run, expected: &[String]) -> Result<(), Outcome> {
    if run.code != 0 {
        return fail(format!(
            "the installer exited {} where 0 was expected; it printed {} on standard output and {} on standard error",
            run.code,
            quote(&run.stdout.lines().collect::<Vec<_>>()),
            quote(&run.stderr.lines().collect::<Vec<_>>())
        ));
    }
    let got: Vec<&str> = run.stdout.lines().collect();
    let want: Vec<&str> = expected.iter().map(String::as_str).collect();
    if got != want {
        return fail(format!(
            "the installer printed {} where {} was expected",
            quote(&got),
            quote(&want)
        ));
    }
    Ok(())
}

fn read_snapshot(label: &str, path: &Path) -> Result<Snapshot, Outcome> {
    snapshot(path).map_err(|e| {
        Outcome::Fail(if e.kind() == io::ErrorKind::NotFound {
            format!("{label} is not there after the run")
        } else {
            format!("cannot read {label}: {e}")
        })
    })
}

fn read_list(setup: &Setup) -> Result<Vec<u8>, Outcome> {
    fs::read(&setup.list).map_err(|e| {
        Outcome::Fail(format!(
            "the list of installed paths cannot be read after the run: {e}"
        ))
    })
}

/// The state that steps 2 and 3 compare against.
struct Installed {
    claude: Snapshot,
    cursor: Snapshot,
    list: Vec<u8>,
}

fn step1(setup: &Setup) -> Result<(String, Installed), Outcome> {
    let run = start(setup, &[])?;
    expect_output(
        &run,
        &[
            status_line("installed", &setup.claude),
            status_line("installed", &setup.cursor),
        ],
    )?;
    let claude = read_snapshot("the Claude skill path", &setup.claude)?;
    let cursor = read_snapshot("the Cursor skill path", &setup.cursor)?;
    for (label, found) in [
        ("the Claude skill path", &claude),
        ("the Cursor skill path", &cursor),
    ] {
        if let Some(difference) = content_difference(&setup.source, found) {
            return fail(format!("{label} is not skill/aealp: {difference}"));
        }
    }
    let list = read_list(setup)?;
    for (label, path) in [("Claude", &setup.claude), ("Cursor", &setup.cursor)] {
        // The lines are compared as bytes, as the installer wrote them.
        if !list
            .split(|byte| *byte == b'\n')
            .any(|line| line == path.as_os_str().as_bytes())
        {
            return fail(format!(
                "the list of installed paths does not record the {label} skill path"
            ));
        }
    }
    let files = setup
        .source
        .values()
        .filter(|e| e.kind == Kind::File)
        .count();
    Ok((
        format!(
            "the first run printed installed for both skill paths, each holds the {files} {} of skill/aealp, and the list records both paths",
            if files == 1 { "file" } else { "files" }
        ),
        Installed { claude, cursor, list },
    ))
}

fn step2(setup: &Setup, installed: &Installed) -> Result<String, Outcome> {
    let run = start(setup, &[])?;
    expect_output(
        &run,
        &[
            status_line("unchanged", &setup.claude),
            status_line("unchanged", &setup.cursor),
        ],
    )?;
    for (label, path, before) in [
        ("the Claude skill path", &setup.claude, &installed.claude),
        ("the Cursor skill path", &setup.cursor, &installed.cursor),
    ] {
        let after = read_snapshot(label, path)?;
        if let Some(difference) = exact_difference(before, &after) {
            return fail(format!(
                "the second run printed unchanged and changed {label}: {difference}"
            ));
        }
    }
    if read_list(setup)? != installed.list {
        return fail("the second run changed the list of installed paths");
    }
    Ok("the second run printed unchanged for both skill paths, and the kind, mode, size, SHA-256 and modification time of every entry under both are as they were".to_string())
}

fn step3(setup: &Setup, installed: &Installed) -> Result<String, Outcome> {
    let edited = setup.claude.join(&setup.edit);
    let edit = fs::OpenOptions::new()
        .append(true)
        .open(&edited)
        .and_then(|mut file| file.write_all(b"\nedited by D6 install step 3\n"));
    if let Err(e) = edit {
        return unmeasured(format!("cannot edit {}: {e}", show_path(&edited)));
    }
    let run = start(setup, &[])?;
    expect_output(
        &run,
        &[
            status_line("updated", &setup.claude),
            status_line("unchanged", &setup.cursor),
        ],
    )?;
    let claude = read_snapshot("the Claude skill path", &setup.claude)?;
    // `file_to_edit` names a key of `setup.source`, so this `else` cannot be reached; the line stays
    // so that a change of either one does not turn into a panic here.
    let Some(source_entry) = setup.source.get(&setup.edit) else {
        return unmeasured(format!(
            "the source holds no entry for the edited file {}",
            show_path(&setup.edit)
        ));
    };
    if claude.get(&setup.edit).map(|e| &e.sha256) != Some(&source_entry.sha256) {
        return fail(format!(
            "the edited file {} is not back to the source bytes",
            show_path(&setup.edit)
        ));
    }
    if let Some(difference) = content_difference(&setup.source, &claude) {
        return fail(format!(
            "the Claude skill path is not skill/aealp after the update: {difference}"
        ));
    }
    let cursor = read_snapshot("the Cursor skill path", &setup.cursor)?;
    if let Some(difference) = exact_difference(&installed.cursor, &cursor) {
        return fail(format!(
            "the run printed unchanged for the Cursor skill path and changed it: {difference}"
        ));
    }
    Ok(format!(
        "after an edit of {} in the Claude skill path the run printed updated for it and unchanged for the Cursor skill path, and the edited file has the source bytes again",
        show_path(&setup.edit)
    ))
}

const KEPT: &[u8] = b"placed by D6 install step 4\n";

/// Passes when `path` is not there, fails with `still` when it is, and is unmeasured when it cannot
/// be read.
fn expect_absent(path: &Path, still: &str) -> Result<(), Outcome> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => unmeasured(format!("cannot read {}: {e}", show_path(path))),
        Ok(_) => fail(still),
    }
}

/// Passes when the file that step 4 placed beside a skill path is there as it was placed.
fn expect_kept(path: &Path) -> Result<(), Outcome> {
    match fs::read(path) {
        Ok(bytes) if bytes == KEPT => Ok(()),
        Ok(_) => fail(format!(
            "--uninstall changed the file {} that stood beside a skill path",
            show_path(path)
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fail(format!(
            "--uninstall removed the file {} that stood beside a skill path",
            show_path(path)
        )),
        Err(e) => unmeasured(format!("cannot read {}: {e}", show_path(path))),
    }
}

fn step4(setup: &Setup) -> Result<String, Outcome> {
    let kept = [
        setup.claude_skills().join("d6-kept.txt"),
        setup.cursor_skills().join("d6-kept.txt"),
    ];
    for path in &kept {
        if let Err(e) = fs::write(path, KEPT) {
            return unmeasured(format!("cannot write {}: {e}", show_path(path)));
        }
    }
    let run = start(setup, &["--uninstall"])?;
    expect_output(
        &run,
        &[
            status_line("removed", &setup.claude),
            status_line("removed", &setup.cursor),
        ],
    )?;
    for (label, path) in [
        ("the Claude skill path", &setup.claude),
        ("the Cursor skill path", &setup.cursor),
    ] {
        expect_absent(path, &format!("{label} is still there after --uninstall"))?;
    }
    expect_absent(
        &setup.list,
        "the list of installed paths is still there after --uninstall",
    )?;
    for path in &kept {
        expect_kept(path)?;
    }
    Ok("--uninstall printed removed for both skill paths, both are absent and the list file is gone, and the file placed beside each in its skills directory is still there".to_string())
}

/// `D6 install step <n> passes: <text>` with every control character of the text written out.
fn passes_line(n: u32, text: &str) -> String {
    escape_controls(&format!("D6 install step {n} passes: {text}"))
}

/// `D6 install step <n> fails: <reason>` with every control character of the reason written out.
fn fails_line(n: u32, reason: &str) -> String {
    escape_controls(&format!("D6 install step {n} fails: {reason}"))
}

/// The number of steps, the first included. The steps after the first are the array of
/// [`measure`], whose length is this number less one, so that a step added there does not compile
/// until this number says so, and the pass line of D6 counts the steps from it.
pub const STEPS: usize = 4;

/// A step after the first: its number and what runs it.
type Step<'a> = (u32, &'a dyn Fn() -> Result<String, Outcome>);

/// Records the end of step `n`, which did not pass, and returns the exit code that it gives.
fn stop(n: u32, outcome: Outcome, lines: &mut Vec<String>) -> u8 {
    match outcome {
        Outcome::Fail(reason) => {
            lines.push(fails_line(n, &reason));
            1
        }
        Outcome::Unmeasured(reason) => {
            lines.push(escape_controls(&format!("unmeasured: {reason}")));
            2
        }
    }
}

fn measure(root: &Path, lines: &mut Vec<String>) -> u8 {
    let setup = match Setup::new(root) {
        Ok(setup) => setup,
        Err(reason) => {
            lines.push(escape_controls(&format!("unmeasured: {reason}")));
            return 2;
        }
    };
    let installed = match step1(&setup) {
        Ok((text, installed)) => {
            lines.push(passes_line(1, &text));
            installed
        }
        Err(outcome) => return stop(1, outcome, lines),
    };
    let steps: [Step; STEPS - 1] = [
        (2, &|| step2(&setup, &installed)),
        (3, &|| step3(&setup, &installed)),
        (4, &|| step4(&setup)),
    ];
    for (n, step) in steps {
        match step() {
            Ok(text) => lines.push(passes_line(n, &text)),
            Err(outcome) => return stop(n, outcome, lines),
        }
    }
    0
}

/// Runs D6 install on the repository at `root`.
#[must_use]
pub fn run(root: &Path) -> Report {
    let mut lines = Vec::new();
    let exit_code = measure(root, &mut lines);
    Report { lines, exit_code }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> Scratch {
        Scratch::new().unwrap()
    }

    fn file(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn the_root_is_the_current_directory_or_the_one_given() {
        assert_eq!(
            root_from_args(vec!["--root".into(), "/x".into()]).unwrap(),
            PathBuf::from("/x")
        );
        assert_eq!(
            root_from_args(vec![]).unwrap(),
            std::env::current_dir().unwrap()
        );
        assert!(root_from_args(vec!["--root".into()])
            .unwrap_err()
            .contains("--root needs a directory"));
        assert!(root_from_args(vec!["--other".into()])
            .unwrap_err()
            .contains("unknown argument"));
    }

    #[test]
    fn an_argument_that_is_not_utf_8_is_refused_and_does_not_panic() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![b'-', b'-', 0xff]);
        assert_eq!(
            root_from_args(vec![bad.clone()]).unwrap_err(),
            "an argument is not valid UTF-8"
        );
        assert_eq!(
            root_from_args(vec!["--root".into(), bad.clone(), bad]).unwrap_err(),
            "an argument is not valid UTF-8"
        );
        // A directory that is not UTF-8 is a root like another.
        let dir = OsString::from_vec(vec![b'/', 0xff]);
        assert_eq!(
            root_from_args(vec!["--root".into(), dir.clone()]).unwrap(),
            PathBuf::from(dir)
        );
    }

    #[test]
    fn a_scratch_directory_is_new_private_and_removed_on_drop() {
        let first = Scratch::new().unwrap();
        let second = Scratch::new().unwrap();
        assert_ne!(first.0, second.0);
        assert_eq!(fs::metadata(&first.0).unwrap().mode() & 0o777, 0o700);
        file(&first.0.join("a/b"), "x");
        let path = first.0.clone();
        drop(first);
        assert!(!path.exists());
        assert!(second.0.exists());
    }

    #[test]
    fn a_path_is_written_in_its_plain_form() {
        assert_eq!(
            plain(Path::new("/a//b/./c/")).unwrap(),
            PathBuf::from("/a/b/c")
        );
        let relative = plain(Path::new("x/y")).unwrap();
        assert!(relative.is_absolute() && relative.ends_with("x/y"));
    }

    #[test]
    fn the_toolchain_follows_the_real_home_unless_the_environment_names_it() {
        let home = OsStr::new("/real");
        assert_eq!(
            toolchain_env(Some(home), None, None),
            vec![
                ("CARGO_HOME", OsString::from("/real/.cargo")),
                ("RUSTUP_HOME", OsString::from("/real/.rustup")),
            ]
        );
        assert_eq!(
            toolchain_env(Some(home), Some(OsStr::new("/c")), None),
            vec![("RUSTUP_HOME", OsString::from("/real/.rustup"))]
        );
        assert_eq!(
            toolchain_env(Some(home), Some(OsStr::new("")), Some(OsStr::new("/r"))),
            vec![("CARGO_HOME", OsString::from("/real/.cargo"))]
        );
        assert!(toolchain_env(None, None, None).is_empty());
        assert!(toolchain_env(Some(OsStr::new("")), None, None).is_empty());
        assert!(toolchain_env(None, Some(OsStr::new("/c")), Some(OsStr::new("/r"))).is_empty());
    }

    #[test]
    fn a_snapshot_holds_every_entry_and_does_not_follow_a_link() {
        let scratch = temp();
        let tree = scratch.0.join("tree");
        file(&tree.join("a.txt"), "a");
        file(&tree.join("d/b.txt"), "bb");
        let outside = scratch.0.join("outside");
        fs::create_dir(&outside).unwrap();
        file(&outside.join("o.txt"), "o");
        std::os::unix::fs::symlink(&outside, tree.join("link")).unwrap();
        let snap = snapshot(&tree).unwrap();
        let keys: Vec<_> = snap.keys().map(|k| k.display().to_string()).collect();
        assert_eq!(keys, [".", "a.txt", "d", "d/b.txt", "link"]);
        assert_eq!(snap[Path::new("a.txt")].kind, Kind::File);
        assert_eq!(snap[Path::new("a.txt")].len, 1);
        assert_eq!(snap[Path::new("d")].kind, Kind::Dir);
        assert_eq!(snap[Path::new("link")].kind, Kind::Link);
        assert_eq!(snap[Path::new("a.txt")].sha256, sha256::hex(b"a"));
        assert!(snapshot(&scratch.0.join("absent")).is_err());
    }

    #[test]
    fn the_content_difference_names_what_is_missing_changed_or_extra() {
        let scratch = temp();
        let source = scratch.0.join("source");
        file(&source.join("a.txt"), "a");
        file(&source.join("d/b.txt"), "b");
        let same = scratch.0.join("same");
        file(&same.join("a.txt"), "a");
        file(&same.join("d/b.txt"), "b");
        let s = snapshot(&source).unwrap();
        assert_eq!(content_difference(&s, &snapshot(&same).unwrap()), None);

        fs::remove_file(same.join("d/b.txt")).unwrap();
        assert_eq!(
            content_difference(&s, &snapshot(&same).unwrap()).unwrap(),
            "d/b.txt is missing"
        );
        file(&same.join("d/b.txt"), "other");
        assert_eq!(
            content_difference(&s, &snapshot(&same).unwrap()).unwrap(),
            "d/b.txt has other bytes than the source"
        );
        file(&same.join("d/b.txt"), "b");
        file(&same.join("extra.txt"), "x");
        assert_eq!(
            content_difference(&s, &snapshot(&same).unwrap()).unwrap(),
            "extra.txt is not in the source"
        );
        fs::remove_file(same.join("extra.txt")).unwrap();
        fs::set_permissions(
            same.join("a.txt"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        assert!(content_difference(&s, &snapshot(&same).unwrap())
            .unwrap()
            .contains("a.txt is executable and the source is not"));
    }

    #[test]
    fn the_exact_difference_sees_a_change_of_mode_bytes_time_or_entries() {
        let scratch = temp();
        let tree = scratch.0.join("tree");
        file(&tree.join("a.txt"), "a");
        file(&tree.join("b.txt"), "b");
        let before = snapshot(&tree).unwrap();
        assert_eq!(exact_difference(&before, &snapshot(&tree).unwrap()), None);

        let mode = |m| std::os::unix::fs::PermissionsExt::from_mode(m);
        fs::set_permissions(tree.join("a.txt"), mode(0o600)).unwrap();
        assert_eq!(
            exact_difference(&before, &snapshot(&tree).unwrap()).unwrap(),
            "a.txt changed: its mode"
        );
        fs::set_permissions(tree.join("a.txt"), mode(0o644)).unwrap();
        assert_eq!(exact_difference(&before, &snapshot(&tree).unwrap()), None);

        fs::write(tree.join("b.txt"), "B").unwrap();
        assert_eq!(
            exact_difference(&before, &snapshot(&tree).unwrap()).unwrap(),
            "b.txt changed: its bytes"
        );
        // The same size, so that only the hash tells it.
        fs::write(tree.join("b.txt"), "b").unwrap();
        let file_handle = fs::File::open(tree.join("b.txt")).unwrap();
        file_handle
            .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(
            exact_difference(&before, &snapshot(&tree).unwrap()).unwrap(),
            "b.txt changed: its modification time"
        );
        fs::remove_file(tree.join("b.txt")).unwrap();
        assert!(exact_difference(&before, &snapshot(&tree).unwrap())
            .unwrap()
            .ends_with("is gone"));
        let after_removal = snapshot(&tree).unwrap();
        file(&tree.join("c.txt"), "c");
        assert_eq!(
            exact_difference(&after_removal, &snapshot(&tree).unwrap()).unwrap(),
            "c.txt is new"
        );
    }

    #[test]
    fn a_status_line_is_the_word_padded_to_nine_characters_and_the_escaped_path() {
        assert_eq!(status_line("updated", Path::new("/h/a")), "updated   /h/a");
        assert_eq!(
            status_line("removed", Path::new("/h/a\nunchanged /b")),
            "removed   /h/a\\nunchanged /b"
        );
    }

    #[test]
    fn a_line_cannot_hold_a_control_character_whatever_the_installer_printed() {
        let run = Run {
            code: 0,
            stdout: "installed /x\r\u{1b}[31m\u{2028}\u{2029}\nD6 install step 9 passes: forged\n"
                .to_string(),
            stderr: String::new(),
        };
        let Err(Outcome::Fail(reason)) =
            expect_output(&run, &[status_line("installed", Path::new("/x"))])
        else {
            panic!("the output differs from what was expected");
        };
        let line = fails_line(1, &reason);
        assert!(line.starts_with("D6 install step 1 fails: "));
        assert!(
            !line
                .chars()
                .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}'),
            "{line:?}"
        );
        assert!(line.contains("\\r\\x1b[31m\\u{2028}\\u{2029}"), "{line}");
        assert!(
            line.contains("| D6 install step 9 passes: forged]"),
            "{line}"
        );
        assert_eq!(passes_line(2, "a\nb"), "D6 install step 2 passes: a\\nb");
    }

    #[test]
    fn a_run_that_exited_other_than_0_fails_with_what_it_printed() {
        let run = Run {
            code: 3,
            stdout: "out\n".to_string(),
            stderr: "boom\n".to_string(),
        };
        let Err(Outcome::Fail(reason)) = expect_output(&run, &[]) else {
            panic!("exit 3 must fail");
        };
        assert!(reason.contains("exited 3"), "{reason}");
        assert!(
            reason.contains("[out]") && reason.contains("[boom]"),
            "{reason}"
        );
    }

    #[test]
    fn a_missing_launcher_or_source_cannot_be_measured() {
        let scratch = temp();
        let mut lines = Vec::new();
        assert_eq!(measure(&scratch.0, &mut lines), 2);
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("unmeasured: cannot read "),
            "{lines:?}"
        );
        file(&scratch.0.join("install.sh"), "#!/bin/sh\n");
        let mut lines = Vec::new();
        assert_eq!(measure(&scratch.0, &mut lines), 2);
        assert!(lines[0].contains("skill/aealp"), "{lines:?}");
        fs::create_dir_all(scratch.0.join("skill/aealp/empty")).unwrap();
        let mut lines = Vec::new();
        assert_eq!(measure(&scratch.0, &mut lines), 2);
        assert!(lines[0].contains("holds no regular file"), "{lines:?}");
    }
}
