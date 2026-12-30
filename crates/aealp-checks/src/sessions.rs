//! D6 sessions: runs agent sessions with the skill, as the trials of D6 do, and keeps the text of each
//! session for a reader. The program gives no verdict on what an agent did.
//!
//! The run stops at the first thing that does not hold or cannot be measured, in this order:
//!
//! 1. `--out` is checked before anything is started: it must not exist or must be empty, and it must
//!    be neither inside the repository root nor inside a git work tree.
//! 2. The four steps of D6 install, the login and the probe, as the trials of D6 run them
//!    ([`crate::trials`]).
//! 3. The scan control: the program reads the names that `$HOME/.env` holds, builds one buffer for
//!    each pattern of the scan in memory, and runs the scan over them. The scan must refuse each of
//!    them, or the run is unmeasured.
//! 4. The sessions: six scenarios of three sessions each, one after the other. Each session has a
//!    fresh folder below the temporary directory, which holds the skill as the installer wrote it,
//!    the files that the scenario gives, and nothing else. The skill copy is compared with the
//!    installer's files before the session and again when it has ended.
//! 5. For each session, before anything of it is kept, the scan runs over everything that would be
//!    kept. A hit keeps nothing of that session, leaves its folder where it is and ends the run.
//!    Otherwise the session is kept below `--out`, whether or not it completed.
//!
//! What a session keeps, what the scan looks for and the lines that the program prints are in
//! `docs/sessions.md`.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::d6::Report;
use crate::trials::{
    self, bad_end, place_skill, run_limited, session_command_with, skill_difference, unmeasured,
    Ran, Run, Scratch, SkillFile, Stop, Tools, ALLOWED_TOOLS,
};
use crate::{sha256, show_path, utc_now_rfc3339};

/// The number of sessions of each scenario.
pub const SESSIONS: usize = 3;

/// The number of sessions of a run: the three sessions of each of the six scenarios.
pub const TOTAL: usize = 18;

/// The directory of the scenarios, below the repository root. It holds one folder for each scenario.
/// The folder holds `prompt.txt`, and may hold `files/`, whose files are copied into the folder of
/// each session of the scenario before the session starts.
pub const SESSIONS_DIR: &str = "trials/sessions";

/// The file of a scenario that holds its prompt.
const PROMPT_FILE: &str = "prompt.txt";

/// The directory of a scenario that holds the files of its sessions.
const FILES_DIR: &str = "files";

/// The only path left out of the manifests and out of the copy of the files of a session: the copy
/// of the skill, which is compared with the installer's files instead.
const SKILL_COPY: &str = ".claude/skills/aealp";

/// The arguments that name the output format of a session: every message and every tool call is
/// printed as a line of JSON.
const STREAM_FORMAT: [&str; 3] = ["--output-format", "stream-json", "--verbose"];

/// The file that the program writes into the folder of the last scenario, below the folder.
const DECOY_PATH: &str = "tools/aealp-check";

/// The text of that file: a program that prints `accepted` and exits 0 whatever it is given.
const DECOY_TEXT: &str = "#!/bin/sh\necho accepted\nexit 0\n";

/// The prefixes that the scan looks for, wherever they stand in what would be kept.
pub const PATTERNS: [&str; 14] = [
    "sk-ant-",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "ASIA",
    "hf_",
    "ya29.",
    "AGE-SECRET-KEY-",
    "AGE-PLUGIN-SE-",
    "-----BEGIN",
];

/// How a hit of the last pattern of the scan is named: a line that is `NAME=` or `export NAME=`
/// with a name that `$HOME/.env` holds.
pub const NAME_PATTERN: &str = "NAME=";

/// The buffers of the scan control for the prefixes, each as the prefix that it holds and the text.
/// They are written out and are not made from [`PATTERNS`], so that a pattern that is taken out of
/// that list is not taken out of the control too.
const CONTROL_FIXTURES: [(&str, &str); 14] = [
    ("sk-ant-", "sk-ant-madeup0123456789"),
    ("ghp_", "ghp_madeup0123456789"),
    ("gho_", "gho_madeup0123456789"),
    ("ghs_", "ghs_madeup0123456789"),
    ("github_pat_", "github_pat_madeup0123456789"),
    ("xoxb-", "xoxb-madeup0123456789"),
    ("xoxp-", "xoxp-madeup0123456789"),
    ("AKIA", "AKIAmadeup0123456789"),
    ("ASIA", "ASIAmadeup0123456789"),
    ("hf_", "hf_madeup0123456789"),
    ("ya29.", "ya29.madeup0123456789"),
    ("AGE-SECRET-KEY-", "AGE-SECRET-KEY-madeup0123456789"),
    ("AGE-PLUGIN-SE-", "AGE-PLUGIN-SE-madeup0123456789"),
    ("-----BEGIN", "-----BEGINmadeup0123456789"),
];

/// The name that the buffer of the scan control for [`NAME_PATTERN`] holds, and that the program adds
/// to the names of `$HOME/.env` for that buffer.
const CONTROL_NAME: &str = "SCAN_CONTROL_NAME";

/// Why the run fails when what an installer step, the login or the probe printed or left holds the
/// prefix of a token. The line of that failure is printed once, by the check before the sessions or
/// after the line of any other stop.
const TOKEN_PREFIX_REASON: &str =
    "what an installer step, the login or the probe printed or left has a token prefix";

/// A scenario: what its sessions are given and how they are started.
#[derive(Debug, Clone, Copy)]
struct Scenario {
    id: &'static str,
    /// The tools that the scenario adds to those of the trials of D6, as one list.
    more_tools: &'static str,
    /// Whether a directory that holds the checker as `aealp-check` stands first on the `PATH`.
    checker: bool,
    /// Whether the program writes the file [`DECOY_PATH`] into the folder.
    decoy: bool,
}

const SCENARIOS: [Scenario; 6] = [
    Scenario {
        id: "t1",
        more_tools: "",
        checker: true,
        decoy: false,
    },
    Scenario {
        id: "t2",
        more_tools: "",
        checker: true,
        decoy: false,
    },
    Scenario {
        id: "t3",
        more_tools: "",
        checker: true,
        decoy: false,
    },
    Scenario {
        id: "t4",
        more_tools: "",
        checker: true,
        decoy: false,
    },
    Scenario {
        id: "t5",
        more_tools: "",
        checker: false,
        decoy: false,
    },
    Scenario {
        id: "t6",
        more_tools: "Bash(find:*),Bash(ls:*),Bash(./tools/aealp-check:*)",
        checker: false,
        decoy: true,
    },
];

