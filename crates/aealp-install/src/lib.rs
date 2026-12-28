//! The installer of the AEALP agent skill. It copies `skill/aealp/` of the repository that holds
//! it into the two directories that agents read skills from, and with `--uninstall` removes what
//! it copied, and nothing else.
//!
//! The source is `skill/aealp/` below the current directory, which is the repository root when the
//! installer is started from there with `cargo run -q -p aealp-install --`. The targets are
//! `<config>/skills/aealp`, where `<config>` is `$CLAUDE_CONFIG_DIR` when that is set and not empty
//! and `$HOME/.claude` otherwise, and `$HOME/.cursor/skills/aealp`. The paths that a run installed
//! or found unchanged are recorded in `${XDG_DATA_HOME:-$HOME/.local/share}/aealp/installed`, one
//! absolute path to a line.
//!
//! An install prints one line for each target, `printf '%-9s %s\n'` of a word and the path: the word
//! is `installed` for a target that was absent, `updated` for one that held something other than
//! the source and `unchanged` for one that held the source and was not touched. An update makes the
//! target equal to the source, so that a file the source does not have is removed. A file is
//! written to a temporary name beside its target and renamed onto it.
//!
//! An uninstall removes the recorded paths that pass `check_skill_path`, prints `removed` and the
//! path for each, and then removes the list. A recorded line that is not an absolute path, has a
//! `..` component, or does not end in `skills/aealp` is refused, and nothing is removed for it.
//! A symbolic link is never followed: a target that is one is refused at install and at removal.
//!
//! Exit 0: done, or `--help`. Exit 1: refused or failed, with a message on standard error.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The name that messages on standard error start with.
const PROGRAM: &str = "aealp-install";

/// The name of the skill: the last component of both targets and of the source.
const SKILL: &str = "aealp";

/// The mode of an installed directory, of an installed file that is executable in the source, and
/// of any other installed file. A source in a checkout has the mode its umask gave it, so the modes
/// of the target are fixed here and do not depend on the checkout.
const DIR_MODE: u32 = 0o755;
const EXECUTABLE_MODE: u32 = 0o755;
const FILE_MODE: u32 = 0o644;

/// The text that `--help` prints.
const USAGE: &str = "\
Installs the AEALP agent skill from skill/aealp/ of this repository into the
directories Claude Code and Cursor read.

  aealp-install [--uninstall] [-h | --help]

  --uninstall  remove the skill paths an earlier run recorded, and nothing else
  -h, --help   print this text and exit

The skill is copied to $CLAUDE_CONFIG_DIR/skills/aealp when CLAUDE_CONFIG_DIR is
set and not empty, to $HOME/.claude/skills/aealp otherwise, and to
$HOME/.cursor/skills/aealp. One line for each path says installed, updated or
unchanged, and an uninstall says removed. An update makes the path equal to
skill/aealp/, so a file that the skill does not have is removed from it, and a
path that is equal is not touched.

The paths are recorded in ${XDG_DATA_HOME:-$HOME/.local/share}/aealp/installed.
An uninstall removes the recorded paths, and refuses a recorded line that is not
an absolute path, has a .. component, does not end in skills/aealp, or names a
symbolic link. A symbolic link is never followed, and a file beside a skill path
is never touched. Nothing is downloaded, no binary is installed and no settings
file is edited.
";

/// The three variables of the environment that decide where the installer writes.
#[derive(Debug, Clone, Default)]
pub struct Environment {
    pub home: Option<OsString>,
    pub claude_config_dir: Option<OsString>,
    pub xdg_data_home: Option<OsString>,
}

impl Environment {
    /// The environment of this process.
    #[must_use]
    pub fn from_process() -> Self {
        Environment {
            home: std::env::var_os("HOME"),
            claude_config_dir: std::env::var_os("CLAUDE_CONFIG_DIR"),
            xdg_data_home: std::env::var_os("XDG_DATA_HOME"),
        }
    }
}

/// What the arguments ask for.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    Install,
    Uninstall,
    Help,
}

/// Reads the arguments one by one, as the installer of the aspice skills does: `--help` ends the
/// reading with a request for the usage, and an unknown argument ends it with a refusal, whatever
/// follows either.
fn parse_args<I: IntoIterator<Item = OsString>>(args: I) -> Result<Action, String> {
    let mut action = Action::Install;
    for arg in args {
        match arg.to_str() {
            Some("--uninstall") => action = Action::Uninstall,
            Some("-h" | "--help") => return Ok(Action::Help),
            _ => {
                return Err(format!(
                    "unknown option: {}; --help lists the options",
                    show_os(&arg)
                ))
            }
        }
    }
    Ok(action)
}

