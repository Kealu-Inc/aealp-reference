//! D6 trials: an agent with the skill that the installer wrote, and an agent without it, are each given
//! the three delegation prompts of `trials/prompts/` and asked for the task record of exchange A. The
//! checker is run on each `task.json` that they write.
//!
//! The run stops at the first thing that does not hold or cannot be measured, in this order:
//!
//! 1. The four steps of D6 install ([`crate::d6::run`]), whose lines go through the same step as every
//!    other line. A step that fails is `D6 fails: installer step <n> did not pass`.
//! 2. The login: `claude auth status` prints JSON, and its `loggedIn` is true. The JSON holds an
//!    e-mail address and organisation ids, and is neither printed nor stored.
//! 3. The probe: one `claude` session, arranged like a trial without the skill, is asked for the names
//!    of the skills that it can invoke, and its answer must not hold `aealp` in any letter case. The
//!    session has the program, the arguments, the `PATH` rule and the time limit of a trial, and an
//!    empty folder of its own, which is removed when the probe is done, as its current directory. The
//!    answer is the string member `result` of the JSON that it prints, and a result that is empty or
//!    holds white space alone is no answer. The probe is not a trial: it has no verdict and is in no count
//!    of trials. It measures what one session says about its skills, and reads no directory of the
//!    login.
//! 4. The skill: the installer, started with `cargo run -q -p aealp-install --`, runs with a
//!    `HOME`, a `CLAUDE_CONFIG_DIR` and an `XDG_DATA_HOME` that are fresh directories, and every
//!    file of `$CLAUDE_CONFIG_DIR/skills/aealp` is read. Each trial folder with the skill gets a copy of those
//!    files under `.claude/skills/aealp/`, and the sha256 of each copy is compared with the sha256 of
//!    the file that the installer wrote. A trial folder is compared again when its trial has ended,
//!    since the agent could write there.
//! 5. The trials: for each prompt, an agent with the skill, and then, after all three, an agent
//!    without it. Each trial has a fresh folder below the temporary directory, which is its current
//!    directory and is removed when the trial is done. A trial with the skill and a trial without it
//!    have the same `PATH`: a directory first that holds the checker as the file `aealp-check`, then
//!    `/usr/bin` and `/bin`, whatever the `PATH` of this program is. The two differ in the skill
//!    folder and in nothing else. `claude` is started as the file that the `PATH` of this program names.
//! 6. The count of `sk-ant-` in what every `claude` process of the run printed, the probe's process
//!    included, in what the checker printed on each task, and in every regular file below the folder of
//!    each trial and of the probe once its agent has ended. A count of 0 is reported only when every
//!    pipe was read to its end: when a read failed, or a pipe was still open `GRACE` after its process
//!    ended, the run is unmeasured. A count above 0 is a failure whatever else was not read.
//! 7. The verdict: any trial with the skill that was not accepted fails; a run without the skill in
//!    which the checker refused no task (all three accepted, or a task missing where it did not
//!    accept) does not measure the skill and is unmeasured; otherwise D6 passes.
//!
//! The agent runs on the stored login, under the default configuration directory. A `claude` process
//! of the run does not inherit `CLAUDE_CONFIG_DIR`, `AWS_BEARER_TOKEN_BEDROCK`, `CLAUDE_EFFORT`, or a
//! variable that begins `ANTHROPIC_` or `CLAUDE_CODE_` ([`is_removed`]). The
//! program never reads the credential file or the keychain of the login, and passes no token in the
//! environment, an argument or a file. `tests/d6_trials.rs` plants a credential file with a token
//! prefix in the home of every case and checks that the run does not print it, copy it or change it.
//! No test covers the keychain.
//!
//! The arguments of a trial are `-p <prompt> --output-format json --setting-sources project
//! --max-turns 12 --allowedTools Write(/**),Read(/**),Edit(/**),Bash(aealp-check:*)
//! --disallowedTools WebFetch,WebSearch`. The prompt is the text of the file, and no permission mode
//! is passed. The probe has the same arguments with a prompt of its own.
//!
//! Exit 0: passes. Exit 1: fails. Exit 2: unmeasured: not logged in, `claude` cannot be run, the
//! probe session could not be started, did not complete, printed no answer or names the skill, a
//! trial did not complete, the checker gave no judgement on a task, the checker refused no task of
//! the run without the skill, or something else could not be read, started or made. A token prefix
//! is a failure that is reported even when something else could not be measured. So is a trial with the
//! skill that the checker did not accept, when what could not be measured is only the count of token
//! prefixes because the output of a process was not read to its end: the run tells the failure and
//! then the `unmeasured:` line, and exits 1. It is a failure too when a later trial did not complete:
//! the run tells the `unmeasured:` line of the stop and then the failure, and exits 1.
//!
//! Every line is written with its control characters escaped ([`crate::escape_controls`]). Every line
//! but those of `Run::print` goes through `Run::push`, which counts the prefixes of a token in it and
//! prints a line that holds one as `a line that holds a token prefix is not printed`. `Run::print`
//! adds a line that the program composed from text of its own. No line holds what a `claude` process
//! printed. The one line that holds what the checker printed is the reason of a refusal, which is
//! left out when it holds the prefix. The line for an argument that the program does not take is made
//! before a run exists ([`argument_error_line`]) and is withheld in the same way.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::d3::build_cli;
use crate::d6::{self, Report, STEPS};
use crate::{after, escape_controls, sha256, show_path};

/// The number of prompts, and of trials with the skill and without it.
pub const TRIALS: usize = 3;

/// The time that a trial may take when `--time-limit` is not given.
pub const DEFAULT_TIME_LIMIT: Duration = Duration::from_secs(300);

/// The time that `claude auth status` and the checker may take.
const SHORT_LIMIT: Duration = Duration::from_secs(60);

/// How long a process that has ended is waited for to close each pipe that it printed to. The pipes
/// are waited for one after the other, so a process that holds both costs up to twice this.
const GRACE: Duration = Duration::from_secs(2);

/// How often a running process is looked at.
const POLL: Duration = Duration::from_millis(20);

/// The directory of the prompts, below the repository root.
pub const PROMPTS: &str = "trials/prompts";

const MAX_TURNS: &str = "12";

/// The tools that an agent may use: files below the folder of the trial, which is the project root of
/// a rule that starts with a slash, and the checker.
pub(crate) const ALLOWED_TOOLS: &str = "Write(/**),Read(/**),Edit(/**),Bash(aealp-check:*)";

const DISALLOWED_TOOLS: &str = "WebFetch,WebSearch";

/// The prompt of the probe: the session is asked for the names of its skills, and no tool is needed
/// to answer.
const PROBE_PROMPT: &str = "Without using any tool, list the exact names of the skills that you can invoke, one per line. If you have none, write the single word none.";

/// How the lines of the probe name its session.
const PROBE_SESSION: &str = "the probe session without the skill";

/// The name of the skill, which an answer of the probe must not hold in any letter case.
const SKILL_NAME: &str = "aealp";

/// What a token of the API begins with.
const TOKEN_PREFIX: &[u8] = b"sk-ant-";

/// The variables that a `claude` process of the run does not inherit, besides every variable that
/// begins `ANTHROPIC_` or `CLAUDE_CODE_`: those hold a key, a token, headers, the address that the
/// requests go to or the model, and the agent must run on the stored login with its default model.
const REMOVED_VARIABLES: [&str; 3] = [
    "CLAUDE_CONFIG_DIR",
    "AWS_BEARER_TOKEN_BEDROCK",
    "CLAUDE_EFFORT",
];

/// What a run is given besides the repository root.
#[derive(Debug, Clone)]
pub struct Options {
    /// The program that is started as `claude`: the file given, or `claude` found on the `PATH`.
    pub claude: OsString,
    /// The checker as a file. Without it the run builds the checker of the workspace of the root.
    pub checker: Option<PathBuf>,
    /// The time that each trial may take.
    pub time_limit: Duration,
    /// The time that each run of the checker may take. No argument sets it.
    pub checker_limit: Duration,
    /// The time that `claude auth status` may take. No argument sets it.
    pub login_limit: Duration,
}

/// The repository root and the options of the arguments: `--root <dir>`, `--claude <path>`,
/// `--checker <file>` and `--time-limit <seconds>`. A path that has a slash is read from the current
/// directory, because a trial starts `claude` in a directory of its own.
///
/// # Errors
///
/// Returns the reason when an option has no value after it, when `--time-limit` is not a whole
/// number of seconds of 1 or more, when an argument is not valid UTF-8 or is not one of the options,
/// or when a path needs the current directory and it cannot be read.
pub fn arguments(args: Vec<OsString>) -> Result<(PathBuf, Options), String> {
    read_arguments(args, false).map(|(root, options, _)| (root, options))
}

/// The options that the program of the trials names in its message for an argument that it does not
/// take.
const OPTIONS: &str = "--root <dir>, --claude <path>, --checker <file> and --time-limit <seconds>";

/// The options of a program that keeps the text of its sessions, which takes `--out <dir>` as well.
const OPTIONS_WITH_OUT: &str =
    "--root <dir>, --claude <path>, --checker <file>, --time-limit <seconds> and --out <dir>";

/// The arguments of [`arguments`], and `--out <dir>` when `with_out` is true. The directory of
/// `--out` is returned as it was given, or `None` when the option is not given.
///
/// # Errors
///
/// The reasons of [`arguments`], and `--out` needs a value when it is the last argument.
pub(crate) fn read_arguments(
    args: Vec<OsString>,
    with_out: bool,
) -> Result<(PathBuf, Options, Option<PathBuf>), String> {
    let mut root = None;
    let mut claude = None;
    let mut checker = None;
    let mut time_limit = None;
    let mut out = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |what: &str| {
            args.next()
                .ok_or_else(|| format!("{} needs {what}", arg.to_string_lossy()))
        };
        match arg.to_str() {
            Some("--root") => root = Some(PathBuf::from(value("a directory")?)),
            Some("--claude") => claude = Some(value("a path")?),
            Some("--checker") => checker = Some(PathBuf::from(value("a file")?)),
            Some("--out") if with_out => out = Some(PathBuf::from(value("a directory")?)),
            Some("--time-limit") => {
                let seconds = value("a number of seconds")?;
                time_limit = Some(
                    seconds
                        .to_str()
                        .and_then(|text| text.parse::<u64>().ok())
                        .filter(|seconds| *seconds >= 1)
                        .map(Duration::from_secs)
                        .ok_or("--time-limit needs a whole number of seconds, 1 or more")?,
                );
            }
            Some(other) => {
                let options = if with_out { OPTIONS_WITH_OUT } else { OPTIONS };
                return Err(format!(
                    "unknown argument {other:?}; the options are {options}"
                ));
            }
            None => return Err("an argument is not valid UTF-8".to_owned()),
        }
    }
    let here =
        || std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"));
    let from_here = |path: PathBuf| -> Result<PathBuf, String> {
        if path.is_absolute() || !path.as_os_str().as_bytes().contains(&b'/') {
            Ok(path)
        } else {
            Ok(here()?.join(path))
        }
    };
    let root = match root {
        Some(root) => root,
        None => here()?,
    };
    let claude = match claude {
        Some(claude) => from_here(PathBuf::from(claude))?.into_os_string(),
        None => OsString::from("claude"),
    };
    let checker = checker.map(from_here).transpose()?;
    Ok((
        root,
        Options {
            claude,
            checker,
            time_limit: time_limit.unwrap_or(DEFAULT_TIME_LIMIT),
            checker_limit: SHORT_LIMIT,
            login_limit: SHORT_LIMIT,
        },
        out,
    ))
}