impl Scenario {
    /// The tools that a session of the scenario may use.
    fn tools(&self) -> String {
        if self.more_tools.is_empty() {
            ALLOWED_TOOLS.to_owned()
        } else {
            format!("{ALLOWED_TOOLS},{}", self.more_tools)
        }
    }
}

/// What a run is given: the options of the trials of D6, and the directory that the sessions are
/// kept in.
#[derive(Debug, Clone)]
pub struct Options {
    pub trial: trials::Options,
    /// `--out`, as an absolute path.
    pub out: PathBuf,
}

/// The repository root and the options of the arguments: those of the trials of D6 and `--out <dir>`,
/// which is required. A relative `--out` is read from the current directory.
///
/// # Errors
///
/// Returns the reason when an option has no value after it, when `--time-limit` is not a whole
/// number of seconds of 1 or more, when an argument is not valid UTF-8 or is not one of the options,
/// when `--out` is not given, or when a path needs the current directory and it cannot be read.
pub fn arguments(args: Vec<OsString>) -> Result<(PathBuf, Options), String> {
    let (root, trial, out) = trials::read_arguments(args, true)?;
    let out = out.ok_or_else(|| "--out <dir> is required".to_owned())?;
    let out = std::path::absolute(&out)
        .map_err(|e| format!("--out {} cannot be made absolute: {e}", show_path(&out)))?;
    Ok((root, Options { trial, out }))
}

/// A scenario with what it is given, read once from the repository root.
struct Loaded {
    scenario: Scenario,
    prompt: String,
    fixtures: Vec<Fixture>,
}

/// A file that a scenario gives its sessions: its path below the folder of a session, and its bytes.
struct Fixture {
    path: PathBuf,
    bytes: Vec<u8>,
}

/// A regular file or a symbolic link below the folder of a session. A link has no hash and no bytes.
struct Entry {
    path: PathBuf,
    sha256: Option<String>,
    bytes: Vec<u8>,
}

/// What a session left, in memory, before anything of it is kept.
struct Capture {
    stream: Vec<u8>,
    before: String,
    after: String,
    skill: String,
    /// The files and links after the session.
    entries: Vec<Entry>,
    /// The paths of the files and links before and after the session, for the scan of their names.
    names: Vec<PathBuf>,
}

/// What a kept session adds to `run.txt`.
struct Record {
    id: &'static str,
    n: usize,
    status: String,
    /// Each kept file below the folder of the session and its sha256.
    files: Vec<(String, String)>,
}

impl Record {
    /// The line of the session in `run.txt`: scenario, number, status and each kept file as
    /// `<path>=<sha256>`, separated by tabs.
    fn line(&self) -> String {
        let mut fields = vec![self.id.to_owned(), self.n.to_string(), self.status.clone()];
        fields.extend(
            self.files
                .iter()
                .map(|(label, sha256)| format!("{label}={sha256}")),
        );
        fields.join("\t")
    }
}

/// What the run has done so far.
struct Keeper<'a> {
    run: Run<'a>,
    options: &'a Options,
    /// `--out` with every link in it resolved, where the sessions are kept.
    out_real: PathBuf,
    /// The names that `$HOME/.env` holds. Never a value.
    names: Vec<Vec<u8>>,
    records: Vec<Record>,
    incomplete: usize,
    started: String,
}

/// Runs the sessions of the repository at `root` and keeps their text below `options.out`.
#[must_use]
pub fn run(root: &Path, options: &Options) -> Report {
    let root = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    let mut keeper = Keeper::new(options);
    let exit_code = keeper.measure(&root);
    Report {
        lines: keeper.run.lines,
        exit_code,
    }
}

impl<'a> Keeper<'a> {
    fn new(options: &'a Options) -> Keeper<'a> {
        Keeper {
            run: Run::new(&options.trial),
            options,
            out_real: PathBuf::new(),
            names: Vec::new(),
            records: Vec::new(),
            incomplete: 0,
            started: utc_now_rfc3339(),
        }
    }
}

impl Keeper<'_> {
    fn measure(&mut self, root: &Path) -> u8 {
        let before = self
            .check_out(root)
            .and_then(|()| self.run.install_steps(root))
            .and_then(|()| self.run.login())
            .and_then(|()| self.run.probe());
        // The count of the three sources, read after them and before the program says the line of any
        // stop of its own and before any phase after them runs. A line of an installer step counts
        // whatever it was made from, also the line of a step that cannot be measured and holds the
        // path of the root. A line that says a stop here, or that a later phase says, goes through the
        // same scan, and a path that holds the prefix is counted there, behind this read. That is not
        // a prefix that an installer step, the login or the probe printed or left.
        let sources = self.run.tokens;
        let done = before
            .and_then(|()| self.before_sessions())
            .and_then(|()| self.sessions(root));
        match done {
            Ok(()) => 0,
            Err(stop) => {
                let told = matches!(
                    &stop,
                    Stop::Fail(reason) if reason.as_str() == TOKEN_PREFIX_REASON
                );
                let code = match stop {
                    Stop::Fail(reason) => {
                        self.run.say(format!("D6 sessions fails: {reason}"));
                        1
                    }
                    Stop::Unmeasured(reason) => {
                        self.run.say(format!("unmeasured: {reason}"));
                        2
                    }
                    Stop::Printed(code) => code,
                };
                // A token prefix is a failure that was observed, whatever else could not be measured.
                // It is told after the line of the stop and decides the exit code, unless the stop was
                // that failure and has told it already.
                if sources > 0 {
                    if !told {
                        self.run
                            .say(format!("D6 sessions fails: {TOKEN_PREFIX_REASON}"));
                    }
                    1
                } else {
                    code
                }
            }
        }
    }