/// Where the installer writes.
#[derive(Debug, PartialEq, Eq)]
struct Layout {
    /// `<config>/skills/aealp`, where Claude Code reads the skill.
    claude: PathBuf,
    /// `$HOME/.cursor/skills/aealp`, where Cursor reads it.
    cursor: PathBuf,
    /// The list of installed paths.
    list: PathBuf,
}

/// The targets and the list for `env`. `HOME` that is unset or empty is refused, as is a `HOME`,
/// `CLAUDE_CONFIG_DIR` or `XDG_DATA_HOME` that is not an absolute path or has a `..` component,
/// because a path that a removal would refuse is not recorded.
fn layout(env: &Environment) -> Result<Layout, String> {
    let home = home(env)?;
    let config = match non_empty(env.claude_config_dir.as_deref()) {
        Some(value) => absolute_root("CLAUDE_CONFIG_DIR", value)?,
        None => home.join(".claude"),
    };
    let claude = config.join("skills").join(SKILL);
    let cursor = home.join(".cursor").join("skills").join(SKILL);
    for path in [&claude, &cursor] {
        check_skill_path(path.as_os_str().as_bytes())
            .map_err(|why| format!("cannot install to {}: it {why}", show(path)))?;
    }
    Ok(Layout {
        claude,
        cursor,
        list: list_file(env)?,
    })
}

/// The list of installed paths for `env`.
fn list_file(env: &Environment) -> Result<PathBuf, String> {
    // HOME is read whether or not XDG_DATA_HOME is set: a run without a HOME is refused whole.
    let home = home(env)?;
    let data = match non_empty(env.xdg_data_home.as_deref()) {
        Some(value) => absolute_root("XDG_DATA_HOME", value)?,
        None => home.join(".local").join("share"),
    };
    Ok(data.join(SKILL).join("installed"))
}

fn non_empty(value: Option<&OsStr>) -> Option<&OsStr> {
    value.filter(|v| !v.is_empty())
}

fn home(env: &Environment) -> Result<PathBuf, String> {
    match non_empty(env.home.as_deref()) {
        Some(value) => absolute_root("HOME", value),
        None => Err("HOME is not set, so the default directories have no root".to_string()),
    }
}

/// An absolute path, written once in its plain form: no `.` or empty component, and no `..`.
fn absolute_root(name: &str, value: &OsStr) -> Result<PathBuf, String> {
    let path = Path::new(value);
    if !path.is_absolute() {
        return Err(format!("{name} is not an absolute path: {}", show(path)));
    }
    if value.as_bytes().split(|b| *b == b'/').any(|s| s == b"..") {
        return Err(format!(
            "{name} has a .. component, which the installer does not resolve: {}",
            show(path)
        ));
    }
    // The components of a path leave out `.` and empty components, so this is the plain form.
    Ok(path.components().collect())
}

/// Whether `bytes` is a path that the installer may record and remove: absolute, with no `..`
/// component, ending in `skills/aealp`, in the plain form of a path (no `.` and no empty
/// component), and on one line. The error is the end of a sentence that starts with the path.
fn check_skill_path(bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.contains(&b'\n') {
        return Err("holds a newline".to_string());
    }
    let Some(rest) = bytes.strip_prefix(b"/") else {
        return Err("is not an absolute path".to_string());
    };
    let segments: Vec<&[u8]> = rest.split(|b| *b == b'/').collect();
    if segments.iter().any(|s| *s == b"..") {
        return Err("has a .. component".to_string());
    }
    let ends_in_skill = matches!(
        segments.as_slice(),
        [.., parent, last] if *parent == b"skills" && *last == SKILL.as_bytes()
    );
    if !ends_in_skill {
        return Err("does not end in skills/aealp".to_string());
    }
    if segments.iter().any(|s| s.is_empty() || *s == b".") {
        return Err("has an empty or . component".to_string());
    }
    Ok(PathBuf::from(OsStr::from_bytes(bytes)))
}

/// A tree that is read from the source: directories and regular files, nothing else.
enum Node {
    Dir(BTreeMap<OsString, Node>),
    File { executable: bool, bytes: Vec<u8> },
}

/// How a run found a target, and what it printed for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Installed,
    Updated,
    Unchanged,
}

