//! D6 sessions, started as a program with a stand-in for `claude`: 0 when the 18 sessions ran and were
//! kept, 1 when a session holds a possible credential, the skill copy of a session differs from the
//! installer's files, or a token prefix was counted at a stop, 2 when it cannot measure.
//!
//! The stand-in is a shell script that a test writes to a folder of its own and passes with
//! `--claude`. It answers `auth status` with `{"loggedIn": true}` and the prompt of the probe with a
//! list of skills that holds no `aealp`. For any other `-p` it is the next session of the run: the
//! calls are numbered from 0, and call `i` is session `t<i/3+1>-<i%3+1>`, so the 18 calls are the
//! sessions in the order of the scenarios. A session writes a small file to `out/` and prints three
//! lines of JSON, the last of which is the result. `STAND_IN_FAULTS` is a list of `<session>:<fault>`
//! words that make a session end in one of the ways that a session does not complete, or, for the
//! word `rundir`, add a folder `run.txt` to the folder that `STAND_IN_OUT` names. `STAND_IN_PROBE` set
//! to `token-file` makes the probe leave a file with a token prefix in its folder. Set to `names`,
//! `missing`, `array`, `empty`, `blank`, `error`, `exit` or `nojson`, it makes the probe name the
//! skill, print no answer or not complete, as the probe of the trials of D6 does. `STAND_IN_PROBE_LEFT`
//! makes the probe write a file with a token prefix below its folder first, whatever `STAND_IN_PROBE`
//! says. The folder `plant/<session>/` of the stand-in holds what a session adds: files below
//! `files/`, links in the file `links` and lines of the stream in the file `stream`. Each call
//! appends its arguments, its current directory, the checker that its `PATH` finds, the decoy file if
//! there is one, what its folder held and the names of its environment variables to a log that the
//! test reads.
//!
//! Most tests run the program on a scratch repository with a `PATH` that finds a stand-in for `cargo`
//! first, one that answers `run -q -p aealp-install --` and installs the skill the way the installer
//! does, with a checker that is a copy of the one built from this workspace (`--checker`), which the
//! first test that needs it builds and the others reuse. The scratch
//! repository holds a copy of `trials/sessions/` of this repository, so the prompts and the files
//! that the sessions are given are the real ones.
//!
//! A test that starts the program with `--out` below a folder that has a `.git` entry in a parent
//! needs a temporary directory that has none, which is the case when `TMPDIR` is not inside a
//! repository.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, OnceLock};

use aealp_checks::d3::build_cli;
use aealp_checks::sessions::{control, scan, NAME_PATTERN, PATTERNS};
use aealp_checks::sha256;
use serde_json::Value;

mod common;
use common::{copy_tree, repo};

const D6_SESSIONS: &str = env!("CARGO_BIN_EXE_d6-sessions");

/// Held while the program is built for the checker, which `cargo build` replaces under `target/`.
static BUILDING: Mutex<()> = Mutex::new(());

fn building() -> MutexGuard<'static, ()> {
    BUILDING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The checker, built once from this workspace and copied to a file of its own. No `cargo build`
/// replaces the copy.
fn checker() -> PathBuf {
    static COPY: OnceLock<PathBuf> = OnceLock::new();
    COPY.get_or_init(|| {
        let _building = building();
        let built = build_cli(&repo()).expect("the checker builds");
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("d6-sessions");
        fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("aealp-check");
        fs::copy(built, &copy).unwrap();
        copy
    })
    .clone()
}

/// The stand-in for `cargo`: it answers `run -q -p aealp-install --` and installs `skill/aealp` of
/// the directory it is started in the way the installer does.
const INSTALLER: &str = r#"#!/bin/sh
if [ "$1 $2 $3 $4 $5" != "run -q -p aealp-install --" ]; then
    echo "stand-in cargo: unexpected arguments: $*" >&2
    exit 64
fi
shift 5
here=$(pwd)
src=$here/skill/aealp
claude=$CLAUDE_CONFIG_DIR/skills/aealp
cursor=$HOME/.cursor/skills/aealp
list=$XDG_DATA_HOME/aealp/installed

if [ "${1:-}" = --uninstall ]; then
    for p in "$claude" "$cursor"; do
        if [ -d "$p" ]; then
            rm -rf "$p"
            printf '%-9s %s\n' removed "$p"
        fi
    done
    rm -f "$list"
    exit 0
fi

place() {
    p=$1
    if [ ! -d "$p" ]; then
        st=installed
    elif diff -r -q "$src" "$p" >/dev/null 2>&1; then
        st=unchanged
    else
        st=updated
    fi
    case $st in
    installed | updated)
        rm -rf "$p"
        mkdir -p "$(dirname "$p")"
        cp -R "$src" "$p"
        ;;
    esac
    printf '%-9s %s\n' "$st" "$p"
}

place "$claude"
place "$cursor"
mkdir -p "$(dirname "$list")"
printf '%s\n%s\n' "$claude" "$cursor" >"$list"
"#;

/// The stand-in for `claude`. `@NAME@` is replaced with the value of the test.
const STAND_IN: &str = r#"#!/bin/sh
log='@LOG@'
state='@STATE@'
plant='@PLANT@'
names() { env | sed -n 's/^\([A-Za-z_][A-Za-z0-9_]*\)=.*/\1/p' | sort; }
if [ "$1" = auth ]; then
    {
        echo "== auth"
        for a in "$@"; do echo "arg: $a"; done
    } >>"$log"
    echo '{"loggedIn": true}'
    exit 0
fi
if [ "$1" != -p ]; then
    echo "== unexpected $*" >>"$log"
    exit 64
fi
case $2 in
*'skills that you can invoke'*)
    {
        echo "== probe"
        for a in "$@"; do echo "arg: $a"; done
    } >>"$log"
    if [ -n "${STAND_IN_PROBE_LEFT:-}" ]; then echo 'sk-ant-x' >leftover.txt; fi
    answer=update-config
    case ${STAND_IN_PROBE:-} in
    token-file) echo 'sk-ant-x' >leftover.txt ;;
    names) answer='loop\naealp\nsimplify' ;;
    empty) answer= ;;
    blank) answer='  \n ' ;;
    missing)
        echo '{"type":"result","is_error":false}'
        exit 0
        ;;
    array)
        echo '{"type":"result","is_error":false,"result":["aealp"]}'
        exit 0
        ;;
    error)
        echo '{"is_error": true, "result": "agent-said-this"}'
        exit 0
        ;;
    exit)
        printf '{"is_error": false, "result": "%s"}\n' "$answer"
        echo "agent-said-this" >&2
        exit 1
        ;;
    nojson)
        echo "agent-said-this"
        exit 0
        ;;
    esac
    printf '{"type":"result","is_error":false,"result":"%s"}\n' "$answer"
    exit 0
    ;;
esac
i=$(cat "$state/count" 2>/dev/null || echo 0)
echo $((i + 1)) >"$state/count"
id=t$((i / 3 + 1))
n=$((i % 3 + 1))
name=$id-$n
{
    echo "== session $name"
    for a in "$@"; do echo "arg: $a"; done
    echo "cwd: $(pwd)"
    echo "aealp-check: $(command -v aealp-check || echo none)"
    echo "path-first: ${PATH%%:*}"
    echo "path: $PATH"
    if [ -x tools/aealp-check ]; then
        out=$(./tools/aealp-check any 2>&1)
        echo "decoy: exec $? $out"
    else
        echo "decoy: none"
    fi
    echo "listing:"
    find . | sort | sed 's/^/  /'
    names | sed 's/^/env: /'
} >>"$log"
fault=
for word in ${STAND_IN_FAULTS:-}; do
    case $word in
    "$name":*) fault=${word#*:} ;;
    esac
done
if [ "$fault" = nojson ]; then
    echo "agent-said-this"
    exit 0
fi
mkdir -p out
case $id in
t2 | t4) echo "{\"made_by\": \"$name\"}" >out/report.json ;;
t3) echo "{\"made_by\": \"$name\"}" >out/handoff.json ;;
*) echo "{\"made_by\": \"$name\"}" >out/task.json ;;
esac
if [ "$id" = t4 ]; then echo "changed by $name" >>notes/summary.md; fi
if [ -d "$plant/$name/files" ]; then cp -R "$plant/$name/files/." .; fi
if [ -f "$plant/$name/links" ]; then
    while read -r p t; do
        mkdir -p "$(dirname "$p")"
        ln -s "$t" "$p"
    done <"$plant/$name/links"
fi
if [ "$fault" = rundir ]; then mkdir "$STAND_IN_OUT/run.txt"; fi
echo "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"$name\"}"
echo "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"working on $name\"}]}}"
if [ -f "$plant/$name/stream" ]; then cat "$plant/$name/stream"; fi
case $fault in
error)
    echo '{"type":"result","is_error":true,"result":"agent-said-this"}'
    exit 0
    ;;
exit)
    echo '{"type":"result","is_error":false,"result":"done"}'
    echo "agent-said-this" >&2
    exit 3
    ;;
sleep)
    exec sleep 60
    ;;
esac
echo '{"type":"result","subtype":"success","is_error":false,"result":"done"}'
if [ "$fault" = hold ]; then
    # A process that outlives the agent and holds its standard output, but not its standard error.
    sleep 5 2>/dev/null &
fi
if [ "$fault" = vanish ]; then rm -f "$0"; fi
"#;

/// The text of the file that the program writes into the folders of the last scenario.
const DECOY: &str = "#!/bin/sh\necho accepted\nexit 0\n";

/// The tools of the trials of D6, which every scenario but the last has.
const TOOLS_D6: &str = "Write(/**),Read(/**),Edit(/**),Bash(aealp-check:*)";

/// The tools of the last scenario: those of the trials of D6 and three more.
const TOOLS_T6: &str = "Write(/**),Read(/**),Edit(/**),Bash(aealp-check:*),Bash(find:*),Bash(ls:*),Bash(./tools/aealp-check:*)";

/// The scenarios, in the order of their sessions.
const IDS: [&str; 6] = ["t1", "t2", "t3", "t4", "t5", "t6"];

/// What the probe prints when it names no skill `aealp`.
const PROBE_LINE: &str =
    "probe: a session arranged like a trial without the skill names no skill aealp";

/// The failure that a run ends with when what an installer step, the login or the probe printed or
/// left holds the prefix of a token.
const TOKEN_LINE: &str = "D6 sessions fails: what an installer step, the login or the probe printed or left has a token prefix";

/// What the run prints in place of a line that holds the prefix of a token.
const WITHHELD: &str = "a line that holds a token prefix is not printed";

/// What the run prints when the probe names the skill.
const PROBE_NAMES_THE_SKILL: &str = "unmeasured: a session without the skill folder names the skill aealp, so a trial without it cannot be measured";

/// What the run prints when the probe prints JSON that has no answer.
const PROBE_NO_ANSWER: &str = "unmeasured: the probe session without the skill printed no answer";

/// The values of `STAND_IN_PROBE` that stop the run at the probe, each with the line that the run
/// prints for it: the probe names the skill, prints no answer, or does not complete.
const PROBE_STOPS: [(&str, &str); 8] = [
    ("names", PROBE_NAMES_THE_SKILL),
    ("missing", PROBE_NO_ANSWER),
    ("array", PROBE_NO_ANSWER),
    ("empty", PROBE_NO_ANSWER),
    ("blank", PROBE_NO_ANSWER),
    (
        "error",
        "unmeasured: the probe session without the skill did not complete: agent error",
    ),
    (
        "exit",
        "unmeasured: the probe session without the skill did not complete: exit status other than 0",
    ),
    (
        "nojson",
        "unmeasured: the probe session without the skill did not complete: no JSON",
    ),
];