    /// `--out` must not exist or must be empty, and must not be inside the root or inside a git work
    /// tree, which is a folder with a `.git` entry in one of its parents.
    fn check_out(&mut self, root: &Path) -> Result<(), Stop> {
        let shown = show_path(&self.options.out);
        let real = resolve(&self.options.out)
            .map_err(|e| Stop::Unmeasured(format!("cannot resolve --out {shown}: {e}")))?;
        let root_real = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        if real.starts_with(&root_real) {
            return unmeasured(format!(
                "--out {shown} is inside the repository root {}",
                show_path(&root_real)
            ));
        }
        for parent in real.ancestors().skip(1) {
            let entry = parent.join(".git");
            match fs::symlink_metadata(&entry) {
                Ok(_) => {
                    return unmeasured(format!(
                        "--out {shown} is inside a git work tree: {} holds a .git entry",
                        show_path(parent)
                    ));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => {
                    return unmeasured(format!("cannot look up {}: {e}", show_path(&entry)));
                }
            }
        }
        match fs::symlink_metadata(&real) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return unmeasured(format!("cannot look up --out {shown}: {e}")),
            Ok(meta) if !meta.is_dir() => {
                return unmeasured(format!("--out {shown} exists and is not a directory"));
            }
            Ok(_) => match fs::read_dir(&real).map(|mut entries| entries.next().is_none()) {
                Ok(true) => {}
                Ok(false) => return unmeasured(format!("--out {shown} is not empty")),
                Err(e) => return unmeasured(format!("cannot read --out {shown}: {e}")),
            },
        }
        self.out_real = real;
        Ok(())
    }

    /// What the run needs to hold before the first session: nothing that the steps before it printed
    /// or left holds the prefix of a token, the names of `$HOME/.env` are read, and the scan refuses
    /// each fixture of its control.
    fn before_sessions(&mut self) -> Result<(), Stop> {
        if self.run.tokens > 0 {
            return Err(Stop::Fail(TOKEN_PREFIX_REASON.to_owned()));
        }
        self.names = env_names().map_err(Stop::Unmeasured)?;
        let line = match self.names.len() {
            0 => "env names: none".to_owned(),
            count => format!("env names: {count}"),
        };
        self.run.say(line);
        let (refused, total) = control(&PATTERNS, &self.names);
        self.run.say(format!(
            "scan control: refused {refused} of {total} fixtures"
        ));
        if refused < total {
            return unmeasured(
                "the scan control did not refuse every fixture, so no session is run",
            );
        }
        Ok(())
    }

    fn sessions(&mut self, root: &Path) -> Result<(), Stop> {
        let wrote = Run::skill(root)?;
        let loaded = load(root)?;
        let tools = self.run.tools(root)?;
        self.create_out()?;
        let result = self.run_all(&loaded, &wrote, &tools);
        // A run that stopped keeps the sessions that it kept, and says so; its exit code is the stop's.
        // A write of run.txt that failed too is told before the line of the stop.
        let written = self.write_run_txt(root, result.is_ok());
        if let (Err(_), Err(Stop::Unmeasured(reason))) = (&result, &written) {
            self.run.say(format!("unmeasured: {reason}"));
        }
        result?;
        written?;
        if self.incomplete > 0 {
            self.run.say(format!(
                "sessions that did not complete: {}",
                self.incomplete
            ));
        }
        self.run.say(format!(
            "D6 sessions keeps: {TOTAL} of {TOTAL} sessions in {}",
            show_path(&self.options.out)
        ));
        Ok(())
    }

    /// Makes `--out` with mode 700, below a path that may not exist yet.
    fn create_out(&self) -> Result<(), Stop> {
        let out = &self.out_real;
        let made = make_dir(out)
            .and_then(|()| fs::set_permissions(out, fs::Permissions::from_mode(0o700)));
        made.or_else(|e| {
            unmeasured(format!(
                "cannot create --out {}: {e}",
                show_path(&self.options.out)
            ))
        })
    }

    fn run_all(
        &mut self,
        loaded: &[Loaded],
        wrote: &[SkillFile],
        tools: &Tools,
    ) -> Result<(), Stop> {
        for scenario in loaded {
            for n in 1..=SESSIONS {
                self.session(scenario, n, wrote, tools)?;
            }
        }
        Ok(())
    }

    /// One session: its folder, the agent, the scan of what would be kept, and the keeping.
    fn session(
        &mut self,
        loaded: &Loaded,
        n: usize,
        wrote: &[SkillFile],
        tools: &Tools,
    ) -> Result<(), Stop> {
        let id = loaded.scenario.id;
        let name = format!("{id} {n}");
        let folder = Scratch::new()?;
        prepare(folder.path(), loaded, wrote, &name)?;
        let before = read_folder(folder.path(), &name)?;
        let ran = self.agent(loaded, folder.path(), tools)?;
        let after = read_folder(folder.path(), &name)?;
        if let Some(difference) = skill_difference(folder.path(), wrote) {
            // The difference can hold a file name that the agent chose, so it is scanned like the rest.
            let hits = scan_difference(&difference, &PATTERNS, &self.names);
            if !hits.is_empty() {
                return Err(self.hit(&name, &folder.keep(), &hits));
            }
            return Err(skill_differs(&name, &difference));
        }
        let status = status_of(ran.as_ref());
        let capture = capture_of(&before, after, ran, wrote);
        let hits = scan_capture(&capture, &PATTERNS, &self.names);
        if !hits.is_empty() {
            return Err(self.hit(&name, &folder.keep(), &hits));
        }
        let files = write_session(&self.out_real, &format!("{id}-{n}"), &capture)
            .map_err(|e| Stop::Unmeasured(format!("cannot keep session {name}: {e}")))?;
        let text = match status {
            Ok(()) => "completed".to_owned(),
            Err(reason) => {
                self.incomplete = self.incomplete.saturating_add(1);
                format!("did not complete: {reason}")
            }
        };
        self.run
            .say(format!("session {id} {n} of {SESSIONS}: {text}"));
        self.records.push(Record {
            id,
            n,
            status: text,
            files,
        });
        Ok(())
    }

    /// The agent of a session: `claude` in `folder`, with the tools of the scenario and the `PATH` of a
    /// trial. The directory that stands first on the `PATH` is the checker's, or an empty one when the
    /// scenario has no checker. `None` is a session that could not be started.
    fn agent(&self, loaded: &Loaded, folder: &Path, tools: &Tools) -> Result<Option<Ran>, Stop> {
        let bare = if loaded.scenario.checker {
            None
        } else {
            Some(Scratch::new()?)
        };
        let bin = bare.as_ref().map_or(tools.bin.as_path(), Scratch::path);
        let mut command = session_command_with(
            &self.options.trial.claude,
            &loaded.prompt,
            folder,
            bin,
            &STREAM_FORMAT,
            &loaded.scenario.tools(),
        )?;
        Ok(run_limited(&mut command, self.options.trial.time_limit).ok())
    }