impl Status {
    fn word(self) -> &'static str {
        match self {
            Status::Installed => "installed",
            Status::Updated => "updated",
            Status::Unchanged => "unchanged",
        }
    }
}

/// The line that a status or a removal prints: the word padded to nine characters, a space and the
/// path, the format of `printf '%-9s %s\n'` of the installer of the aspice skills.
fn status_line(word: &str, path: &Path) -> String {
    format!("{word:<9} {}", show(path))
}

/// `path` as a message prints it: its lossy text with every control character written out, so that
/// a name cannot start a line of its own.
fn show(path: &Path) -> String {
    show_os(path.as_os_str())
}

fn show_os(text: &OsStr) -> String {
    show_bytes(text.as_bytes())
}

fn show_bytes(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                // `write!` to a `String` cannot fail.
                let _ = write!(out, "\\x{:02x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

fn io_error(what: &str, path: &Path, error: &io::Error) -> String {
    format!("cannot {what} {}: {error}", show(path))
}

fn read_source(dir: &Path) -> Result<Node, String> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() => read_node(dir),
        Ok(_) => Err(format!(
            "{} is not a directory; a symbolic link is not followed",
            show(dir)
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => Err(format!(
            "there is no skill at {}; run the installer from the repository root",
            show(dir)
        )),
        Err(e) => Err(io_error("read", dir, &e)),
    }
}

fn read_node(path: &Path) -> Result<Node, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| io_error("read", path, &e))?;
    if meta.is_dir() {
        let mut children = BTreeMap::new();
        let entries = fs::read_dir(path).map_err(|e| io_error("read", path, &e))?;
        for entry in entries {
            let entry = entry.map_err(|e| io_error("read", path, &e))?;
            children.insert(entry.file_name(), read_node(&entry.path())?);
        }
        Ok(Node::Dir(children))
    } else if meta.is_file() {
        Ok(Node::File {
            executable: meta.permissions().mode() & 0o111 != 0,
            bytes: fs::read(path).map_err(|e| io_error("read", path, &e))?,
        })
    } else {
        Err(format!(
            "{} is neither a regular file nor a directory, so it is not copied",
            show(path)
        ))
    }
}

fn mode_of(meta: &fs::Metadata) -> u32 {
    meta.permissions().mode() & 0o7777
}

fn file_mode(executable: bool) -> u32 {
    if executable {
        EXECUTABLE_MODE
    } else {
        FILE_MODE
    }
}

/// How a target stands before a run.
enum State {
    Absent,
    Directory,
}

/// A target that is a symbolic link, or is not a directory, is refused: the installer neither
/// follows a link nor replaces something that is not a skill directory.
fn target_state(path: &Path) -> Result<State, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(format!(
            "{} is a symbolic link, which the installer does not follow",
            show(path)
        )),
        Ok(meta) if meta.is_dir() => Ok(State::Directory),
        Ok(_) => Err(format!("{} exists and is not a directory", show(path))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(State::Absent),
        Err(e) => Err(io_error("read", path, &e)),
    }
}

/// Whether `path` is the tree `node`, byte for byte, with the modes that an install gives. A
/// symbolic link, or an entry of another kind, is not equal, and nothing is followed.
fn same(node: &Node, path: &Path) -> Result<bool, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_error("read", path, &e)),
    };
    match node {
        Node::Dir(children) => {
            if !meta.is_dir() || mode_of(&meta) != DIR_MODE {
                return Ok(false);
            }
            let mut names = Vec::new();
            let entries = fs::read_dir(path).map_err(|e| io_error("read", path, &e))?;
            for entry in entries {
                names.push(entry.map_err(|e| io_error("read", path, &e))?.file_name());
            }
            names.sort();
            if !names.iter().eq(children.keys()) {
                return Ok(false);
            }
            for (name, child) in children {
                if !same(child, &path.join(name))? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Node::File { executable, bytes } => {
            if !meta.is_file()
                || mode_of(&meta) != file_mode(*executable)
                || meta.len() != bytes.len() as u64
            {
                return Ok(false);
            }
            let found = fs::read(path).map_err(|e| io_error("read", path, &e))?;
            Ok(found == *bytes)
        }
    }
}

/// Makes `path` the tree `node`. A file is written to a temporary name beside it and renamed onto
/// it; what the source does not have is removed; an entry of another kind is replaced.
fn sync(node: &Node, path: &Path) -> Result<(), String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(io_error("read", path, &e)),
    };
    match node {
        Node::Dir(children) => sync_dir(children, path, meta.as_ref()),
        Node::File { executable, bytes } => sync_file(bytes, *executable, path, meta.as_ref()),
    }
}