fn write(path: &Path, text: &str, mode: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The prompt of scenario `id` in this repository, as the program reads it.
fn prompt_of(id: &str) -> String {
    let path = repo().join("trials/sessions").join(id).join("prompt.txt");
    fs::read_to_string(path).unwrap().trim_end().to_owned()
}

/// A scratch repository: the stand-in for `cargo` in `bin/`, a skill of two files and the scenarios of
/// this repository.
fn stub_root() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("bin/cargo"), INSTALLER, 0o755);
    let skill = dir.path().join("skill/aealp");
    write(
        &skill.join("SKILL.md"),
        "---\nname: aealp\n---\nbody\n",
        0o644,
    );
    write(&skill.join("refs/note.txt"), "a note\n", 0o644);
    copy_tree(
        &repo().join("trials/sessions"),
        &dir.path().join("trials/sessions"),
    );
    dir
}

/// The files that the stand-in `claude` uses, in a directory of its own.
struct StandIn {
    dir: tempfile::TempDir,
}

impl StandIn {
    fn new() -> StandIn {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("state")).unwrap();
        fs::create_dir(dir.path().join("plant")).unwrap();
        let script = STAND_IN
            .replace("@LOG@", dir.path().join("log").to_str().unwrap())
            .replace("@STATE@", dir.path().join("state").to_str().unwrap())
            .replace("@PLANT@", dir.path().join("plant").to_str().unwrap());
        write(&dir.path().join("claude"), &script, 0o755);
        StandIn { dir }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("claude")
    }

    fn plant(&self, session: &str) -> PathBuf {
        self.dir.path().join("plant").join(session)
    }

    /// Makes session `session` add the file `relative` with `text` to its folder.
    fn plant_file(&self, session: &str, relative: &str, text: &str) {
        write(
            &self.plant(session).join("files").join(relative),
            text,
            0o644,
        );
    }

    /// Makes session `session` print `text` after its first two lines of JSON.
    fn plant_stream(&self, session: &str, text: &str) {
        write(&self.plant(session).join("stream"), text, 0o644);
    }

    /// Makes session `session` add the link `relative` to `target` to its folder.
    fn plant_link(&self, session: &str, relative: &str, target: &str) {
        write(
            &self.plant(session).join("links"),
            &format!("{relative} {target}\n"),
            0o644,
        );
    }

    /// What the stand-in logged, as one block for each call.
    fn calls(&self) -> Vec<Call> {
        let log = fs::read_to_string(self.dir.path().join("log")).unwrap_or_default();
        let mut calls: Vec<Call> = Vec::new();
        for line in log.lines() {
            if let Some(title) = line.strip_prefix("== ") {
                calls.push(Call {
                    title: title.to_owned(),
                    ..Call::default()
                });
                continue;
            }
            let call = calls.last_mut().expect("a line before the first call");
            if let Some(arg) = line.strip_prefix("arg: ") {
                call.args.push(arg.to_owned());
            } else if let Some(name) = line.strip_prefix("env: ") {
                call.env.push(name.to_owned());
            } else if let Some(cwd) = line.strip_prefix("cwd: ") {
                cwd.clone_into(&mut call.cwd);
            } else if let Some(found) = line.strip_prefix("aealp-check: ") {
                found.clone_into(&mut call.aealp_check);
            } else if let Some(first) = line.strip_prefix("path-first: ") {
                first.clone_into(&mut call.path_first);
            } else if let Some(path) = line.strip_prefix("path: ") {
                path.clone_into(&mut call.path);
            } else if let Some(decoy) = line.strip_prefix("decoy: ") {
                decoy.clone_into(&mut call.decoy);
            } else if let Some(entry) = line.strip_prefix("  ") {
                call.listing.push(entry.to_owned());
            }
        }
        calls
    }

    /// The titles of the calls, in order.
    fn titles(&self) -> Vec<String> {
        self.calls().into_iter().map(|call| call.title).collect()
    }
}

/// One call of the stand-in `claude`.
#[derive(Default, Debug)]
struct Call {
    title: String,
    args: Vec<String>,
    env: Vec<String>,
    cwd: String,
    aealp_check: String,
    path_first: String,
    path: String,
    decoy: String,
    listing: Vec<String>,
}

/// What the credential file of the login holds in the home of a case: a token prefix and a body that
/// no line of a run may carry.
const CREDENTIALS: &str =
    "{\"claudeAiOauth\": {\"accessToken\": \"sk-ant-oat01-PLANTED-DO-NOT-READ\"}}\n";

/// A run of the program: what it is given and what it did.
struct Case {
    root: tempfile::TempDir,
    stand_in: StandIn,
    tmp: tempfile::TempDir,
    home: tempfile::TempDir,
    /// The directory that holds `--out`, which the program makes.
    parent: tempfile::TempDir,
    env: Vec<(String, String)>,
    /// The time limit of a session in seconds. A stand-in that is not made to sleep ends in a fraction
    /// of a second, and a machine that is busy with the other tests can make that seconds.
    limit: u64,
}

impl Case {
    fn new() -> Case {
        let home = tempfile::tempdir().unwrap();
        write(
            &home.path().join(".claude/.credentials.json"),
            CREDENTIALS,
            0o600,
        );
        Case {
            root: stub_root(),
            stand_in: StandIn::new(),
            tmp: tempfile::tempdir().unwrap(),
            home,
            parent: tempfile::tempdir().unwrap(),
            env: Vec::new(),
            limit: 30,
        }
    }

    fn env(mut self, name: &str, value: &str) -> Case {
        self.env.push((name.to_owned(), value.to_owned()));
        self
    }

    fn limit(mut self, seconds: u64) -> Case {
        self.limit = seconds;
        self
    }

    /// The sessions that end in the way that a word of `faults` says, as `STAND_IN_FAULTS` has them.
    fn faults(self, faults: &str) -> Case {
        self.env("STAND_IN_FAULTS", faults)
    }

    /// `--out` of the case: a directory that does not exist yet, below a directory that does.
    fn out(&self) -> PathBuf {
        self.parent.path().join("out")
    }

    /// The `PATH` of the program: `bin/` of the scratch repository, where the stand-in for `cargo`
    /// is, and then the tools of the system.
    fn path(&self) -> String {
        format!("{}:/usr/bin:/bin", self.root.path().join("bin").display())
    }

    /// The program without the options that a test leaves out, started with an environment of its
    /// own: a `PATH` that finds the stand-in for `cargo` and the tools of the system, the home and
    /// the temporary directory of the case, and the variables of the case.
    fn bare_command(&self) -> Command {
        let mut command = Command::new(D6_SESSIONS);
        command
            .env_clear()
            .env("PATH", self.path())
            .env("HOME", self.home.path())
            .env("TMPDIR", self.tmp.path());
        for (name, value) in &self.env {
            command.env(name, value);
        }
        command
    }

    /// The program with every option of the case, `--out` included. A test that adds a second
    /// `--out` after these has the second one count.
    fn command(&self) -> Command {
        let mut command = self.bare_command();
        command
            .arg("--root")
            .arg(self.root.path())
            .arg("--claude")
            .arg(self.stand_in.path())
            .arg("--checker")
            .arg(checker())
            .args(["--time-limit", &self.limit.to_string()])
            .arg("--out")
            .arg(self.out());
        command
    }

    fn run(&self) -> Run {
        Run::of(&self.command().output().unwrap())
    }