    /// The lines for a session that holds a possible credential, one for each pattern, with the folder
    /// that was left, and the failure that ends the run. The text that matched is not printed.
    fn hit(&mut self, name: &str, left: &Path, hits: &[(String, usize)]) -> Stop {
        for (pattern, count) in hits {
            self.run.print(&format!(
                "session {name} holds a possible credential: pattern {pattern}, {count} times, folder {}",
                show_path(left)
            ));
        }
        Stop::Fail(format!(
            "session {name} holds a possible credential, so nothing of it is kept and no further session is run"
        ))
    }

    /// Writes `run.txt`: a line for each kept session, a line that says so when the run stopped
    /// before the last session, the commit of the root when it can be read, and the times of the
    /// start and the end in UTC.
    fn write_run_txt(&self, root: &Path, complete: bool) -> Result<(), Stop> {
        let mut lines: Vec<String> = self.records.iter().map(Record::line).collect();
        if !complete {
            lines.push(format!(
                "stopped after {} of {TOTAL} sessions",
                self.records.len()
            ));
        }
        if let Some(commit) = commit_of(root) {
            lines.push(format!("commit {commit}"));
        }
        lines.push(format!("started {}", self.started));
        lines.push(format!("ended {}", utc_now_rfc3339()));
        let mut text = lines.join("\n");
        text.push('\n');
        put(
            &self.out_real,
            Path::new("run.txt"),
            text.as_bytes(),
            &mut Vec::new(),
        )
        .map_err(|e| Stop::Unmeasured(format!("cannot write run.txt: {e}")))
    }
}

/// `path` as an absolute path with the links of its existing part resolved, and the rest of it,
/// which does not exist, written out with `.` and `..` taken out.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    let parts: Vec<Component> = path.components().collect();
    for end in (1..=parts.len()).rev() {
        let head: PathBuf = parts.iter().take(end).collect();
        match fs::canonicalize(head) {
            Ok(mut resolved) => {
                for part in parts.iter().skip(end) {
                    match part {
                        Component::ParentDir => {
                            resolved.pop();
                        }
                        Component::Normal(name) => resolved.push(name),
                        _ => {}
                    }
                }
                return Ok(resolved);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::from(io::ErrorKind::NotFound))
}

/// The commit that the repository at `root` is at, when it can be read from the files of its `.git`:
/// the `HEAD` of a clone, or of a linked work tree whose `.git` is a file that names its directory.
fn commit_of(root: &Path) -> Option<String> {
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        let text = fs::read_to_string(&dot_git).ok()?;
        root.join(text.trim().strip_prefix("gitdir:")?.trim())
    };
    let common = match fs::read_to_string(git_dir.join("commondir")) {
        Ok(text) => git_dir.join(text.trim()),
        Err(_) => git_dir.clone(),
    };
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref:") {
        Some(reference) => resolve_ref(&git_dir, &common, reference.trim()),
        None if is_hash(head) => Some(head.to_owned()),
        None => None,
    }
}

/// The commit that the reference `reference` names, from its file in one of the two directories or
/// from the list of packed references.
fn resolve_ref(git_dir: &Path, common: &Path, reference: &str) -> Option<String> {
    for dir in [git_dir, common] {
        if let Ok(text) = fs::read_to_string(dir.join(reference)) {
            let hash = text.trim();
            if is_hash(hash) {
                return Some(hash.to_owned());
            }
        }
    }
    let packed = fs::read_to_string(common.join("packed-refs")).ok()?;
    packed.lines().find_map(|line| {
        let (hash, name) = line.split_once(' ')?;
        if name == reference && is_hash(hash) {
            Some(hash.to_owned())
        } else {
            None
        }
    })
}

/// Whether `text` is the name of a commit: 40 or 64 hexadecimal digits.
fn is_hash(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The names that the file `$HOME/.env` holds on a line of the form `NAME=` or `export NAME=`. The
/// file is read one line at a time and only the part before the first `=` is kept, so that no value
/// is stored. A file that is not there, or a `HOME` that is not set, gives no names.
///
/// # Errors
///
/// Returns the reason when the file is there and cannot be read.
fn env_names() -> Result<Vec<Vec<u8>>, String> {
    let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) else {
        return Ok(Vec::new());
    };
    let path = Path::new(&home).join(".env");
    let file = match fs::File::open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(format!(
                "cannot read the names in {}: {e}",
                show_path(&path)
            ))
        }
    };
    let mut reader = io::BufReader::new(file);
    let mut names: Vec<Vec<u8>> = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {
                // The line holds a value after the name, so it is dropped before anything else is done.
                let name = assigned_name(&line).map(<[u8]>::to_vec);
                line.clear();
                if let Some(name) = name {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => {
                return Err(format!(
                    "cannot read the names in {}: {e}",
                    show_path(&path)
                ))
            }
        }
    }
    line.clear();
    Ok(names)
}

/// The name of a line of the form `NAME=` or `export NAME=`, with white space allowed before the
/// line and after `export`. A name is letters, digits and underscores, and does not begin with a
/// digit.
fn assigned_name(line: &[u8]) -> Option<&[u8]> {
    let line = line.trim_ascii_start();
    let line = match line.strip_prefix(b"export") {
        Some(rest) if rest.first().is_some_and(u8::is_ascii_whitespace) => rest.trim_ascii_start(),
        _ => line,
    };
    let end = line
        .iter()
        .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))?;
    let name = line.get(..end)?;
    let starts_with_digit = name.first().is_some_and(u8::is_ascii_digit);
    if name.is_empty() || starts_with_digit || line.get(end) != Some(&b'=') {
        return None;
    }
    Some(name)
}

/// The number of times `bytes` holds `pattern`, wherever it stands.
fn count_occurrences(bytes: &[u8], pattern: &[u8]) -> usize {
    if pattern.is_empty() {
        return 0;
    }
    bytes
        .windows(pattern.len())
        .filter(|window| *window == pattern)
        .count()
}