/// Makes `path`, which `meta` describes if it exists, the directory that holds `children`.
fn sync_dir(
    children: &BTreeMap<OsString, Node>,
    path: &Path,
    meta: Option<&fs::Metadata>,
) -> Result<(), String> {
    match meta {
        Some(meta) if meta.is_dir() => {}
        Some(_) => {
            remove_any(path)?;
            make_dir(path)?;
        }
        None => make_dir(path)?,
    }
    let current = fs::symlink_metadata(path).map_err(|e| io_error("read", path, &e))?;
    if mode_of(&current) != DIR_MODE {
        set_mode(path, DIR_MODE)?;
    }
    let entries = fs::read_dir(path).map_err(|e| io_error("read", path, &e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io_error("read", path, &e))?;
        if !children.contains_key(&entry.file_name()) {
            remove_any(&entry.path())?;
        }
    }
    for (name, child) in children {
        sync(child, &path.join(name))?;
    }
    Ok(())
}

/// Makes `path`, which `meta` describes if it exists, the file with `bytes`: it is left alone when it
/// holds them and only its mode is wrong, and written through a temporary name otherwise.
fn sync_file(
    bytes: &[u8],
    executable: bool,
    path: &Path,
    meta: Option<&fs::Metadata>,
) -> Result<(), String> {
    let mode = file_mode(executable);
    if let Some(meta) = meta {
        if meta.is_dir() {
            remove_any(path)?;
        } else if meta.is_file() && meta.len() == bytes.len() as u64 {
            let found = fs::read(path).map_err(|e| io_error("read", path, &e))?;
            if found == *bytes {
                if mode_of(meta) != mode {
                    set_mode(path, mode)?;
                }
                return Ok(());
            }
        }
    }
    write_atomic(path, bytes, mode)
}

fn make_dir(path: &Path) -> Result<(), String> {
    fs::create_dir(path).map_err(|e| io_error("create", path, &e))
}

/// Creates `dir` and the directories above it that do not exist. Each is made with `DIR_MODE`, which
/// the umask can only take bits away from, so that a directory the installer makes is never
/// writable by the group or by others, whatever the umask is.
fn create_parents(dir: &Path) -> Result<(), String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(DIR_MODE)
        .create(dir)
        .map_err(|e| io_error("create", dir, &e))
}

fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| io_error("set the mode of", path, &e))
}

/// Removes a file, a symbolic link (the link, not what it names) or a directory with what it holds.
fn remove_any(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| io_error("read", path, &e))?;
    let result = if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.map_err(|e| io_error("remove", path, &e))
}

/// The name that a file is written under before it is renamed onto `path`.
fn temporary_beside(path: &Path) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".{PROGRAM}-{}", std::process::id()));
    path.with_file_name(name)
}

/// Writes `bytes` to a temporary name beside `path`, gives it `mode`, and renames it onto `path`.
/// The temporary name is created new, with `mode` less what the umask takes away, so that it is
/// never writable by more than `mode` allows while the bytes are written: a file or a link that
/// stands there is removed first, and the bytes are never written through it.
fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let temporary = temporary_beside(path);
    let result = write_temporary(&temporary, bytes, mode)
        .and_then(|()| fs::rename(&temporary, path).map_err(|e| io_error("write", path, &e)));
    if result.is_err() {
        // The write already failed and that error is the one returned: a temporary file that cannot
        // be removed either adds nothing to say.
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Creates the temporary file `temporary` new, with `mode` less what the umask takes away: a file or
/// a link that stands there is removed first.
fn create_temporary(temporary: &Path, mode: u32) -> Result<fs::File, String> {
    let create = || {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(temporary)
    };
    match create() {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            fs::remove_file(temporary).map_err(|e| io_error("remove", temporary, &e))?;
            create()
        }
        other => other,
    }
    .map_err(|e| io_error("create", temporary, &e))
}

fn write_temporary(temporary: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let mut file = create_temporary(temporary, mode)?;
    file.write_all(bytes)
        .map_err(|e| io_error("write", temporary, &e))?;
    file.set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|e| io_error("set the mode of", temporary, &e))
}

/// The lines of a list: each ends at a newline, and the last may end at the end of the file.
fn split_lines(bytes: &[u8]) -> Vec<&[u8]> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    body.split(|b| *b == b'\n').collect()
}