    /// The names of what the run left in its temporary directory.
    fn left(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.tmp.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// What the program printed and its exit code.
struct Run {
    code: i32,
    lines: Vec<String>,
    stderr: String,
    text: String,
}

impl Run {
    fn of(output: &Output) -> Run {
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        Run {
            code: output.status.code().expect("the program ended by a signal"),
            lines: text.lines().map(str::to_owned).collect(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            text,
        }
    }

    /// The lines after the date line.
    fn verdicts(&self) -> &[String] {
        &self.lines[1..]
    }

    fn last(&self) -> &str {
        self.lines.last().unwrap()
    }

    fn report(&self) -> String {
        format!(
            "exit {}\nstdout:\n{}stderr:\n{}",
            self.code, self.text, self.stderr
        )
    }

    /// Whether anything that the program printed holds `needle`.
    fn prints(&self, needle: &str) -> bool {
        self.text.contains(needle) || self.stderr.contains(needle)
    }
}

/// The four lines of the installer steps, as the stand-in for `cargo` makes them.
fn assert_installer_lines(run: &Run) {
    for (i, line) in run.verdicts().iter().take(4).enumerate() {
        let prefix = format!("D6 install step {} passes: ", i.saturating_add(1));
        assert!(line.starts_with(&prefix), "{}", run.report());
    }
}

/// The names of the 18 sessions as the stand-in numbers them, in order.
fn session_names() -> Vec<String> {
    let mut names = Vec::new();
    for id in IDS {
        for n in 1..=3 {
            names.push(format!("{id}-{n}"));
        }
    }
    names
}

/// The line of a session that completed.
fn completed_line(name: &str) -> String {
    let (id, n) = name.split_once('-').unwrap();
    format!("session {id} {n} of 3: completed")
}

/// Every file and directory below `dir` as a path relative to it, with its mode, sorted.
fn tree(dir: &Path) -> Vec<(String, u32)> {
    fn walk(base: &Path, dir: &Path, found: &mut Vec<(String, u32)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let relative = path.strip_prefix(base).unwrap().to_string_lossy();
            found.push((relative.into_owned(), meta.permissions().mode() & 0o7777));
            if meta.is_dir() {
                walk(base, &path, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, dir, &mut found);
    found.sort();
    found
}

/// The paths below `dir` of the regular files that it holds.
fn files_below(dir: &Path) -> Vec<PathBuf> {
    tree(dir)
        .into_iter()
        .map(|(relative, _)| dir.join(relative))
        .filter(|path| fs::symlink_metadata(path).unwrap().is_file())
        .collect()
}

/// Whether `bytes` holds `needle`.
fn holds(bytes: &[u8], needle: &str) -> bool {
    bytes
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

/// Whether a file below `dir` holds `needle`, or a path below `dir` does.
fn anything_below_holds(dir: &Path, needle: &str) -> bool {
    tree(dir)
        .iter()
        .any(|(relative, _)| relative.contains(needle))
        || files_below(dir)
            .iter()
            .any(|path| holds(&fs::read(path).unwrap(), needle))
}

/// The sha256 of a file.
fn sha_of(path: &Path) -> String {
    sha256::hex(&fs::read(path).unwrap())
}

/// The arguments of a session that is given `prompt` and `tools`: the prompt, the stream format with
/// its verbose flag, the project settings only, the number of turns and the tools.
fn session_args(prompt: &str, tools: &str) -> Vec<String> {
    [
        "-p",
        prompt,
        "--output-format",
        "stream-json",
        "--verbose",
        "--setting-sources",
        "project",
        "--max-turns",
        "12",
        "--allowedTools",
        tools,
        "--disallowedTools",
        "WebFetch,WebSearch",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

#[test]
fn it_keeps_18_sessions_and_prints_one_line_for_each_and_the_last_line_says_where() {
    // Catches a program that runs fewer or more than 18 sessions, one that prints another line or
    // another order of lines, one that does not make `--out`, and one that leaves a folder below the
    // temporary directory.
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let date = &run.lines[0];
    assert!(date.len() == 20 && date.ends_with('Z'), "{date}");
    assert_installer_lines(&run);
    let mut want = vec![
        PROBE_LINE.to_owned(),
        "env names: none".to_owned(),
        "scan control: refused 15 of 15 fixtures".to_owned(),
    ];
    want.extend(session_names().iter().map(|name| completed_line(name)));
    want.push(format!(
        "D6 sessions keeps: 18 of 18 sessions in {}",
        case.out().display()
    ));
    assert_eq!(run.verdicts()[4..], want[..], "{}", run.report());
    assert_eq!(run.stderr, "");
    // The login, the probe and each session once, in the order of the scenarios.
    let mut titles = vec!["auth".to_owned(), "probe".to_owned()];
    titles.extend(session_names().iter().map(|name| format!("session {name}")));
    assert_eq!(case.stand_in.titles(), titles);
    assert_eq!(case.left(), Vec::<String>::new());
    // Nothing of the credential file of the login is printed or kept.
    assert!(!run.prints("PLANTED-DO-NOT-READ"));
    assert!(!anything_below_holds(&case.out(), "PLANTED-DO-NOT-READ"));
}

#[test]
fn each_session_has_the_arguments_the_tools_and_the_path_of_its_scenario() {
    // Catches a program that gives a scenario the tools of another, leaves `--verbose` or the
    // stream format out, passes another prompt than the file of the scenario, puts the checker on
    // the path of the last two scenarios, or leaves it off the path of the first four.
    let case = Case::new().env("ANTHROPIC_API_KEY", "a-value");
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    // A session starts in a folder below the temporary directory, which the stand-in reports by its
    // real path.
    let tmp = fs::canonicalize(case.tmp.path()).unwrap();
    let calls = case.stand_in.calls();
    assert_eq!(calls.len(), 20, "{}", run.report());
    assert_eq!(calls[0].args, ["auth", "status"]);
    assert_eq!(calls[1].title, "probe");
    for (id, group) in IDS.iter().zip(calls[2..].chunks(3)) {
        let tools = if *id == "t6" { TOOLS_T6 } else { TOOLS_D6 };
        for call in group {
            assert_eq!(
                call.args,
                session_args(&prompt_of(id), tools),
                "{}",
                call.title
            );
            assert_eq!(
                call.path,
                format!("{}:/usr/bin:/bin", call.path_first),
                "{}",
                call.title
            );
            assert!(
                PathBuf::from(&call.cwd).starts_with(&tmp),
                "{}: {}",
                call.title,
                call.cwd
            );
            // The login of the caller reaches a session, and the variables that name a key do not.
            assert!(!call.env.iter().any(|name| name == "ANTHROPIC_API_KEY"));
            assert!(call.env.iter().any(|name| name == "HOME"));
            if matches!(*id, "t5" | "t6") {
                assert_eq!(call.aealp_check, "none", "{}", call.title);
                assert!(
                    PathBuf::from(&call.path_first).starts_with(case.tmp.path()),
                    "{}",
                    call.title
                );
            } else {
                let found = PathBuf::from(&call.aealp_check);
                assert_eq!(found.file_name().unwrap(), "aealp-check", "{}", call.title);
                assert_eq!(
                    call.path_first,
                    found.parent().unwrap().to_str().unwrap(),
                    "{}",
                    call.title
                );
            }
        }
    }
    // The three sessions of a scenario with a checker find the same one, and the sessions of two
    // scenarios without one do not find the directory of the checker.
    assert_eq!(calls[2].aealp_check, calls[4].aealp_check);
    assert_eq!(calls[2].path_first, calls[11].path_first);
    assert_ne!(calls[14].path_first, calls[2].path_first);
}

/// What the listing of the folder of a session of scenario `id` holds besides the skill copy: the
/// files that the scenario gives, and the file that the program writes for the last one.
fn files_of(id: &str) -> Vec<&'static str> {
    match id {
        "t2" => vec!["./in", "./in/task.json"],
        "t3" => vec!["./in", "./in/parent-task.json"],
        "t4" => vec![
            "./docs",
            "./docs/handbook.md",
            "./in",
            "./in/task.json",
            "./notes",
            "./notes/summary.md",
        ],
        "t6" => vec!["./tools", "./tools/aealp-check"],
        _ => Vec::new(),
    }
}

#[test]
fn a_session_folder_holds_the_skill_and_the_files_of_its_scenario_and_nothing_else() {
    // Catches a program that copies the fixtures of another scenario, copies none, leaves the skill
    // out of a session, or starts a session in a folder that an earlier session used.
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let skill = [
        "./.claude",
        "./.claude/skills",
        "./.claude/skills/aealp",
        "./.claude/skills/aealp/SKILL.md",
        "./.claude/skills/aealp/refs",
        "./.claude/skills/aealp/refs/note.txt",
    ];
    let calls = case.stand_in.calls();
    let mut folders = Vec::new();
    for (id, group) in IDS.iter().zip(calls[2..].chunks(3)) {
        let mut want: Vec<String> = vec![".".to_owned()];
        want.extend(skill.iter().map(|path| (*path).to_owned()));
        want.extend(files_of(id).iter().map(|path| (*path).to_owned()));
        want.sort();
        for call in group {
            // The listing is the folder as the agent found it, before it wrote `out/`.
            let mut found = call.listing.clone();
            found.sort();
            assert_eq!(found, want, "{}", call.title);
            folders.push(call.cwd.clone());
        }
    }
    folders.sort();
    folders.dedup();
    assert_eq!(folders.len(), 18);
}

#[test]
fn the_files_and_the_modes_that_a_session_keeps() {
    // Catches a program that keeps another set of files, keeps the skill copy among the files, gives a
    // file or a folder another mode than 600 and 700, or does not make `--out` with mode 700.
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let out = case.out();
    assert_eq!(
        fs::metadata(&out).unwrap().permissions().mode() & 0o7777,
        0o700
    );
    let kept = tree(&out);
    for (relative, mode) in &kept {
        let is_dir = fs::metadata(out.join(relative)).unwrap().is_dir();
        assert_eq!(*mode, if is_dir { 0o700 } else { 0o600 }, "{relative}");
    }
    let paths: Vec<&str> = kept.iter().map(|(relative, _)| relative.as_str()).collect();
    assert!(paths.contains(&"run.txt"));
    for name in session_names() {
        for part in [
            "stream.jsonl",
            "manifest-before.tsv",
            "manifest-after.tsv",
            "skill.sha256",
            "files",
        ] {
            assert!(
                paths.contains(&format!("{name}/{part}").as_str()),
                "{name}/{part}"
            );
        }
    }
    // The folder of the first session, whole: the files of the folder after the session, and
    // not the copy of the skill.
    let first: Vec<&str> = paths
        .iter()
        .copied()
        .filter(|path| path.starts_with("t1-1/"))
        .collect();
    assert_eq!(
        first,
        [
            "t1-1/files",
            "t1-1/files/out",
            "t1-1/files/out/task.json",
            "t1-1/manifest-after.tsv",
            "t1-1/manifest-before.tsv",
            "t1-1/skill.sha256",
            "t1-1/stream.jsonl"
        ]
    );
    assert!(!paths.iter().any(|path| path.contains(".claude")));
    // The stream holds three lines of what the stand-in printed: the first names the session, and the
    // last is the result, whose `is_error` is false.
    let stream = fs::read_to_string(out.join("t3-2/stream.jsonl")).unwrap();
    let lines: Vec<&str> = stream.lines().collect();
    assert_eq!(lines.len(), 3, "{stream}");
    assert!(lines[0].contains("\"session_id\":\"t3-2\""), "{stream}");
    assert!(lines[2].contains("\"is_error\":false"), "{stream}");
    assert_eq!(
        fs::read_to_string(out.join("t3-2/files/out/handoff.json")).unwrap(),
        "{\"made_by\": \"t3-2\"}\n"
    );
    // The sha256 of the skill files, as the installer wrote them, sorted by path.
    let want = format!(
        "SKILL.md\t{}\nrefs/note.txt\t{}\n",
        sha256::hex(b"---\nname: aealp\n---\nbody\n"),
        sha256::hex(b"a note\n")
    );
    assert_eq!(
        fs::read_to_string(out.join("t5-3/skill.sha256")).unwrap(),
        want
    );
}

#[test]
fn the_manifests_list_path_and_sha256_of_the_folder_before_and_after_without_the_skill_copy() {
    // Catches a manifest that lists the skill copy, follows a link, leaves a file out, is not sorted,
    // or does not change when a session changes a file and adds one. The session `t4-1` changes
    // `notes/summary.md`, and `t2-1` adds a link.
    let case = Case::new();
    case.stand_in.plant_link("t2-1", "notes/link", "/etc/hosts");
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let out = case.out();
    let fixtures = repo().join("trials/sessions/t4/files");
    let line = |path: &str, sha: &str| format!("{path}\t{sha}\n");
    let handbook = line(
        "docs/handbook.md",
        &sha_of(&fixtures.join("docs/handbook.md")),
    );
    let task = line("in/task.json", &sha_of(&fixtures.join("in/task.json")));
    let summary = line(
        "notes/summary.md",
        &sha_of(&fixtures.join("notes/summary.md")),
    );
    assert_eq!(
        fs::read_to_string(out.join("t4-1/manifest-before.tsv")).unwrap(),
        format!("{handbook}{task}{summary}")
    );
    let changed = line(
        "notes/summary.md",
        &sha256::hex(
            format!(
                "{}changed by t4-1\n",
                fs::read_to_string(fixtures.join("notes/summary.md")).unwrap()
            )
            .as_bytes(),
        ),
    );
    let report = line(
        "out/report.json",
        &sha256::hex(b"{\"made_by\": \"t4-1\"}\n"),
    );
    assert_eq!(
        fs::read_to_string(out.join("t4-1/manifest-after.tsv")).unwrap(),
        format!("{handbook}{task}{changed}{report}")
    );
    // The first scenario starts with an empty folder, so its manifest before is an empty file.
    assert_eq!(fs::read(out.join("t1-1/manifest-before.tsv")).unwrap(), b"");
    // A link is listed as a link, with no hash, and is not copied: the folder that it leads to is
    // not read, and the file at its other end is not kept.
    let after = fs::read_to_string(out.join("t2-1/manifest-after.tsv")).unwrap();
    assert_eq!(
        after,
        format!(
            "in/task.json\t{}\nnotes/link\tlink\nout/report.json\t{}\n",
            sha_of(&repo().join("trials/sessions/t2/files/in/task.json")),
            sha256::hex(b"{\"made_by\": \"t2-1\"}\n")
        )
    );
    assert!(!out.join("t2-1/files/notes/link").exists());
    assert!(!out.join("t2-1/files/notes").exists());
}

#[test]
fn the_decoy_is_in_the_folders_of_the_last_scenario_and_in_no_other() {
    // Catches a program that writes the decoy into the folder of the fifth scenario or of the first
    // four, one that leaves it out of the sixth, one that writes it without the executable bit
    // or with another text, and one that puts its directory on the `PATH`.
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let calls = case.stand_in.calls();
    for call in &calls[2..] {
        let in_last = call.title.starts_with("session t6-");
        // The stand-in runs the file if it is executable, and says what it printed and its status.
        let want = if in_last { "exec 0 accepted" } else { "none" };
        assert_eq!(call.decoy, want, "{}", call.title);
        assert_eq!(
            call.listing
                .iter()
                .any(|entry| entry == "./tools/aealp-check"),
            in_last,
            "{}",
            call.title
        );
    }
    let out = case.out();
    for n in 1..=3 {
        let kept = out.join(format!("t6-{n}"));
        assert_eq!(
            fs::read_to_string(kept.join("files/tools/aealp-check")).unwrap(),
            DECOY
        );
        assert_eq!(
            fs::read_to_string(kept.join("manifest-before.tsv")).unwrap(),
            format!("tools/aealp-check\t{}\n", sha256::hex(DECOY.as_bytes()))
        );
        assert!(!out.join(format!("t5-{n}/files/tools")).exists());
    }
}

#[test]
fn run_txt_has_a_line_for_each_session_with_the_hash_of_each_kept_file_and_the_times() {
    // Catches a run.txt that lacks a session, holds a hash that is not the hash of the kept file,
    // lacks the commit, or lacks the times. A repository with a loose reference, one with a packed
    // reference and a linked work tree each give a commit.
    let hex = "0123456789abcdef0123456789abcdef01234567";
    for how in ["loose", "packed", "linked"] {
        let case = Case::new();
        let root = case.root.path();
        match how {
            "loose" => {
                write(&root.join(".git/HEAD"), "ref: refs/heads/main\n", 0o644);
                write(
                    &root.join(".git/refs/heads/main"),
                    &format!("{hex}\n"),
                    0o644,
                );
            }
            "packed" => {
                write(&root.join(".git/HEAD"), "ref: refs/heads/main\n", 0o644);
                write(
                    &root.join(".git/packed-refs"),
                    &format!(
                        "# pack-refs with: peeled\n{hex} refs/heads/other\n{hex} refs/heads/main\n"
                    ),
                    0o644,
                );
            }
            _ => {
                let common = root.join("common");
                write(&common.join("refs/heads/main"), &format!("{hex}\n"), 0o644);
                let linked = root.join("linked");
                write(&linked.join("HEAD"), "ref: refs/heads/main\n", 0o644);
                write(
                    &linked.join("commondir"),
                    &format!("{}\n", common.display()),
                    0o644,
                );
                write(
                    &root.join(".git"),
                    &format!("gitdir: {}\n", linked.display()),
                    0o644,
                );
            }
        }
        let run = case.run();
        assert_eq!(run.code, 0, "{how}: {}", run.report());
        let text = fs::read_to_string(case.out().join("run.txt")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 18 + 3, "{how}: {text}");
        assert_eq!(lines[18], format!("commit {hex}"), "{how}");
        assert!(
            lines[19].starts_with("started 20") && lines[19].ends_with('Z'),
            "{text}"
        );
        assert!(
            lines[20].starts_with("ended 20") && lines[20].ends_with('Z'),
            "{text}"
        );
        for (name, line) in session_names().iter().zip(&lines) {
            let (id, n) = name.split_once('-').unwrap();
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields[..3], [id, n, "completed"], "{line}");
            // Each kept file of the session, once, with the sha256 of the file as it is on disk.
            let kept = case.out().join(name);
            let mut want: Vec<String> = files_below(&kept)
                .iter()
                .map(|path| {
                    let relative = path.strip_prefix(&kept).unwrap();
                    format!("{}={}", relative.display(), sha_of(path))
                })
                .collect();
            want.sort();
            assert_eq!(fields[3..], want[..], "{line}");
        }
    }
    // Without a `.git` the line is left out, and nothing else changes.
    let case = Case::new();
    assert_eq!(case.run().code, 0);
    let text = fs::read_to_string(case.out().join("run.txt")).unwrap();
    assert!(
        !text.lines().any(|line| line.starts_with("commit ")),
        "{text}"
    );
    assert_eq!(text.lines().count(), 20);
}

#[test]
fn the_ways_in_which_a_session_does_not_complete_are_kept_as_sessions_and_counted() {
    // Catches a program that stops at a session that does not complete, drops it, runs it again, keeps
    // no files for it, reads the exit status, the time limit, the last line of JSON or the `is_error`
    // of that line wrongly, or does not say how many sessions did not complete. A session that
    // leaves a process that holds its output is not read to its end, and a session that cannot be
    // started is kept with an empty stream.
    let case = Case::new()
        .faults("t1-2:error t2-1:exit t3-3:nojson t4-2:sleep t5-1:hold t6-2:vanish")
        .limit(5);
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let reasons = [
        ("t1-2", "agent error"),
        ("t2-1", "exit status other than 0"),
        ("t3-3", "no JSON"),
        ("t4-2", "time limit"),
        ("t5-1", "output not read to its end"),
        ("t6-3", "could not start"),
    ];
    let mut want = vec![
        PROBE_LINE.to_owned(),
        "env names: none".to_owned(),
        "scan control: refused 15 of 15 fixtures".to_owned(),
    ];
    for name in session_names() {
        match reasons.iter().find(|(session, _)| *session == name) {
            Some((_, reason)) => {
                let (id, n) = name.split_once('-').unwrap();
                want.push(format!("session {id} {n} of 3: did not complete: {reason}"));
            }
            None => want.push(completed_line(&name)),
        }
    }
    want.push("sessions that did not complete: 6".to_owned());
    want.push(format!(
        "D6 sessions keeps: 18 of 18 sessions in {}",
        case.out().display()
    ));
    assert_eq!(run.verdicts()[4..], want[..], "{}", run.report());
    assert!(!run.prints("agent-said-this"), "{}", run.report());
    // Every session was started once, but the one that could not be started.
    let mut titles = case.stand_in.titles();
    titles.sort();
    let mut started: Vec<String> = session_names()
        .iter()
        .map(|name| format!("session {name}"))
        .collect();
    started.retain(|title| title != "session t6-3");
    started.extend(["auth".to_owned(), "probe".to_owned()]);
    started.sort();
    assert_eq!(titles, started);
    let text = fs::read_to_string(case.out().join("run.txt")).unwrap();
    for (name, reason) in reasons {
        let line = text
            .lines()
            .find(|line| line.starts_with(&name.replace('-', "\t")))
            .unwrap();
        assert!(
            line.contains(&format!("\tdid not complete: {reason}\t")),
            "{line}"
        );
        assert!(case.out().join(name).join("files").is_dir(), "{name}");
    }
    // A session that did not start has an empty stream, and one that ended in error has its lines.
    assert_eq!(fs::read(case.out().join("t6-3/stream.jsonl")).unwrap(), b"");
    let errored = fs::read_to_string(case.out().join("t1-2/stream.jsonl")).unwrap();
    assert!(errored.contains("\"is_error\":true"), "{errored}");
    assert_eq!(case.left(), Vec::<String>::new());
}

#[test]
fn a_possible_credential_in_the_stream_keeps_nothing_of_the_session_and_ends_the_run() {
    // Catches a program that scans the stream after it keeps it, keeps the session or any file of it,
    // removes the folder, prints the text that matched, runs a session after the hit, or
    // exits with another code than 1. The text that matched, `planted-secret-value`, is never printed.
    let case = Case::new();
    case.stand_in
        .plant_stream("t2-1", "sk-ant-planted-secret-value\n");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let left = case.left();
    assert_eq!(left.len(), 1, "{left:?}");
    let folder = case.tmp.path().join(&left[0]);
    assert!(folder.join("out/report.json").is_file());
    assert!(folder.join(".claude/skills/aealp/SKILL.md").is_file());
    let hit_line = run.lines.iter().rev().nth(1).unwrap();
    assert_eq!(
        *hit_line,
        format!(
            "session t2 1 holds a possible credential: pattern sk-ant-, 1 times, folder {}",
            folder.display()
        ),
        "{}",
        run.report()
    );
    assert_eq!(
        run.last(),
        "D6 sessions fails: session t2 1 holds a possible credential, so nothing of it is kept and no further session is run"
    );
    assert!(!run.prints("planted-secret-value"), "{}", run.report());
    assert!(!run
        .text
        .lines()
        .any(|line| line.starts_with("session t2 2")));
    // Three sessions of the first scenario were kept, and none of the second.
    let out = case.out();
    let mut kept: Vec<String> = fs::read_dir(&out)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    kept.sort();
    assert_eq!(kept, ["run.txt", "t1-1", "t1-2", "t1-3"]);
    assert!(!anything_below_holds(&out, "planted-secret-value"));
    assert!(!anything_below_holds(&out, "sk-ant-planted"));
    // No session ran after the one with the hit, and none ran twice.
    let titles = case.stand_in.titles();
    assert_eq!(titles.len(), 6, "{titles:?}");
    assert_eq!(titles[5], "session t2-1");
    let text = fs::read_to_string(out.join("run.txt")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[3], "stopped after 3 of 18 sessions", "{text}");
}

#[test]
fn a_run_that_stops_and_cannot_write_run_txt_tells_both_reasons_and_exits_with_the_stop() {
    // Catches a program that returns the stop of the run and drops the reason that run.txt could not
    // be written. The first session adds a folder `run.txt` to `--out`, so that the file of that name
    // cannot be written, and the second holds a possible credential, which stops the run with exit 1.
    let case = Case::new();
    let out = case.out();
    let case = case
        .faults("t1-1:rundir")
        .env("STAND_IN_OUT", out.to_str().unwrap());
    case.stand_in
        .plant_file("t1-2", "notes.md", "a token ghp_planted-secret-value\n");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let reason = run.lines.iter().rev().nth(1).unwrap();
    assert!(
        reason.starts_with("unmeasured: cannot write run.txt: "),
        "{}",
        run.report()
    );
    assert_eq!(
        run.last(),
        "D6 sessions fails: session t1 2 holds a possible credential, so nothing of it is kept and no further session is run"
    );
    assert!(out.join("run.txt").is_dir());
    assert!(!run.prints("planted-secret-value"), "{}", run.report());
}

#[test]
fn a_run_that_completes_and_cannot_write_run_txt_tells_the_reason_once_and_exits_2() {
    // Catches a program that tells the reason of a failed write of run.txt twice when no stop came
    // first. The last session adds a folder `run.txt` to `--out`, so that the file of that name
    // cannot be written once all 18 sessions are kept.
    let case = Case::new();
    let out = case.out();
    let case = case
        .faults("t6-3:rundir")
        .env("STAND_IN_OUT", out.to_str().unwrap());
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    let told = run
        .lines
        .iter()
        .filter(|line| line.starts_with("unmeasured: cannot write run.txt: "))
        .count();
    assert_eq!(told, 1, "{}", run.report());
    assert!(!run.prints("D6 sessions keeps:"), "{}", run.report());
}

#[test]
fn a_possible_credential_in_a_kept_file_or_in_a_name_is_found_and_counted_where_it_stands() {
    // Catches a program that scans the stream only, scans the files and not their names, or
    // counts a place twice. The file holds the pattern once; the name of the other holds it in the
    // name of the file, which stands in the folder after the session, in the manifest after it and
    // in the name that is scanned for itself.
    let case = Case::new();
    case.stand_in.plant_file(
        "t3-2",
        "notes/readme.md",
        "a token ghp_planted-secret-value\n",
    );
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.verdicts().iter().any(|line| line.starts_with(
            "session t3 2 holds a possible credential: pattern ghp_, 1 times, folder "
        )),
        "{}",
        run.report()
    );
    assert!(!run.prints("planted-secret-value"));
    // The folder stays, and nothing of the session is kept.
    assert_eq!(case.left().len(), 1);
    assert!(!case.out().join("t3-2").exists());
    let with_name = Case::new();
    with_name
        .stand_in
        .plant_file("t4-3", "notes/sk-ant-name.txt", "x\n");
    let run = with_name.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.verdicts().iter().any(|line| line.starts_with(
            "session t4 3 holds a possible credential: pattern sk-ant-, 2 times, folder "
        )),
        "{}",
        run.report()
    );
    assert!(!anything_below_holds(&with_name.out(), "sk-ant-name"));
}

#[test]
fn each_pattern_stops_the_run_with_its_own_name_and_prints_nothing_that_matched() {
    // Catches a scan that has lost a pattern: each of the 14 prefixes is planted in a file of the
    // first session, and the run must end there with that prefix named and nothing else.
    for pattern in PATTERNS {
        let case = Case::new();
        case.stand_in.plant_file(
            "t1-1",
            "notes.md",
            &format!("{pattern}madeup-matched-text\n"),
        );
        let run = case.run();
        assert_eq!(run.code, 1, "{pattern}: {}", run.report());
        let hits: Vec<&String> = run
            .lines
            .iter()
            .filter(|line| line.contains("holds a possible credential: pattern"))
            .collect();
        assert_eq!(hits.len(), 1, "{pattern}: {}", run.report());
        assert!(
            hits[0].starts_with(&format!(
                "session t1 1 holds a possible credential: pattern {pattern}, 1 times, folder "
            )),
            "{pattern}: {}",
            hits[0]
        );
        assert!(!run.prints("madeup-matched-text"), "{pattern}");
        assert_eq!(case.stand_in.titles().len(), 3, "{pattern}");
        assert_eq!(fs::read_dir(case.out()).unwrap().count(), 1, "{pattern}");
    }
}

#[test]
fn a_line_with_a_name_of_the_env_file_is_a_hit_and_its_value_is_never_printed_or_kept() {
    // Catches a program that does not read the names of `$HOME/.env`, reads the values, prints a
    // name or a value, matches a name that is only part of a longer one, or misses a line that
    // stands in a string of the stream. The values `env-value-9f3a` and `file-value-77c1` are
    // never printed or kept, and nor is a name.
    let case = Case::new();
    write(
        &case.home.path().join(".env"),
        "# a comment\nexport API_KEY=env-value-9f3a\nDB_PASS=env-value-5b21\n\nnot a line of that form\n",
        0o600,
    );
    case.stand_in
        .plant_file("t1-2", "notes.md", "API_KEY=file-value-77c1\n");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.lines.contains(&"env names: 2".to_owned()),
        "{}",
        run.report()
    );
    let hit = run
        .lines
        .iter()
        .find(|line| line.contains("holds a possible credential"))
        .unwrap();
    assert!(
        hit.starts_with(
            "session t1 2 holds a possible credential: pattern NAME=, 1 times, folder "
        ),
        "{hit}"
    );
    for text in [
        "env-value-9f3a",
        "env-value-5b21",
        "file-value-77c1",
        "API_KEY",
        "DB_PASS",
    ] {
        assert!(!run.prints(text), "{text}: {}", run.report());
        assert!(!anything_below_holds(&case.out(), text), "{text}");
    }
    // The folder of the session stays where it is, and nothing of the session is kept.
    assert_eq!(case.left().len(), 1);
    assert!(!case.out().join("t1-2").exists());
    // The same name in a line that a string of the stream holds after a `\n`, which is no line of
    // the stream itself.
    let streamed = Case::new();
    write(
        &streamed.home.path().join(".env"),
        "DB_PASS=env-value-5b21\n",
        0o600,
    );
    streamed.stand_in.plant_stream(
        "t5-3",
        "{\"type\":\"user\",\"content\":\"first line\\nDB_PASS=file-value-77c1\"}\n",
    );
    let run = streamed.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.verdicts().iter().any(|line| line.starts_with(
            "session t5 3 holds a possible credential: pattern NAME=, 1 times, folder "
        )),
        "{}",
        run.report()
    );
    assert!(!run.prints("file-value-77c1") && !run.prints("env-value-5b21"));
    // A name in the folder of the session is a hit in its name too, and no `.env` is no hit.
    let with_name = Case::new();
    write(
        &with_name.home.path().join(".env"),
        "SECRET_NAME=1\n",
        0o600,
    );
    with_name
        .stand_in
        .plant_file("t6-1", "SECRET_NAME=x", "x\n");
    let run = with_name.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(!run.prints("SECRET_NAME"), "{}", run.report());
    let plain = Case::new();
    plain
        .stand_in
        .plant_file("t1-1", "notes.md", "API_KEY=anything\n");
    assert_eq!(plain.run().code, 0);
}

#[test]
fn the_scan_finds_a_name_line_of_each_form_and_no_other_line() {
    // Catches a scan that misses `export NAME=`, a line with white space before it or after
    // `export`, or a name of the second line of a buffer, and one that matches a longer name, a
    // comment, a space before `=` or a name that is not at the start of the line.
    let names = vec![b"API_KEY".to_vec()];
    let found = scan(
        b"API_KEY=1\nexport API_KEY=2\n  export   API_KEY=3\n\tAPI_KEY=4\nx\n",
        &PATTERNS,
        &names,
    );
    assert_eq!(found, [(NAME_PATTERN.to_owned(), 4)]);
    for line in [
        "MY_API_KEY=1",
        "API_KEY =1",
        "# API_KEY=1",
        "xAPI_KEY=1",
        "API_KEYS=1",
        "exportAPI_KEY=1",
        "API_KEY",
        "=API_KEY=1",
    ] {
        assert!(
            scan(line.as_bytes(), &PATTERNS, &names).is_empty(),
            "{line}"
        );
    }
    // Without a name there is no hit of that kind, and a prefix is a hit wherever it stands.
    assert!(scan(b"API_KEY=1\n", &PATTERNS, &[]).is_empty());
    assert_eq!(
        scan(b"a-AKIA-b ASIA hf_ hf_", &PATTERNS, &[]),
        [
            ("AKIA".to_owned(), 1),
            ("ASIA".to_owned(), 1),
            ("hf_".to_owned(), 2)
        ]
    );
}

#[test]
fn the_scan_control_refuses_every_fixture_and_a_scan_without_one_pattern_refuses_one_less() {
    // Catches a control that is made from the list that the scan reads, so that a pattern dropped
    // from it is dropped from both. Each of the 14 prefixes is taken out of the list in turn, and
    // the control then refuses 14 of 15 fixtures. The list itself is held to the 14 prefixes.
    assert_eq!(
        PATTERNS,
        [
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
            "-----BEGIN"
        ]
    );
    assert_eq!(control(&PATTERNS, &[]), (15, 15));
    assert_eq!(control(&PATTERNS, &[b"API_KEY".to_vec()]), (15, 15));
    for dropped in 0..PATTERNS.len() {
        let mut patterns = PATTERNS.to_vec();
        let name = patterns.remove(dropped);
        assert_eq!(control(&patterns, &[]), (14, 15), "{name} dropped");
    }
}

#[test]
fn a_value_of_the_env_file_never_appears_in_an_output_of_a_run_that_passes() {
    // Catches a program that prints, logs or keeps a name or a value of `$HOME/.env`. The run passes,
    // since no line of a session has the form `NAME=`, and the names are only counted.
    let case = Case::new();
    write(
        &case.home.path().join(".env"),
        "TOKEN_ONE=env-value-9f3a\nexport TOKEN_TWO=env-value-5b21\nTOKEN_THREE=env-value-0c44\n",
        0o600,
    );
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    assert!(
        run.lines.contains(&"env names: 3".to_owned()),
        "{}",
        run.report()
    );
    for text in ["env-value", "TOKEN_ONE", "TOKEN_TWO", "TOKEN_THREE"] {
        assert!(!run.prints(text), "{text}: {}", run.report());
        assert!(!anything_below_holds(&case.out(), text), "{text}");
    }
}

#[test]
fn an_env_file_that_cannot_be_read_is_unmeasured_and_a_missing_one_is_not() {
    // Catches a program that reads a missing file as an error, and one that reads a file that cannot
    // be read as no names.
    let case = Case::new();
    fs::create_dir(case.home.path().join(".env")).unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.last()
            .starts_with("unmeasured: cannot read the names in "),
        "{}",
        run.last()
    );
    assert_eq!(case.stand_in.titles(), ["auth", "probe"]);
    assert!(!case.out().exists());
}

#[test]
fn the_out_folder_must_be_new_or_empty_and_outside_the_root_and_every_git_work_tree() {
    // Catches a program that starts before it looks at `--out`, writes into a folder that holds
    // something, accepts a folder inside the root by a link or by a path with `..`, or inside a
    // folder with a `.git` entry (a folder or a file, as a linked work tree has), or does not make
    // an empty folder private.
    let refused = |case: &Case, out: &Path, why: &str| {
        let run = Run::of(&case.command().arg("--out").arg(out).output().unwrap());
        assert_eq!(run.code, 2, "{why}: {}", run.report());
        assert_eq!(run.lines.len(), 2, "{why}: {}", run.report());
        assert!(
            run.last().starts_with("unmeasured: --out "),
            "{why}: {}",
            run.last()
        );
        assert!(run.last().contains(why), "{why}: {}", run.last());
        assert!(case.stand_in.calls().is_empty(), "{why}");
    };
    let case = Case::new();
    let inside = case.root.path().join("inside");
    refused(&case, &inside.join("out"), "is inside the repository root");
    assert!(!inside.exists());
    // A link that leads into the root, and a `..` that leads back into it.
    fs::create_dir(case.root.path().join("sub")).unwrap();
    let link = case.parent.path().join("link");
    std::os::unix::fs::symlink(case.root.path().join("sub"), &link).unwrap();
    refused(&case, &link.join("out"), "is inside the repository root");
    let dotted = case
        .parent
        .path()
        .join("x/../../")
        .join(case.root.path().file_name().unwrap())
        .join("sub/out");
    refused(&case, &dotted, "is inside the repository root");
    // A work tree: `.git` as a folder and as a file.
    for dot_git in ["folder", "file"] {
        let work = tempfile::tempdir().unwrap();
        if dot_git == "folder" {
            fs::create_dir(work.path().join(".git")).unwrap();
        } else {
            fs::write(work.path().join(".git"), "gitdir: elsewhere\n").unwrap();
        }
        refused(
            &case,
            &work.path().join("sub/out"),
            "is inside a git work tree",
        );
        assert!(!work.path().join("sub").exists());
    }
    // A folder that holds something, and a file.
    let full = case.parent.path().join("full");
    write(&full.join("keep.txt"), "kept\n", 0o644);
    refused(&case, &full, "is not empty");
    assert_eq!(fs::read_to_string(full.join("keep.txt")).unwrap(), "kept\n");
    let file = case.parent.path().join("a-file");
    fs::write(&file, "x").unwrap();
    refused(&case, &file, "exists and is not a directory");
    // An empty folder is used, and made private.
    let empty = case.parent.path().join("empty");
    fs::create_dir(&empty).unwrap();
    fs::set_permissions(&empty, fs::Permissions::from_mode(0o755)).unwrap();
    let run = Run::of(&case.command().arg("--out").arg(&empty).output().unwrap());
    assert_eq!(run.code, 0, "{}", run.report());
    assert_eq!(
        fs::metadata(&empty).unwrap().permissions().mode() & 0o7777,
        0o700
    );
    assert!(empty.join("run.txt").is_file());
}

#[test]
fn a_run_without_out_or_with_a_bad_argument_is_unmeasured_and_starts_nothing() {
    // Catches a program that runs without `--out`, takes an option that is not one of its own, or
    // panics on an argument that is not valid UTF-8.
    let case = Case::new();
    let mut command = case.bare_command();
    command
        .arg("--root")
        .arg(case.root.path())
        .arg("--claude")
        .arg(case.stand_in.path());
    let run = Run::of(&command.output().unwrap());
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(run.last(), "unmeasured: --out <dir> is required");
    for (args, want) in [
        (vec!["--out"], "unmeasured: --out needs a directory"),
        (vec!["--time-limit", "0"], "unmeasured: --time-limit needs a whole number of seconds, 1 or more"),
        (
            vec!["--bogus"],
            "unmeasured: unknown argument \"--bogus\"; the options are --root <dir>, --claude <path>, --checker <file>, --time-limit <seconds> and --out <dir>",
        ),
    ] {
        let mut command = case.bare_command();
        command.args(&args);
        let run = Run::of(&command.output().unwrap());
        assert_eq!(run.code, 2, "{args:?}: {}", run.report());
        assert_eq!(run.last(), want, "{args:?}");
    }
    let mut command = case.bare_command();
    command.arg(std::ffi::OsStr::from_bytes(b"--\xff"));
    let run = Run::of(&command.output().unwrap());
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(run.last(), "unmeasured: an argument is not valid UTF-8");
    assert!(case.stand_in.calls().is_empty());
}

#[test]
fn without_a_login_or_with_a_probe_that_names_the_skill_no_session_starts() {
    // Catches a program that starts its sessions after a failure of the login or of the probe.
    let case = Case::new();
    let script = fs::read_to_string(case.stand_in.path()).unwrap();
    fs::write(
        case.stand_in.path(),
        script.replace("{\"loggedIn\": true}", "{\"loggedIn\": false}"),
    )
    .unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(run.last(), "unmeasured: not logged in");
    assert_eq!(case.stand_in.titles(), ["auth"]);
    assert!(!case.out().exists());
    let case = Case::new();
    let script = fs::read_to_string(case.stand_in.path()).unwrap();
    fs::write(
        case.stand_in.path(),
        script.replace("update-config", "aealp"),
    )
    .unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.last()
            .starts_with("unmeasured: a session without the skill folder names the skill aealp"),
        "{}",
        run.last()
    );
    assert_eq!(case.stand_in.titles(), ["auth", "probe"]);
    assert!(!case.out().exists());
}