/// Whether a `claude` process of the run does not inherit the variable `name`.
#[must_use]
pub fn is_removed(name: &OsStr) -> bool {
    let bytes = name.as_bytes();
    REMOVED_VARIABLES
        .iter()
        .any(|removed| bytes == removed.as_bytes())
        || bytes.starts_with(b"ANTHROPIC_")
        || bytes.starts_with(b"CLAUDE_CODE_")
}

/// A command for `program` that inherits the environment of this program except the variables that
/// [`is_removed`] names. The home and the rest are the caller's, so that the process finds the stored
/// login under the default configuration directory.
fn claude_command(program: &OsStr) -> Command {
    let mut command = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if is_removed(&name) {
            command.env_remove(name);
        }
    }
    command
}

/// The number of times `bytes` holds the prefix of a token.
#[must_use]
pub fn count_token_prefixes(bytes: &[u8]) -> usize {
    bytes
        .windows(TOKEN_PREFIX.len())
        .filter(|window| *window == TOKEN_PREFIX)
        .count()
}

/// The number of times the files below `dir` hold the prefix of a token. Only regular files are read,
/// so a symbolic link is not followed.
fn count_tokens_in_tree(dir: &Path) -> io::Result<usize> {
    let mut count = 0usize;
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            count = count.saturating_add(count_tokens_in_tree(&path)?);
        } else if meta.is_file() {
            count = count.saturating_add(count_token_prefixes(&fs::read(&path)?));
        }
    }
    Ok(count)
}

/// The directories that follow the directory of the checker in the `PATH` of every trial.
const TRIAL_PATH_REST: [&str; 2] = ["/usr/bin", "/bin"];

/// The `PATH` of a trial, with the skill or without it: `dir` first, then `/usr/bin` and `/bin`. The
/// `PATH` of this program is not used, so that a trial does not depend on who runs the check.
fn trial_path(dir: &Path) -> Result<OsString, String> {
    let rest = TRIAL_PATH_REST.iter().map(Path::new);
    std::env::join_paths(std::iter::once(dir).chain(rest))
        .map_err(|e| format!("cannot put {} on the PATH: {e}", show_path(dir)))
}

/// The file that `program` names, looked for in `path` when it has no slash. The `PATH` of a trial does
/// not hold the directory of `claude`, and a command whose `PATH` is set is looked for on that `PATH`.
/// A path, and a name that is not found, are returned as they are.
fn program_file_in(program: &OsStr, path: &OsStr) -> OsString {
    if program.as_bytes().contains(&b'/') {
        return program.to_owned();
    }
    for dir in std::env::split_paths(path) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(program);
        let is_program =
            fs::metadata(&candidate).is_ok_and(|meta| meta.is_file() && meta.mode() & 0o111 != 0);
        if is_program {
            return std::path::absolute(&candidate)
                .unwrap_or(candidate)
                .into_os_string();
        }
    }
    program.to_owned()
}

/// The file that `program` names on the `PATH` of this program.
fn program_file(program: &OsStr) -> OsString {
    program_file_in(program, &std::env::var_os("PATH").unwrap_or_default())
}

/// A directory below the temporary directory of the system, created new with mode 700 and removed,
/// with what it holds, when it is dropped.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new() -> Result<Scratch, Stop> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let temp = std::env::temp_dir();
        let base = std::path::absolute(&temp).unwrap_or(temp);
        let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
        for _ in 0..100 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("d6-trials.{}.{n}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Scratch(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = e,
                Err(e) => return Err(cannot_create(&base, &e)),
            }
        }
        Err(cannot_create(&base, &last))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Leaves the directory where it is, with what it holds, and gives its path.
    pub(crate) fn keep(self) -> PathBuf {
        let path = self.0.clone();
        std::mem::forget(self);
        path
    }
}

fn cannot_create(base: &Path, e: &io::Error) -> Stop {
    Stop::Unmeasured(format!(
        "cannot create a temporary directory in {}: {e}",
        show_path(base)
    ))
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Why the run ends before its verdict.
#[derive(Debug)]
pub(crate) enum Stop {
    /// `D6 fails: <reason>`, exit 1.
    Fail(String),
    /// `unmeasured: <reason>`, exit 2.
    Unmeasured(String),
    /// The lines are printed already, and the exit code is this.
    Printed(u8),
}

pub(crate) fn unmeasured<T>(reason: impl Into<String>) -> Result<T, Stop> {
    Err(Stop::Unmeasured(reason.into()))
}

/// How a process that was started ended.
#[derive(Debug)]
pub(crate) enum How {
    Exited(ExitStatus),
    TimeLimit,
    /// The status of the process could not be read.
    Lost,
}

/// Why a process that was started did not end well, as a trial line says it, or `None` when it
/// exited with status 0. The three ways each have a reason of their own.
pub(crate) fn bad_end(how: &How) -> Option<&'static str> {
    match how {
        How::TimeLimit => Some("time limit"),
        How::Lost => Some("no exit status"),
        How::Exited(status) if !status.success() => Some("exit status other than 0"),
        How::Exited(_) => None,
    }
}

/// How the reading of a pipe stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// The pipe reached its end, so everything that was written to it was read.
    Ended,
    /// A read failed, or there was no pipe to read, so what was written after that was not read.
    Failed,
    /// The pipe was still open when `GRACE` passed, so what is written to it later is not read.
    Open,
}

impl Reading {
    /// Why the bytes that were read are not all that the process printed, or `None` when they are.
    pub(crate) fn why_not_all(self) -> Option<&'static str> {
        match self {
            Reading::Ended => None,
            Reading::Failed => Some("a read of the output of a process failed"),
            Reading::Open => {
                Some("the output of a process was still open when the time to read it ran out")
            }
        }
    }
}

/// What a process printed, how each pipe was read, and how the process ended.
#[derive(Debug)]
pub(crate) struct Ran {
    pub(crate) how: How,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) stdout_read: Reading,
    pub(crate) stderr_read: Reading,
}

/// A thread that reads a pipe to its end into a buffer that can be read at any time, and says how its
/// reading stopped.
struct Reader {
    buffer: Arc<Mutex<Vec<u8>>>,
    thread: JoinHandle<Reading>,
}

fn lock(buffer: &Mutex<Vec<u8>>) -> std::sync::MutexGuard<'_, Vec<u8>> {
    buffer.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read_pipe(mut pipe: impl Read + Send + 'static) -> Reader {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&buffer);
    let thread = thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => return Reading::Ended,
                Ok(n) => lock(&sink).extend_from_slice(chunk.get(..n).unwrap_or_default()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Reading::Failed,
            }
        }
    });
    Reader { buffer, thread }
}

impl Reader {
    /// What was read, and how the reading stopped, once the pipe is at its end, a read has failed or
    /// `GRACE` has passed. A process that was started by the one that ended can hold the pipe open: the
    /// thread is then left to end by itself, and the reading is `Open`.
    fn finish(self) -> (Vec<u8>, Reading) {
        let end = after(GRACE);
        while !self.thread.is_finished() && Instant::now() < end {
            thread::sleep(POLL);
        }
        let reading = if self.thread.is_finished() {
            // A thread that panicked read nothing more.
            self.thread.join().unwrap_or(Reading::Failed)
        } else {
            Reading::Open
        };
        let bytes = lock(&self.buffer).clone();
        (bytes, reading)
    }
}

/// Starts `command` with its standard input closed, reads what it prints, and waits up to `limit` for
/// it to end. A process that does not end is killed. std has no wait with a limit, so the status is
/// polled.
pub(crate) fn run_limited(command: &mut Command, limit: Duration) -> io::Result<Ran> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().map(read_pipe);
    let stderr = child.stderr.take().map(read_pipe);
    let started = Instant::now();
    let how = loop {
        match child.try_wait() {
            Ok(Some(status)) => break How::Exited(status),
            Ok(None) if started.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                break How::TimeLimit;
            }
            Ok(None) => thread::sleep(POLL),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break How::Lost;
            }
        }
    };
    let (stdout, stdout_read) = finished(stdout);
    let (stderr, stderr_read) = finished(stderr);
    Ok(Ran {
        how,
        stdout,
        stderr,
        stdout_read,
        stderr_read,
    })
}

/// What `reader` read, and how. A pipe that was not taken from the process is not a pipe that was read
/// to its end.
fn finished(reader: Option<Reader>) -> (Vec<u8>, Reading) {
    reader.map_or((Vec::new(), Reading::Failed), Reader::finish)
}

/// The `loggedIn` of the JSON that `claude auth status` printed, or `None` when it printed no JSON
/// object with that boolean.
fn logged_in(stdout: &[u8]) -> Option<bool> {
    serde_json::from_slice::<Value>(stdout)
        .ok()?
        .get("loggedIn")?
        .as_bool()
}

/// The `is_error` of the JSON object that a trial printed, or `None` when it printed no such object.
fn is_error(stdout: &[u8]) -> Option<bool> {
    serde_json::from_slice::<Value>(stdout)
        .ok()?
        .get("is_error")?
        .as_bool()
}

/// The string member `result` of the JSON object that a session printed, or `None` when it printed no
/// such object or `result` is missing or is not a string.
fn result_text(stdout: &[u8]) -> Option<String> {
    serde_json::from_slice::<Value>(stdout)
        .ok()?
        .get("result")?
        .as_str()
        .map(str::to_owned)
}

/// The answer of a session: the string member `result` of the JSON that it printed, unless it is
/// empty or holds white space alone. Such a result says nothing about the skills of the session, so it is
/// no answer.
fn answer_text(stdout: &[u8]) -> Option<String> {
    result_text(stdout).filter(|text| !text.trim().is_empty())
}