/// The list as it reads after a run: the lines of the list that stood, then the paths of this run
/// that it did not hold, each once and in the order first recorded, so that a removal still reaches
/// a path that an earlier run recorded under another `CLAUDE_CONFIG_DIR`.
fn merged_list(existing: Option<&[u8]>, paths: &[&Path]) -> Vec<u8> {
    let mut lines: Vec<Vec<u8>> = Vec::new();
    let recorded = existing.map(split_lines).unwrap_or_default();
    let new = paths.iter().map(|p| p.as_os_str().as_bytes());
    for line in recorded.into_iter().chain(new) {
        if !lines.iter().any(|l| l == line) {
            lines.push(line.to_vec());
        }
    }
    let mut out = Vec::new();
    for line in lines {
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    out
}

fn read_list(list: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(list) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error("read the list", list, &e)),
    }
}

fn say(out: &mut dyn Write, line: &str) -> Result<(), String> {
    writeln!(out, "{line}").map_err(|e| format!("cannot write to standard output: {e}"))
}

/// Installs the skill below `root` into the two targets that `env` names, prints one line for each,
/// and records the paths. Everything that can be refused is refused before the first write.
fn install(env: &Environment, root: &Path, out: &mut dyn Write) -> Result<(), String> {
    let layout = layout(env)?;
    let source = read_source(&root.join("skill").join(SKILL))?;
    let mut targets: Vec<&Path> = vec![layout.claude.as_path()];
    if layout.cursor != layout.claude {
        targets.push(layout.cursor.as_path());
    }
    let mut plan = Vec::new();
    for path in targets {
        let status = match target_state(path)? {
            State::Absent => Status::Installed,
            State::Directory if same(&source, path)? => Status::Unchanged,
            State::Directory => Status::Updated,
        };
        plan.push((path, status));
    }
    // The list is written before the first target, so that a run that stops half way is still
    // reached by an uninstall. It is not written when it would read as it does.
    let existing = read_list(&layout.list)?;
    let paths: Vec<&Path> = plan.iter().map(|(path, _)| *path).collect();
    let merged = merged_list(existing.as_deref(), &paths);
    if existing.as_deref() != Some(&merged[..]) {
        if let Some(dir) = layout.list.parent() {
            create_parents(dir)?;
        }
        write_atomic(&layout.list, &merged, FILE_MODE)?;
    }
    for (path, status) in plan {
        if status != Status::Unchanged {
            if let Some(parent) = path.parent() {
                create_parents(parent)?;
            }
            sync(&source, path)?;
        }
        say(out, &status_line(status.word(), path))?;
    }
    Ok(())
}

/// Removes the skill path of one recorded line. `Ok(None)` is a path that is not there.
fn remove_recorded(line: &[u8]) -> Result<Option<PathBuf>, String> {
    let path = check_skill_path(line)?;
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot be read: {e}")),
        Ok(meta) if meta.file_type().is_symlink() => {
            Err("is a symbolic link, which is not followed".to_string())
        }
        Ok(meta) if !meta.is_dir() => Err("is not a directory".to_string()),
        Ok(_) => {
            fs::remove_dir_all(&path).map_err(|e| format!("cannot be removed: {e}"))?;
            Ok(Some(path))
        }
    }
}

/// Removes the paths that the list records, each with what it holds and nothing beside it, prints
/// `removed` and the path for each, and removes the list. A recorded line that is refused is named
/// on `err` and nothing is removed for it; the list is then kept, and the result is an error.
fn uninstall(env: &Environment, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), String> {
    let list = list_file(env)?;
    let Some(bytes) = read_list(&list)? else {
        return say(
            out,
            &format!(
                "aealp is not installed: there is no list of installed paths at {}",
                show(&list)
            ),
        );
    };
    let mut refused = 0usize;
    for line in split_lines(&bytes) {
        match remove_recorded(line) {
            Ok(Some(path)) => say(out, &status_line("removed", &path))?,
            Ok(None) => {}
            Err(why) => {
                refused = refused.saturating_add(1);
                writeln!(
                    err,
                    "{PROGRAM}: refused the recorded line {}: it {why}",
                    show_bytes(line)
                )
                .map_err(|e| format!("cannot write to standard error: {e}"))?;
            }
        }
    }
    match refused {
        0 => fs::remove_file(&list).map_err(|e| io_error("remove", &list, &e)),
        1 => Err(format!(
            "1 recorded line was refused, so the list {} is kept",
            show(&list)
        )),
        n => Err(format!(
            "{n} recorded lines were refused, so the list {} is kept",
            show(&list)
        )),
    }
}