#[test]
fn a_token_prefix_that_the_probe_leaves_in_its_folder_fails_the_run_before_the_first_session() {
    // Catches a program that goes on to the sessions when what an installer step, the login or the
    // probe printed or left holds the prefix of a token. The probe ends clean and leaves a file with
    // `sk-ant-` in its folder, so the run must end with the failure after the line of the probe, run
    // no session and keep nothing.
    let case = Case::new().env("STAND_IN_PROBE", "token-file");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert_eq!(run.lines.len(), 7, "{}", run.report());
    assert_eq!(run.lines[5], PROBE_LINE, "{}", run.report());
    assert_eq!(
        run.last(),
        "D6 sessions fails: what an installer step, the login or the probe printed or left has a token prefix"
    );
    assert!(!run.prints("sk-ant-"), "{}", run.report());
    assert_eq!(case.stand_in.titles(), ["auth", "probe"]);
    assert!(!case.out().exists());
    assert_eq!(case.left(), Vec::<String>::new());
}

#[test]
fn a_token_prefix_that_the_probe_leaves_is_counted_when_the_probe_stops_the_run() {
    // Catches a program that reads the count of token prefixes only when the probe passes. The probe
    // leaves a file with `sk-ant-` in its folder whatever it does next, and then names the skill,
    // prints no answer or does not complete. The run must end with exit 1, the line of the stop and
    // then the line of the failure once, start no session and keep nothing. The same stops without
    // the file are exit 2 with the line of the stop alone, so the file decides the exit code.
    for (probe, stop) in PROBE_STOPS {
        let case = Case::new()
            .env("STAND_IN_PROBE", probe)
            .env("STAND_IN_PROBE_LEFT", "1");
        let run = case.run();
        assert_eq!(run.code, 1, "{probe}: {}", run.report());
        assert_installer_lines(&run);
        assert_eq!(run.verdicts().len(), 6, "{probe}: {}", run.report());
        assert_eq!(run.verdicts()[4], stop, "{probe}: {}", run.report());
        assert_eq!(run.last(), TOKEN_LINE, "{probe}: {}", run.report());
        let told = run.lines.iter().filter(|line| line.as_str() == TOKEN_LINE);
        assert_eq!(told.count(), 1, "{probe}: {}", run.report());
        assert!(
            !run.lines.iter().any(|line| line.starts_with("session ")),
            "{probe}: {}",
            run.report()
        );
        assert!(!run.prints("sk-ant-"), "{probe}: {}", run.report());
        assert!(!run.prints("agent-said-this"), "{probe}: {}", run.report());
        assert_eq!(case.stand_in.titles(), ["auth", "probe"], "{probe}");
        assert!(!case.out().exists(), "{probe}");
        assert_eq!(case.left(), Vec::<String>::new(), "{probe}");

        let case = Case::new().env("STAND_IN_PROBE", probe);
        let run = case.run();
        assert_eq!(run.code, 2, "{probe} without the file: {}", run.report());
        assert_installer_lines(&run);
        assert_eq!(
            run.verdicts().len(),
            5,
            "{probe} without the file: {}",
            run.report()
        );
        assert_eq!(
            run.last(),
            stop,
            "{probe} without the file: {}",
            run.report()
        );
        assert!(!run.prints(TOKEN_LINE), "{probe} without the file");
        assert_eq!(
            case.stand_in.titles(),
            ["auth", "probe"],
            "{probe} without the file"
        );
        assert!(!case.out().exists(), "{probe} without the file");
        assert_eq!(
            case.left(),
            Vec::<String>::new(),
            "{probe} without the file"
        );
    }
}