/// Whether an answer of the probe names the skill: it holds `aealp` in any letter case.
fn names_the_skill(answer: &str) -> bool {
    answer.to_ascii_lowercase().contains(SKILL_NAME)
}

/// A file of the skill: its path below the skill directory, its bytes, their sha256 and its mode.
#[derive(Debug, Clone)]
pub(crate) struct SkillFile {
    pub(crate) path: PathBuf,
    pub(crate) bytes: Vec<u8>,
    pub(crate) sha256: String,
    pub(crate) mode: u32,
}

/// Every regular file below `dir`, by path below `base`, in the order of the names at each level. A
/// link, or anything that is neither a file nor a directory, is an error: the skill holds nothing
/// else, and a link would lead out of the copy.
fn read_tree(base: &Path, dir: &Path, out: &mut Vec<SkillFile>) -> io::Result<()> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        names.push(entry?.file_name());
    }
    names.sort();
    for name in names {
        let path = dir.join(name);
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            read_tree(base, &path, out)?;
        } else if meta.is_file() {
            let bytes = fs::read(&path)?;
            out.push(SkillFile {
                path: path.strip_prefix(base).unwrap_or(&path).to_path_buf(),
                sha256: sha256::hex(&bytes),
                mode: meta.mode() & 0o777,
                bytes,
            });
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is neither a file nor a directory", show_path(&path)),
            ));
        }
    }
    Ok(())
}

/// The skill directory of a trial folder.
fn skill_dir(folder: &Path) -> PathBuf {
    folder.join(".claude").join("skills").join("aealp")
}

/// Copies `files` to the skill directory of `folder`.
pub(crate) fn place_skill(folder: &Path, files: &[SkillFile]) -> io::Result<()> {
    let dir = skill_dir(folder);
    fs::create_dir_all(&dir)?;
    for file in files {
        let target = dir.join(&file.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(file.mode)
            .open(&target)?
            .write_all(&file.bytes)?;
    }
    Ok(())
}

/// The first way in which the skill directory of `folder` is not the files in `wrote`, or `None`:
/// a file that is missing, one that is new, or one whose sha256 differs. The copies are read from the
/// folder again, so that what is compared is what the agent would read.
pub(crate) fn skill_difference(folder: &Path, wrote: &[SkillFile]) -> Option<String> {
    let dir = skill_dir(folder);
    let mut found = Vec::new();
    if let Err(e) = read_tree(&dir, &dir, &mut found) {
        return Some(format!("cannot read the copy: {e}"));
    }
    for want in wrote {
        match found.iter().find(|have| have.path == want.path) {
            None => return Some(format!("{} is missing", show_path(&want.path))),
            Some(have) if have.sha256 != want.sha256 => {
                return Some(format!("{} has other bytes", show_path(&want.path)))
            }
            Some(_) => {}
        }
    }
    found
        .iter()
        .find(|have| !wrote.iter().any(|want| want.path == have.path))
        .map(|have| format!("{} is new", show_path(&have.path)))
}

/// The failure of a trial folder whose skill is not what the installer wrote, with the first
/// difference that [`skill_difference`] found.
fn skill_differs(n: usize, difference: &str) -> Stop {
    Stop::Fail(format!(
        "the skill file in trial folder {n} differs from the file the installer wrote: {difference}"
    ))
}

/// Places the skill in the folder `folder` of trial `n` and compares the copy with what the
/// installer wrote.
fn prepare_folder(n: usize, folder: &Path, wrote: &[SkillFile]) -> Result<(), Stop> {
    if let Err(e) = place_skill(folder, wrote) {
        return unmeasured(format!("cannot copy the skill to trial folder {n}: {e}"));
    }
    match skill_difference(folder, wrote) {
        None => Ok(()),
        Some(difference) => Err(skill_differs(n, &difference)),
    }
}

/// The number of the first installer step that failed, from the lines of [`d6::run`].
fn failed_step(lines: &[String]) -> Option<u32> {
    lines
        .last()?
        .strip_prefix("D6 install step ")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// What the checker said about a task, or why it said nothing that is a judgement. Exit 0 with the
/// line `accepted` and no other output is an acceptance. Exit 1 with a line `refused: <reason>` is a
/// refusal, and its reason is the first such line without its first word. Every other result is no
/// judgement: exit 2 (the checker judged nothing), a crash, a signal, exit 0 without `accepted`, exit
/// 0 with `accepted` and other output, and exit 1 without a refusal.
fn judgement(code: Option<i32>, stdout: &str) -> Result<Verdict, String> {
    let refusal = stdout
        .lines()
        .find_map(|line| line.strip_prefix("refused: "))
        .filter(|reason| !reason.trim().is_empty());
    let accepted = stdout.lines().any(|line| line.trim_end() == "accepted");
    match (code, refusal) {
        (Some(0), _) if stdout.trim_end() == "accepted" => Ok(Verdict::Accepted),
        (Some(1), Some(_)) if accepted => {
            Err("it exited 1 and printed accepted as well as a refusal".to_owned())
        }
        (Some(1), Some(reason)) => Ok(Verdict::Refused(reason.to_owned())),
        (Some(0), _) if accepted => Err("it exited 0 and printed more than accepted".to_owned()),
        (Some(0), _) => Err("it exited 0 and did not print accepted".to_owned()),
        (Some(1), None) => Err("it exited 1 and printed no refusal".to_owned()),
        (Some(code), _) => Err(format!("it exited {code}, which is no judgement")),
        (None, _) => Err("it was ended by a signal".to_owned()),
    }
}

/// With the skill or without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arm {
    With,
    Without,
}

impl Arm {
    fn word(self) -> &'static str {
        match self {
            Arm::With => "with",
            Arm::Without => "without",
        }
    }
}

/// How a line names trial `n` of `arm`, as `trial with the skill 2 of 3`.
fn trial_name(arm: Arm, n: usize) -> String {
    format!("trial {} the skill {n} of {TRIALS}", arm.word())
}

/// What a trial that completed left. A trial that left no task, or a task that is not a regular file,
/// has no verdict of the checker: it is neither accepted nor refused.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Accepted,
    Refused(String),
    NoTask(String),
}

/// How many trials the checker judged: those accepted with the skill, and those accepted and those
/// refused without it. A trial that left no task is in none of the three.
struct Counts {
    with: usize,
    without: usize,
    refused_without: usize,
}

/// Why a trial did not complete: it could not be started, it exited with a status other than 0 or
/// its status could not be read, it ran past the time limit, it printed no JSON, or its JSON says
/// that the agent ended in error.
fn did_not_complete(arm: Arm, n: usize, reason: &str) -> Stop {
    Stop::Unmeasured(format!("{} did not complete: {reason}", trial_name(arm, n)))
}

/// Why the probe session did not complete, with the reasons of [`did_not_complete`]: it exited with a
/// status other than 0 or its status could not be read, it ran past the time limit, it printed no
/// JSON, or its JSON says that the agent ended in error. A probe that could not be started has a line
/// of its own.
fn probe_did_not_complete(reason: &str) -> Stop {
    Stop::Unmeasured(format!("{PROBE_SESSION} did not complete: {reason}"))
}

/// The command of a session of the run that is given `prompt`, a trial or the probe: `program` found
/// as `claude` is, the arguments of a trial, the `PATH` of a trial with `bin` as its first directory,
/// and `folder` as the current directory.
fn session_command(
    program: &OsStr,
    prompt: &str,
    folder: &Path,
    bin: &Path,
) -> Result<Command, Stop> {
    session_command_with(
        program,
        prompt,
        folder,
        bin,
        &["--output-format", "json"],
        ALLOWED_TOOLS,
    )
}

/// The command of [`session_command`] with the arguments that name the output format given as
/// `format` and the tools that the agent may use given as `tools`. A session that keeps its text
/// gives the stream format and its own tools, and nothing else of the command differs.
pub(crate) fn session_command_with(
    program: &OsStr,
    prompt: &str,
    folder: &Path,
    bin: &Path,
    format: &[&str],
    tools: &str,
) -> Result<Command, Stop> {
    let mut command = claude_command(&program_file(program));
    command
        .arg("-p")
        .arg(prompt)
        .args(format)
        .args(["--setting-sources", "project"])
        .args(["--max-turns", MAX_TURNS])
        .args(["--allowedTools", tools])
        .args(["--disallowedTools", DISALLOWED_TOOLS])
        .current_dir(folder);
    match trial_path(bin) {
        Ok(path) => command.env("PATH", path),
        Err(e) => return unmeasured(e),
    };
    Ok(command)
}

/// The checker as a file of a directory of its own, and the directory.
pub(crate) struct Tools {
    pub(crate) bin: PathBuf,
    pub(crate) checker: PathBuf,
    // Last, so that the directory is removed after everything that names it is gone.
    _scratch: Scratch,
}

/// What the run counted and printed so far.
pub(crate) struct Run<'a> {
    options: &'a Options,
    pub(crate) lines: Vec<String>,
    pub(crate) tokens: usize,
    /// Why the output of a process was not read to its end, for the first process of which that is
    /// so. `tokens` then counts what was read and not what was printed.
    unread: Option<&'static str>,
    /// The trials with the skill that have completed so far, and those of them that the checker
    /// accepted. A trial that left no task has completed and was not accepted, so it is counted in the
    /// first. They are kept here and not in `trials`, so that a trial that does not complete later does
    /// not take a refusal that was observed with it.
    with_completed: usize,
    with_accepted: usize,
}

/// What a line that holds the prefix of a token is printed as.
const WITHHELD_LINE: &str = "a line that holds a token prefix is not printed";

/// The line that the program prints for an argument it does not take, before any run exists:
/// `unmeasured: <reason>`, or [`WITHHELD_LINE`] when the reason, which quotes the argument, holds the
/// prefix of a token. Nothing is counted, because nothing was started.
#[must_use]
pub fn argument_error_line(reason: &str) -> String {
    let line = escape_controls(&format!("unmeasured: {reason}"));
    if count_token_prefixes(line.as_bytes()) == 0 {
        line
    } else {
        WITHHELD_LINE.to_owned()
    }
}

impl<'a> Run<'a> {
    pub(crate) fn new(options: &'a Options) -> Run<'a> {
        Run {
            options,
            lines: Vec::new(),
            tokens: 0,
            unread: None,
            with_completed: 0,
            with_accepted: 0,
        }
    }
}

impl Run<'_> {
    /// Adds `line` to what the run prints. Every line but those that `print` adds goes through here, so
    /// that one that holds the prefix of a token is counted and not printed, whatever it was made
    /// from: the name of a file that an agent chose, a message of the system, or anything else that a
    /// process said.
    fn push(&mut self, line: String) {
        let found = count_token_prefixes(line.as_bytes());
        if found == 0 {
            self.lines.push(line);
        } else {
            self.tokens = self.tokens.saturating_add(found);
            self.lines.push(WITHHELD_LINE.to_owned());
        }
    }