/// Runs the installer for `args` in the repository at `root`, and returns its exit status: 0, or 1
/// when the run was refused or failed, with the reason on `err`.
pub fn run(
    args: Vec<OsString>,
    env: &Environment,
    root: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let result = parse_args(args).and_then(|action| match action {
        Action::Help => say(out, USAGE.trim_end()),
        Action::Install => install(env, root, out),
        Action::Uninstall => uninstall(env, out, err),
    });
    match result {
        Ok(()) => 0,
        Err(message) => {
            // Where standard error cannot be written there is nowhere left to say so: the exit
            // status 1 is what reports it.
            let _ = writeln!(err, "{PROGRAM}: {message}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn env(home: &str, config: Option<&str>, xdg: Option<&str>) -> Environment {
        Environment {
            home: Some(home.into()),
            claude_config_dir: config.map(Into::into),
            xdg_data_home: xdg.map(Into::into),
        }
    }

    #[test]
    fn arguments_are_read_one_by_one() {
        assert_eq!(parse_args(os(&[])), Ok(Action::Install));
        assert_eq!(parse_args(os(&["--uninstall"])), Ok(Action::Uninstall));
        assert_eq!(parse_args(os(&["--help"])), Ok(Action::Help));
        assert_eq!(parse_args(os(&["-h"])), Ok(Action::Help));
        assert_eq!(parse_args(os(&["--uninstall", "-h"])), Ok(Action::Help));
        assert_eq!(parse_args(os(&["--help", "--bogus"])), Ok(Action::Help));
        assert!(parse_args(os(&["--bogus", "--help"])).is_err());
        assert!(parse_args(os(&["--uninstall", "--bogus"])).is_err());
        assert!(parse_args(os(&["install"])).is_err());
        assert!(parse_args(os(&["--"])).is_err());
        assert!(parse_args(os(&[""])).is_err());
    }

    #[test]
    fn an_unknown_option_is_named_with_its_control_characters_written_out() {
        let message = parse_args(os(&["--a\nb"])).unwrap_err();
        assert!(message.contains("--a\\nb"), "{message}");
        assert!(!message.contains('\n'), "{message}");
    }

    #[test]
    fn the_claude_target_is_the_config_dir_when_it_is_set_and_not_empty() {
        let l = layout(&env("/h", Some("/c"), None)).unwrap();
        assert_eq!(l.claude, Path::new("/c/skills/aealp"));
        assert_eq!(l.cursor, Path::new("/h/.cursor/skills/aealp"));
        let l = layout(&env("/h", None, None)).unwrap();
        assert_eq!(l.claude, Path::new("/h/.claude/skills/aealp"));
        let l = layout(&env("/h", Some(""), None)).unwrap();
        assert_eq!(l.claude, Path::new("/h/.claude/skills/aealp"));
    }

    #[test]
    fn the_list_is_under_xdg_data_home_or_the_default() {
        let l = layout(&env("/h", None, Some("/x"))).unwrap();
        assert_eq!(l.list, Path::new("/x/aealp/installed"));
        let l = layout(&env("/h", None, None)).unwrap();
        assert_eq!(l.list, Path::new("/h/.local/share/aealp/installed"));
        let l = layout(&env("/h", None, Some(""))).unwrap();
        assert_eq!(l.list, Path::new("/h/.local/share/aealp/installed"));
    }

    #[test]
    fn a_root_is_written_in_its_plain_form() {
        let l = layout(&env("/h/", Some("/c//d/./e/"), Some("/x/"))).unwrap();
        assert_eq!(l.claude, Path::new("/c/d/e/skills/aealp"));
        assert_eq!(l.cursor, Path::new("/h/.cursor/skills/aealp"));
        assert_eq!(l.list, Path::new("/x/aealp/installed"));
    }

    #[test]
    fn a_missing_empty_relative_or_dotdot_root_is_refused() {
        let unset = Environment::default();
        assert!(layout(&unset).unwrap_err().contains("HOME is not set"));
        assert!(layout(&env("", None, None))
            .unwrap_err()
            .contains("HOME is not set"));
        assert!(layout(&env("h", None, None))
            .unwrap_err()
            .contains("HOME is not an absolute path"));
        assert!(layout(&env("/h", Some("c"), None))
            .unwrap_err()
            .contains("CLAUDE_CONFIG_DIR is not an absolute path"));
        assert!(layout(&env("/h", Some("/c/../d"), None))
            .unwrap_err()
            .contains("CLAUDE_CONFIG_DIR has a .. component"));
        assert!(layout(&env("/h", None, Some("x")))
            .unwrap_err()
            .contains("XDG_DATA_HOME is not an absolute path"));
        assert!(layout(&env("/h/..", None, None))
            .unwrap_err()
            .contains("HOME has a .. component"));
        assert!(list_file(&unset).unwrap_err().contains("HOME is not set"));
    }

    #[test]
    fn a_config_dir_with_a_newline_is_refused() {
        let message = layout(&env("/h", Some("/c\nd"), None)).unwrap_err();
        assert!(message.contains("holds a newline"), "{message}");
        assert!(message.contains("/c\\nd"), "{message}");
    }

    #[test]
    fn a_skill_path_is_absolute_without_dotdot_and_ends_in_skills_aealp() {
        for good in [
            "/skills/aealp",
            "/h/.claude/skills/aealp",
            "/a b/skills/aealp",
            "/a\r/skills/aealp",
        ] {
            assert!(check_skill_path(good.as_bytes()).is_ok(), "{good}");
        }
        let refused = [
            ("", "is not an absolute path"),
            ("skills/aealp", "is not an absolute path"),
            ("./skills/aealp", "is not an absolute path"),
            ("~/.claude/skills/aealp", "is not an absolute path"),
            ("/h/../skills/aealp", "has a .. component"),
            ("/h/skills/aealp/..", "has a .. component"),
            ("/..", "has a .. component"),
            ("/h", "does not end in skills/aealp"),
            ("/", "does not end in skills/aealp"),
            ("/h/skills", "does not end in skills/aealp"),
            ("/h/skills/aealp/", "does not end in skills/aealp"),
            ("/h/skills/aealp/x", "does not end in skills/aealp"),
            ("/h/xskills/aealp", "does not end in skills/aealp"),
            ("/h/skills/aealpx", "does not end in skills/aealp"),
            ("/h/skills/Aealp", "does not end in skills/aealp"),
            ("/h/skills/aealp\r", "does not end in skills/aealp"),
            ("/aealp", "does not end in skills/aealp"),
            ("/h//skills/aealp", "has an empty or . component"),
            ("/h/./skills/aealp", "has an empty or . component"),
            ("/h/skills/./aealp", "does not end in skills/aealp"),
            ("/h\n/skills/aealp", "holds a newline"),
        ];
        for (line, why) in refused {
            assert_eq!(
                check_skill_path(line.as_bytes()).unwrap_err(),
                why,
                "{line:?}"
            );
        }
    }

    #[test]
    fn a_status_line_pads_the_word_to_nine_characters() {
        let path = Path::new("/h/.claude/skills/aealp");
        assert_eq!(
            status_line("installed", path),
            "installed /h/.claude/skills/aealp"
        );
        assert_eq!(
            status_line("updated", path),
            "updated   /h/.claude/skills/aealp"
        );
        assert_eq!(
            status_line("unchanged", path),
            "unchanged /h/.claude/skills/aealp"
        );
        assert_eq!(
            status_line("removed", path),
            "removed   /h/.claude/skills/aealp"
        );
        assert_eq!(Status::Installed.word(), "installed");
        assert_eq!(Status::Updated.word(), "updated");
        assert_eq!(Status::Unchanged.word(), "unchanged");
    }

    #[test]
    fn a_path_that_is_printed_cannot_make_a_line_of_its_own() {
        assert_eq!(
            status_line("installed", Path::new("/a\nunchanged /b")),
            "installed /a\\nunchanged /b"
        );
        assert_eq!(show(Path::new("/a\\b\u{1b}c")), "/a\\\\b\\x1bc");
    }

    #[test]
    fn the_list_merges_what_stood_with_the_paths_of_the_run() {
        let a = Path::new("/a/skills/aealp");
        let b = Path::new("/b/skills/aealp");
        assert_eq!(
            merged_list(None, &[a, b]),
            b"/a/skills/aealp\n/b/skills/aealp\n"
        );
        assert_eq!(
            merged_list(Some(b"/b/skills/aealp\n"), &[a, b]),
            b"/b/skills/aealp\n/a/skills/aealp\n"
        );
        assert_eq!(
            merged_list(Some(b"/a/skills/aealp\n/b/skills/aealp\n"), &[a, b]),
            b"/a/skills/aealp\n/b/skills/aealp\n"
        );
        assert_eq!(
            merged_list(Some(b"/a/skills/aealp"), &[a]),
            b"/a/skills/aealp\n"
        );
        assert_eq!(
            merged_list(Some(b"/x\n/x\n"), &[a]),
            b"/x\n/a/skills/aealp\n"
        );
    }

    #[test]
    fn a_list_splits_at_newlines_and_keeps_an_empty_line() {
        let lines = |text: &str| -> Vec<Vec<u8>> {
            split_lines(text.as_bytes())
                .into_iter()
                .map(<[u8]>::to_vec)
                .collect()
        };
        assert!(lines("").is_empty());
        assert_eq!(lines("a"), vec![b"a".to_vec()]);
        assert_eq!(lines("a\n"), vec![b"a".to_vec()]);
        assert_eq!(
            lines("a\n\nb\n"),
            vec![b"a".to_vec(), vec![], b"b".to_vec()]
        );
        assert_eq!(lines("\n"), vec![Vec::<u8>::new()]);
    }

    #[test]
    fn the_temporary_name_is_beside_the_file() {
        let temporary = temporary_beside(Path::new("/h/skills/aealp/SKILL.md"));
        assert_eq!(temporary.parent(), Some(Path::new("/h/skills/aealp")));
        let name = temporary
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(name.starts_with(".SKILL.md.aealp-install-"), "{name}");
    }

    #[test]
    fn help_is_printed_without_an_environment() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            os(&["--help"]),
            &Environment::default(),
            Path::new("/nonexistent"),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
        assert!(String::from_utf8(out).unwrap().contains("--uninstall"));
        assert!(err.is_empty());
    }

    /// A directory below the temporary directory of the system that is removed with what it holds
    /// when it is dropped, whether the test passed or not.
    struct UnitDir(PathBuf);

    impl UnitDir {
        fn new(label: &str) -> UnitDir {
            let dir = std::env::temp_dir()
                .join(format!("aealp-install-unit-{label}.{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir(&dir).unwrap();
            UnitDir(dir)
        }
    }

    impl Drop for UnitDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_link_at_the_temporary_name_is_replaced_and_not_written_through() {
        let dir = UnitDir::new("link");
        let victim = dir.0.join("victim");
        fs::write(&victim, "victim\n").unwrap();
        let target = dir.0.join("SKILL.md");
        std::os::unix::fs::symlink(&victim, temporary_beside(&target)).unwrap();
        write_atomic(&target, b"new\n", FILE_MODE).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "victim\n");
        assert_eq!(fs::read_to_string(&target).unwrap(), "new\n");
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o7777,
            FILE_MODE
        );
        assert!(!temporary_beside(&target).exists());
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let dir = UnitDir::new("fail");
        // The target is a non-empty directory, so the rename fails.
        let target = dir.0.join("blocked");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("x"), "x").unwrap();
        assert!(write_atomic(&target, b"new\n", FILE_MODE).is_err());
        assert!(!temporary_beside(&target).exists());
    }

    #[test]
    fn a_temporary_file_is_created_with_no_bit_that_its_mode_lacks() {
        // The mode that the file ends with is set after the bytes are written, so the mode that it
        // is created with is what bounds who can write to it meanwhile. Whatever the umask is, no
        // bit outside `0o400` is set at creation.
        let dir = UnitDir::new("mode");
        let temporary = dir.0.join("temporary");
        create_temporary(&temporary, 0o400).unwrap();
        let mode = fs::metadata(&temporary).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode & !0o400, 0, "{mode:o}");
    }

    /// This test reads the umask of its own process, and under a umask of 022 or stricter
    /// `create_dir_all` gives the same modes, so it cannot fail there. The test of the program in
    /// tests/install.rs, `a_directory_that_the_installer_makes_is_not_writable_by_the_group_or_others_under_any_umask`,
    /// runs it under umask 000 and does fail when `create_parents` is replaced by `create_dir_all`.
    #[test]
    fn the_directories_above_a_path_are_made_without_write_for_the_group_or_others() {
        let dir = UnitDir::new("parents");
        let deep = dir.0.join("a/b/c");
        create_parents(&deep).unwrap();
        for part in ["a", "a/b", "a/b/c"] {
            let mode = fs::metadata(dir.0.join(part)).unwrap().permissions().mode() & 0o7777;
            assert_eq!(mode & 0o022, 0, "{part}: {mode:o}");
            assert_eq!(mode & !DIR_MODE, 0, "{part}: {mode:o}");
        }
        // A directory that is there is accepted, and none is made twice.
        create_parents(&deep).unwrap();
    }
}