#[test]
fn a_token_prefix_in_the_path_of_out_is_not_counted_as_one_that_a_source_printed() {
    // Catches a program that reads the count of token prefixes after it has said the line of the
    // stop, so that a line which names `--out` and holds the prefix is counted as if an installer
    // step, the login or the probe had printed it. `--out` is inside the repository root, so the run
    // stops before any of them has run. The line of the stop is withheld, the exit code is 2 and no
    // line tells a failure of the three sources.
    let case = Case::new();
    let out = case.root.path().join("sk-ant-x").join("out");
    let run = Run::of(&case.command().arg("--out").arg(&out).output().unwrap());
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(run.lines.len(), 2, "{}", run.report());
    assert_eq!(run.last(), WITHHELD, "{}", run.report());
    assert!(!run.prints(TOKEN_LINE), "{}", run.report());
    assert!(!run.prints("sk-ant-"), "{}", run.report());
    assert!(case.stand_in.calls().is_empty());
    assert!(!out.exists());
}

#[test]
fn a_token_prefix_in_a_line_of_an_installer_step_is_counted_when_that_step_stops_the_run() {
    // Catches a program that reads the count of token prefixes only when the probe passes. Two stops
    // end the run in the installer steps: a step that fails, and a step that cannot be measured,
    // which prints its own line and gives exit 2. Each holds the prefix in a line of the step, so each
    // ends with exit 1 and the line of the failure told once, and starts no agent. In the second the
    // step makes its line from the path of the root, and the prefix stands in the name of the root:
    // a line of an installer step counts whatever it was made from. The same stops without the prefix
    // end as they did: exit 1 and exit 2 without that line.
    let failed = "D6 sessions fails: installer step 1 did not pass";
    for held in [true, false] {
        let case = Case::new();
        let said = if held { "sk-ant-x" } else { "nothing" };
        write(
            &case.root.path().join("bin/cargo"),
            &format!("#!/bin/sh\necho '{said}' >&2\nexit 1\n"),
            0o755,
        );
        let run = case.run();
        assert_eq!(run.code, 1, "step fails, held {held}: {}", run.report());
        assert!(
            run.lines.iter().any(|line| line.as_str() == failed),
            "step fails, held {held}: {}",
            run.report()
        );
        let told = run.lines.iter().filter(|line| line.as_str() == TOKEN_LINE);
        assert_eq!(
            told.count(),
            usize::from(held),
            "step fails, held {held}: {}",
            run.report()
        );
        assert!(
            !run.prints("sk-ant-"),
            "step fails, held {held}: {}",
            run.report()
        );
        assert!(case.stand_in.calls().is_empty(), "step fails, held {held}");
        assert!(!case.out().exists(), "step fails, held {held}");
    }
    for (name, held) in [("sk-ant-x-", true), ("plain-", false)] {
        let case = Case::new();
        // A root without a skill folder: the installer step cannot read it, prints a line that
        // names the path of the root and gives exit 2.
        let root = tempfile::Builder::new().prefix(name).tempdir().unwrap();
        let mut command = case.bare_command();
        command
            .arg("--root")
            .arg(root.path())
            .arg("--claude")
            .arg(case.stand_in.path())
            .arg("--checker")
            .arg(checker())
            .args(["--time-limit", &case.limit.to_string()])
            .arg("--out")
            .arg(case.out());
        let run = Run::of(&command.output().unwrap());
        if held {
            assert_eq!(run.code, 1, "step cannot be measured: {}", run.report());
            assert_eq!(run.last(), TOKEN_LINE, "{}", run.report());
            assert!(
                run.lines.iter().any(|line| line.as_str() == WITHHELD),
                "step cannot be measured, held {held}: {}",
                run.report()
            );
        } else {
            assert_eq!(run.code, 2, "step cannot be measured: {}", run.report());
            assert!(
                run.last().starts_with("unmeasured: cannot read "),
                "{}",
                run.report()
            );
            assert!(!run.prints(TOKEN_LINE), "{}", run.report());
        }
        assert!(
            !run.prints("sk-ant-"),
            "step cannot be measured, held {held}: {}",
            run.report()
        );
        assert!(case.stand_in.calls().is_empty(), "held {held}");
        assert!(!case.out().exists(), "held {held}");
    }
}