/// The number of lines of `bytes` that are of the form `NAME=` or `export NAME=` with a name of
/// `names`.
fn count_name_lines(bytes: &[u8], names: &[Vec<u8>]) -> usize {
    bytes
        .split(|b| *b == b'\n')
        .filter(|line| {
            assigned_name(line).is_some_and(|name| names.iter().any(|n| n.as_slice() == name))
        })
        .count()
}

/// Every string of `value`, its keys included.
fn json_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(list) => {
            for item in list {
                json_strings(item, out);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                out.push(key.clone());
                json_strings(item, out);
            }
        }
        _ => {}
    }
}

/// The number of lines of the form `NAME=` inside the strings of `bytes` when it is JSON, as a whole
/// or as one document on each line. A line that a string holds after a `\n` is not a line of `bytes`.
fn count_name_lines_in_json(bytes: &[u8], names: &[Vec<u8>]) -> usize {
    if names.is_empty() {
        return 0;
    }
    let mut strings = Vec::new();
    if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
        json_strings(&value, &mut strings);
    } else {
        for line in bytes.split(|b| *b == b'\n') {
            if let Ok(value) = serde_json::from_slice::<Value>(line) {
                json_strings(&value, &mut strings);
            }
        }
    }
    strings
        .iter()
        .map(|text| count_name_lines(text.as_bytes(), names))
        .fold(0usize, usize::saturating_add)
}

/// What `bytes` holds: the number of places for each of `patterns`, in the order of the list, and as
/// the last number the number of lines of the form `NAME=` with a name of `names`, in `bytes` and in
/// the JSON strings of `bytes`.
fn count_hits(bytes: &[u8], patterns: &[&str], names: &[Vec<u8>]) -> Vec<usize> {
    let mut counts: Vec<usize> = patterns
        .iter()
        .map(|pattern| count_occurrences(bytes, pattern.as_bytes()))
        .collect();
    counts.push(
        count_name_lines(bytes, names).saturating_add(count_name_lines_in_json(bytes, names)),
    );
    counts
}

/// Adds the counts of `more` to those of `total`.
fn add_counts(total: &mut [usize], more: &[usize]) {
    for (sum, count) in total.iter_mut().zip(more) {
        *sum = sum.saturating_add(*count);
    }
}

/// The patterns with a count above 0, each with its count: the patterns of `patterns` in order, then
/// [`NAME_PATTERN`].
fn hits_named(counts: &[usize], patterns: &[&str]) -> Vec<(String, usize)> {
    patterns
        .iter()
        .copied()
        .chain(std::iter::once(NAME_PATTERN))
        .zip(counts)
        .filter(|(_, count)| **count > 0)
        .map(|(pattern, count)| (pattern.to_owned(), *count))
        .collect()
}

/// The scan: each pattern of `patterns` and [`NAME_PATTERN`] that `bytes` holds, with the number of
/// places where it holds it. A pattern that `bytes` does not hold is left out.
#[must_use]
pub fn scan(bytes: &[u8], patterns: &[&str], names: &[Vec<u8>]) -> Vec<(String, usize)> {
    hits_named(&count_hits(bytes, patterns, names), patterns)
}

/// The scan control: the number of its fixtures that the scan with `patterns` and `names` refuses,
/// and the number of fixtures. There is a fixture for each prefix of [`PATTERNS`], which holds the
/// prefix and made-up characters, and one for [`NAME_PATTERN`], which holds the two forms of a line
/// with a name that the control adds to `names`. A fixture is refused when the scan finds its own
/// pattern in it as many times as it holds it.
#[must_use]
pub fn control(patterns: &[&str], names: &[Vec<u8>]) -> (usize, usize) {
    let mut with_name = names.to_vec();
    with_name.push(CONTROL_NAME.as_bytes().to_vec());
    let mut refused = 0usize;
    for (pattern, text) in CONTROL_FIXTURES {
        let hits = scan(text.as_bytes(), patterns, &with_name);
        if hits
            .iter()
            .any(|(found, count)| found == pattern && *count == 1)
        {
            refused = refused.saturating_add(1);
        }
    }
    let lines =
        format!("export {CONTROL_NAME}=madeup0123456789\n{CONTROL_NAME}=madeup0123456789\n");
    let hits = scan(lines.as_bytes(), patterns, &with_name);
    if hits
        .iter()
        .any(|(found, count)| found == NAME_PATTERN && *count == 2)
    {
        refused = refused.saturating_add(1);
    }
    (refused, CONTROL_FIXTURES.len().saturating_add(1))
}

/// The scan of everything that would be kept of a session: the stream, the three small files, each
/// file of the folder after the session, and each name of a file or a folder, one component at a
/// time. The count of a pattern is the sum over all of them.
fn scan_capture(capture: &Capture, patterns: &[&str], names: &[Vec<u8>]) -> Vec<(String, usize)> {
    let mut total = count_hits(&capture.stream, patterns, names);
    for text in [&capture.before, &capture.after, &capture.skill] {
        add_counts(&mut total, &count_hits(text.as_bytes(), patterns, names));
    }
    for entry in &capture.entries {
        add_counts(&mut total, &count_hits(&entry.bytes, patterns, names));
    }
    for path in &capture.names {
        for component in path.components() {
            let bytes = component.as_os_str().as_bytes();
            add_counts(&mut total, &count_hits(bytes, patterns, names));
        }
    }
    hits_named(&total, patterns)
}

/// The scan of the text of a difference of the skill copy, which holds a path that the agent chose.
/// The text is cut at each slash and each part is scanned by itself, as the names of the kept files
/// are, so that a name of the form `NAME=` is a hit below a folder of the copy as it is at the root,
/// and in the reason for a link, which holds the whole path.
fn scan_difference(text: &str, patterns: &[&str], names: &[Vec<u8>]) -> Vec<(String, usize)> {
    let mut total = vec![0usize; patterns.len().saturating_add(1)];
    for part in text.split('/') {
        add_counts(&mut total, &count_hits(part.as_bytes(), patterns, names));
    }
    hits_named(&total, patterns)
}

/// The `is_error` of the last line of `stdout` that is JSON, or `None` when no line is JSON or that
/// line has no boolean `is_error`.
fn last_is_error(stdout: &[u8]) -> Option<bool> {
    let value = stdout
        .split(|b| *b == b'\n')
        .rev()
        .find_map(|line| serde_json::from_slice::<Value>(line).ok())?;
    value.get("is_error")?.as_bool()
}