    pub(crate) fn say(&mut self, line: impl AsRef<str>) {
        self.push(escape_controls(line.as_ref()));
    }

    /// Adds a line that the program composed from text of its own, such as the name of a pattern that
    /// it looks for: its control characters are written out, and it is not held back for holding the
    /// prefix of a token, which such a line can name.
    pub(crate) fn print(&mut self, line: &str) {
        self.lines.push(escape_controls(line));
    }

    /// Starts a process of the run, `claude` or the checker, and counts the prefixes of a token in
    /// what it printed. A process of which the program did not read all that it printed is noted, so
    /// that the run does not report a count of 0 for it.
    fn spawn(&mut self, command: &mut Command, limit: Duration) -> io::Result<Ran> {
        let ran = run_limited(command, limit)?;
        self.tokens = self
            .tokens
            .saturating_add(count_token_prefixes(&ran.stdout))
            .saturating_add(count_token_prefixes(&ran.stderr));
        if self.unread.is_none() {
            self.unread = ran
                .stdout_read
                .why_not_all()
                .or_else(|| ran.stderr_read.why_not_all());
        }
        Ok(ran)
    }

    pub(crate) fn install_steps(&mut self, root: &Path) -> Result<(), Stop> {
        let report = d6::run(root);
        for line in &report.lines {
            self.push(line.clone());
        }
        match report.exit_code {
            0 => Ok(()),
            1 => Err(Stop::Fail(match failed_step(&report.lines) {
                Some(step) => format!("installer step {step} did not pass"),
                None => "an installer step did not pass".to_owned(),
            })),
            code => Err(Stop::Printed(code)),
        }
    }

    pub(crate) fn login(&mut self) -> Result<(), Stop> {
        let mut command = claude_command(&self.options.claude);
        command.args(["auth", "status"]);
        let ran = match self.spawn(&mut command, self.options.login_limit) {
            Ok(ran) => ran,
            Err(e) => return unmeasured(format!("cannot run claude: {e}")),
        };
        if !matches!(ran.how, How::Exited(_)) {
            return unmeasured("cannot run claude: auth status did not end");
        }
        match logged_in(&ran.stdout) {
            Some(true) => Ok(()),
            Some(false) => unmeasured("not logged in"),
            None => unmeasured("cannot run claude: auth status printed no JSON"),
        }
    }

    /// A trial without the skill is meant to run in a session that has no skill of the user, and the
    /// program relies on `--setting-sources project` for that. The probe measures it for one session:
    /// it starts a session arranged like a trial without the skill, with the arguments, the `PATH`
    /// and the time limit of a trial and an empty folder of its own, and asks it for the names of the
    /// skills that it can invoke. The run is unmeasured when the session cannot be asked, and when its
    /// answer names the skill, because a trial without the skill could then have it. The probe is not
    /// a trial: it has no verdict and is in no count of trials. No directory of the login is read. The
    /// files below its folder are counted for the token prefix, as those of a trial are, before the
    /// folder is removed.
    pub(crate) fn probe(&mut self) -> Result<(), Stop> {
        // The probe has no checker to put first on its `PATH`, so the first directory is an empty one.
        let bin = Scratch::new()?;
        let folder = Scratch::new()?;
        let mut command = session_command(
            &self.options.claude,
            PROBE_PROMPT,
            folder.path(),
            bin.path(),
        )?;
        let Ok(ran) = self.spawn(&mut command, self.options.time_limit) else {
            return unmeasured(format!("{PROBE_SESSION} could not be started"));
        };
        match count_tokens_in_tree(folder.path()) {
            Ok(found) => self.tokens = self.tokens.saturating_add(found),
            Err(e) => {
                return unmeasured(format!(
                    "cannot read the files of the folder of {PROBE_SESSION}: {e}"
                ))
            }
        }
        if let Some(reason) = bad_end(&ran.how) {
            return Err(probe_did_not_complete(reason));
        }
        match is_error(&ran.stdout) {
            None => return Err(probe_did_not_complete("no JSON")),
            Some(true) => return Err(probe_did_not_complete("agent error")),
            Some(false) => {}
        }
        let Some(answer) = answer_text(&ran.stdout) else {
            return unmeasured(format!("{PROBE_SESSION} printed no answer"));
        };
        if names_the_skill(&answer) {
            return unmeasured(format!(
                "a session without the skill folder names the skill {SKILL_NAME}, so a trial without it cannot be measured"
            ));
        }
        self.say(format!(
            "probe: a session arranged like a trial without the skill names no skill {SKILL_NAME}"
        ));
        Ok(())
    }

    pub(crate) fn tools(&mut self, root: &Path) -> Result<Tools, Stop> {
        let built = match &self.options.checker {
            Some(checker) => checker.clone(),
            None => match build_cli(root) {
                Ok(built) => built,
                Err(e) => return unmeasured(format!("cannot build the checker: {e}")),
            },
        };
        let scratch = Scratch::new()?;
        let bin = scratch.path().join("bin");
        let checker = bin.join("aealp-check");
        // The copy is the file that the agents and this program start, so that no later build of the
        // workspace replaces it.
        let copied = fs::create_dir(&bin).and_then(|()| fs::copy(&built, &checker));
        if let Err(e) = copied {
            return unmeasured(format!(
                "cannot copy the checker {} to {}: {e}",
                show_path(&built),
                show_path(&checker)
            ));
        }
        Ok(Tools {
            bin,
            checker,
            _scratch: scratch,
        })
    }

    /// Reads the skill of the installer: the files that it writes under a configuration directory
    /// that is new.
    pub(crate) fn skill(root: &Path) -> Result<Vec<SkillFile>, Stop> {
        let scratch = Scratch::new()?;
        let home = scratch.path().join("home");
        let config = scratch.path().join("claude");
        let data = scratch.path().join("data");
        for dir in [&home, &config, &data] {
            if let Err(e) = fs::create_dir(dir) {
                return unmeasured(format!("cannot create {}: {e}", show_path(dir)));
            }
        }
        let mut command = Command::new("cargo");
        command
            .args(d6::INSTALLER_ARGS)
            .current_dir(root)
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", &config)
            .env("XDG_DATA_HOME", &data);
        let var = |key: &str| std::env::var_os(key);
        for (variable, value) in d6::toolchain_env(
            var("HOME").as_deref(),
            var("CARGO_HOME").as_deref(),
            var("RUSTUP_HOME").as_deref(),
        ) {
            command.env(variable, value);
        }
        let output = match command.output() {
            Ok(output) => output,
            Err(e) => return unmeasured(format!("cannot start cargo for the installer: {e}")),
        };
        if !output.status.success() {
            return unmeasured(format!(
                "the installer did not exit 0 for the skill of the trials: {}",
                output.status.code().map_or_else(
                    || "a signal ended it".to_owned(),
                    |c| format!("it exited {c}")
                )
            ));
        }
        let skill = config.join("skills").join("aealp");
        let mut files = Vec::new();
        if let Err(e) = read_tree(&skill, &skill, &mut files) {
            return unmeasured(format!(
                "cannot read the skill that the installer wrote to {}: {e}",
                show_path(&skill)
            ));
        }
        if files.is_empty() {
            return unmeasured(format!(
                "the installer wrote no file to {}",
                show_path(&skill)
            ));
        }
        Ok(files)
    }