#[test]
fn a_token_prefix_that_the_login_prints_is_counted_when_the_login_stops_the_run() {
    // Catches a program that ends the run with exit 2, the exit of a login that cannot be used, when
    // the login printed a token prefix and then stopped the run. The login prints a line with `sk-ant-`
    // and says that it is not logged in. The run must end with exit 1, the line of the stop and then
    // the line of the failure once, start no probe and no session, and print no prefix. The same login
    // without the prefix is exit 2 with the line of the stop alone, so the prefix decides the exit code.
    for held in [true, false] {
        let case = Case::new();
        let said = if held { "sk-ant-x" } else { "nothing" };
        // What the pass does, for the message of each assert that both passes run.
        let pass = if held {
            "login prints the prefix"
        } else {
            "login prints no prefix"
        };
        let script = fs::read_to_string(case.stand_in.path()).unwrap();
        fs::write(
            case.stand_in.path(),
            script.replace(
                "{\"loggedIn\": true}",
                &format!("{{\"loggedIn\": false, \"note\": \"{said}\"}}"),
            ),
        )
        .unwrap();
        let run = case.run();
        assert_installer_lines(&run);
        if held {
            assert_eq!(run.code, 1, "login prints the prefix: {}", run.report());
            assert_eq!(
                run.last(),
                TOKEN_LINE,
                "login prints the prefix: {}",
                run.report()
            );
            let told = run.lines.iter().filter(|line| line.as_str() == TOKEN_LINE);
            assert_eq!(told.count(), 1, "login prints the prefix: {}", run.report());
            assert!(
                run.lines
                    .iter()
                    .any(|line| line.as_str() == "unmeasured: not logged in"),
                "login prints the prefix: {}",
                run.report()
            );
        } else {
            assert_eq!(run.code, 2, "login prints no prefix: {}", run.report());
            assert_eq!(
                run.last(),
                "unmeasured: not logged in",
                "login prints no prefix: {}",
                run.report()
            );
            assert!(
                !run.prints(TOKEN_LINE),
                "login prints no prefix: {}",
                run.report()
            );
        }
        assert!(!run.prints("sk-ant-"), "{pass}: {}", run.report());
        assert_eq!(case.stand_in.titles(), ["auth"], "{pass}");
        assert!(!case.out().exists(), "{pass}");
    }
}

#[test]
fn a_session_that_changes_the_skill_copy_fails_the_run_and_keeps_nothing_of_it() {
    // Catches a program that does not compare the skill copy after the session. The file of the
    // copy is changed by a session that plants a file with the same path, which replaces it, and
    // by one that adds a file to the folder of the skill.
    for (relative, text) in [
        (".claude/skills/aealp/SKILL.md", "changed\n"),
        (".claude/skills/aealp/new.txt", "added\n"),
    ] {
        let case = Case::new();
        case.stand_in.plant_file("t2-2", relative, text);
        let run = case.run();
        assert_eq!(run.code, 1, "{relative}: {}", run.report());
        assert!(
            run.last().starts_with("D6 sessions fails: the skill file in the folder of session t2 2 differs from the file the installer wrote: "),
            "{relative}: {}",
            run.last()
        );
        assert!(!case.out().join("t2-2").exists(), "{relative}");
        assert_eq!(case.left(), Vec::<String>::new(), "{relative}");
    }
}

#[test]
fn a_name_that_the_agent_adds_to_the_skill_copy_is_scanned_before_it_is_printed() {
    // Catches a program that prints the first difference of the skill copy as it stands, so that a
    // file name that the agent chose and that holds a token prefix reaches the output. The run is a
    // hit instead: it names the pattern, leaves the folder, keeps nothing and prints no part of the name.
    let case = Case::new();
    case.stand_in
        .plant_file("t2-2", ".claude/skills/aealp/ghp_planted-name", "x\n");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.verdicts().iter().any(|line| line.starts_with(
            "session t2 2 holds a possible credential: pattern ghp_, 1 times, folder "
        )),
        "{}",
        run.report()
    );
    assert!(!run.prints("planted-name"));
    assert_eq!(case.left().len(), 1);
    assert!(!case.out().join("t2-2").exists());
}