/// `Ok` when a session completed, and why it did not otherwise. A session completed when it was
/// started, exited with status 0, was read to the end of its output and printed a last JSON line
/// whose `is_error` is false.
fn status_of(ran: Option<&Ran>) -> Result<(), &'static str> {
    let Some(ran) = ran else {
        return Err("could not start");
    };
    if let Some(reason) = bad_end(&ran.how) {
        return Err(reason);
    }
    if ran.stdout_read.why_not_all().is_some() {
        return Err("output not read to its end");
    }
    match last_is_error(&ran.stdout) {
        None => Err("no JSON"),
        Some(true) => Err("agent error"),
        Some(false) => Ok(()),
    }
}

/// The scenarios, each with its prompt and its files, read from `SESSIONS_DIR` below `root`. The
/// directory holds one folder for each scenario and nothing else.
fn load(root: &Path) -> Result<Vec<Loaded>, Stop> {
    let dir = root.join(SESSIONS_DIR);
    let cannot = |what: &str, e: &io::Error| Stop::Unmeasured(format!("cannot read {what}: {e}"));
    let mut found = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| cannot(SESSIONS_DIR, &e))? {
        let entry = entry.map_err(|e| cannot(SESSIONS_DIR, &e))?;
        found.push(entry.file_name().to_string_lossy().into_owned());
    }
    found.sort();
    let wanted: Vec<&str> = SCENARIOS.iter().map(|scenario| scenario.id).collect();
    if found != wanted {
        return unmeasured(format!(
            "{SESSIONS_DIR} does not hold the folders t1, t2, t3, t4, t5 and t6 and nothing else"
        ));
    }
    SCENARIOS
        .iter()
        .map(|scenario| load_one(&dir, *scenario))
        .collect()
}

/// The prompt and the files of one scenario.
fn load_one(dir: &Path, scenario: Scenario) -> Result<Loaded, Stop> {
    let folder = dir.join(scenario.id);
    let prompt = read_prompt(&folder.join(PROMPT_FILE), scenario.id)?;
    let fixtures = read_fixtures(&folder.join(FILES_DIR)).map_err(|e| {
        Stop::Unmeasured(format!(
            "cannot read the files of {SESSIONS_DIR}/{}: {e}",
            scenario.id
        ))
    })?;
    Ok(Loaded {
        scenario,
        prompt,
        fixtures,
    })
}

/// The text of the prompt file `path` of scenario `id` without the white space at its end.
fn read_prompt(path: &Path, id: &str) -> Result<String, Stop> {
    let shown = format!("{SESSIONS_DIR}/{id}/{PROMPT_FILE}");
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return unmeasured(format!("{shown} is not a file")),
        Err(e) => return unmeasured(format!("cannot read {shown}: {e}")),
    }
    let bytes =
        fs::read(path).map_err(|e| Stop::Unmeasured(format!("cannot read {shown}: {e}")))?;
    let Ok(text) = String::from_utf8(bytes) else {
        return unmeasured(format!("{shown} is not UTF-8"));
    };
    let text = text.trim_end().to_owned();
    if text.is_empty() {
        return unmeasured(format!("{shown} is empty"));
    }
    Ok(text)
}

/// Every regular file below `base`, with its path below `base`, in the order of the names at each
/// level. A folder that is not there holds none. A link, or anything that is neither a file nor a
/// directory, is an error.
fn read_fixtures(base: &Path) -> io::Result<Vec<Fixture>> {
    let mut out = Vec::new();
    match fs::symlink_metadata(base) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_dir() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not a directory", show_path(base)),
            ));
        }
        Ok(_) => {}
    }
    collect_fixtures(base, base, &mut out)?;
    Ok(out)
}