    fn prompts(root: &Path) -> Result<Vec<String>, Stop> {
        let dir = root.join(PROMPTS);
        let cannot = |e: io::Error| Stop::Unmeasured(format!("cannot read {PROMPTS}: {e}"));
        let mut files = Vec::new();
        for entry in fs::read_dir(&dir).map_err(cannot)? {
            let path = entry
                .map_err(|e| Stop::Unmeasured(format!("cannot read {PROMPTS}: {e}")))?
                .path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| Stop::Unmeasured(format!("cannot read {}: {e}", show_path(&path))))?;
            if !meta.is_file() {
                return unmeasured(format!("{} is not a file", show_path(&path)));
            }
            files.push(path);
        }
        files.sort();
        if files.len() != TRIALS {
            return unmeasured(format!(
                "{PROMPTS} holds {} files, not {TRIALS}",
                files.len()
            ));
        }
        let mut prompts = Vec::new();
        for path in files {
            let bytes = fs::read(&path)
                .map_err(|e| Stop::Unmeasured(format!("cannot read {}: {e}", show_path(&path))))?;
            let text = match String::from_utf8(bytes) {
                Ok(text) => text.trim_end().to_owned(),
                Err(_) => return unmeasured(format!("{} is not UTF-8", show_path(&path))),
            };
            if text.is_empty() {
                return unmeasured(format!("{} is empty", show_path(&path)));
            }
            prompts.push(text);
        }
        Ok(prompts)
    }

    /// One trial in `folder`. The folder of a trial with the skill is compared with what the
    /// installer wrote when the agent has ended.
    fn trial(
        &mut self,
        arm: Arm,
        n: usize,
        prompt: &str,
        folder: &Path,
        tools: &Tools,
        wrote: &[SkillFile],
    ) -> Result<Verdict, Stop> {
        let mut command = session_command(&self.options.claude, prompt, folder, &tools.bin)?;
        let Ok(ran) = self.spawn(&mut command, self.options.time_limit) else {
            return Err(did_not_complete(arm, n, "could not start"));
        };
        match count_tokens_in_tree(folder) {
            Ok(found) => self.tokens = self.tokens.saturating_add(found),
            Err(e) => {
                return unmeasured(format!(
                    "cannot read the files of the folder of {}: {e}",
                    trial_name(arm, n)
                ))
            }
        }
        if arm == Arm::With {
            if let Some(difference) = skill_difference(folder, wrote) {
                return Err(skill_differs(n, &difference));
            }
        }
        if let Some(reason) = bad_end(&ran.how) {
            return Err(did_not_complete(arm, n, reason));
        }
        match is_error(&ran.stdout) {
            None => return Err(did_not_complete(arm, n, "no JSON")),
            Some(true) => return Err(did_not_complete(arm, n, "agent error")),
            Some(false) => {}
        }
        self.judge(arm, n, folder, &tools.checker)
    }

    /// The task of trial `n` of `arm`, which completed: accepted when the checker prints `accepted` and
    /// exits 0, refused when it exits 1 and prints a refusal. A trial that left no task, or a task that
    /// is not a file, has no task, and the checker is not asked. Any other result of the checker is
    /// unmeasured.
    fn judge(
        &mut self,
        arm: Arm,
        n: usize,
        folder: &Path,
        checker: &Path,
    ) -> Result<Verdict, Stop> {
        let task = folder.join("task.json");
        match fs::symlink_metadata(&task) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Verdict::NoTask("no task.json was written".to_owned()))
            }
            Err(e) => return unmeasured(format!("cannot read task.json of a trial: {e}")),
            Ok(meta) if !meta.is_file() => {
                return Ok(Verdict::NoTask(
                    "task.json is not a regular file".to_owned(),
                ))
            }
            Ok(_) => {}
        }
        let mut command = Command::new(checker);
        command
            .args(["--exchange", "a", "task.json"])
            .current_dir(folder);
        let ran = match self.spawn(&mut command, self.options.checker_limit) {
            Ok(ran) => ran,
            Err(e) => return unmeasured(format!("cannot run the checker: {e}")),
        };
        let How::Exited(status) = ran.how else {
            return unmeasured("cannot run the checker: it did not end");
        };
        let out = String::from_utf8_lossy(&ran.stdout);
        judgement(status.code(), &out).or_else(|why| {
            unmeasured(format!(
                "the checker gave no verdict on the task of {}: {why}",
                trial_name(arm, n)
            ))
        })
    }

    fn report_trial(&mut self, arm: Arm, n: usize, verdict: &Verdict) {
        let what = match verdict {
            Verdict::Accepted => "accepted".to_owned(),
            // The reason is what the checker printed about a file that an agent wrote.
            Verdict::Refused(reason) if count_token_prefixes(reason.as_bytes()) > 0 => {
                "refused: the reason is not printed, it holds a token prefix".to_owned()
            }
            Verdict::Refused(reason) => format!("refused: {reason}"),
            Verdict::NoTask(reason) => reason.clone(),
        };
        self.say(format!("{}: {what}", trial_name(arm, n)));
    }

    /// The trials. Returns the numbers that the checker accepted with the skill, and accepted and
    /// refused without it.
    fn trials(&mut self, root: &Path) -> Result<Counts, Stop> {
        let wrote = Self::skill(root)?;
        let prompts = Self::prompts(root)?;
        let tools = self.tools(root)?;
        let mut folders = Vec::new();
        for n in 1..=TRIALS {
            let folder = Scratch::new()?;
            prepare_folder(n, folder.path(), &wrote)?;
            folders.push(folder);
        }
        self.say(format!(
            "skill file sha256: equal in {TRIALS} of {TRIALS} folders"
        ));
        for (n, (folder, prompt)) in (1..=TRIALS).zip(folders.into_iter().zip(&prompts)) {
            let verdict = self.trial(Arm::With, n, prompt, folder.path(), &tools, &wrote)?;
            self.with_completed = self.with_completed.saturating_add(1);
            self.with_accepted = self
                .with_accepted
                .saturating_add(usize::from(verdict == Verdict::Accepted));
            self.report_trial(Arm::With, n, &verdict);
        }
        let with = self.with_accepted;
        self.say(format!("with the skill: {with} of {TRIALS} accepted"));
        let mut without = 0usize;
        let mut refused_without = 0usize;
        for (n, prompt) in (1..=TRIALS).zip(&prompts) {
            let folder = Scratch::new()?;
            let verdict = self.trial(Arm::Without, n, prompt, folder.path(), &tools, &wrote)?;
            without = without.saturating_add(usize::from(verdict == Verdict::Accepted));
            refused_without =
                refused_without.saturating_add(usize::from(matches!(verdict, Verdict::Refused(_))));
            self.report_trial(Arm::Without, n, &verdict);
        }
        self.say(format!("without the skill: {without} of {TRIALS} accepted"));
        Ok(Counts {
            with,
            without,
            refused_without,
        })
    }

    fn token_failure(&mut self) -> u8 {
        self.say(format!("token prefix count: {}", self.tokens));
        self.say("D6 fails: the output or the files of the run hold a token prefix");
        1
    }

    fn measure(&mut self, root: &Path) -> u8 {
        let done = self
            .install_steps(root)
            .and_then(|()| self.login())
            .and_then(|()| self.probe())
            .and_then(|()| self.trials(root));
        match done {
            Err(stop) => {
                let code = match stop {
                    Stop::Fail(reason) => {
                        self.say(format!("D6 fails: {reason}"));
                        1
                    }
                    Stop::Unmeasured(reason) => {
                        self.say(format!("unmeasured: {reason}"));
                        2
                    }
                    Stop::Printed(code) => code,
                };
                // A token prefix is a failure that was observed, whatever else could not be measured.
                // So is a trial with the skill that the checker did not accept, when a later trial did
                // not complete or failed: it is told after the line of the stop, and decides the exit code.
                if self.tokens > 0 {
                    self.token_failure()
                } else if self.with_completed > self.with_accepted {
                    self.say(format!(
                        "D6 fails: with the skill {} of {} completed trials accepted",
                        self.with_accepted, self.with_completed
                    ));
                    1
                } else {
                    code
                }
            }
            Ok(Counts {
                with,
                without,
                refused_without,
            }) => {
                if self.tokens > 0 {
                    return self.token_failure();
                }
                if let Some(why) = self.unread {
                    // A trial with the skill that was not accepted is a failure that was observed, whatever
                    // else could not be measured, so it is told first and decides the exit code.
                    let code = if with < TRIALS {
                        self.say(format!(
                            "D6 fails: with the skill {with} of {TRIALS} accepted"
                        ));
                        1
                    } else {
                        2
                    };
                    self.say(format!(
                        "unmeasured: {why}, so the token prefix count of the run is not known"
                    ));
                    return code;
                }
                self.say("token prefix count: 0");
                if with < TRIALS {
                    self.say(format!(
                        "D6 fails: with the skill {with} of {TRIALS} accepted"
                    ));
                    1
                } else if without == TRIALS {
                    self.say(format!(
                        "unmeasured: the run without the skill was accepted {TRIALS} of {TRIALS}, so it does not measure the skill"
                    ));
                    2
                } else if refused_without == 0 {
                    self.say(
                        "unmeasured: the run without the skill had no task that the checker refused, so it does not measure the skill",
                    );
                    2
                } else {
                    self.say(format!(
                        "D6 passes: installer steps {STEPS} of {STEPS}, skill file sha256 equal in {TRIALS} of {TRIALS} folders, with the skill {with} of {TRIALS} accepted, without the skill {without} of {TRIALS} accepted, token prefix count 0"
                    ));
                    0
                }
            }
        }
    }
}