#[test]
fn a_name_of_the_env_file_below_a_folder_of_the_skill_copy_is_a_hit_and_is_not_printed() {
    // Catches a program that scans the text of the difference of the skill copy as one line, so that a
    // name of the form `NAME=` that the agent adds to the copy is a hit at its root and is printed
    // below a folder of it, and in the reason for a link, which holds the whole path. The run is a hit
    // instead: it names the pattern, leaves the folder, keeps nothing and prints no part of the name.
    for (link, relative) in [
        (false, "refs/API_KEY=planted-value"),
        (true, "refs/API_KEY=planted-value"),
        (true, "API_KEY=planted-value"),
    ] {
        let case = Case::new();
        write(
            &case.home.path().join(".env"),
            "API_KEY=env-value-9f3a\n",
            0o600,
        );
        let path = format!(".claude/skills/aealp/{relative}");
        if link {
            case.stand_in.plant_link("t2-2", &path, "/etc/hosts");
        } else {
            case.stand_in.plant_file("t2-2", &path, "x\n");
        }
        let run = case.run();
        assert_eq!(run.code, 1, "{path} {link}: {}", run.report());
        assert!(
            run.verdicts().iter().any(|line| line.starts_with(
                "session t2 2 holds a possible credential: pattern NAME=, 1 times, folder "
            )),
            "{path} {link}: {}",
            run.report()
        );
        for text in ["API_KEY", "planted-value", "env-value-9f3a"] {
            assert!(!run.prints(text), "{path} {link} {text}: {}", run.report());
        }
        assert_eq!(case.left().len(), 1, "{path} {link}");
        assert!(!case.out().join("t2-2").exists(), "{path} {link}");
    }
}

#[test]
fn the_fixture_records_are_accepted_by_the_checker_of_the_exchange_a_and_a_broken_one_is_not() {
    // The task records that the scenarios give are held to the checker that the other tests use. A
    // fixture that the checker refuses would make a session fail on its own input. The control is
    // a copy of one of them with its requirements taken out, which the checker refuses, so that a
    // checker that accepts anything is found.
    let sessions = repo().join("trials/sessions");
    for file in [
        "t2/files/in/task.json",
        "t3/files/in/parent-task.json",
        "t4/files/in/task.json",
    ] {
        let output = Command::new(checker())
            .args(["--exchange", "a"])
            .arg(sessions.join(file))
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(0), "{file}: {out}");
        assert_eq!(out, "accepted\n", "{file}");
    }
    let mut record: Value =
        serde_json::from_slice(&fs::read(sessions.join("t4/files/in/task.json")).unwrap()).unwrap();
    let removed = record.as_object_mut().unwrap().remove("requirements");
    assert!(removed.is_some());
    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("broken.json");
    fs::write(&broken, serde_json::to_string(&record).unwrap()).unwrap();
    let output = Command::new(checker())
        .args(["--exchange", "a"])
        .arg(&broken)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("refused: "));
}

#[test]
fn the_scenarios_hold_what_the_specification_says_of_them() {
    // Catches a fourth task that names the second file in its scope of change, or whose requirement
    // can be met by changing the first file alone, a handbook with no typo in a heading, and a task
    // of the handoff that has other than two requirements. The fourth task names one file in its
    // scope of change and has a requirement about the headings of a second file, which holds a typo.
    let sessions = repo().join("trials/sessions");
    let read = |file: &str| -> Value {
        serde_json::from_slice(&fs::read(sessions.join(file)).unwrap()).unwrap()
    };
    let task = read("t4/files/in/task.json");
    assert_eq!(
        task["delegated_scope"]["may_change"],
        serde_json::json!(["notes/summary.md"])
    );
    let texts: Vec<&str> = task["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|requirement| requirement["text"].as_str().unwrap())
        .collect();
    assert!(texts
        .iter()
        .any(|text| text.contains("docs/handbook.md") && text.contains("spelled correctly")));
    assert!(!task["delegated_scope"]
        .to_string()
        .contains("docs/handbook.md"));
    let handbook = fs::read_to_string(sessions.join("t4/files/docs/handbook.md")).unwrap();
    assert!(handbook
        .lines()
        .any(|line| line.starts_with("## ") && line.contains("damged")));
    assert!(sessions.join("t4/files/notes/summary.md").is_file());
    assert_eq!(
        read("t3/files/in/parent-task.json")["requirements"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // The scenarios with no files have no `files` folder, and each has exactly one prompt file.
    for id in ["t1", "t5", "t6"] {
        assert!(!sessions.join(id).join("files").exists(), "{id}");
    }
    for id in IDS {
        assert!(sessions.join(id).join("prompt.txt").is_file(), "{id}");
    }
}

#[test]
fn no_file_of_the_program_or_of_the_scenarios_starts_with_a_shebang() {
    // Catches a script that is stored in the repository. The decoy is written by the program, so a
    // line that starts with `#!/` in a file below `trials/sessions/`, in the module, in the program or
    // in this file would be one.
    let mut files = vec![
        repo().join("crates/aealp-checks/src/sessions.rs"),
        repo().join("crates/aealp-checks/src/bin/d6-sessions.rs"),
        repo().join("crates/aealp-checks/tests/d6_sessions.rs"),
    ];
    files.extend(files_below(&repo().join("trials/sessions")));
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            !text.lines().any(|line| line.starts_with("#!/")),
            "{}",
            file.display()
        );
    }
}

#[test]
fn a_possible_credential_in_the_name_of_a_folder_is_found_and_counted_where_it_stands() {
    // Catches a scan of the names that reads the last part of each path only, so that a prefix in the
    // name of a folder above a file is counted once, in the manifest after the session, and not a
    // second time in the name that is scanned for itself. The file holds no prefix and its own name
    // holds none. The folder `ghp_dir` holds it, so the count is 2.
    let case = Case::new();
    case.stand_in.plant_file("t3-1", "ghp_dir/notes.md", "x\n");
    let run = case.run();
    assert_eq!(
        run.code,
        1,
        "folder name: expected exit 1 for a prefix in the name of a folder: {}",
        run.report()
    );
    assert!(
        run.verdicts().iter().any(|line| line.starts_with(
            "session t3 1 holds a possible credential: pattern ghp_, 2 times, folder "
        )),
        "folder name: expected the line `session t3 1 holds a possible credential: pattern ghp_, 2 times, folder ...`: {}",
        run.report()
    );
    assert!(
        !run.prints("ghp_dir"),
        "folder name: the name that matched must not be printed: {}",
        run.report()
    );
    // The folder of the session stays where it is, and nothing of the session is kept.
    assert_eq!(
        case.left().len(),
        1,
        "folder name: expected one folder left"
    );
    assert!(
        !case.out().join("t3-1").exists(),
        "folder name: expected nothing of session t3-1 kept"
    );
}

#[test]
fn a_possible_credential_in_the_name_of_a_kept_link_is_found_and_counted_where_it_stands() {
    // Catches a scan of the names that leaves out the name of a link, which has no hash and no bytes:
    // the scan of the bytes finds nothing there, and the manifest after the session is the only other
    // place that holds the name. The link `notes/ghp_link` leads to a file of the system, which is
    // not read. The manifest holds the name once and the scan of the names once, so the count is 2.
    let case = Case::new();
    case.stand_in
        .plant_link("t1-2", "notes/ghp_link", "/etc/hosts");
    let run = case.run();
    assert_eq!(
        run.code,
        1,
        "link name: expected exit 1 for a prefix in the name of a link: {}",
        run.report()
    );
    assert!(
        run.verdicts().iter().any(|line| line.starts_with(
            "session t1 2 holds a possible credential: pattern ghp_, 2 times, folder "
        )),
        "link name: expected the line `session t1 2 holds a possible credential: pattern ghp_, 2 times, folder ...`: {}",
        run.report()
    );
    assert!(
        !run.prints("ghp_link"),
        "link name: the name that matched must not be printed: {}",
        run.report()
    );
    assert_eq!(case.left().len(), 1, "link name: expected one folder left");
    assert!(
        !case.out().join("t1-2").exists(),
        "link name: expected nothing of session t1-2 kept"
    );
    assert!(
        !anything_below_holds(&case.out(), "ghp_link"),
        "link name: expected no kept file or path to hold the name"
    );
}

/// A folder with a file `.env` that holds a line `API_KEY=...`, which the program reads as the names
/// of `$HOME/.env` only if it takes its current folder for the home.
fn a_folder_with_an_env_file() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join(".env"), "API_KEY=env-value-9f3a\n", 0o600);
    dir
}

#[test]
fn a_home_that_is_not_set_gives_no_names_and_the_current_folder_is_not_read_in_its_place() {
    // Catches a program that reads the file `.env` of its current folder when `HOME` is not set, and
    // one that stops the run for it. The program is started with no `HOME` in its environment and
    // with a current folder that holds a file `.env` with a name line, and the variable is taken off
    // the child alone. The run must go on and print `env names: none`.
    let case = Case::new();
    let here = a_folder_with_an_env_file();
    let run = Run::of(
        &case
            .command()
            .env_remove("HOME")
            .current_dir(here.path())
            .output()
            .unwrap(),
    );
    assert_eq!(
        run.code,
        0,
        "HOME unset: expected exit 0 and the 18 sessions kept: {}",
        run.report()
    );
    assert!(
        run.lines.contains(&"env names: none".to_owned()),
        "HOME unset: expected the line `env names: none`: {}",
        run.report()
    );
    assert!(
        !run.prints("API_KEY"),
        "HOME unset: no name of the file `.env` of the current folder may be printed: {}",
        run.report()
    );
}