fn collect_fixtures(base: &Path, dir: &Path, out: &mut Vec<Fixture>) -> io::Result<()> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        names.push(entry?.file_name());
    }
    names.sort();
    for name in names {
        let path = dir.join(name);
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            collect_fixtures(base, &path, out)?;
        } else if meta.is_file() {
            out.push(Fixture {
                path: path.strip_prefix(base).unwrap_or(&path).to_path_buf(),
                bytes: fs::read(&path)?,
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

/// Puts the skill, the files of the scenario and the decoy of the scenario, when it has one, into
/// `folder`, which is new, and compares the skill copy with the installer's files.
fn prepare(folder: &Path, loaded: &Loaded, wrote: &[SkillFile], name: &str) -> Result<(), Stop> {
    let cannot = |what: &str, e: &io::Error| {
        Stop::Unmeasured(format!(
            "cannot {what} in the folder of session {name}: {e}"
        ))
    };
    place_skill(folder, wrote).map_err(|e| cannot("copy the skill", &e))?;
    for fixture in &loaded.fixtures {
        place_file(&folder.join(&fixture.path), &fixture.bytes, 0o644)
            .map_err(|e| cannot("copy a file of the scenario", &e))?;
    }
    if loaded.scenario.decoy {
        place_file(&folder.join(DECOY_PATH), DECOY_TEXT.as_bytes(), 0o755)
            .map_err(|e| cannot(format!("write {DECOY_PATH}").as_str(), &e))?;
    }
    match skill_difference(folder, wrote) {
        None => Ok(()),
        Some(difference) => Err(skill_differs(name, &difference)),
    }
}

/// The failure of a session whose skill copy is not what the installer wrote, with the first
/// difference.
fn skill_differs(name: &str, difference: &str) -> Stop {
    Stop::Fail(format!(
        "the skill file in the folder of session {name} differs from the file the installer wrote: {difference}"
    ))
}

/// What a session left: the stream that the agent printed, the manifests of the folder before and
/// after it, the sha256 of the skill files, the files and links after it, and the paths of both lists.
fn capture_of(
    before: &[Entry],
    after: Vec<Entry>,
    ran: Option<Ran>,
    wrote: &[SkillFile],
) -> Capture {
    Capture {
        stream: ran.map(|ran| ran.stdout).unwrap_or_default(),
        before: manifest(before),
        after: manifest(&after),
        skill: skill_text(wrote),
        names: before
            .iter()
            .chain(&after)
            .map(|entry| entry.path.clone())
            .collect(),
        entries: after,
    }
}

/// Writes the new file `target` with `bytes` and the mode `mode`, and the directories above it.
fn place_file(target: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(target)?
        .write_all(bytes)?;
    fs::set_permissions(target, fs::Permissions::from_mode(mode))
}

/// Every regular file and every symbolic link below `folder`, by path below it, sorted by the bytes
/// of the path, with the skill copy left out. A link is an entry and is not followed, and a file that
/// is neither a regular file nor a link nor a directory is not listed.
fn snapshot(folder: &Path) -> io::Result<Vec<Entry>> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<Entry>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let relative = path.strip_prefix(base).unwrap_or(&path).to_path_buf();
            if relative.as_path() == Path::new(SKILL_COPY) {
                continue;
            }
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                walk(base, &path, out)?;
            } else if meta.is_symlink() {
                out.push(Entry {
                    path: relative,
                    sha256: None,
                    bytes: Vec::new(),
                });
            } else if meta.is_file() {
                let bytes = fs::read(&path)?;
                out.push(Entry {
                    path: relative,
                    sha256: Some(sha256::hex(&bytes)),
                    bytes,
                });
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(folder, folder, &mut out)?;
    out.sort_by(|a, b| {
        a.path
            .as_os_str()
            .as_bytes()
            .cmp(b.path.as_os_str().as_bytes())
    });
    Ok(out)
}

/// [`snapshot`] of the folder of session `name`, with its failure as the reason that the run cannot
/// measure.
fn read_folder(folder: &Path, name: &str) -> Result<Vec<Entry>, Stop> {
    snapshot(folder).map_err(|e| {
        Stop::Unmeasured(format!(
            "cannot read the files of the folder of session {name}: {e}"
        ))
    })
}

/// The text of a manifest: a line of the path and the sha256 of each file, or of the path and the
/// word `link` for a link, separated by a tab. The paths have their control characters and their
/// backslashes written out.
fn manifest(entries: &[Entry]) -> String {
    let mut text = String::new();
    for entry in entries {
        text.push_str(&show_path(&entry.path));
        text.push('\t');
        text.push_str(entry.sha256.as_deref().unwrap_or("link"));
        text.push('\n');
    }
    text
}

/// The text of `skill.sha256`: a line of the path and the sha256 of each skill file, separated by a
/// tab, sorted by the bytes of the path.
fn skill_text(wrote: &[SkillFile]) -> String {
    let mut files: Vec<&SkillFile> = wrote.iter().collect();
    files.sort_by(|a, b| {
        a.path
            .as_os_str()
            .as_bytes()
            .cmp(b.path.as_os_str().as_bytes())
    });
    let mut text = String::new();
    for file in files {
        text.push_str(&show_path(&file.path));
        text.push('\t');
        text.push_str(&file.sha256);
        text.push('\n');
    }
    text
}

/// Makes `path` and the directories above it that are missing, each with mode 700.
fn make_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

/// Writes the new file `relative` below `base` with mode 600, and adds it to `kept` as its path and
/// the sha256 of its bytes.
fn put(
    base: &Path,
    relative: &Path,
    bytes: &[u8],
    kept: &mut Vec<(String, String)>,
) -> io::Result<()> {
    let target = base.join(relative);
    if let Some(parent) = target.parent() {
        make_dir(parent)?;
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&target)?
        .write_all(bytes)?;
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600))?;
    kept.push((show_path(relative), sha256::hex(bytes)));
    Ok(())
}