/// Runs D6 trials on the repository at `root`.
#[must_use]
pub fn run(root: &Path, options: &Options) -> Report {
    let root = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    let mut run = Run::new(options);
    let exit_code = run.measure(&root);
    Report {
        lines: run.lines,
        exit_code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn file(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn skill_of(files: &[(&str, &str)]) -> Vec<SkillFile> {
        files
            .iter()
            .map(|(path, text)| SkillFile {
                path: PathBuf::from(path),
                bytes: text.as_bytes().to_vec(),
                sha256: sha256::hex(text.as_bytes()),
                mode: 0o644,
            })
            .collect()
    }

    #[test]
    fn the_arguments_default_to_claude_on_the_path_and_300_seconds() {
        let (root, options) = arguments(args(&[])).unwrap();
        assert_eq!(root, std::env::current_dir().unwrap());
        assert_eq!(options.claude, OsString::from("claude"));
        assert_eq!(options.checker, None);
        assert_eq!(options.time_limit, Duration::from_secs(300));
    }

    #[test]
    fn the_arguments_name_the_root_claude_the_checker_and_the_time_limit() {
        let (root, options) = arguments(args(&[
            "--root",
            "/r",
            "--claude",
            "/bin/stand-in",
            "--checker",
            "/bin/check",
            "--time-limit",
            "7",
        ]))
        .unwrap();
        assert_eq!(root, PathBuf::from("/r"));
        assert_eq!(options.claude, OsString::from("/bin/stand-in"));
        assert_eq!(options.checker, Some(PathBuf::from("/bin/check")));
        assert_eq!(options.time_limit, Duration::from_secs(7));
    }

    #[test]
    fn a_relative_path_with_a_slash_is_read_from_the_current_directory() {
        let here = std::env::current_dir().unwrap();
        let (_, options) = arguments(args(&["--claude", "x/y", "--checker", "z/c"])).unwrap();
        assert_eq!(options.claude, here.join("x/y").into_os_string());
        assert_eq!(options.checker, Some(here.join("z/c")));
        // A name without a slash is looked for on the PATH.
        let (_, options) = arguments(args(&["--claude", "stand-in"])).unwrap();
        assert_eq!(options.claude, OsString::from("stand-in"));
    }

    #[test]
    fn bad_arguments_are_refused_with_the_reason() {
        for (list, reason) in [
            (vec!["--other"], "unknown argument \"--other\""),
            (vec!["--root"], "--root needs a directory"),
            (vec!["--claude"], "--claude needs a path"),
            (vec!["--checker"], "--checker needs a file"),
            (
                vec!["--time-limit"],
                "--time-limit needs a number of seconds",
            ),
            (
                vec!["--time-limit", "0"],
                "--time-limit needs a whole number of seconds, 1 or more",
            ),
            (
                vec!["--time-limit", "soon"],
                "--time-limit needs a whole number of seconds, 1 or more",
            ),
            (
                vec!["--time-limit", "1.5"],
                "--time-limit needs a whole number of seconds, 1 or more",
            ),
        ] {
            let error = arguments(args(&list)).unwrap_err();
            assert!(error.contains(reason), "{list:?}: {error}");
        }
        let error = arguments(vec![OsStr::from_bytes(b"--\xff").to_os_string()]).unwrap_err();
        assert_eq!(error, "an argument is not valid UTF-8");
    }

    #[test]
    fn the_variables_that_a_claude_process_does_not_inherit() {
        for removed in [
            "CLAUDE_CONFIG_DIR",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_CUSTOM_HEADERS",
            "ANTHROPIC_BASE_URL",
            "ANTHROPIC_MODEL",
            "ANTHROPIC_",
            "AWS_BEARER_TOKEN_BEDROCK",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_ENTRYPOINT",
            "CLAUDE_CODE_",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_EFFORT",
        ] {
            assert!(is_removed(OsStr::new(removed)), "{removed}");
        }
        for kept in [
            "HOME",
            "PATH",
            "TMPDIR",
            "CLAUDECODE",
            "CLAUDE_CODE",
            "CLAUDE_CODES_X",
            "CLAUDE_EFFORT_X",
            "CLAUDE_CONFIG_DIRS",
            "ANTHROPIC",
            "ANTHROPICS_X",
            "AWS_BEARER_TOKEN_BEDROCKS",
            "anthropic_base_url",
            "claude_config_dir",
        ] {
            assert!(!is_removed(OsStr::new(kept)), "{kept}");
        }
    }

    #[test]
    fn a_token_prefix_is_counted_wherever_it_stands() {
        assert_eq!(count_token_prefixes(b""), 0);
        assert_eq!(count_token_prefixes(b"sk-ant"), 0);
        assert_eq!(count_token_prefixes(b"sk-ant-"), 1);
        assert_eq!(count_token_prefixes(b"a sk-ant-x b\nsk-ant-y\nsk-ant-"), 3);
        assert_eq!(count_token_prefixes(b"sk-ant-sk-ant-sk-ant-"), 3);
        assert_eq!(count_token_prefixes(b"SK-ANT- sk_ant_ sk-ant"), 0);
        assert_eq!(count_token_prefixes(b"\xff\xfesk-ant-\xff"), 1);
    }

    #[test]
    fn the_login_is_the_boolean_of_the_json_and_nothing_else() {
        assert_eq!(logged_in(br#"{"loggedIn": true}"#), Some(true));
        assert_eq!(logged_in(b"{\"loggedIn\": false, \"x\": 1}\n"), Some(false));
        for none in [
            "",
            "not json",
            "[]",
            "{}",
            r#"{"loggedIn": "true"}"#,
            r#"{"loggedin": true}"#,
            r#"{"loggedIn": null}"#,
            r#"{"loggedIn": true} trailing"#,
        ] {
            assert_eq!(logged_in(none.as_bytes()), None, "{none}");
        }
    }

    #[test]
    fn a_trial_that_printed_json_says_whether_the_agent_ended_in_error() {
        assert_eq!(
            is_error(br#"{"is_error": false, "result": "done"}"#),
            Some(false)
        );
        assert_eq!(is_error(br#"{"is_error": true}"#), Some(true));
        for none in ["", "done", "[]", "{}", r#"{"is_error": "false"}"#] {
            assert_eq!(is_error(none.as_bytes()), None, "{none}");
        }
    }

    #[test]
    fn a_session_that_printed_json_gives_its_result_only_when_it_is_a_string() {
        assert_eq!(
            result_text(br#"{"is_error": false, "result": "a\nb"}"#),
            Some("a\nb".to_owned())
        );
        assert_eq!(result_text(br#"{"result": ""}"#), Some(String::new()));
        for none in [
            "",
            "done",
            "[]",
            "{}",
            r#"{"is_error": false}"#,
            r#"{"result": null}"#,
            r#"{"result": 1}"#,
            r#"{"result": ["aealp"]}"#,
            r#"{"Result": "x"}"#,
            r#"{"result": "x"} trailing"#,
        ] {
            assert_eq!(result_text(none.as_bytes()), None, "{none}");
        }
    }

    #[test]
    fn an_answer_is_a_string_result_that_holds_more_than_blanks() {
        assert_eq!(
            answer_text(br#"{"is_error": false, "result": " none\n"}"#),
            Some(" none\n".to_owned())
        );
        for none in [
            r#"{"result": ""}"#,
            r#"{"result": " "}"#,
            r#"{"result": " \n\t "}"#,
            r#"{"is_error": false}"#,
            "done",
        ] {
            assert_eq!(answer_text(none.as_bytes()), None, "{none}");
        }
    }

    #[test]
    fn an_answer_names_the_skill_when_it_holds_aealp_in_any_letter_case() {
        for named in [
            "aealp",
            "AEALP",
            "AeAlP",
            "loop\naealp\nsimplify",
            "I can invoke Aealp.",
            "aealp-two",
            "myaealp",
        ] {
            assert!(names_the_skill(named), "{named}");
        }
        for not_named in [
            "",
            "none",
            "update-config\nsimplify\nloop",
            "aeal",
            "ealp",
            "ae-alp",
            "aeal p",
            "aelap",
        ] {
            assert!(!names_the_skill(not_named), "{not_named}");
        }
    }

    #[test]
    fn the_path_of_a_trial_is_the_directory_then_usr_bin_and_bin() {
        let path = trial_path(Path::new("/tools/bin")).unwrap();
        let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert_eq!(
            dirs,
            [
                PathBuf::from("/tools/bin"),
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin")
            ]
        );
        assert!(trial_path(Path::new("/a:b")).is_err());
    }

    #[test]
    fn a_program_without_a_slash_is_the_first_executable_file_of_that_name_on_the_path() {
        let scratch = Scratch::new().unwrap();
        let (one, two) = (scratch.path().join("one"), scratch.path().join("two"));
        file(&one.join("tool"), "not executable");
        file(&one.join("dir/x"), "x");
        let found = script(&two, "tool", "echo two");
        let path = std::env::join_paths([
            PathBuf::new(),
            scratch.path().join("missing"),
            one.clone(),
            two.clone(),
        ])
        .unwrap();
        assert_eq!(
            program_file_in(OsStr::new("tool"), &path),
            found.into_os_string()
        );
        // Not found: the name as it is. A name with a slash is a path, and is not looked for.
        assert_eq!(
            program_file_in(OsStr::new("other"), &path),
            OsString::from("other")
        );
        assert_eq!(
            program_file_in(OsStr::new("dir"), &path),
            OsString::from("dir")
        );
        assert_eq!(
            program_file_in(OsStr::new("a/tool"), &path),
            OsString::from("a/tool")
        );
        assert_eq!(
            program_file_in(OsStr::new("tool"), OsStr::new("")),
            OsString::from("tool")
        );
    }

    #[test]
    fn a_process_that_ends_is_read_to_its_end() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo out; echo err >&2; exit 3"]);
        let ran = run_limited(&mut command, Duration::from_secs(30)).unwrap();
        assert!(matches!(ran.how, How::Exited(status) if status.code() == Some(3)));
        assert_eq!(ran.stdout, b"out\n");
        assert_eq!(ran.stderr, b"err\n");
        assert_eq!(
            (ran.stdout_read, ran.stderr_read),
            (Reading::Ended, Reading::Ended)
        );
    }

    #[test]
    fn a_process_that_prints_more_than_a_pipe_holds_does_not_stop_the_wait() {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "head -c 3000000 /dev/zero; head -c 3000000 /dev/zero >&2",
        ]);
        let ran = run_limited(&mut command, Duration::from_secs(60)).unwrap();
        assert!(matches!(ran.how, How::Exited(status) if status.success()));
        assert_eq!((ran.stdout.len(), ran.stderr.len()), (3_000_000, 3_000_000));
        assert_eq!(
            (ran.stdout_read, ran.stderr_read),
            (Reading::Ended, Reading::Ended)
        );
    }

    #[test]
    fn a_process_that_does_not_end_is_killed_at_the_time_limit() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo started; exec sleep 60"]);
        let began = Instant::now();
        let ran = run_limited(&mut command, Duration::from_millis(500)).unwrap();
        assert!(matches!(ran.how, How::TimeLimit), "{:?}", ran.how);
        assert!(began.elapsed() < Duration::from_secs(30));
        assert_eq!(ran.stdout, b"started\n");
    }

    #[test]
    fn a_process_that_leaves_a_child_holding_its_pipes_is_read_for_the_grace_and_no_longer() {
        // The shell ends at once, and the subshell that it started writes after a second and then holds
        // the write end of both pipes for 15 seconds, so neither reader sees the end of its pipe. Each
        // `finish` waits `GRACE` for its pipe, one pipe after the other, so the run takes 4 seconds with
        // a `GRACE` of 2 seconds. The bounds are literals, so that a shorter `GRACE` fails the test.
        let mut command = Command::new("sh");
        command.args(["-c", "(sleep 1; echo started; sleep 15) & exit 0"]);
        let began = Instant::now();
        let ran = run_limited(&mut command, Duration::from_secs(60)).unwrap();
        let took = began.elapsed();
        assert!(
            matches!(ran.how, How::Exited(status) if status.success()),
            "{:?}",
            ran.how
        );
        assert_eq!(ran.stdout, b"started\n");
        // Neither pipe reached its end, and the reading says so.
        assert_eq!(
            (ran.stdout_read, ran.stderr_read),
            (Reading::Open, Reading::Open)
        );
        assert!(took >= Duration::from_secs(3), "{took:?}");
        assert!(took < Duration::from_secs(10), "{took:?}");
    }

    /// A pipe that gives each of `steps` in turn and then ends, or fails when `fails` is set.
    struct Scripted {
        steps: Vec<io::Result<&'static [u8]>>,
        fails: bool,
    }

    impl Read for Scripted {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.steps.is_empty() {
                return if self.fails {
                    Err(io::Error::other("planted"))
                } else {
                    Ok(0)
                };
            }
            self.steps.remove(0).map(|bytes| {
                buf[..bytes.len()].copy_from_slice(bytes);
                bytes.len()
            })
        }
    }

    #[test]
    fn a_read_that_fails_is_reported_as_failed_with_what_was_read_before_it() {
        let pipe = Scripted {
            steps: vec![Ok(b"ab"), Ok(b"c")],
            fails: true,
        };
        let (bytes, reading) = read_pipe(pipe).finish();
        assert_eq!(bytes, b"abc");
        assert_eq!(reading, Reading::Failed);
    }

    #[test]
    fn a_read_that_fails_at_once_is_reported_as_failed_with_nothing() {
        let pipe = Scripted {
            steps: Vec::new(),
            fails: true,
        };
        assert_eq!(read_pipe(pipe).finish(), (Vec::new(), Reading::Failed));
    }

    #[test]
    fn an_interrupted_read_is_tried_again_and_the_pipe_ends() {
        let pipe = Scripted {
            steps: vec![
                Ok(b"ab"),
                Err(io::Error::from(io::ErrorKind::Interrupted)),
                Ok(b"c"),
            ],
            fails: false,
        };
        let (bytes, reading) = read_pipe(pipe).finish();
        assert_eq!(bytes, b"abc");
        assert_eq!(reading, Reading::Ended);
    }

    #[test]
    fn a_pipe_that_was_not_taken_is_not_a_pipe_that_was_read_to_its_end() {
        assert_eq!(finished(None), (Vec::new(), Reading::Failed));
    }

    #[test]
    fn only_a_pipe_that_ended_has_all_that_the_process_printed() {
        assert_eq!(Reading::Ended.why_not_all(), None);
        assert_eq!(
            Reading::Failed.why_not_all(),
            Some("a read of the output of a process failed")
        );
        assert_eq!(
            Reading::Open.why_not_all(),
            Some("the output of a process was still open when the time to read it ran out")
        );
    }

    #[test]
    fn a_run_notes_the_first_process_of_which_it_did_not_read_all() {
        let options = options("claude");
        let mut run = Run::new(&options);
        let mut ended = Command::new("sh");
        ended.args(["-c", "echo out"]);
        run.spawn(&mut ended, Duration::from_secs(30)).unwrap();
        assert_eq!(run.unread, None);
        // The subshell holds standard output for 4 seconds and has no standard error, so one pipe is
        // read for the grace and the other reaches its end.
        let mut held = Command::new("sh");
        held.args(["-c", "(sleep 4) 2>/dev/null & exit 0"]);
        let ran = run.spawn(&mut held, Duration::from_secs(30)).unwrap();
        assert_eq!(ran.stdout_read, Reading::Open);
        assert_eq!(ran.stderr_read, Reading::Ended);
        let open = "the output of a process was still open when the time to read it ran out";
        assert_eq!(run.unread, Some(open));
        // A later process that ended does not clear it.
        run.spawn(&mut ended, Duration::from_secs(30)).unwrap();
        assert_eq!(run.unread, Some(open));
    }

    #[test]
    fn a_process_that_did_not_end_well_has_a_reason_for_each_way() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(bad_end(&How::TimeLimit), Some("time limit"));
        assert_eq!(bad_end(&How::Lost), Some("no exit status"));
        assert_eq!(
            bad_end(&How::Exited(ExitStatus::from_raw(1 << 8))),
            Some("exit status other than 0")
        );
        // A process that a signal ended has no code and is not a success either.
        assert_eq!(
            bad_end(&How::Exited(ExitStatus::from_raw(9))),
            Some("exit status other than 0")
        );
        assert_eq!(bad_end(&How::Exited(ExitStatus::from_raw(0))), None);
    }

    #[test]
    fn a_run_notes_a_process_of_which_only_the_standard_error_was_not_read_to_its_end() {
        // The subshell holds standard error for 4 seconds and has no standard output, so the pipe of
        // standard output reaches its end and the other is read for the grace only.
        let options = options("claude");
        let mut run = Run::new(&options);
        let mut held = Command::new("sh");
        held.args(["-c", "(sleep 4) >/dev/null & exit 0"]);
        let ran = run.spawn(&mut held, Duration::from_secs(30)).unwrap();
        assert_eq!(
            (ran.stdout_read, ran.stderr_read),
            (Reading::Ended, Reading::Open)
        );
        assert_eq!(
            run.unread,
            Some("the output of a process was still open when the time to read it ran out")
        );
    }

    #[test]
    fn a_process_that_cannot_be_started_is_an_error_and_has_its_input_closed() {
        let mut command = Command::new("/nonexistent/d6-trials");
        assert_eq!(
            run_limited(&mut command, Duration::from_secs(1))
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        // A read of the standard input ends at once.
        let mut command = Command::new("sh");
        command.args(["-c", "cat; echo ended"]);
        let ran = run_limited(&mut command, Duration::from_secs(30)).unwrap();
        assert_eq!(ran.stdout, b"ended\n");
    }

    #[test]
    fn the_files_of_a_tree_are_read_in_order_with_their_hashes_and_modes() {
        let scratch = Scratch::new().unwrap();
        let tree = scratch.path().join("tree");
        file(&tree.join("b.txt"), "b");
        file(&tree.join("a/z.txt"), "z");
        file(&tree.join("a/y.txt"), "y");
        fs::set_permissions(
            tree.join("b.txt"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let mut files = Vec::new();
        read_tree(&tree, &tree, &mut files).unwrap();
        let paths: Vec<String> = files.iter().map(|f| f.path.display().to_string()).collect();
        assert_eq!(paths, ["a/y.txt", "a/z.txt", "b.txt"]);
        assert_eq!(files[2].sha256, sha256::hex(b"b"));
        assert_eq!(files[2].mode, 0o755);
        assert_eq!(files[0].mode & 0o111, 0);
    }

    #[test]
    fn a_link_in_a_tree_is_refused_and_not_followed() {
        let scratch = Scratch::new().unwrap();
        let tree = scratch.path().join("tree");
        file(&tree.join("a.txt"), "a");
        file(&scratch.path().join("outside.txt"), "o");
        std::os::unix::fs::symlink(scratch.path().join("outside.txt"), tree.join("link")).unwrap();
        let error = read_tree(&tree, &tree, &mut Vec::new()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("link"), "{error}");
    }

    #[test]
    fn a_placed_skill_is_equal_to_the_files_that_were_written() {
        let scratch = Scratch::new().unwrap();
        let wrote = skill_of(&[("SKILL.md", "skill\n"), ("refs/note.txt", "note\n")]);
        prepare_folder(1, scratch.path(), &wrote).unwrap();
        let dir = skill_dir(scratch.path());
        assert_eq!(fs::read(dir.join("SKILL.md")).unwrap(), b"skill\n");
        assert_eq!(fs::read(dir.join("refs/note.txt")).unwrap(), b"note\n");
        assert_eq!(skill_difference(scratch.path(), &wrote), None);
    }

    #[test]
    fn a_copy_that_differs_from_the_file_that_was_written_is_found() {
        let scratch = Scratch::new().unwrap();
        let wrote = skill_of(&[("SKILL.md", "skill\n"), ("refs/note.txt", "note\n")]);
        place_skill(scratch.path(), &wrote).unwrap();
        let dir = skill_dir(scratch.path());
        // Other bytes of the same length.
        fs::write(dir.join("SKILL.md"), "SKILL\n").unwrap();
        assert_eq!(
            skill_difference(scratch.path(), &wrote).unwrap(),
            "SKILL.md has other bytes"
        );
        fs::write(dir.join("SKILL.md"), "skill\n").unwrap();
        assert_eq!(skill_difference(scratch.path(), &wrote), None);
        fs::remove_file(dir.join("refs/note.txt")).unwrap();
        assert_eq!(
            skill_difference(scratch.path(), &wrote).unwrap(),
            "refs/note.txt is missing"
        );
        file(&dir.join("refs/note.txt"), "note\n");
        file(&dir.join("extra.txt"), "x");
        assert_eq!(
            skill_difference(scratch.path(), &wrote).unwrap(),
            "extra.txt is new"
        );
        fs::remove_dir_all(&dir).unwrap();
        assert!(skill_difference(scratch.path(), &wrote)
            .unwrap()
            .starts_with("cannot read the copy"));
    }

    #[test]
    fn a_file_that_was_written_with_other_bytes_than_its_hash_says_is_a_difference() {
        // The copy step cannot be made to fail from outside, so a record whose hash is not the hash
        // of its bytes stands for a copy that does not hold what was read.
        let scratch = Scratch::new().unwrap();
        let mut wrote = skill_of(&[("SKILL.md", "skill\n")]);
        wrote[0].sha256 = sha256::hex(b"another file\n");
        let Err(Stop::Fail(reason)) = prepare_folder(2, scratch.path(), &wrote) else {
            panic!("a copy that is not what was written fails");
        };
        assert_eq!(
            reason,
            "the skill file in trial folder 2 differs from the file the installer wrote: SKILL.md has other bytes"
        );
    }

    #[test]
    fn the_copy_keeps_the_executable_bit_and_does_not_replace_a_file() {
        let scratch = Scratch::new().unwrap();
        let mut wrote = skill_of(&[("run.sh", "#!/bin/sh\n")]);
        wrote[0].mode = 0o755;
        place_skill(scratch.path(), &wrote).unwrap();
        let mode = fs::metadata(skill_dir(scratch.path()).join("run.sh"))
            .unwrap()
            .mode();
        assert_ne!(mode & 0o100, 0, "{mode:o}");
        assert_eq!(
            place_skill(scratch.path(), &wrote).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
    }

    #[test]
    fn a_scratch_directory_is_new_private_and_removed_on_drop() {
        let first = Scratch::new().unwrap();
        let second = Scratch::new().unwrap();
        assert_ne!(first.path(), second.path());
        assert_eq!(fs::metadata(first.path()).unwrap().mode() & 0o777, 0o700);
        file(&first.path().join("a/b"), "x");
        let path = first.path().to_path_buf();
        drop(first);
        assert!(!path.exists());
        assert!(second.path().exists());
    }

    #[test]
    fn the_failed_step_is_the_number_in_the_last_line_of_the_installer() {
        let lines = [
            "D6 install step 1 passes: a".to_owned(),
            "D6 install step 2 fails: b".to_owned(),
        ];
        assert_eq!(failed_step(&lines), Some(2));
        assert_eq!(failed_step(&[]), None);
        assert_eq!(failed_step(&["unmeasured: x".to_owned()]), None);
    }

    #[test]
    fn the_reason_of_a_refusal_is_the_first_refused_line_without_its_first_word() {
        assert_eq!(
            judgement(
                Some(1),
                "refused: missing A2 task ID\nrefused: missing A6 x\n"
            ),
            Ok(Verdict::Refused("missing A2 task ID".to_owned()))
        );
        assert_eq!(
            judgement(
                Some(1),
                "note\nrefused: invalid A1 protocol version: expected the value \"0.1\"\n"
            ),
            Ok(Verdict::Refused(
                "invalid A1 protocol version: expected the value \"0.1\"".to_owned()
            ))
        );
        assert_eq!(judgement(Some(0), "accepted\n"), Ok(Verdict::Accepted));
    }

    #[test]
    fn a_result_of_the_checker_that_is_not_accepted_or_refused_is_no_judgement() {
        for (code, out, why) in [
            (Some(2), "", "it exited 2, which is no judgement"),
            (
                Some(101),
                "refused: x\n",
                "it exited 101, which is no judgement",
            ),
            (Some(127), "", "it exited 127, which is no judgement"),
            (None, "accepted\n", "it was ended by a signal"),
            (None, "refused: x\n", "it was ended by a signal"),
            (Some(0), "", "it exited 0 and did not print accepted"),
            (
                Some(0),
                "accept\n",
                "it exited 0 and did not print accepted",
            ),
            (
                Some(0),
                "refused: x\n",
                "it exited 0 and did not print accepted",
            ),
            (Some(1), "accepted\n", "it exited 1 and printed no refusal"),
            (
                Some(1),
                "accepted\nrefused: x\n",
                "it exited 1 and printed accepted as well as a refusal",
            ),
            (
                Some(1),
                "refused: x\naccepted\n",
                "it exited 1 and printed accepted as well as a refusal",
            ),
            (
                Some(0),
                "accepted\nrefused: x\n",
                "it exited 0 and printed more than accepted",
            ),
            (
                Some(0),
                "note\naccepted\n",
                "it exited 0 and printed more than accepted",
            ),
            (Some(1), "refused: \n", "it exited 1 and printed no refusal"),
            (Some(1), "", "it exited 1 and printed no refusal"),
        ] {
            assert_eq!(
                judgement(code, out),
                Err(why.to_owned()),
                "{code:?} {out:?}"
            );
        }
    }

    #[test]
    fn a_trial_that_did_not_complete_names_the_arm_the_number_and_the_reason() {
        let Stop::Unmeasured(reason) = did_not_complete(Arm::With, 2, "time limit") else {
            panic!("a trial that did not complete is unmeasured");
        };
        assert_eq!(
            reason,
            "trial with the skill 2 of 3 did not complete: time limit"
        );
        let Stop::Unmeasured(reason) = did_not_complete(Arm::Without, 3, "could not start") else {
            panic!("a trial that did not complete is unmeasured");
        };
        assert_eq!(
            reason,
            "trial without the skill 3 of 3 did not complete: could not start"
        );
    }

    fn options(claude: &str) -> Options {
        Options {
            claude: OsString::from(claude),
            checker: None,
            time_limit: Duration::from_secs(30),
            checker_limit: Duration::from_secs(30),
            login_limit: Duration::from_secs(30),
        }
    }

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        file(&path, &format!("#!/bin/sh\n{body}\n"));
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        path
    }

    /// A folder with a task of `text`, and a checker that runs `body`.
    fn judged(text: Option<&str>, body: &str) -> (Result<Verdict, Stop>, Scratch) {
        let scratch = Scratch::new().unwrap();
        let folder = scratch.path().join("folder");
        fs::create_dir(&folder).unwrap();
        if let Some(text) = text {
            file(&folder.join("task.json"), text);
        }
        let checker = script(scratch.path(), "checker", body);
        let options = options("claude");
        let mut run = Run::new(&options);
        let verdict = run.judge(Arm::Without, 2, &folder, &checker);
        (verdict, scratch)
    }

    #[test]
    fn a_task_is_accepted_when_the_checker_prints_accepted_and_exits_0() {
        let (verdict, _scratch) = judged(Some("{}"), "echo accepted");
        assert_eq!(verdict.unwrap(), Verdict::Accepted);
    }

    #[test]
    fn a_task_is_refused_with_the_first_refused_line_of_the_checker() {
        let (verdict, _scratch) = judged(
            Some("{}"),
            "echo 'refused: missing A2 task ID'; echo 'refused: missing A6 x'; exit 1",
        );
        assert_eq!(
            verdict.unwrap(),
            Verdict::Refused("missing A2 task ID".to_owned())
        );
    }

    #[test]
    fn a_checker_that_gives_no_judgement_leaves_the_task_unmeasured_and_names_the_arm_and_the_trial(
    ) {
        for (body, why) in [
            (
                "echo accepted; exit 1",
                "it exited 1 and printed no refusal",
            ),
            (
                "echo accept; exit 0",
                "it exited 0 and did not print accepted",
            ),
            (
                "echo error >&2; exit 2",
                "it exited 2, which is no judgement",
            ),
            ("exit 0", "it exited 0 and did not print accepted"),
            (
                "echo note; echo accepted; exit 0",
                "it exited 0 and printed more than accepted",
            ),
            (
                "echo accepted >&2; exit 0",
                "it exited 0 and did not print accepted",
            ),
            (
                "echo 'refused: x' >&2; exit 1",
                "it exited 1 and printed no refusal",
            ),
            (
                "echo accepted; echo 'refused: x'; exit 1",
                "it exited 1 and printed accepted as well as a refusal",
            ),
            ("exit 101", "it exited 101, which is no judgement"),
            ("kill -9 $$", "it was ended by a signal"),
        ] {
            let (verdict, _scratch) = judged(Some("{}"), body);
            let Err(Stop::Unmeasured(reason)) = verdict else {
                panic!("{body}: {verdict:?}");
            };
            assert_eq!(
                reason,
                format!("the checker gave no verdict on the task of trial without the skill 2 of 3: {why}"),
                "{body}"
            );
        }
    }

    #[test]
    fn a_checker_that_does_not_end_within_its_time_limit_leaves_the_task_unmeasured() {
        let scratch = Scratch::new().unwrap();
        let folder = scratch.path().join("folder");
        fs::create_dir(&folder).unwrap();
        file(&folder.join("task.json"), "{}");
        let checker = script(scratch.path(), "checker", "exec sleep 30");
        let mut options = options("claude");
        options.checker_limit = Duration::from_millis(500);
        let mut run = Run::new(&options);
        let started = Instant::now();
        let Err(Stop::Unmeasured(reason)) = run.judge(Arm::With, 3, &folder, &checker) else {
            panic!("a checker that does not end is unmeasured");
        };
        assert_eq!(reason, "cannot run the checker: it did not end");
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn a_login_that_does_not_end_within_its_time_limit_is_unmeasured_and_starts_no_agent() {
        let scratch = Scratch::new().unwrap();
        let log = scratch.path().join("log");
        let claude = script(
            scratch.path(),
            "claude",
            &format!("echo \"$@\" >>'{}'; exec sleep 30", log.display()),
        );
        let mut options = options(claude.to_str().unwrap());
        options.login_limit = Duration::from_secs(1);
        let mut run = Run::new(&options);
        let started = Instant::now();
        let Err(Stop::Unmeasured(reason)) = run.login() else {
            panic!("a login that does not end is unmeasured");
        };
        assert_eq!(reason, "cannot run claude: auth status did not end");
        assert!(started.elapsed() < Duration::from_secs(20));
        // The limit can end the stand-in before its first line, so the log can be empty.
        let calls = fs::read_to_string(&log).unwrap_or_default();
        assert!(calls.lines().all(|call| call == "auth status"), "{calls:?}");
    }

    #[test]
    fn the_login_and_the_checker_each_have_a_minute_and_no_argument_changes_it() {
        let (_, options) = arguments(Vec::new()).unwrap();
        assert_eq!(options.login_limit, Duration::from_secs(60));
        assert_eq!(options.checker_limit, Duration::from_secs(60));
    }

    #[test]
    fn the_checker_is_started_in_the_folder_on_task_json_as_a_task_of_exchange_a() {
        let (verdict, scratch) = judged(
            Some("{}"),
            "echo \"$@\" >args.txt; pwd -P >cwd.txt; echo accepted",
        );
        assert_eq!(verdict.unwrap(), Verdict::Accepted);
        let folder = scratch.path().join("folder");
        assert_eq!(
            fs::read_to_string(folder.join("args.txt")).unwrap(),
            "--exchange a task.json\n"
        );
        assert_eq!(
            fs::read_to_string(folder.join("cwd.txt"))
                .unwrap()
                .trim_end(),
            folder.canonicalize().unwrap().to_str().unwrap()
        );
    }

    #[test]
    fn a_trial_that_left_no_task_or_no_file_has_no_task_and_the_checker_is_not_asked() {
        let (verdict, _scratch) = judged(None, "echo accepted");
        assert_eq!(
            verdict.unwrap(),
            Verdict::NoTask("no task.json was written".to_owned())
        );
        // A link is not followed: it could lead to a file that the agent may not write.
        let scratch = Scratch::new().unwrap();
        let folder = scratch.path().join("folder");
        file(&scratch.path().join("elsewhere"), "sk-ant-secret");
        fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(scratch.path().join("elsewhere"), folder.join("task.json"))
            .unwrap();
        let checker = script(scratch.path(), "checker", "echo accepted");
        let options = options("claude");
        let mut run = Run::new(&options);
        assert_eq!(
            run.judge(Arm::With, 1, &folder, &checker).unwrap(),
            Verdict::NoTask("task.json is not a regular file".to_owned())
        );
        assert_eq!(run.tokens, 0);
    }

    #[test]
    fn the_prefixes_of_a_token_in_any_regular_file_below_a_folder_are_counted() {
        let scratch = Scratch::new().unwrap();
        let folder = scratch.path().join("folder");
        fs::create_dir(&folder).unwrap();
        assert_eq!(count_tokens_in_tree(&folder).unwrap(), 0);
        file(&folder.join("task.json"), "sk-ant-a sk-ant-b");
        assert_eq!(count_tokens_in_tree(&folder).unwrap(), 2);
        file(&folder.join("notes.md"), "a sk-ant-c");
        file(&folder.join("one/two/deep.txt"), "sk-ant-d");
        file(&folder.join(".claude/skills/aealp/SKILL.md"), "clean");
        assert_eq!(count_tokens_in_tree(&folder).unwrap(), 4);
        // A link is not followed: it could lead out of the folder.
        file(&scratch.path().join("elsewhere"), "sk-ant-secret");
        std::os::unix::fs::symlink(scratch.path().join("elsewhere"), folder.join("link")).unwrap();
        std::os::unix::fs::symlink(scratch.path(), folder.join("up")).unwrap();
        assert_eq!(count_tokens_in_tree(&folder).unwrap(), 4);
        assert!(count_tokens_in_tree(&folder.join("missing")).is_err());
    }

    #[test]
    fn a_file_below_a_folder_that_cannot_be_read_is_an_error() {
        let scratch = Scratch::new().unwrap();
        let path = scratch.path().join("closed.txt");
        file(&path, "sk-ant-a");
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
        // A process that may read any file reads this one.
        if fs::read(&path).is_ok() {
            return;
        }
        assert!(count_tokens_in_tree(scratch.path()).is_err());
    }

    #[test]
    fn a_checker_that_cannot_be_started_is_unmeasured() {
        let scratch = Scratch::new().unwrap();
        let folder = scratch.path().join("folder");
        file(&folder.join("task.json"), "{}");
        let options = options("claude");
        let mut run = Run::new(&options);
        let Err(Stop::Unmeasured(reason)) =
            run.judge(Arm::With, 1, &folder, &scratch.path().join("none"))
        else {
            panic!("a checker that cannot be started is unmeasured");
        };
        assert!(reason.starts_with("cannot run the checker: "), "{reason}");
    }

    #[test]
    fn a_trial_that_cannot_be_started_did_not_complete() {
        let scratch = Scratch::new().unwrap();
        let tools = Tools {
            bin: scratch.path().join("bin"),
            checker: scratch.path().join("bin/aealp-check"),
            _scratch: Scratch::new().unwrap(),
        };
        let options = options("/nonexistent/d6-trials-claude");
        let mut run = Run::new(&options);
        for (arm, word) in [(Arm::With, "with"), (Arm::Without, "without")] {
            let Err(Stop::Unmeasured(reason)) =
                run.trial(arm, 2, "prompt", scratch.path(), &tools, &[])
            else {
                panic!("a trial that cannot be started is unmeasured");
            };
            assert_eq!(
                reason,
                format!("trial {word} the skill 2 of 3 did not complete: could not start")
            );
        }
        assert!(run.lines.is_empty());
    }
}