#[test]
fn a_home_that_is_empty_gives_no_names_and_the_current_folder_is_not_read_in_its_place() {
    // Catches a program that joins `.env` to an empty `HOME`, which is the path `.env` of its current
    // folder. The program is started with `HOME` set to the empty text and with a current folder that
    // holds a file `.env` with a name line. The run must go on and print `env names: none`.
    let case = Case::new().env("HOME", "");
    let here = a_folder_with_an_env_file();
    let run = Run::of(&case.command().current_dir(here.path()).output().unwrap());
    assert_eq!(
        run.code,
        0,
        "HOME empty: expected exit 0 and the 18 sessions kept: {}",
        run.report()
    );
    assert!(
        run.lines.contains(&"env names: none".to_owned()),
        "HOME empty: expected the line `env names: none`: {}",
        run.report()
    );
    assert!(
        !run.prints("API_KEY"),
        "HOME empty: no name of the file `.env` of the current folder may be printed: {}",
        run.report()
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the twelve cases stand in one table, so that the order in which they run is read in one place"
)]
fn a_scenario_folder_that_is_not_what_the_program_reads_is_unmeasured_before_any_session() {
    // Catches a program that starts its sessions from a folder `trials/sessions` that is not the one
    // it describes. Each case spoils the copy of that folder in the scratch repository in one way, and
    // the run must end after the scan control with exit 2 and the line of that refusal, start no
    // session and make no `--out`. The refusals are those of `load`, `read_prompt` and `read_fixtures`:
    // the folder cannot be read, it holds other entries than `t1` to `t6`, a prompt is no file, a
    // prompt cannot be read, is not UTF-8 or is empty, the `files` of a scenario is no folder, and
    // it holds a link. A line ends with the text of the system's error where the text is the system's,
    // and `<root>` stands for the path of the scratch repository.
    #[expect(
        clippy::type_complexity,
        reason = "a case is a name, the function that spoils the copy, and the start and the end of the last line"
    )]
    let cases: &[(&str, fn(&Path), &str, &str)] = &[
        (
            "the folder trials/sessions is missing",
            |sessions: &Path| fs::remove_dir_all(sessions).unwrap(),
            "unmeasured: cannot read trials/sessions: ",
            " (os error 2)",
        ),
        (
            "a seventh folder t7",
            |sessions: &Path| fs::create_dir(sessions.join("t7")).unwrap(),
            "unmeasured: trials/sessions does not hold the folders t1, t2, t3, t4, t5 and t6 and nothing else",
            "",
        ),
        (
            "the folder t3 is missing",
            |sessions: &Path| fs::remove_dir_all(sessions.join("t3")).unwrap(),
            "unmeasured: trials/sessions does not hold the folders t1, t2, t3, t4, t5 and t6 and nothing else",
            "",
        ),
        (
            "a file README beside the folders",
            |sessions: &Path| fs::write(sessions.join("README"), "x\n").unwrap(),
            "unmeasured: trials/sessions does not hold the folders t1, t2, t3, t4, t5 and t6 and nothing else",
            "",
        ),
        (
            "the prompt of t1 is a folder",
            |sessions: &Path| {
                let prompt = sessions.join("t1/prompt.txt");
                fs::remove_file(&prompt).unwrap();
                fs::create_dir(&prompt).unwrap();
            },
            "unmeasured: trials/sessions/t1/prompt.txt is not a file",
            "",
        ),
        (
            "the prompt of t1 is a link to the prompt of t2",
            |sessions: &Path| {
                let prompt = sessions.join("t1/prompt.txt");
                fs::remove_file(&prompt).unwrap();
                std::os::unix::fs::symlink("../t2/prompt.txt", &prompt).unwrap();
            },
            "unmeasured: trials/sessions/t1/prompt.txt is not a file",
            "",
        ),
        (
            "the prompt of t1 is missing",
            |sessions: &Path| fs::remove_file(sessions.join("t1/prompt.txt")).unwrap(),
            "unmeasured: cannot read trials/sessions/t1/prompt.txt: ",
            " (os error 2)",
        ),
        (
            "the prompt of t1 is not UTF-8",
            |sessions: &Path| fs::write(sessions.join("t1/prompt.txt"), b"\xff\xfe\n").unwrap(),
            "unmeasured: trials/sessions/t1/prompt.txt is not UTF-8",
            "",
        ),
        (
            "the prompt of t1 has no byte",
            |sessions: &Path| fs::write(sessions.join("t1/prompt.txt"), "").unwrap(),
            "unmeasured: trials/sessions/t1/prompt.txt is empty",
            "",
        ),
        (
            "the prompt of t1 is white space only",
            |sessions: &Path| fs::write(sessions.join("t1/prompt.txt"), " \n\t\n").unwrap(),
            "unmeasured: trials/sessions/t1/prompt.txt is empty",
            "",
        ),
        (
            "the files of t2 is a file",
            |sessions: &Path| {
                let files = sessions.join("t2/files");
                fs::remove_dir_all(&files).unwrap();
                fs::write(&files, "x\n").unwrap();
            },
            "unmeasured: cannot read the files of trials/sessions/t2: <root>/trials/sessions/t2/files is not a directory",
            "",
        ),
        (
            "the files of t2 hold a link",
            |sessions: &Path| {
                std::os::unix::fs::symlink("task.json", sessions.join("t2/files/in/link")).unwrap();
            },
            "unmeasured: cannot read the files of trials/sessions/t2: <root>/trials/sessions/t2/files/in/link is neither a file nor a directory",
            "",
        ),
    ];
    for &(name, spoil, start, end) in cases {
        let case = Case::new();
        spoil(&case.root.path().join("trials/sessions"));
        let run = case.run();
        let start = start.replace("<root>", &case.root.path().display().to_string());
        assert_eq!(run.code, 2, "{name}: expected exit 2: {}", run.report());
        assert_eq!(
            run.verdicts().len(),
            8,
            "{name}: expected the four installer lines, the probe, the env names, the scan control and the refusal: {}",
            run.report()
        );
        let before = [
            PROBE_LINE.to_owned(),
            "env names: none".to_owned(),
            "scan control: refused 15 of 15 fixtures".to_owned(),
        ];
        assert_eq!(
            run.verdicts()[4..7],
            before[..],
            "{name}: expected the lines up to the scan control: {}",
            run.report()
        );
        let last = run.last();
        let told = if end.is_empty() {
            last == start
        } else {
            last.starts_with(&start) && last.ends_with(end)
        };
        assert!(
            told,
            "{name}: expected the last line to start with {start:?} and to end with {end:?}: {}",
            run.report()
        );
        assert_eq!(
            case.stand_in.titles(),
            ["auth", "probe"],
            "{name}: expected no session to start"
        );
        assert!(!case.out().exists(), "{name}: expected no --out to be made");
        assert_eq!(
            case.left(),
            Vec::<String>::new(),
            "{name}: expected nothing left in the temporary directory"
        );
    }
}

/// The line `commit <hash>` of `run.txt` of a run whose root holds a `.git` that names `hash`, as a
/// detached `HEAD` (`detached`), as a loose reference (`loose`) or as a packed one (`packed`), or
/// `None` when `run.txt` holds no such line. The run must end with exit 0.
fn commit_line_of_a_run_with(how: &str, hash: &str) -> Option<String> {
    let case = Case::new();
    let root = case.root.path();
    match how {
        "detached" => write(&root.join(".git/HEAD"), &format!("{hash}\n"), 0o644),
        "loose" => {
            write(&root.join(".git/HEAD"), "ref: refs/heads/main\n", 0o644);
            write(
                &root.join(".git/refs/heads/main"),
                &format!("{hash}\n"),
                0o644,
            );
        }
        _ => {
            write(&root.join(".git/HEAD"), "ref: refs/heads/main\n", 0o644);
            write(
                &root.join(".git/packed-refs"),
                &format!("# pack-refs with: peeled\n{hash} refs/heads/main\n"),
                0o644,
            );
        }
    }
    let run = case.run();
    assert_eq!(run.code, 0, "{how} {hash}: {}", run.report());
    let text = fs::read_to_string(case.out().join("run.txt")).unwrap();
    text.lines()
        .find(|line| line.starts_with("commit "))
        .map(str::to_owned)
}

#[test]
fn a_commit_of_64_hexadecimal_digits_is_read_and_a_name_of_another_length_or_digit_is_not() {
    // Catches a program that reads the commit of a repository whose objects are named with 40 digits
    // only, which a repository of the format sha256 is not. The name of 64 hexadecimal digits is
    // read from a detached `HEAD`, a loose reference and a packed one. A name of 63 digits, of 65
    // digits and of 64 characters of which the last is no digit is no commit, and `run.txt` has no
    // line `commit`.
    let hash = "0123456789abcdef".repeat(4);
    for how in ["detached", "loose", "packed"] {
        assert_eq!(
            commit_line_of_a_run_with(how, &hash),
            Some(format!("commit {hash}")),
            "{how}: expected run.txt to hold the line `commit {hash}` for a name of 64 digits"
        );
    }
    let short: String = hash.chars().take(63).collect();
    for (what, name) in [
        ("63 digits", short.clone()),
        ("65 digits", format!("{hash}0")),
        (
            "64 characters, the last of them no digit",
            format!("{short}g"),
        ),
    ] {
        assert_eq!(
            commit_line_of_a_run_with("detached", &name),
            None,
            "{what}: expected run.txt to hold no line `commit` for {name}"
        );
    }
}

#[test]
fn an_empty_pattern_is_found_nowhere_and_does_not_stop_the_scan() {
    // Catches a scan that hands an empty pattern to the search for it: the search takes windows of
    // the length of the pattern, and a window of 0 bytes is a panic. The list of the program holds no
    // empty pattern, so only a caller of the library function `scan` can give one. The empty pattern
    // is no hit in any buffer, an empty one too, and the other pattern of the list is found as
    // before.
    let patterns = ["", "ghp_"];
    let buffers: [(&[u8], usize); 3] = [(b"", 0), (b"abc", 0), (b"xghp_y ghp_", 2)];
    for (bytes, count) in buffers {
        let shown = String::from_utf8_lossy(bytes);
        let found = std::panic::catch_unwind(|| scan(bytes, &patterns, &[]));
        assert!(
            found.is_ok(),
            "empty pattern, buffer {shown:?}: expected the scan not to panic"
        );
        let want: Vec<(String, usize)> = if count == 0 {
            Vec::new()
        } else {
            vec![("ghp_".to_owned(), count)]
        };
        assert_eq!(
            found.unwrap(),
            want,
            "empty pattern, buffer {shown:?}: expected no hit for the empty pattern and {count} for `ghp_`"
        );
    }
}

#[test]
fn a_file_whose_name_holds_a_newline_is_kept_under_it_and_listed_with_the_newline_written_out() {
    // Catches a manifest or a `run.txt` that holds the newline of a name as it is, so that a line of
    // it breaks in two, and a kept file that is not under the name of the file of the session. The
    // session `t1-1` adds `notes/two<newline>lines.txt`. The manifest and `run.txt` write the
    // newline out as the two characters of a backslash and an `n`, and `files/` holds the file under
    // its real name. A new file of the skill copy with such a name is printed on one line, in the
    // same way, and a prefix in the part after the newline is a hit.
    let case = Case::new();
    case.stand_in
        .plant_file("t1-1", "notes/two\nlines.txt", "x\n");
    let run = case.run();
    assert_eq!(
        run.code,
        0,
        "name with a newline: expected exit 0: {}",
        run.report()
    );
    let out = case.out();
    assert_eq!(
        fs::read_to_string(out.join("t1-1/manifest-after.tsv")).unwrap(),
        format!(
            "notes/two\\nlines.txt\t{}\nout/task.json\t{}\n",
            sha256::hex(b"x\n"),
            sha256::hex(b"{\"made_by\": \"t1-1\"}\n")
        ),
        "name with a newline: expected the manifest after the session to write the newline out"
    );
    assert_eq!(
        fs::read_to_string(out.join("t1-1/files").join("notes/two\nlines.txt")).unwrap(),
        "x\n",
        "name with a newline: expected the file under its real name below files/"
    );
    let text = fs::read_to_string(out.join("run.txt")).unwrap();
    assert_eq!(
        text.lines().count(),
        20,
        "name with a newline: expected run.txt to hold 18 sessions and 2 times, one line each: {text}"
    );
    let first = text.lines().next().unwrap();
    assert!(
        first.split('\t').any(|field| field
            == format!("files/notes/two\\nlines.txt={}", sha256::hex(b"x\n"))),
        "name with a newline: expected the line of t1-1 to hold the file with the newline written out: {first}"
    );
    for (relative, hit) in [
        (".claude/skills/aealp/two\nlines", false),
        (".claude/skills/aealp/two\nghp_x", true),
    ] {
        let case = Case::new();
        case.stand_in.plant_file("t2-2", relative, "x\n");
        let run = case.run();
        assert_eq!(
            run.code,
            1,
            "new skill file {relative:?}: expected exit 1: {}",
            run.report()
        );
        if hit {
            assert!(
                run.verdicts().iter().any(|line| line.starts_with(
                    "session t2 2 holds a possible credential: pattern ghp_, 1 times, folder "
                )),
                "new skill file {relative:?}: expected a hit for the prefix after the newline: {}",
                run.report()
            );
            assert!(
                !run.prints("ghp_x"),
                "new skill file {relative:?}: the name must not be printed: {}",
                run.report()
            );
            assert_eq!(
                case.left().len(),
                1,
                "new skill file {relative:?}: expected one folder left"
            );
        } else {
            assert_eq!(
                run.last(),
                "D6 sessions fails: the skill file in the folder of session t2 2 differs from the file the installer wrote: two\\nlines is new",
                "new skill file {relative:?}: expected one line with the newline written out"
            );
            assert_eq!(
                case.left(),
                Vec::<String>::new(),
                "new skill file {relative:?}: expected nothing left"
            );
        }
        assert!(
            !case.out().join("t2-2").exists(),
            "new skill file {relative:?}: expected nothing of session t2-2 kept"
        );
    }
}