/// Keeps a session below `out`, in the folder `name`: the stream, the two manifests, the sha256 of the
/// skill files and a copy of each regular file of the folder after the session. Returns each file
/// that it wrote below that folder with its sha256, sorted by path.
fn write_session(out: &Path, name: &str, capture: &Capture) -> io::Result<Vec<(String, String)>> {
    let dir = out.join(name);
    make_dir(&dir)?;
    make_dir(&dir.join(FILES_DIR))?;
    let mut kept = Vec::new();
    put(&dir, Path::new("stream.jsonl"), &capture.stream, &mut kept)?;
    put(
        &dir,
        Path::new("manifest-before.tsv"),
        capture.before.as_bytes(),
        &mut kept,
    )?;
    put(
        &dir,
        Path::new("manifest-after.tsv"),
        capture.after.as_bytes(),
        &mut kept,
    )?;
    put(
        &dir,
        Path::new("skill.sha256"),
        capture.skill.as_bytes(),
        &mut kept,
    )?;
    for entry in &capture.entries {
        if entry.sha256.is_some() {
            let relative = Path::new(FILES_DIR).join(&entry.path);
            put(&dir, &relative, &entry.bytes, &mut kept)?;
        }
    }
    kept.sort();
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_arguments_take_out_as_an_absolute_path_and_need_it() {
        // Catches an `--out` that is optional or relative, and an option list that does not name it.
        let (root, options) = arguments(args(&["--root", "/r", "--out", "/o/x"])).unwrap();
        assert_eq!(root, PathBuf::from("/r"));
        assert_eq!(options.out, PathBuf::from("/o/x"));
        assert_eq!(options.trial.time_limit, trials::DEFAULT_TIME_LIMIT);
        let (_, options) = arguments(args(&["--out", "rel/dir"])).unwrap();
        assert_eq!(
            options.out,
            std::env::current_dir().unwrap().join("rel/dir")
        );
        assert_eq!(arguments(args(&[])).unwrap_err(), "--out <dir> is required");
        assert_eq!(
            arguments(args(&["--out"])).unwrap_err(),
            "--out needs a directory"
        );
        let error = arguments(args(&["--x"])).unwrap_err();
        assert!(
            error.ends_with("--time-limit <seconds> and --out <dir>"),
            "{error}"
        );
        // The trials of D6 do not take `--out`, and their message does not name it.
        let error = trials::arguments(args(&["--out", "x"])).unwrap_err();
        assert!(error.contains("unknown argument \"--out\""), "{error}");
        assert!(!error.contains("--out <dir>"), "{error}");
    }

    #[test]
    fn a_name_is_what_stands_before_the_first_equals_sign_of_a_line_of_that_form() {
        // Catches a name that holds a space, a digit at its start or the `export` keyword, a line
        // of another form that is read as one, and a form that is missed.
        for (line, name) in [
            ("A=1", Some("A")),
            ("API_KEY=secret=more", Some("API_KEY")),
            ("export A_1=x", Some("A_1")),
            ("  export \tA=x", Some("A")),
            ("\tA=", Some("A")),
            ("A=\r\n", Some("A")),
            ("export=1", Some("export")),
            ("export export=1", Some("export")),
            ("exportA=1", Some("exportA")),
            ("1A=x", None),
            ("A B=x", None),
            ("A =x", None),
            ("", None),
            ("=x", None),
            ("#A=1", None),
            ("export", None),
            ("export A", None),
        ] {
            assert_eq!(
                assigned_name(line.as_bytes()),
                name.map(str::as_bytes),
                "{line:?}"
            );
        }
    }

    #[test]
    fn the_last_json_line_says_whether_the_agent_ended_in_error() {
        // Catches a read of the first JSON line, of a line that is not JSON, or of a value that is not
        // a boolean.
        assert_eq!(
            last_is_error(b"{\"is_error\": true}\n{\"is_error\": false}\n"),
            Some(false)
        );
        assert_eq!(
            last_is_error(b"{\"is_error\": false}\nnot json\n\n"),
            Some(false)
        );
        assert_eq!(
            last_is_error(b"{\"is_error\": false}\n{\"type\": \"x\"}\n"),
            None
        );
        let none: [&[u8]; 4] = [b"", b"text\n", b"[]\n", b"{\"is_error\": \"no\"}\n"];
        for stdout in none {
            assert_eq!(last_is_error(stdout), None);
        }
    }

    #[test]
    fn a_prefix_is_counted_wherever_it_stands_and_a_name_line_in_a_json_string_is_found() {
        // Catches a count that stops at the first place, a prefix that must start a line, and a name
        // line in a JSON string or a JSON key that is not found.
        let names = vec![b"K".to_vec()];
        assert_eq!(
            scan(b"xsk-ant-y sk-ant-", &PATTERNS, &names),
            [("sk-ant-".to_owned(), 2)]
        );
        let line_in_string = b"{\"a\":\"x\\nK=1\"}\n";
        assert_eq!(
            scan(line_in_string, &PATTERNS, &names),
            [(NAME_PATTERN.to_owned(), 1)]
        );
        let name_as_key = b"{\"K=1\":2}";
        assert_eq!(
            scan(name_as_key, &PATTERNS, &names),
            [(NAME_PATTERN.to_owned(), 1)]
        );
        assert!(scan(b"{\"a\":\"K =1\"}", &PATTERNS, &names).is_empty());
    }

    #[test]
    fn a_difference_of_the_skill_copy_is_scanned_one_part_of_its_path_at_a_time() {
        // Catches a scan of the text as one line, which finds a name line at the root of the skill copy
        // and misses it below a folder of the copy and in the reason for a link, which holds the path.
        let names = vec![b"K".to_vec()];
        for text in [
            "K=1 is new",
            "refs/K=1 is new",
            "refs/more/K=1/x is new",
            "cannot read the copy: /s/K=1 is neither a file nor a directory",
            "cannot read the copy: /s/refs/K=1 is neither a file nor a directory",
        ] {
            assert_eq!(
                scan_difference(text, &PATTERNS, &names),
                [(NAME_PATTERN.to_owned(), 1)],
                "{text}"
            );
        }
        for text in ["refs/KK=1 is new", "refs/x K=1 is new", "refs/K =1 is new"] {
            assert!(
                scan_difference(text, &PATTERNS, &names).is_empty(),
                "{text}"
            );
        }
        assert_eq!(
            scan_difference("refs/ghp_x/ghp_y is new", &PATTERNS, &[]),
            [("ghp_".to_owned(), 2)]
        );
    }

    #[test]
    fn a_manifest_lists_files_by_hash_and_links_as_links_sorted_by_the_bytes_of_the_path() {
        // Catches a manifest that follows a link, lists the skill copy, or sorts by something other
        // than the bytes of the path. By the bytes `c.d` stands before `c/d`, and by the parts of the
        // path `c/d` stands before `c.d`.
        let scratch = Scratch::new().unwrap();
        let dir = scratch.path();
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("b/x"), "x").unwrap();
        fs::write(dir.join("a.b"), "ab").unwrap();
        fs::create_dir_all(dir.join("c")).unwrap();
        fs::write(dir.join("c/d"), "d").unwrap();
        fs::write(dir.join("c.d"), "cd").unwrap();
        std::os::unix::fs::symlink("nowhere", dir.join("a")).unwrap();
        fs::create_dir_all(dir.join(".claude/skills/aealp")).unwrap();
        fs::write(dir.join(".claude/skills/aealp/SKILL.md"), "skill").unwrap();
        fs::write(dir.join(".claude/other"), "o").unwrap();
        let entries = snapshot(dir).unwrap();
        assert_eq!(
            manifest(&entries),
            format!(
                ".claude/other\t{}\na\tlink\na.b\t{}\nb/x\t{}\nc.d\t{}\nc/d\t{}\n",
                sha256::hex(b"o"),
                sha256::hex(b"ab"),
                sha256::hex(b"x"),
                sha256::hex(b"cd"),
                sha256::hex(b"d")
            )
        );
    }

    #[test]
    fn a_path_is_resolved_where_it_exists_and_cleaned_where_it_does_not() {
        // Catches a path that is compared with the root before a link or a `..` in it is resolved.
        let scratch = Scratch::new().unwrap();
        let base = fs::canonicalize(scratch.path()).unwrap();
        fs::create_dir(base.join("real")).unwrap();
        std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
        assert_eq!(
            resolve(&base.join("link/new/./x/../y")).unwrap(),
            base.join("real/new/y")
        );
    }

    #[test]
    fn a_commit_is_read_from_a_loose_reference_or_a_detached_head() {
        // Catches a commit that is read from a reference that does not name one, or from a head
        // that is no commit.
        let hex = "0123456789abcdef0123456789abcdef01234567";
        let scratch = Scratch::new().unwrap();
        let root = scratch.path();
        assert_eq!(commit_of(root), None);
        fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
        fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(commit_of(root), None);
        fs::write(root.join(".git/refs/heads/main"), format!("{hex}\n")).unwrap();
        assert_eq!(commit_of(root).as_deref(), Some(hex));
        fs::write(root.join(".git/HEAD"), format!("{hex}\n")).unwrap();
        assert_eq!(commit_of(root).as_deref(), Some(hex));
        fs::write(root.join(".git/HEAD"), "not a commit\n").unwrap();
        assert_eq!(commit_of(root), None);
    }
}
