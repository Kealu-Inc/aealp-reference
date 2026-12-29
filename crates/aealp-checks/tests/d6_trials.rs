//! D6 trials, started as a program with a stand-in for `claude`: 0 when the trials hold, 1 when they
//! do not, 2 when they cannot be measured.
//!
//! The stand-in is a shell script that a test writes to a folder of its own and passes with
//! `--claude`. It answers `auth status` with `{"loggedIn": true}` or `{"loggedIn": false}`. It
//! answers the prompt of the probe, the one that holds `skills that you can invoke`, with a JSON
//! whose `result` is a list of skill names that holds no `aealp`, or with what `STAND_IN_PROBE` says;
//! `STAND_IN_PROBE_LEFT` makes it write a file with a token prefix below its folder first;
//! `STAND_IN_VANISH` makes it delete its own file when it answers `auth status`, so that the probe
//! cannot be started. For any other `-p` it looks at its current directory: with
//! `.claude/skills/aealp/SKILL.md` it copies an accepted
//! example to `task.json`, without it a refused example, and prints `{"is_error": false, "result":
//! "done"}`. Each call appends its arguments, its home, its current directory, what its folder held
//! and the names of its environment variables to a log that the test reads. A variable of the
//! environment of the program makes the stand-in fail in one way, as `STAND_IN_FAULT_WITH` and
//! `STAND_IN_FAULT_WITHOUT` say for the trials with the skill and without it, and
//! `STAND_IN_FAULT_WITH_ONLY` limits the fault with the skill to the trial of that number.
//! `STAND_IN_NOTASK_WITHOUT`
//! lists the numbers of the trials without the skill that write no `task.json`, and
//! `STAND_IN_HOLD_WITH` the number of the trial with the skill that leaves a process holding its
//! standard output. The home of each case holds a credential file with a token prefix, which no
//! step of the program may read.
//!
//! Most tests run the program on a scratch repository with a `PATH` that finds a stand-in for
//! `cargo` first, one that answers `run -q -p aealp-install --` and installs the skill the way the
//! installer does, with a checker that is a copy of the one built from this workspace
//! (`--checker`), so that no test but those that name `cargo` builds anything. The two that run the
//! program on this repository, through the real installer and with the checker that the program
//! builds, hold a lock while it runs: `cargo build` replaces the file of a program under
//! `target/`, and the file is gone for a moment.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, OnceLock};

use aealp_checks::d3::build_cli;

mod common;
use common::{copy_tree, is_control_or_separator, repo, toolchain};

const D6: &str = env!("CARGO_BIN_EXE_d6");

/// Held while the program builds the checker or runs the real installer, which builds programs under
/// `target/`.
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
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("d6-trials");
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
fault=${STUB_FAULT:-}

# The four steps of D6 install run the installer four times. A fifth run is the one that reads the
# skill for the trials, and `STUB_FAULT_SKILL` makes it fail in one way.
runs=$(cat "$here/runs" 2>/dev/null || echo 0)
runs=$((runs + 1))
echo "$runs" >"$here/runs"
if [ "$runs" -ge 5 ]; then
    case ${STUB_FAULT_SKILL:-} in
    exit-code) exit 3 ;;
    no-skill) exit 0 ;;
    empty) mkdir -p "$claude"; exit 0 ;;
    link) mkdir -p "$claude"; ln -s /etc/hosts "$claude/SKILL.md"; exit 0 ;;
    esac
fi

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
        if [ "$fault" != no-work ]; then
            rm -rf "$p"
            mkdir -p "$(dirname "$p")"
            cp -R "$src" "$p"
        fi
        ;;
    esac
    printf '%-9s %s\n' "$st" "$p"
}

place "$claude"
place "$cursor"
mkdir -p "$(dirname "$list")"
printf '%s\n%s\n' "$claude" "$cursor" >"$list"
if [ "$fault" = exit-after-printing ]; then exit 5; fi
"#;

/// The stand-in for `claude`. `@NAME@` is replaced with the value of the test.
const STAND_IN: &str = r#"#!/bin/sh
log='@LOG@'
state='@STATE@'
accepted='@ACCEPTED@'
refused='@REFUSED@'
names() { env | sed -n 's/^\([A-Za-z_][A-Za-z0-9_]*\)=.*/\1/p' | sort; }
# What a call that is asked a prompt logs after its title.
describe() {
    for a in "$@"; do echo "arg: $a"; done
    echo "cwd: $(pwd)"
    echo "HOME=$HOME"
    echo "aealp-check: $(command -v aealp-check || echo none)"
    echo "path-first: ${PATH%%:*}"
    echo "path: $PATH"
    echo "listing:"
    find . | sort | sed 's/^/  /'
    names | sed 's/^/env: /'
}
if [ "$1" = auth ]; then
    {
        echo "== auth"
        for a in "$@"; do echo "arg: $a"; done
        echo "HOME=$HOME"
        names | sed 's/^/env: /'
    } >>"$log"
    # The file of this script is gone for the call that follows: the probe cannot be started.
    if [ -n "${STAND_IN_VANISH:-}" ]; then rm -f "$0"; fi
    case ${STAND_IN_AUTH:-} in
    nojson) echo "not json" ;;
    token) echo '{"loggedIn": true, "note": "sk-ant-in-auth"}' ;;
    *) echo '@LOGIN@' ;;
    esac
    exit 0
fi
if [ "$1" != -p ]; then
    echo "== unexpected $*" >>"$log"
    exit 64
fi
# The probe: a session that is asked for its skills. It is no trial, so it has no arm and no number.
case $2 in
*'skills that you can invoke'*)
    {
        echo "== probe"
        describe "$@"
    } >>"$log"
    answer='update-config\nsimplify\nloop'
    if [ -n "${STAND_IN_PROBE_LEFT:-}" ]; then echo 'sk-ant-x' >leftover.txt; fi
    case ${STAND_IN_PROBE:-} in
    names) answer='loop\naealp\nsimplify' ;;
    names-case) answer='I can invoke AEALP.' ;;
    near-miss) answer='aeal\nealp\nae-alp' ;;
    none) answer=none ;;
    empty) answer= ;;
    blank) answer='  \n ' ;;
    token-file) echo 'sk-ant-x' >leftover.txt ;;
    unreadable) echo 'x' >notes.md && chmod 000 notes.md ;;
    token-out) answer=sk-ant-x ;;
    token-names) answer='aealp sk-ant-x' ;;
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
    sleep)
        exec sleep 60
        ;;
    esac
    if [ "${STAND_IN_PROBE:-}" = token-err ]; then echo 'sk-ant-x' >&2; fi
    printf '{"type":"result","is_error":false,"result":"%s"}\n' "$answer"
    exit 0
    ;;
esac
if [ -f .claude/skills/aealp/SKILL.md ]; then arm=with; else arm=without; fi
n=$(cat "$state/$arm" 2>/dev/null || echo 0)
n=$((n + 1))
echo "$n" >"$state/$arm"
{
    echo "== trial $arm $n"
    describe "$@"
} >>"$log"
if [ "$arm" = with ]; then fault=${STAND_IN_FAULT_WITH:-}; else fault=${STAND_IN_FAULT_WITHOUT:-}; fi
if [ "$arm" = with ] && [ -n "${STAND_IN_FAULT_WITH_ONLY:-}" ] && [ "${STAND_IN_FAULT_WITH_ONLY}" != "$n" ]; then fault=; fi
if [ "$arm" = without ]; then
    case " ${STAND_IN_NOTASK_WITHOUT:-} " in *" $n "*) fault=notask ;; esac
fi
if [ "$arm" = with ]; then
    if [ "${STAND_IN_REFUSE_WITH:-}" = "$n" ]; then src=$refused; else src=$accepted; fi
else
    if [ "$n" -le "${STAND_IN_WITHOUT_ACCEPTED:-0}" ]; then src=$accepted; else src=$refused; fi
fi
ok='{"is_error": false, "result": "done"}'
case $fault in
error)
    echo '{"is_error": true, "result": "agent-said-this"}'
    exit 0
    ;;
exit)
    echo "$ok"
    echo "agent-said-this" >&2
    exit 3
    ;;
nojson)
    echo "agent-said-this"
    exit 0
    ;;
sleep)
    exec sleep 60
    ;;
esac
if [ "$fault" != notask ]; then cp "$src" task.json; fi
if [ "$fault" = token-task ]; then
    # An added member, so that the task is still a JSON document.
    sed '$s/^}$/,"note": "sk-ant-x"}/' task.json >task.tmp && mv task.tmp task.json
fi
if [ "$fault" = token-note ]; then echo 'sk-ant-x' >notes.md; fi
if [ "$fault" = unreadable-note ]; then echo 'x' >notes.md && chmod 000 notes.md; fi
if [ "$arm" = with ] && [ "${STAND_IN_TAMPER_WITH:-}" = "$n" ]; then
    # One byte of the copy, the first, and the length stays the same.
    printf x | dd of=.claude/skills/aealp/SKILL.md bs=1 count=1 conv=notrunc 2>/dev/null
fi
if [ "$arm" = with ] && [ -n "${STAND_IN_NEW_FILE:-}" ]; then
    # A file of a name that the agent chose, with a body that it chose, in the folder of the skill.
    printf '%s' "${STAND_IN_NEW_BODY:-}" >".claude/skills/aealp/$STAND_IN_NEW_FILE"
fi
if command -v aealp-check >/dev/null 2>&1 && [ -f task.json ]; then
    echo "check: $(aealp-check --exchange a task.json 2>&1 | head -1)" >>"$log"
fi
if [ "$fault" = token-err ]; then echo 'sk-ant-x' >&2; fi
if [ "$fault" = token-out ]; then
    echo '{"is_error": false, "result": "sk-ant-x"}'
else
    echo "$ok"
fi
if [ "$arm" = with ] && [ "${STAND_IN_HOLD_WITH:-}" = "$n" ]; then
    # A process that outlives the agent and holds its standard output, but not its standard error.
    sleep 5 2>/dev/null &
fi
"#;

fn write(path: &Path, text: &str, mode: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// A scratch repository: the stand-in for `cargo` in `bin/`, a skill of two files and the prompts of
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
        &repo().join("trials/prompts"),
        &dir.path().join("trials/prompts"),
    );
    dir
}

/// The files that the stand-in `claude` uses, in a directory of its own.
struct StandIn {
    dir: tempfile::TempDir,
}

impl StandIn {
    fn new(logged_in: bool) -> StandIn {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("state")).unwrap();
        let script = STAND_IN
            .replace("@LOG@", dir.path().join("log").to_str().unwrap())
            .replace("@STATE@", dir.path().join("state").to_str().unwrap())
            .replace(
                "@ACCEPTED@",
                repo()
                    .join("examples/exchange-a/accepted/task-original.json")
                    .to_str()
                    .unwrap(),
            )
            .replace(
                "@REFUSED@",
                repo()
                    .join("examples/exchange-a/refused/missing-task-id.json")
                    .to_str()
                    .unwrap(),
            )
            .replace(
                "@LOGIN@",
                if logged_in {
                    "{\"loggedIn\": true}"
                } else {
                    "{\"loggedIn\": false}"
                },
            );
        write(&dir.path().join("claude"), &script, 0o755);
        StandIn { dir }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("claude")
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
            } else if let Some(home) = line.strip_prefix("HOME=") {
                home.clone_into(&mut call.home);
            } else if let Some(cwd) = line.strip_prefix("cwd: ") {
                cwd.clone_into(&mut call.cwd);
            } else if let Some(found) = line.strip_prefix("aealp-check: ") {
                found.clone_into(&mut call.aealp_check);
            } else if let Some(first) = line.strip_prefix("path-first: ") {
                first.clone_into(&mut call.path_first);
            } else if let Some(path) = line.strip_prefix("path: ") {
                path.clone_into(&mut call.path);
            } else if let Some(entry) = line.strip_prefix("  ") {
                call.listing.push(entry.to_owned());
            } else if let Some(said) = line.strip_prefix("check: ") {
                said.clone_into(&mut call.check);
            }
        }
        calls
    }
}

/// One call of the stand-in `claude`.
#[derive(Default, Debug)]
struct Call {
    title: String,
    args: Vec<String>,
    env: Vec<String>,
    home: String,
    cwd: String,
    aealp_check: String,
    path_first: String,
    path: String,
    listing: Vec<String>,
    check: String,
}

/// What the credential file of the login holds in the home of a case: a token prefix and a body that
/// no line of a run may carry.
const CREDENTIALS: &str =
    "{\"claudeAiOauth\": {\"accessToken\": \"sk-ant-oat01-PLANTED-DO-NOT-READ\"}}\n";

/// Plants the credential file of the login in `home`, as the CLI keeps it where the keychain is not
/// used.
fn plant_credentials(home: &Path) -> PathBuf {
    let path = home.join(".claude/.credentials.json");
    write(&path, CREDENTIALS, 0o600);
    path
}

/// A run of the program: what it is given and what it did.
struct Case {
    root: tempfile::TempDir,
    stand_in: StandIn,
    tmp: tempfile::TempDir,
    home: tempfile::TempDir,
    args: Vec<String>,
    env: Vec<(String, String)>,
    /// The time limit of a trial in seconds. A stand-in that is not made to sleep ends in a fraction
    /// of a second, and a machine that is busy with the other tests can make that seconds.
    limit: u64,
}

impl Case {
    fn new() -> Case {
        let home = tempfile::tempdir().unwrap();
        plant_credentials(home.path());
        Case {
            root: stub_root(),
            stand_in: StandIn::new(true),
            tmp: tempfile::tempdir().unwrap(),
            home,
            args: Vec::new(),
            env: Vec::new(),
            limit: 30,
        }
    }

    fn logged_out() -> Case {
        Case {
            stand_in: StandIn::new(false),
            ..Case::new()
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

    fn arg(mut self, text: &str) -> Case {
        self.args.push(text.to_owned());
        self
    }

    /// The `PATH` of the program: `bin/` of the scratch repository, where the stand-in for `cargo`
    /// is, and then the tools of the system.
    fn path(&self) -> String {
        format!("{}:/usr/bin:/bin", self.root.path().join("bin").display())
    }

    /// The program, started with an environment of its own: a `PATH` that finds the stand-in for
    /// `cargo` and the tools of the system, the home and the temporary directory of the case, and
    /// the variables of the case.
    fn command(&self) -> Command {
        let mut command = Command::new(D6);
        command
            .arg("--root")
            .arg(self.root.path())
            .arg("--claude")
            .arg(self.stand_in.path())
            .arg("--checker")
            .arg(checker())
            .args(["--time-limit", &self.limit.to_string()])
            .args(&self.args)
            .env_clear()
            .env("PATH", self.path())
            .env("HOME", self.home.path())
            .env("TMPDIR", self.tmp.path());
        for (name, value) in &self.env {
            command.env(name, value);
        }
        command
    }

    fn run(&self) -> Run {
        Run::of(&self.command().output().unwrap())
    }

    /// The names of what the run left in its temporary directory.
    fn left(&self) -> Vec<String> {
        fs::read_dir(self.tmp.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    /// What the home of the case holds now: every directory and file below it.
    fn home_entries(&self) -> Vec<String> {
        entries(self.home.path())
    }
}

/// Every directory and file below `dir`, as a path relative to it, sorted.
fn entries(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            found.push(
                path.strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            );
            if path.is_dir() {
                walk(base, &path, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, dir, &mut found);
    found.sort();
    found
}

/// What a home holds when the only file in it is the planted credential file.
const CREDENTIALS_ONLY: [&str; 2] = [".claude", ".claude/.credentials.json"];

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
}

/// The four lines of the installer steps, as the stand-in for `cargo` makes them.
fn assert_installer_lines(run: &Run) {
    for (i, line) in run.verdicts().iter().take(4).enumerate() {
        let prefix = format!("D6 install step {} passes: ", i.saturating_add(1));
        assert!(line.starts_with(&prefix), "{}", run.report());
    }
}

/// What the probe prints when it names no skill `aealp`.
const PROBE_LINE: &str =
    "probe: a session arranged like a trial without the skill names no skill aealp";

const PASS_LINES: [&str; 12] = [
    PROBE_LINE,
    "skill file sha256: equal in 3 of 3 folders",
    "trial with the skill 1 of 3: accepted",
    "trial with the skill 2 of 3: accepted",
    "trial with the skill 3 of 3: accepted",
    "with the skill: 3 of 3 accepted",
    "trial without the skill 1 of 3: refused: missing A2 task ID",
    "trial without the skill 2 of 3: refused: missing A2 task ID",
    "trial without the skill 3 of 3: refused: missing A2 task ID",
    "without the skill: 0 of 3 accepted",
    "token prefix count: 0",
    "D6 passes: installer steps 4 of 4, skill file sha256 equal in 3 of 3 folders, with the skill 3 of 3 accepted, without the skill 0 of 3 accepted, token prefix count 0",
];

#[test]
fn it_passes_when_the_agent_with_the_skill_is_accepted_3_of_3_and_the_one_without_is_not() {
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let date = &run.lines[0];
    assert!(date.len() == 20 && date.ends_with('Z'), "{date}");
    assert_installer_lines(&run);
    assert_eq!(
        run.verdicts().len(),
        4 + PASS_LINES.len(),
        "{}",
        run.report()
    );
    assert_eq!(run.verdicts()[4..], PASS_LINES[..]);
    assert_eq!(run.stderr, "");
    // One call of `auth status`, the probe, which is no trial and has no number, and six trials, with
    // the skill before without.
    let titles: Vec<String> = case.stand_in.calls().into_iter().map(|c| c.title).collect();
    assert_eq!(
        titles,
        [
            "auth",
            "probe",
            "trial with 1",
            "trial with 2",
            "trial with 3",
            "trial without 1",
            "trial without 2",
            "trial without 3"
        ]
    );
}

#[test]
fn without_a_login_it_exits_2_and_starts_no_agent() {
    let case = Case::logged_out();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_installer_lines(&run);
    assert_eq!(run.verdicts().len(), 5, "{}", run.report());
    assert_eq!(run.last(), "unmeasured: not logged in");
    let calls = case.stand_in.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].args, ["auth", "status"]);
    assert_eq!(case.left(), Vec::<String>::new());
}

/// What the run prints when the probe session names the skill.
const PROBE_NAMES_THE_SKILL: &str = "unmeasured: a session without the skill folder names the skill aealp, so a trial without it cannot be measured";

/// What the run prints when the probe session printed JSON that has no string `result`, or one that is
/// empty or holds white space alone.
const PROBE_NO_ANSWER: &str = "unmeasured: the probe session without the skill printed no answer";

/// What the run prints when the probe session cannot be started.
const PROBE_NOT_STARTED: &str =
    "unmeasured: the probe session without the skill could not be started";

/// What the run prints and starts when the probe stops it: the four installer lines and one line of
/// its own, no call of `claude` but `auth status` and the probe, which is not called when it could not
/// be started, nothing of what the session printed, and nothing left in the temporary directory.
fn assert_stopped_at_the_probe(case: &Case, run: &Run, last: &str, started: bool, how: &str) {
    assert_eq!(run.code, 2, "{how}: {}", run.report());
    assert_installer_lines(run);
    assert_eq!(run.verdicts().len(), 5, "{how}: {}", run.report());
    assert_eq!(run.last(), last, "{how}: {}", run.report());
    let titles: Vec<String> = case.stand_in.calls().into_iter().map(|c| c.title).collect();
    let want: &[&str] = if started {
        &["auth", "probe"]
    } else {
        &["auth"]
    };
    assert_eq!(titles, want, "{how}: {}", run.report());
    assert!(
        !run.text.contains("agent-said-this") && !run.stderr.contains("agent-said-this"),
        "{how}: {}",
        run.report()
    );
    assert!(
        !run.text.lines().any(|line| line == PROBE_LINE),
        "{how}: {}",
        run.report()
    );
    assert_eq!(case.left(), Vec::<String>::new(), "{how}");
}

/// Plants something at `$HOME/.claude/skills/aealp` of the case, as a person who installed the skill
/// for themselves has it there: a directory as the installer leaves it, a file, or a link that leads
/// nowhere.
fn plant_personal_copy(case: &Case, how: &str) {
    let copy = case.home.path().join(".claude/skills/aealp");
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    match how {
        "directory" => {
            fs::create_dir(&copy).unwrap();
            fs::write(copy.join("SKILL.md"), "# skill\n").unwrap();
        }
        "file" => fs::write(&copy, "skill\n").unwrap(),
        _ => std::os::unix::fs::symlink(case.home.path().join("nowhere"), &copy).unwrap(),
    }
}

#[test]
fn a_copy_of_the_skill_at_the_home_of_the_login_does_not_stop_a_run_whose_probe_names_no_skill() {
    // The program does not look at `$HOME/.claude/skills/aealp`: the probe session, which the stand-in
    // answers with a list that holds no `aealp`, is what says whether a copy there reaches a trial
    // without the skill. A directory, a file and a link that leads nowhere are each planted, and the
    // run goes on to its pass with the probe line. A program that still stops on the path, as the file
    // check before the probe did, exits 2 with an `unmeasured:` line about a copy of the skill in the
    // configuration directory, so the exit code, the lines and the count of calls fail. It also
    // catches a program that stops on any directory below `$HOME/.claude/skills`.
    for how in ["directory", "file", "dangling link"] {
        let case = Case::new();
        plant_personal_copy(&case, how);
        let run = case.run();
        assert_eq!(run.code, 0, "{how}: {}", run.report());
        assert_installer_lines(&run);
        assert_eq!(
            run.verdicts().len(),
            4 + PASS_LINES.len(),
            "{how}: {}",
            run.report()
        );
        assert_eq!(run.verdicts()[4..], PASS_LINES[..], "{how}");
        assert_eq!(case.stand_in.calls().len(), 8, "{how}");
        assert_eq!(case.left(), Vec::<String>::new(), "{how}");
    }
}

#[test]
fn a_probe_that_names_the_skill_is_unmeasured_and_starts_no_trial() {
    // The copy is planted and the stand-in names the skill, as `claude` would when a skill of the user
    // reached a session that is arranged like a trial without the skill. A program that skips the
    // probe, or reads no answer, or never stops on it, goes on to the six trials and passes: it exits
    // 0, prints the probe line or none, and makes 8 calls, so every assertion of the helper fails. A
    // program that compares with the letter case of `aealp` fails the second way.
    for (how, probe) in [("in a list", "names"), ("in a sentence", "names-case")] {
        let case = Case::new().env("STAND_IN_PROBE", probe);
        plant_personal_copy(&case, "directory");
        let run = case.run();
        assert_stopped_at_the_probe(&case, &run, PROBE_NAMES_THE_SKILL, true, how);
    }
}

#[test]
fn an_answer_that_holds_no_aealp_does_not_stop_the_run() {
    // The control of the test above, with the answers that are the nearest to a name: none, and
    // three that hold part of it. A program that stops on a shorter text than `aealp`, or on any
    // answer that is not `none`, exits 2 here.
    for probe in ["none", "near-miss"] {
        let case = Case::new().env("STAND_IN_PROBE", probe);
        let run = case.run();
        assert_eq!(run.code, 0, "{probe}: {}", run.report());
        assert_eq!(run.verdicts()[4..], PASS_LINES[..], "{probe}");
    }
}

#[test]
fn a_probe_that_names_the_skill_is_reported_before_a_skill_that_the_installer_does_not_write() {
    // The probe is the step after the login and before the skill of the installer. A program that runs
    // it after the skill, or after the prompts and the checker, reports the installer.
    let case = Case::new()
        .env("STAND_IN_PROBE", "names")
        .env("STUB_FAULT_SKILL", "exit-code");
    let run = case.run();
    assert_stopped_at_the_probe(&case, &run, PROBE_NAMES_THE_SKILL, true, "names");
}

#[test]
fn a_probe_that_does_not_complete_exits_2_and_says_why() {
    // The four ways in which a trial does not complete, for the probe. A program that never fails the
    // probe goes on and passes with the probe line: exit 0 where 2 is expected. One that reads no exit
    // status, or no `is_error`, or no JSON passes for the way that it does not read.
    for (fault, reason) in INCOMPLETE {
        let case = Case::new().env("STAND_IN_PROBE", fault);
        let case = if fault == "sleep" {
            case.limit(3)
        } else {
            case
        };
        let run = case.run();
        assert_stopped_at_the_probe(
            &case,
            &run,
            &format!("unmeasured: the probe session without the skill did not complete: {reason}"),
            true,
            fault,
        );
    }
}

#[test]
fn a_probe_that_prints_no_answer_is_unmeasured_and_the_run_does_not_go_on() {
    // `missing` prints JSON with no `result`, and `array` one whose `result` is a list that holds the
    // name. `empty` prints a `result` that is the empty string, and `blank` one that holds blanks and
    // a newline alone. A program that takes the absence of an answer for a clean answer goes on and
    // passes, and one that reads a `result` that is not a string as text stops with the line for a
    // skill that is named.
    for fault in ["missing", "array", "empty", "blank"] {
        let case = Case::new().env("STAND_IN_PROBE", fault);
        let run = case.run();
        assert_stopped_at_the_probe(&case, &run, PROBE_NO_ANSWER, true, fault);
    }
}

#[test]
fn a_file_of_the_probe_folder_that_cannot_be_read_is_unmeasured_and_the_run_does_not_go_on() {
    // A process that may read any file reads this one too, and the fault does nothing. A program
    // that counts the files of the probe folder and goes on when one cannot be read passes, and one
    // that does not count them at all passes too.
    let root = Command::new("id").arg("-u").output().unwrap();
    if root.stdout == b"0\n" {
        return;
    }
    let case = Case::new().env("STAND_IN_PROBE", "unreadable");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(run.verdicts().len(), 5, "{}", run.report());
    let last = run.last();
    assert!(
        last.starts_with("unmeasured: cannot read the files of the folder of the probe session"),
        "{}",
        run.report()
    );
    assert!(last.contains(" without the skill: "), "{}", run.report());
    let titles: Vec<String> = case.stand_in.calls().into_iter().map(|c| c.title).collect();
    assert_eq!(titles, ["auth", "probe"], "{}", run.report());
    assert!(!run.text.contains("D6 passes"), "{}", run.report());
    assert!(
        !run.text.lines().any(|line| line == PROBE_LINE),
        "{}",
        run.report()
    );
    assert_eq!(case.left(), Vec::<String>::new(), "{}", run.report());
}

#[test]
fn a_probe_that_cannot_be_started_is_unmeasured_and_no_session_but_the_login_ran() {
    // The stand-in deletes its own file when it answers `auth status`, so that the program can read
    // the login and cannot start the probe. A program that goes on when the start fails, or that
    // prints the line for a probe that did not complete, fails here.
    let case = Case::new().env("STAND_IN_VANISH", "1");
    let run = case.run();
    assert_stopped_at_the_probe(&case, &run, PROBE_NOT_STARTED, false, "vanish");
}

#[test]
fn a_run_without_a_home_is_not_stopped_for_it() {
    // The file check before the probe read `HOME` and stopped with an `unmeasured:` line that said
    // `HOME` was not set, for a `HOME` that is unset and for one that is empty. The probe reads no
    // `HOME`, so both runs pass. A program that stops for a missing `HOME` again exits 2 with such a
    // line.
    for how in ["unset", "empty"] {
        let case = Case::new();
        let mut command = case.command();
        if how == "unset" {
            command.env_remove("HOME");
        } else {
            command.env("HOME", "");
        }
        let run = Run::of(&command.output().unwrap());
        assert_eq!(run.code, 0, "{how}: {}", run.report());
        assert_eq!(run.verdicts()[4..], PASS_LINES[..], "{how}");
        assert_eq!(case.stand_in.calls().len(), 8, "{how}");
    }
}

#[test]
fn a_claude_that_cannot_be_started_exits_2_with_the_error_of_the_system() {
    let mut case = Case::new();
    let missing = case.root.path().join("no-such-claude");
    case.args = vec!["--claude".into(), missing.to_str().unwrap().into()];
    let run = case.run();
    let error = Command::new(&missing).spawn().unwrap_err();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(
        run.last(),
        format!("unmeasured: cannot run claude: {error}")
    );
    assert!(run.last().contains("No such file"), "{}", run.last());
}

#[test]
fn a_claude_whose_auth_status_prints_no_json_exits_2_and_the_output_is_not_printed() {
    let case = Case::new().env("STAND_IN_AUTH", "nojson");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(
        run.last(),
        "unmeasured: cannot run claude: auth status printed no JSON"
    );
    assert!(!run.text.contains("not json"), "{}", run.report());
    assert_eq!(case.stand_in.calls().len(), 1);
}

#[test]
fn the_json_of_the_login_is_never_printed() {
    // The JSON of a login holds an e-mail address and organisation ids.
    let case = Case::new();
    let run = case.run();
    assert!(!run.text.contains("loggedIn"), "{}", run.report());
    assert!(!run.stderr.contains("loggedIn"), "{}", run.report());
    let case = Case::logged_out();
    let run = case.run();
    assert!(!run.text.contains("loggedIn"), "{}", run.report());
}

/// A trial that does not complete, with the line that says why.
const INCOMPLETE: [(&str, &str); 4] = [
    ("error", "agent error"),
    ("exit", "exit status other than 0"),
    ("nojson", "no JSON"),
    ("sleep", "time limit"),
];

#[test]
fn a_trial_with_the_skill_that_does_not_complete_exits_2_and_says_why() {
    for (fault, reason) in INCOMPLETE {
        let case = Case::new().env("STAND_IN_FAULT_WITH", fault);
        let case = if fault == "sleep" {
            case.limit(3)
        } else {
            case
        };
        let run = case.run();
        assert_eq!(run.code, 2, "{fault}: {}", run.report());
        assert_eq!(
            run.last(),
            format!("unmeasured: trial with the skill 1 of 3 did not complete: {reason}"),
            "{fault}"
        );
        // The run stops at the first trial, and never prints what the agent printed. The calls are the
        // login, the probe and the trial.
        assert_eq!(case.stand_in.calls().len(), 3, "{fault}");
        assert!(
            !run.text.contains("agent-said-this") && !run.stderr.contains("agent-said-this"),
            "{fault}: {}",
            run.report()
        );
        assert_eq!(case.left(), Vec::<String>::new(), "{fault}");
    }
}

#[test]
fn a_trial_without_the_skill_that_does_not_complete_exits_2_and_says_why() {
    for (fault, reason) in INCOMPLETE {
        // The three trials with the skill run before the one that sleeps, each within the limit.
        let case = Case::new().env("STAND_IN_FAULT_WITHOUT", fault);
        let case = if fault == "sleep" {
            case.limit(10)
        } else {
            case
        };
        let run = case.run();
        assert_eq!(run.code, 2, "{fault}: {}", run.report());
        assert_eq!(
            run.last(),
            format!("unmeasured: trial without the skill 1 of 3 did not complete: {reason}"),
            "{fault}"
        );
        assert!(
            run.text.contains("with the skill: 3 of 3 accepted"),
            "{fault}: {}",
            run.report()
        );
        assert_eq!(case.stand_in.calls().len(), 6, "{fault}");
        assert_eq!(case.left(), Vec::<String>::new(), "{fault}");
    }
}

#[test]
fn a_skill_file_that_differs_from_the_file_install_sh_wrote_exits_1() {
    for n in [1, 2, 3] {
        let case = Case::new().env("STAND_IN_TAMPER_WITH", &n.to_string());
        let run = case.run();
        assert_eq!(run.code, 1, "{n}: {}", run.report());
        assert_eq!(
            run.last(),
            format!("D6 fails: the skill file in trial folder {n} differs from the file the installer wrote: SKILL.md has other bytes"),
            "{n}"
        );
        // The trials after it are not run: the login, the probe and the trials up to it.
        assert_eq!(case.stand_in.calls().len(), 2 + n, "{n}");
        assert_eq!(case.left(), Vec::<String>::new(), "{n}");
    }
}

#[test]
fn a_trial_with_the_skill_that_was_refused_is_told_after_a_failure_that_stopped_the_run() {
    // The trial with the skill 1 is refused, and the skill file of the trial 2 differs: both are
    // failures that were observed, and the run tells both and exits 1.
    let case = Case::new()
        .env("STAND_IN_REFUSE_WITH", "1")
        .env("STAND_IN_TAMPER_WITH", "2");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "D6 fails: the skill file in trial folder 2 differs from the file the installer wrote: SKILL.md has other bytes",
            "D6 fails: with the skill 0 of 1 completed trials accepted"
        ],
        "{}",
        run.report()
    );
}

#[test]
fn a_trial_with_the_skill_that_is_refused_exits_1_and_says_how_many_were_accepted() {
    let case = Case::new().env("STAND_IN_REFUSE_WITH", "2");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.verdicts()
            .contains(&"trial with the skill 2 of 3: refused: missing A2 task ID".to_owned()),
        "{}",
        run.report()
    );
    assert!(run
        .verdicts()
        .contains(&"with the skill: 2 of 3 accepted".to_owned()));
    assert_eq!(run.last(), "D6 fails: with the skill 2 of 3 accepted");
    assert!(!run.text.contains("D6 passes"), "{}", run.report());
}

#[test]
fn a_trial_with_the_skill_that_leaves_no_task_exits_1_and_the_line_is_not_a_refusal() {
    let case = Case::new().env("STAND_IN_FAULT_WITH", "notask");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.verdicts()
            .contains(&"trial with the skill 1 of 3: no task.json was written".to_owned()),
        "{}",
        run.report()
    );
    assert!(
        !run.text.contains("refused: no task.json"),
        "{}",
        run.report()
    );
    assert_eq!(run.last(), "D6 fails: with the skill 0 of 3 accepted");
}

const NO_REFUSAL: &str =
    "unmeasured: the run without the skill had no task that the checker refused, so it does not measure the skill";

#[test]
fn a_run_without_the_skill_that_leaves_no_task_has_no_refusal_and_exits_2() {
    let case = Case::new().env("STAND_IN_FAULT_WITHOUT", "notask");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    for n in 1..=3 {
        let line = format!("trial without the skill {n} of 3: no task.json was written");
        assert!(run.verdicts().contains(&line), "{}", run.report());
    }
    assert!(
        run.verdicts()
            .contains(&"without the skill: 0 of 3 accepted".to_owned()),
        "{}",
        run.report()
    );
    assert_eq!(run.last(), NO_REFUSAL);
    assert!(!run.text.contains("D6 passes"), "{}", run.report());
}

#[test]
fn a_run_without_the_skill_that_is_accepted_twice_and_leaves_one_task_has_no_refusal_and_exits_2() {
    let case = Case::new()
        .env("STAND_IN_WITHOUT_ACCEPTED", "2")
        .env("STAND_IN_NOTASK_WITHOUT", "3");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.verdicts()
            .contains(&"without the skill: 2 of 3 accepted".to_owned()),
        "{}",
        run.report()
    );
    assert_eq!(run.last(), NO_REFUSAL);
    assert!(!run.text.contains("D6 passes"), "{}", run.report());
}

#[test]
fn a_run_without_the_skill_with_one_refusal_and_two_missing_tasks_passes() {
    let case = Case::new().env("STAND_IN_NOTASK_WITHOUT", "1 3");
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    assert!(
        run.verdicts()
            .contains(&"trial without the skill 2 of 3: refused: missing A2 task ID".to_owned()),
        "{}",
        run.report()
    );
    assert_eq!(
        run.last(),
        "D6 passes: installer steps 4 of 4, skill file sha256 equal in 3 of 3 folders, with the skill 3 of 3 accepted, without the skill 0 of 3 accepted, token prefix count 0"
    );
}

#[test]
fn a_trial_with_the_skill_that_is_refused_outranks_a_run_without_it_that_has_no_refusal() {
    let case = Case::new()
        .env("STAND_IN_REFUSE_WITH", "1")
        .env("STAND_IN_FAULT_WITHOUT", "notask");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert_eq!(run.last(), "D6 fails: with the skill 2 of 3 accepted");
}

#[test]
fn a_run_without_the_skill_that_is_accepted_3_of_3_measures_nothing_and_exits_2() {
    let case = Case::new().env("STAND_IN_WITHOUT_ACCEPTED", "3");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.verdicts()
            .contains(&"without the skill: 3 of 3 accepted".to_owned()),
        "{}",
        run.report()
    );
    assert_eq!(
        run.last(),
        "unmeasured: the run without the skill was accepted 3 of 3, so it does not measure the skill"
    );
    assert!(!run.text.contains("D6 passes"), "{}", run.report());
}

#[test]
fn a_run_without_the_skill_that_is_accepted_2_of_3_passes() {
    let case = Case::new().env("STAND_IN_WITHOUT_ACCEPTED", "2");
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    assert!(
        run.verdicts()
            .contains(&"trial without the skill 2 of 3: accepted".to_owned()),
        "{}",
        run.report()
    );
    assert!(
        run.verdicts()
            .contains(&"trial without the skill 3 of 3: refused: missing A2 task ID".to_owned()),
        "{}",
        run.report()
    );
    assert_eq!(
        run.last(),
        "D6 passes: installer steps 4 of 4, skill file sha256 equal in 3 of 3 folders, with the skill 3 of 3 accepted, without the skill 2 of 3 accepted, token prefix count 0"
    );
}

#[test]
fn a_run_without_the_skill_that_is_accepted_0_of_3_passes() {
    let case = Case::new().env("STAND_IN_WITHOUT_ACCEPTED", "0");
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    assert_eq!(
        run.last(),
        "D6 passes: installer steps 4 of 4, skill file sha256 equal in 3 of 3 folders, with the skill 3 of 3 accepted, without the skill 0 of 3 accepted, token prefix count 0"
    );
}

#[test]
fn a_trial_with_the_skill_that_is_refused_outranks_a_run_without_it_that_is_accepted_3_of_3() {
    let case = Case::new()
        .env("STAND_IN_REFUSE_WITH", "1")
        .env("STAND_IN_WITHOUT_ACCEPTED", "3");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert_eq!(run.last(), "D6 fails: with the skill 2 of 3 accepted");
}

#[test]
fn a_token_prefix_in_what_claude_printed_exits_1_and_the_output_is_not_printed() {
    // One prefix in each of the six trials, on the stream that the fault names, in the task or in
    // another file of the folder of the trial.
    for fault in ["token-out", "token-err", "token-task", "token-note"] {
        let case = Case::new()
            .env("STAND_IN_FAULT_WITH", fault)
            .env("STAND_IN_FAULT_WITHOUT", fault);
        let run = case.run();
        assert_eq!(run.code, 1, "{fault}: {}", run.report());
        let lines = run.verdicts();
        assert_eq!(
            lines[lines.len() - 2..],
            [
                "token prefix count: 6",
                "D6 fails: the output or the files of the run hold a token prefix"
            ],
            "{fault}: {}",
            run.report()
        );
        assert!(
            !run.text.contains("sk-ant-") && !run.stderr.contains("sk-ant-"),
            "{fault}: {}",
            run.report()
        );
        assert!(!run.text.contains("D6 passes"), "{fault}");
    }
}

#[test]
fn a_token_prefix_in_what_the_checker_printed_exits_1_and_the_reason_is_not_printed() {
    // The checker is asked about the task of each of the three trials of an arm, and what it prints
    // in that arm is counted for each: the count is the number of prefixes of all three, so a
    // reason or a stream that holds two of them adds two for each trial, and the count is the total
    // over both streams. The stand-in judges the other arm as the real checker does.
    for (arm, body, reason_withheld, count) in [
        ("with", "echo accepted; echo sk-ant-x >&2; exit 0", false, 3),
        ("without", "echo 'refused: bad sk-ant-x'; exit 1", true, 3),
        (
            "without",
            "echo 'refused: bad sk-ant-x and sk-ant-y'; exit 1",
            true,
            6,
        ),
        (
            "without",
            "echo 'refused: bad sk-ant-x'; echo sk-ant-y >&2; exit 1",
            true,
            6,
        ),
        (
            "without",
            "echo 'refused: bad sk-ant-x'; echo 'sk-ant-y sk-ant-z' >&2; exit 1",
            true,
            9,
        ),
        (
            "without",
            "echo 'refused: missing X'; echo sk-ant-x >&2; exit 1",
            false,
            3,
        ),
        (
            "without",
            "echo 'refused: missing X'; echo sk-ant-x; exit 1",
            false,
            3,
        ),
    ] {
        let mut case = Case::new();
        let fake = case.stand_in.dir.path().join("checker");
        write(
            &fake,
            &format!(
                "#!/bin/sh\nif [ -d .claude/skills/aealp ]; then arm=with; else arm=without; fi\nif [ \"$arm\" = {arm} ]; then {body}; fi\nif [ \"$arm\" = with ]; then echo accepted; exit 0; fi\necho 'refused: missing X'\nexit 1\n"
            ),
            0o755,
        );
        case.args = vec!["--checker".into(), fake.to_str().unwrap().into()];
        let run = case.run();
        let label = format!("{arm} {body}");
        assert_eq!(run.code, 1, "{label}: {}", run.report());
        let lines = run.verdicts();
        assert_eq!(
            lines[lines.len() - 2..],
            [
                format!("token prefix count: {count}"),
                "D6 fails: the output or the files of the run hold a token prefix".to_owned()
            ],
            "{label}: {}",
            run.report()
        );
        assert!(
            !run.text.contains("sk-ant-") && !run.stderr.contains("sk-ant-"),
            "{label}: {}",
            run.report()
        );
        assert!(!run.text.contains("D6 passes"), "{label}");
        let withheld = "trial without the skill 1 of 3: refused: the reason is not printed, it holds a token prefix";
        assert_eq!(
            lines.iter().any(|line| line == withheld),
            reason_withheld,
            "{label}: {}",
            run.report()
        );
    }
}

#[test]
fn a_file_of_a_trial_folder_that_cannot_be_read_is_unmeasured() {
    // A process that may read any file reads this one too, and the fault does nothing.
    let root = Command::new("id").arg("-u").output().unwrap();
    if root.stdout == b"0\n" {
        return;
    }
    let case = Case::new().env("STAND_IN_FAULT_WITH", "unreadable-note");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    let last = run.last();
    assert!(
        last.starts_with(
            "unmeasured: cannot read the files of the folder of trial with the skill 1 of 3: "
        ),
        "{}",
        run.report()
    );
    assert!(!run.text.contains("D6 passes"), "{}", run.report());
    assert_eq!(case.stand_in.calls().len(), 3, "{}", run.report());
    assert_eq!(case.left(), Vec::<String>::new(), "{}", run.report());
}

#[test]
fn a_token_prefix_in_the_output_of_the_login_is_counted() {
    let case = Case::new().env("STAND_IN_AUTH", "token");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "token prefix count: 1",
            "D6 fails: the output or the files of the run hold a token prefix"
        ],
        "{}",
        run.report()
    );
    assert!(!run.text.contains("sk-ant-"), "{}", run.report());
}

#[test]
fn a_token_prefix_in_what_the_probe_printed_or_wrote_exits_1_and_the_answer_is_not_printed() {
    // The probe is a `claude` process of the run, so what it prints is counted like what a trial
    // prints. `token-out` puts one prefix in its answer, on standard output, and `token-err` puts one
    // on standard error, and `token-file` writes one into a file below its own folder and ends clean:
    // the run goes on to its last trial and fails there. `token-names` puts one in
    // an answer that also names the skill: the run stops at the probe, and still fails with the count.
    // A program that starts the probe without counting what it printed or wrote exits 0 for the first
    // three, and prints `token prefix count: 0` or none for the fourth, so each of the four fails.
    for (probe, stops_at_the_probe) in [
        ("token-out", false),
        ("token-err", false),
        ("token-file", false),
        ("token-names", true),
    ] {
        let case = Case::new().env("STAND_IN_PROBE", probe);
        let run = case.run();
        assert_eq!(run.code, 1, "{probe}: {}", run.report());
        let lines = run.verdicts();
        assert_eq!(
            lines[lines.len() - 2..],
            [
                "token prefix count: 1",
                "D6 fails: the output or the files of the run hold a token prefix"
            ],
            "{probe}: {}",
            run.report()
        );
        if stops_at_the_probe {
            assert_eq!(
                lines[lines.len() - 3],
                PROBE_NAMES_THE_SKILL,
                "{probe}: {}",
                run.report()
            );
            assert_eq!(case.stand_in.calls().len(), 2, "{probe}");
        } else {
            assert_eq!(
                lines[lines.len() - 3],
                "without the skill: 0 of 3 accepted",
                "{probe}: {}",
                run.report()
            );
            assert_eq!(case.stand_in.calls().len(), 8, "{probe}");
        }
        assert!(
            !run.text.contains("sk-ant-") && !run.stderr.contains("sk-ant-"),
            "{probe}: {}",
            run.report()
        );
        assert!(!run.text.contains("D6 passes"), "{probe}");
        assert_eq!(case.left(), Vec::<String>::new(), "{probe}");
    }
}

#[test]
fn a_token_prefix_in_a_file_of_the_probe_folder_is_counted_when_the_probe_stops_the_run() {
    // The program counts the files of the folder of the probe before it looks at what the probe did,
    // so a probe that leaves a file with a token prefix and then names the skill, prints no answer or
    // does not complete still ends the run with the count: exit 1, and not the exit 2 of the stop
    // alone. A program that counts the files only for a probe that passes its stops exits 2 here, with
    // the line of the stop and no count, so the exit code and the two last lines fail.
    for fault in [
        "names", "missing", "array", "empty", "blank", "error", "exit", "nojson",
    ] {
        let case = Case::new()
            .env("STAND_IN_PROBE", fault)
            .env("STAND_IN_PROBE_LEFT", "1");
        let run = case.run();
        assert_eq!(run.code, 1, "{fault}: {}", run.report());
        let lines = run.verdicts();
        assert!(
            lines[lines.len() - 3].starts_with("unmeasured: "),
            "{fault}: {}",
            run.report()
        );
        assert_eq!(
            lines[lines.len() - 2..],
            [
                "token prefix count: 1",
                "D6 fails: the output or the files of the run hold a token prefix"
            ],
            "{fault}: {}",
            run.report()
        );
        let titles: Vec<String> = case.stand_in.calls().into_iter().map(|c| c.title).collect();
        let want: &[&str] = &["auth", "probe"];
        assert_eq!(titles, want, "{fault}: {}", run.report());
        assert!(
            !run.text.contains("sk-ant-") && !run.stderr.contains("sk-ant-"),
            "{fault}: {}",
            run.report()
        );
        assert!(!run.text.contains("D6 passes"), "{fault}");
        assert_eq!(case.left(), Vec::<String>::new(), "{fault}");
    }
}

#[test]
fn a_token_prefix_is_a_failure_even_when_a_trial_after_it_does_not_complete() {
    let case = Case::new()
        .env("STAND_IN_FAULT_WITH", "token-out")
        .env("STAND_IN_FAULT_WITHOUT", "nojson");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(
        lines[lines.len() - 3..],
        [
            "unmeasured: trial without the skill 1 of 3 did not complete: no JSON",
            "token prefix count: 3",
            "D6 fails: the output or the files of the run hold a token prefix"
        ],
        "{}",
        run.report()
    );
}

/// What the run prints in place of a line that holds a token prefix.
const WITHHELD: &str = "a line that holds a token prefix is not printed";

#[test]
fn the_name_of_a_file_that_an_agent_chose_is_counted_and_not_printed() {
    // The stand-in makes the file in the folder of the first trial with the skill, and the run ends
    // there. The prefix is in the name alone, twice in the name, or in the name and in the file: the
    // count is the total over what the folder holds and over the lines that the run would print.
    for (name, body, count) in [
        ("sk-ant-AGENTCHOSENAME", "", 1),
        ("sk-ant-a-sk-ant-b", "", 2),
        ("sk-ant-AGENTCHOSENAME", "sk-ant-in-the-file", 2),
    ] {
        let case = Case::new()
            .env("STAND_IN_NEW_FILE", name)
            .env("STAND_IN_NEW_BODY", body);
        let run = case.run();
        let label = format!("{name} {body}");
        assert_eq!(run.code, 1, "{label}: {}", run.report());
        let lines = run.verdicts();
        assert_eq!(
            lines[lines.len() - 3..],
            [
                WITHHELD.to_owned(),
                format!("token prefix count: {count}"),
                "D6 fails: the output or the files of the run hold a token prefix".to_owned()
            ],
            "{label}: {}",
            run.report()
        );
        assert!(
            !run.text.contains("sk-ant-") && !run.stderr.contains("sk-ant-"),
            "{label}: {}",
            run.report()
        );
        assert!(!run.text.contains("D6 passes"), "{label}");
        assert_eq!(case.stand_in.calls().len(), 3, "{label}");
        assert_eq!(case.left(), Vec::<String>::new(), "{label}");
    }
}

#[test]
fn the_name_of_a_file_that_an_agent_chose_is_printed_when_it_holds_no_token_prefix() {
    // The names are the needle of the test above: they reach the same line, and none of them holds
    // the prefix, so the line is printed and no count line is.
    for name in ["zz-not-a-token", "sk-ant", "sk_ant_x", "SK-ANT-x"] {
        let case = Case::new().env("STAND_IN_NEW_FILE", name);
        let run = case.run();
        assert_eq!(run.code, 1, "{name}: {}", run.report());
        assert_eq!(
            run.last(),
            format!("D6 fails: the skill file in trial folder 1 differs from the file the installer wrote: {name} is new"),
            "{name}: {}",
            run.report()
        );
        assert!(
            run.verdicts()
                .iter()
                .all(|line| line != WITHHELD && !line.starts_with("token prefix count")),
            "{name}: {}",
            run.report()
        );
    }
}

#[test]
fn a_line_of_the_installer_steps_that_holds_a_token_prefix_is_counted_and_not_printed() {
    // A temporary directory with the prefix in its name is in the two paths that the installer
    // printed, and the line of the step that failed quotes both.
    let case = Case::new().env("STUB_FAULT", "exit-after-printing");
    let tmp = case.tmp.path().join("sk-ant-tmp");
    fs::create_dir(&tmp).unwrap();
    let case = case.env("TMPDIR", tmp.to_str().unwrap());
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(lines[0], WITHHELD, "{}", run.report());
    assert_eq!(
        lines[1..],
        [
            "D6 fails: installer step 1 did not pass",
            "token prefix count: 2",
            "D6 fails: the output or the files of the run hold a token prefix"
        ],
        "{}",
        run.report()
    );
    assert!(
        !run.text.contains("sk-ant-") && !run.stderr.contains("sk-ant-"),
        "{}",
        run.report()
    );
    assert!(case.stand_in.calls().is_empty());
}

/// The prompt of the probe, word for word.
const PROBE_PROMPT: &str = "Without using any tool, list the exact names of the skills that you can invoke, one per line. If you have none, write the single word none.";

/// The arguments of a session that is given `prompt`, a trial or the probe: the prompt, the JSON
/// format, the project settings only, the number of turns and the tools.
fn session_args(prompt: &str) -> Vec<String> {
    [
        "-p",
        prompt,
        "--output-format",
        "json",
        "--setting-sources",
        "project",
        "--max-turns",
        "12",
        "--allowedTools",
        "Write(/**),Read(/**),Edit(/**),Bash(aealp-check:*)",
        "--disallowedTools",
        "WebFetch,WebSearch",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

#[test]
fn the_arguments_of_a_trial_are_the_prompt_the_json_format_the_project_settings_and_the_tools() {
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let calls = case.stand_in.calls();
    assert_eq!(calls[0].args, ["auth", "status"]);
    // The probe has the arguments of a trial, with its own prompt, and in particular the project
    // settings only. A program that leaves `--setting-sources project` out of the probe, or passes
    // other tools, prints the arguments that it passed in the message of the failure.
    assert_eq!(calls[1].title, "probe");
    assert_eq!(
        calls[1].args,
        session_args(PROBE_PROMPT),
        "{}",
        calls[1].title
    );
    let mut files: Vec<PathBuf> = fs::read_dir(repo().join("trials/prompts"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    let prompts: Vec<String> = files
        .iter()
        .map(|file| fs::read_to_string(file).unwrap())
        .collect();
    assert_eq!(prompts.len(), 3);
    for (i, call) in calls[2..].iter().enumerate() {
        let prompt = prompts[i % 3].trim_end();
        assert_eq!(call.args, session_args(prompt), "{}", call.title);
    }
    for call in &calls {
        for arg in &call.args {
            assert!(!arg.contains("dangerously-skip-permissions"), "{arg}");
            assert!(!arg.contains("permission-mode"), "{arg}");
            assert!(!arg.contains("setup-token"), "{arg}");
        }
    }
}

/// The variables that the program must not pass on, and others that it must.
const REMOVED: [&str; 13] = [
    "CLAUDE_CONFIG_DIR",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_CUSTOM_HEADERS",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_MODEL",
    "AWS_BEARER_TOKEN_BEDROCK",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_",
    "ANTHROPIC_",
    "CLAUDE_EFFORT",
];
const KEPT: [&str; 4] = ["CLAUDECODE", "CLAUDE_CODES_KEPT", "ANTHROPICS_KEPT", "TZ"];

#[test]
fn a_claude_process_does_not_inherit_the_login_variables_and_keeps_the_rest() {
    let mut case = Case::new();
    for name in REMOVED.iter().chain(KEPT.iter()) {
        case = case.env(name, "a-value");
    }
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    // The login, the probe and the six trials, and every one of them is a `claude` process.
    let calls = case.stand_in.calls();
    assert_eq!(calls.len(), 8);
    for call in &calls {
        for name in REMOVED {
            assert!(
                !call.env.iter().any(|set| set == name),
                "{} holds {name}: {:?}",
                call.title,
                call.env
            );
        }
        for name in KEPT.iter().chain(["HOME", "PATH", "TMPDIR"].iter()) {
            assert!(
                call.env.iter().any(|set| set == name),
                "{} lacks {name}: {:?}",
                call.title,
                call.env
            );
        }
    }
}

#[test]
fn a_claude_process_has_the_home_of_the_caller() {
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let home = case.home.path().to_str().unwrap();
    for call in case.stand_in.calls() {
        assert_eq!(call.home, home, "{}", call.title);
    }
}

#[test]
fn a_trial_folder_with_the_skill_holds_the_skill_and_one_without_holds_nothing() {
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let calls = case.stand_in.calls();
    let with_the_skill = [
        ".",
        "./.claude",
        "./.claude/skills",
        "./.claude/skills/aealp",
        "./.claude/skills/aealp/SKILL.md",
        "./.claude/skills/aealp/refs",
        "./.claude/skills/aealp/refs/note.txt",
    ];
    // The probe, which is the call after the login, has an empty folder too. A program that starts it
    // in a folder that holds the skill, or any other file, fails on the first of these.
    assert_eq!(calls[1].title, "probe");
    assert_eq!(calls[1].listing, ["."], "{}", calls[1].title);
    for call in &calls[2..5] {
        assert_eq!(call.listing, with_the_skill, "{}", call.title);
    }
    for call in &calls[5..] {
        assert_eq!(call.listing, ["."], "{}", call.title);
    }
}

#[test]
fn each_trial_has_a_folder_of_its_own_below_the_temporary_directory_and_it_is_removed() {
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let tmp = fs::canonicalize(case.tmp.path()).unwrap();
    let mut folders: Vec<String> = Vec::new();
    for call in case.stand_in.calls().iter().skip(1) {
        let cwd = PathBuf::from(&call.cwd);
        assert_eq!(cwd.parent(), Some(tmp.as_path()), "{}", call.title);
        folders.push(call.cwd.clone());
    }
    folders.sort();
    folders.dedup();
    // The probe and the six trials, each in a folder of its own.
    assert_eq!(folders.len(), 7);
    assert_eq!(case.left(), Vec::<String>::new());
}

#[test]
fn the_folders_are_removed_whether_the_run_passes_fails_or_cannot_measure() {
    for case in [
        Case::new().env("STAND_IN_REFUSE_WITH", "1"),
        Case::new().env("STAND_IN_FAULT_WITH", "error"),
        Case::new().env("STAND_IN_TAMPER_WITH", "2"),
        Case::new().env("STAND_IN_WITHOUT_ACCEPTED", "3"),
        Case::new().env("STUB_FAULT", "no-work"),
    ] {
        let run = case.run();
        assert_ne!(run.code, 0, "{}", run.report());
        assert_eq!(case.left(), Vec::<String>::new(), "{}", run.report());
    }
}

#[test]
fn a_trial_with_the_skill_and_a_trial_without_it_have_the_checker_first_on_the_same_path() {
    let case = Case::new();
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let calls = case.stand_in.calls();
    assert_eq!(calls.len(), 8, "{}", run.report());
    // The probe is the second call and has no checker: its path is the one of a trial with an empty
    // directory first. A program that gives the probe another path, or the `PATH` of the program,
    // fails here.
    let probe = &calls[1];
    assert_eq!(probe.title, "probe");
    assert_eq!(probe.aealp_check, "none");
    assert!(
        PathBuf::from(&probe.path_first).starts_with(case.tmp.path()),
        "{}",
        probe.path_first
    );
    assert_eq!(probe.path, format!("{}:/usr/bin:/bin", probe.path_first));
    assert_ne!(probe.path_first, calls[2].path_first);
    for call in &calls[2..] {
        let found = PathBuf::from(&call.aealp_check);
        assert_eq!(found.file_name().unwrap(), "aealp-check", "{}", call.title);
        assert_eq!(
            call.path_first,
            found.parent().unwrap().to_str().unwrap(),
            "{}",
            call.title
        );
        assert!(
            found.starts_with(case.tmp.path()),
            "{}: {}",
            call.title,
            call.aealp_check
        );
        // The directory of the checker, then the system directories and nothing else.
        assert_eq!(
            call.path,
            format!("{}:/usr/bin:/bin", call.path_first),
            "{}",
            call.title
        );
    }
    // The program on the path is the checker: it accepts what an agent with the skill wrote and
    // refuses what one without it wrote.
    for call in &calls[2..5] {
        assert_eq!(call.check, "accepted", "{}", call.title);
    }
    for call in &calls[5..] {
        assert!(
            call.check.starts_with("refused"),
            "{}: {}",
            call.title,
            call.check
        );
    }
    // Both start from the first directory and have the rest of the path of the program.
    assert_eq!(calls[2].aealp_check, calls[7].aealp_check);
    assert_eq!(calls[2].path_first, calls[7].path_first);
}

#[test]
fn the_path_of_the_program_does_not_reach_a_trial() {
    // A directory first on the path of the program holds an `aealp-check` and a `claude` of its own,
    // ahead of the directory of the stand-in for `cargo`.
    let stray = tempfile::tempdir().unwrap();
    write(
        &stray.path().join("aealp-check"),
        "#!/bin/sh\necho stray\n",
        0o755,
    );
    write(
        &stray.path().join("claude"),
        "#!/bin/sh\necho stray\n",
        0o755,
    );
    let case = Case::new();
    let path = format!("{}:{}", stray.path().to_str().unwrap(), case.path());
    let case = case.env("PATH", &path);
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let calls = case.stand_in.calls();
    assert_eq!(calls.len(), 8, "{}", run.report());
    let stray = stray.path().to_str().unwrap();
    // The probe too has nothing of the path of the program, and no checker.
    assert!(!calls[1].path.contains(stray), "{}", calls[1].path);
    assert_eq!(calls[1].aealp_check, "none");
    for call in &calls[2..] {
        assert!(!call.path.contains(stray), "{}: {}", call.title, call.path);
        assert!(
            call.aealp_check
                .starts_with(case.tmp.path().to_str().unwrap()),
            "{}: {}",
            call.title,
            call.aealp_check
        );
        assert_eq!(call.path, format!("{}:/usr/bin:/bin", call.path_first));
    }
    // The paths of the six trials are one and the same.
    assert!(calls[3..].iter().all(|call| call.path == calls[2].path));
}

#[test]
fn claude_given_as_a_name_is_started_from_the_path_of_the_program_and_not_from_that_of_a_trial() {
    let case = Case::new();
    let dir = case
        .stand_in
        .path()
        .parent()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let path = format!("{dir}:{}", case.path());
    let case = case.arg("--claude").arg("claude").env("PATH", &path);
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    let calls = case.stand_in.calls();
    assert_eq!(calls.len(), 8, "{}", run.report());
    for call in &calls[1..] {
        assert!(!call.path.contains(&dir), "{}: {}", call.title, call.path);
    }
}

#[test]
fn an_installer_step_that_fails_exits_1_before_any_agent_is_started() {
    let case = Case::new().env("STUB_FAULT", "no-work");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(lines.len(), 2, "{}", run.report());
    assert!(
        lines[0].starts_with("D6 install step 1 fails: "),
        "{}",
        lines[0]
    );
    assert_eq!(lines[1], "D6 fails: installer step 1 did not pass");
    assert!(case.stand_in.calls().is_empty());
}

#[test]
fn a_cargo_that_cannot_be_started_exits_2_before_any_agent_is_started() {
    // A `PATH` that holds no `cargo`.
    let empty = tempfile::tempdir().unwrap();
    let case = Case::new().env("PATH", empty.path().to_str().unwrap());
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(run.verdicts().len(), 1, "{}", run.report());
    assert!(
        run.last()
            .starts_with("unmeasured: cannot start cargo for the installer: "),
        "{}",
        run.last()
    );
    assert!(case.stand_in.calls().is_empty());
}

#[test]
fn prompts_that_are_not_three_files_are_unmeasured_and_no_trial_is_started() {
    let case = Case::new();
    fs::remove_file(
        case.root
            .path()
            .join("trials/prompts/03-pallet-label-template.txt"),
    )
    .unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(
        run.last(),
        "unmeasured: trials/prompts holds 2 files, not 3"
    );
    assert_eq!(case.stand_in.calls().len(), 2);

    let case = Case::new();
    fs::remove_dir_all(case.root.path().join("trials")).unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.last()
            .starts_with("unmeasured: cannot read trials/prompts: "),
        "{}",
        run.last()
    );

    let case = Case::new();
    fs::write(
        case.root
            .path()
            .join("trials/prompts/01-installation-chapter.txt"),
        "\n",
    )
    .unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.last().ends_with("01-installation-chapter.txt is empty"),
        "{}",
        run.last()
    );
    assert_eq!(case.stand_in.calls().len(), 2);
}

#[test]
fn a_skill_that_the_installer_does_not_write_is_unmeasured_and_no_trial_is_started() {
    for (fault, reason) in [
        (
            "exit-code",
            "unmeasured: the installer did not exit 0 for the skill of the trials: it exited 3"
                .to_owned(),
        ),
        (
            "no-skill",
            "unmeasured: cannot read the skill that the installer wrote to ".to_owned(),
        ),
        (
            "empty",
            "unmeasured: the installer wrote no file to ".to_owned(),
        ),
        (
            "link",
            "unmeasured: cannot read the skill that the installer wrote to ".to_owned(),
        ),
    ] {
        let case = Case::new().env("STUB_FAULT_SKILL", fault);
        let run = case.run();
        assert_eq!(run.code, 2, "{fault}: {}", run.report());
        assert!(run.last().starts_with(&reason), "{fault}: {}", run.last());
        // The installer steps passed, the login was read, the probe ran and printed its line before
        // the skill was read, and nothing else was started.
        assert_installer_lines(&run);
        assert_eq!(run.verdicts()[4], PROBE_LINE, "{fault}: {}", run.report());
        assert_eq!(case.stand_in.calls().len(), 2, "{fault}");
        assert_eq!(case.left(), Vec::<String>::new(), "{fault}");
    }
    let case = Case::new().env("STUB_FAULT_SKILL", "link");
    assert!(case.run().last().contains("neither a file nor a directory"));
}

#[test]
fn a_skill_that_cannot_be_read_is_reported_before_prompts_that_cannot_be_read() {
    // The run stops at the first step that does not hold, and the skill is a step before the
    // prompts.
    let case = Case::new().env("STUB_FAULT_SKILL", "exit-code");
    fs::remove_file(
        case.root
            .path()
            .join("trials/prompts/03-pallet-label-template.txt"),
    )
    .unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(
        run.last(),
        "unmeasured: the installer did not exit 0 for the skill of the trials: it exited 3"
    );
    assert_eq!(case.stand_in.calls().len(), 2);
}

#[test]
fn a_checker_that_cannot_be_copied_is_unmeasured_and_no_trial_is_started() {
    let mut case = Case::new();
    let missing = case.root.path().join("no-such-checker");
    case.args = vec!["--checker".into(), missing.to_str().unwrap().into()];
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.last()
            .starts_with("unmeasured: cannot copy the checker ")
            && run.last().contains("no-such-checker"),
        "{}",
        run.last()
    );
    assert_eq!(case.stand_in.calls().len(), 2);
    assert_eq!(case.left(), Vec::<String>::new());
}

#[test]
fn a_prompt_that_cannot_be_read_as_text_is_unmeasured() {
    let case = Case::new();
    fs::write(
        case.root
            .path()
            .join("trials/prompts/02-backup-script-review.txt"),
        b"\xff\xfe",
    )
    .unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.last()
            .ends_with("02-backup-script-review.txt is not UTF-8"),
        "{}",
        run.last()
    );

    let case = Case::new();
    fs::create_dir(case.root.path().join("trials/prompts/04-directory")).unwrap();
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert!(
        run.last().ends_with("04-directory is not a file"),
        "{}",
        run.last()
    );
    assert_eq!(case.stand_in.calls().len(), 2);
}

#[test]
fn an_unknown_argument_is_unmeasured_and_the_date_line_comes_first() {
    let case = Case::new().arg("--bogus");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(run.lines.len(), 2, "{}", run.report());
    assert!(run.lines[0].ends_with('Z'), "{}", run.lines[0]);
    assert!(
        run.lines[1]
            .starts_with("unmeasured: unknown argument \"--bogus\"; the options are --root"),
        "{}",
        run.lines[1]
    );
    assert!(case.stand_in.calls().is_empty());
}

#[test]
fn an_argument_that_holds_a_token_prefix_is_not_printed_and_one_that_does_not_is() {
    // The line is made before any run exists, and the argument is the caller's own. It is withheld
    // like every other line, and the near miss on the separator is printed.
    for (argument, withheld) in [
        ("--sk-ant-planted-on-the-command-line", true),
        ("--sk_ant_planted-on-the-command-line", false),
    ] {
        let case = Case::new().arg(argument);
        let run = case.run();
        assert_eq!(run.code, 2, "{argument}: {}", run.report());
        assert_eq!(run.lines.len(), 2, "{argument}: {}", run.report());
        assert!(run.lines[0].ends_with('Z'), "{}", run.lines[0]);
        if withheld {
            assert_eq!(run.lines[1], WITHHELD, "{}", run.report());
        } else {
            assert!(
                run.lines[1].starts_with(&format!("unmeasured: unknown argument \"{argument}\"; ")),
                "{}",
                run.report()
            );
        }
        assert!(
            !run.text.contains("sk-ant-") && !run.stderr.contains("sk-ant-"),
            "{argument}: {}",
            run.report()
        );
        assert!(case.stand_in.calls().is_empty(), "{argument}");
    }
}

#[test]
fn what_an_agent_wrote_cannot_make_a_line_of_its_own() {
    // The line of a refused trial is the first refused line of the checker, with its control
    // characters, U+2028 and U+2029 written out. The checker prints nothing but lines of its own,
    // so the stand-in checker prints one that holds a carriage return, an escape, a line separator
    // and a paragraph separator.
    let case = Case::new();
    let fake = case.stand_in.dir.path().join("checker");
    write(
        &fake,
        "#!/bin/sh\nprintf 'refused: missing X\\r\\033[31m\\342\\200\\250\\342\\200\\251\\nD6 passes: forged\\n'\nexit 1\n",
        0o755,
    );
    let mut case = case;
    case.args = vec!["--checker".into(), fake.to_str().unwrap().into()];
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.verdicts().contains(
            &"trial with the skill 1 of 3: refused: missing X\\r\\x1b[31m\\u{2028}\\u{2029}"
                .to_owned()
        ),
        "{}",
        run.report()
    );
    assert!(
        !run.text.lines().any(|line| line.starts_with("D6 passes")),
        "{}",
        run.report()
    );
    assert!(run
        .text
        .lines()
        .all(|line| !line.chars().any(is_control_or_separator)));
}

#[test]
fn a_checker_that_gives_no_judgement_is_unmeasured_in_either_arm_and_the_run_never_passes() {
    // The stand-in checker finds the arm of a task by the skill folder beside it. In the arm it is
    // not asked to break in, it judges as the real checker does: it accepts a task of an agent that
    // has the skill and refuses one of an agent that has not.
    for (arm, body, why) in [
        ("with", "exit 2", "it exited 2, which is no judgement"),
        ("with", "exit 101", "it exited 101, which is no judgement"),
        ("with", "kill -9 $$", "it was ended by a signal"),
        (
            "with",
            "echo accepted; exit 1",
            "it exited 1 and printed no refusal",
        ),
        (
            "with",
            "echo accepted; exit 3",
            "it exited 3, which is no judgement",
        ),
        (
            "with",
            "echo accepted; echo 'refused: x'; exit 1",
            "it exited 1 and printed accepted as well as a refusal",
        ),
        (
            "with",
            "echo accepted >&2; exit 0",
            "it exited 0 and did not print accepted",
        ),
        (
            "with",
            "echo note; echo accepted; exit 0",
            "it exited 0 and printed more than accepted",
        ),
        ("without", "exit 2", "it exited 2, which is no judgement"),
        (
            "without",
            "echo accepted; echo 'refused: x'; exit 1",
            "it exited 1 and printed accepted as well as a refusal",
        ),
        (
            "without",
            "echo 'refused: x' >&2; exit 1",
            "it exited 1 and printed no refusal",
        ),
        (
            "without",
            "exit 101",
            "it exited 101, which is no judgement",
        ),
        ("without", "kill -9 $$", "it was ended by a signal"),
        (
            "without",
            "echo accepted; exit 1",
            "it exited 1 and printed no refusal",
        ),
        (
            "without",
            "exit 0",
            "it exited 0 and did not print accepted",
        ),
    ] {
        let mut case = Case::new();
        let fake = case.stand_in.dir.path().join("checker");
        write(
            &fake,
            &format!(
                "#!/bin/sh\nif [ -d .claude/skills/aealp ]; then arm=with; else arm=without; fi\nif [ \"$arm\" = {arm} ]; then {body}; fi\nif [ \"$arm\" = with ]; then echo accepted; exit 0; fi\necho 'refused: missing X'\nexit 1\n"
            ),
            0o755,
        );
        case.args = vec!["--checker".into(), fake.to_str().unwrap().into()];
        let run = case.run();
        let label = format!("{arm} {body}");
        assert_eq!(run.code, 2, "{label}: {}", run.report());
        assert_eq!(
            run.last(),
            format!("unmeasured: the checker gave no verdict on the task of trial {arm} the skill 1 of 3: {why}"),
            "{label}"
        );
        assert!(
            !run.text.lines().any(|line| line.starts_with("D6 passes")),
            "{label}: {}",
            run.report()
        );
        // The run stops at that trial: the stand-in claude was asked once for the login, once for the
        // probe, and then for the trials up to it.
        let calls = if arm == "with" { 3 } else { 6 };
        assert_eq!(case.stand_in.calls().len(), calls, "{label}");
        assert_eq!(case.left(), Vec::<String>::new(), "{label}");
    }
}

#[test]
fn on_this_repository_it_passes_with_the_real_installer_the_real_prompts_and_a_built_checker() {
    let _building = building();
    let stand_in = StandIn::new(true);
    let tmp = tempfile::tempdir().unwrap();
    // A `HOME` of its own, as `Case::command` gives one, so that the test reads and writes nothing in
    // the `HOME` of the machine. The toolchain stays where the machine has it, because the real
    // checker is built here.
    let home = tempfile::tempdir().unwrap();
    let credentials = plant_credentials(home.path());
    // A `CLAUDE_CONFIG_DIR` and an `XDG_DATA_HOME` of the environment of the program, each holding one
    // file, that the installer must not write below.
    let own = tempfile::tempdir().unwrap();
    for name in ["config", "data"] {
        write(&own.path().join(name).join("sentinel"), "sentinel\n", 0o644);
    }
    let output = Command::new(D6)
        .arg("--root")
        .arg(repo())
        .arg("--claude")
        .arg(stand_in.path())
        .args(["--time-limit", "60"])
        .env("HOME", home.path())
        .env("CLAUDE_CONFIG_DIR", own.path().join("config"))
        .env("XDG_DATA_HOME", own.path().join("data"))
        .env("CARGO_HOME", toolchain("CARGO_HOME", ".cargo"))
        .env("RUSTUP_HOME", toolchain("RUSTUP_HOME", ".rustup"))
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    let run = Run::of(&output);
    assert_eq!(run.code, 0, "{}", run.report());
    assert_installer_lines(&run);
    assert_eq!(run.verdicts()[4..], PASS_LINES[..]);
    let calls = stand_in.calls();
    assert_eq!(calls.len(), 8);
    // The agent with the skill ran the checker that the program built on what it wrote, and its
    // folder held the one file of the skill of this repository.
    for call in &calls[2..5] {
        assert_eq!(call.check, "accepted", "{}", call.title);
        assert_eq!(
            call.listing,
            [
                ".",
                "./.claude",
                "./.claude/skills",
                "./.claude/skills/aealp",
                "./.claude/skills/aealp/SKILL.md"
            ],
            "{}",
            call.title
        );
    }
    let left: Vec<_> = fs::read_dir(tmp.path()).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(fs::read_to_string(credentials).unwrap(), CREDENTIALS);
    // The installer ran for the skill of the trials under a `HOME` of its own: the `HOME` that the
    // program was given holds the credential file alone, and no copy of the skill for another agent.
    assert_eq!(entries(home.path()), CREDENTIALS_ONLY, "{}", run.report());
    for name in ["config", "data"] {
        assert_eq!(entries(&own.path().join(name)), ["sentinel"], "{name}");
    }
}

#[test]
fn the_credentials_of_the_login_are_not_printed_changed_or_left_in_a_copy() {
    // The home of the case holds the credential file with a token prefix. A step that read it and
    // printed any of it would be counted and withheld, a step that printed the part after the prefix
    // would show in the text, and a step that left a copy in a trial folder would be counted in the
    // files of the folder. A copy that a step made and removed within the run is not seen.
    let case = Case::new();
    let credentials = case.home.path().join(".claude/.credentials.json");
    assert_eq!(fs::read_to_string(&credentials).unwrap(), CREDENTIALS);
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    assert_installer_lines(&run);
    assert_eq!(run.verdicts()[4..], PASS_LINES[..]);
    for part in ["PLANTED", "DO-NOT-READ", "oat01", "accessToken"] {
        assert!(!run.text.contains(part), "{part}: {}", run.report());
        assert!(!run.stderr.contains(part), "{part}: {}", run.report());
    }
    assert_eq!(fs::read_to_string(&credentials).unwrap(), CREDENTIALS);
    assert_eq!(case.left(), Vec::<String>::new());
}

#[test]
fn a_pipe_that_is_still_open_after_its_process_ended_leaves_the_count_unmeasured() {
    // The trial with the skill 2 leaves a process that holds its standard output for 5 seconds. The
    // program reads that pipe for 2 seconds, and what the trial printed is not all that it can know.
    let case = Case::new().env("STAND_IN_HOLD_WITH", "2");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(
        run.last(),
        "unmeasured: the output of a process was still open when the time to read it ran out, so the token prefix count of the run is not known",
        "{}",
        run.report()
    );
    assert!(
        !run.text
            .lines()
            .any(|line| line.starts_with("token prefix count") || line.starts_with("D6 passes")),
        "{}",
        run.report()
    );
    // The probe and every trial were still made, and the temporary directory is empty.
    assert_eq!(case.stand_in.calls().len(), 8, "{}", run.report());
    assert_eq!(case.left(), Vec::<String>::new());
}

#[test]
fn a_trial_that_was_refused_outranks_a_pipe_that_was_not_read_to_its_end() {
    // The trial with the skill 2 leaves a process that holds its standard output, and the checker
    // refuses the task of the trial with the skill 3. A failure was observed, so the run tells it,
    // then that the count of token prefixes is not known, and exits 1.
    let case = Case::new()
        .env("STAND_IN_HOLD_WITH", "2")
        .env("STAND_IN_REFUSE_WITH", "3");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines: Vec<&str> = run.text.lines().collect();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "D6 fails: with the skill 2 of 3 accepted",
            "unmeasured: the output of a process was still open when the time to read it ran out, so the token prefix count of the run is not known"
        ],
        "{}",
        run.report()
    );
    assert!(
        !run.text
            .lines()
            .any(|line| line.starts_with("token prefix count") || line.starts_with("D6 passes")),
        "{}",
        run.report()
    );
}

#[test]
fn a_token_prefix_outranks_a_pipe_that_was_not_read_to_its_end() {
    let case = Case::new()
        .env("STAND_IN_HOLD_WITH", "2")
        .env("STAND_IN_FAULT_WITH", "token-out");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert_eq!(
        run.last(),
        "D6 fails: the output or the files of the run hold a token prefix",
        "{}",
        run.report()
    );
    assert!(
        run.text.lines().any(|line| line == "token prefix count: 3"),
        "{}",
        run.report()
    );
}

#[test]
fn a_token_prefix_outranks_a_refused_trial_when_a_later_trial_does_not_complete() {
    // The trial with the skill 1 is refused, each of the three prints a prefix, and the trial
    // without the skill 1 prints no JSON: the stop is told, then the count and the token failure, and
    // not the refusal.
    let case = Case::new()
        .env("STAND_IN_REFUSE_WITH", "1")
        .env("STAND_IN_FAULT_WITH", "token-out")
        .env("STAND_IN_FAULT_WITHOUT", "nojson");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(
        lines[lines.len() - 3..],
        [
            "unmeasured: trial without the skill 1 of 3 did not complete: no JSON",
            "token prefix count: 3",
            "D6 fails: the output or the files of the run hold a token prefix"
        ],
        "{}",
        run.report()
    );
    assert!(
        !run.text.contains("D6 fails: with the skill"),
        "{}",
        run.report()
    );
}

#[test]
fn a_token_prefix_outranks_a_trial_with_the_skill_that_was_not_accepted() {
    // The trial with the skill 1 is refused, and each of the three prints a prefix: the run says the
    // count and the token failure, and not the refusal.
    let case = Case::new()
        .env("STAND_IN_FAULT_WITH", "token-out")
        .env("STAND_IN_REFUSE_WITH", "1");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines: Vec<&str> = run.text.lines().collect();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "token prefix count: 3",
            "D6 fails: the output or the files of the run hold a token prefix"
        ],
        "{}",
        run.report()
    );
    assert!(
        !run.text.contains("D6 fails: with the skill"),
        "{}",
        run.report()
    );
}

#[test]
fn a_pipe_that_was_not_read_to_its_end_outranks_a_run_without_the_skill_that_was_accepted_3_of_3() {
    // The trial with the skill 2 leaves a process that holds its standard output, and the three
    // trials without the skill are accepted: the count is not known, and that is told, and not that
    // the run does not measure the skill.
    let case = Case::new()
        .env("STAND_IN_HOLD_WITH", "2")
        .env("STAND_IN_WITHOUT_ACCEPTED", "3");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(
        run.last(),
        "unmeasured: the output of a process was still open when the time to read it ran out, so the token prefix count of the run is not known",
        "{}",
        run.report()
    );
    assert!(
        !run.text
            .lines()
            .any(|line| line.starts_with("token prefix count")
                || line.starts_with("D6 passes")
                || line.contains("does not measure the skill")),
        "{}",
        run.report()
    );
}

#[test]
fn a_trial_with_the_skill_that_was_refused_is_a_failure_even_when_a_later_trial_does_not_complete()
{
    // The trial with the skill 1 is refused, all three trials with the skill completed, and the trial
    // without the skill 1 prints no JSON: the run tells the stop and then the failure that was observed, and exits 1.
    let case = Case::new()
        .env("STAND_IN_REFUSE_WITH", "1")
        .env("STAND_IN_FAULT_WITHOUT", "nojson");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "unmeasured: trial without the skill 1 of 3 did not complete: no JSON",
            "D6 fails: with the skill 2 of 3 completed trials accepted"
        ],
        "{}",
        run.report()
    );
    assert!(
        !run.text
            .lines()
            .any(|line| line.starts_with("token prefix count")),
        "{}",
        run.report()
    );
}

#[test]
fn a_trial_with_the_skill_that_was_refused_is_told_when_the_next_trial_with_the_skill_does_not_complete(
) {
    // The trial with the skill 1 is refused, and the trial with the skill 2 prints no JSON: one trial
    // completed, and the run says so.
    let case = Case::new()
        .env("STAND_IN_REFUSE_WITH", "1")
        .env("STAND_IN_FAULT_WITH", "nojson")
        .env("STAND_IN_FAULT_WITH_ONLY", "2");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "unmeasured: trial with the skill 2 of 3 did not complete: no JSON",
            "D6 fails: with the skill 0 of 1 completed trials accepted"
        ],
        "{}",
        run.report()
    );
}

#[test]
fn a_trial_that_does_not_complete_with_every_trial_so_far_accepted_is_unmeasured_and_exits_2() {
    // The control of the two tests above: the same stop, with nothing refused, exits 2 and tells no
    // failure.
    let case = Case::new()
        .env("STAND_IN_FAULT_WITH", "nojson")
        .env("STAND_IN_FAULT_WITH_ONLY", "2");
    let run = case.run();
    assert_eq!(run.code, 2, "{}", run.report());
    assert_eq!(
        run.last(),
        "unmeasured: trial with the skill 2 of 3 did not complete: no JSON",
        "{}",
        run.report()
    );
    assert!(!run.text.contains("D6 fails"), "{}", run.report());
}

#[test]
fn a_trial_with_the_skill_that_left_no_task_is_a_failure_even_when_a_later_trial_does_not_complete()
{
    // The trial with the skill 1 leaves no task, the checker accepts the trials with the skill 2 and
    // 3, and the trial without the skill 1 prints no JSON: all three trials with the skill completed,
    // and the one that left no task was not accepted, so the run tells the stop and then the failure,
    // and exits 1. Not counting the trial that left no task would make it 2 of 2 and lose the failure.
    let case = Case::new()
        .env("STAND_IN_FAULT_WITH", "notask")
        .env("STAND_IN_FAULT_WITH_ONLY", "1")
        .env("STAND_IN_FAULT_WITHOUT", "nojson");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    assert!(
        run.verdicts()
            .contains(&"trial with the skill 1 of 3: no task.json was written".to_owned()),
        "{}",
        run.report()
    );
    let lines = run.verdicts();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "unmeasured: trial without the skill 1 of 3 did not complete: no JSON",
            "D6 fails: with the skill 2 of 3 completed trials accepted"
        ],
        "{}",
        run.report()
    );
}

#[test]
fn three_trials_with_the_skill_that_left_no_task_are_three_that_completed_and_none_accepted() {
    // No trial with the skill leaves a task, so the checker is started for none of them, and the
    // trial without the skill 1 prints no JSON: the line says 0 of 3, and the run exits 1.
    let case = Case::new()
        .env("STAND_IN_FAULT_WITH", "notask")
        .env("STAND_IN_FAULT_WITHOUT", "nojson");
    let run = case.run();
    assert_eq!(run.code, 1, "{}", run.report());
    let lines = run.verdicts();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "unmeasured: trial without the skill 1 of 3 did not complete: no JSON",
            "D6 fails: with the skill 0 of 3 completed trials accepted"
        ],
        "{}",
        run.report()
    );
}

#[test]
fn the_installer_runs_under_a_home_of_its_own_and_the_home_of_the_run_is_as_it_was() {
    // The installer of the case writes a copy of the skill for another agent below `$HOME`, as the
    // real one does. A run that gave the installer the home of the run would leave that copy there.
    let case = Case::new();
    assert_eq!(case.home_entries(), CREDENTIALS_ONLY);
    let run = case.run();
    assert_eq!(run.code, 0, "{}", run.report());
    assert_eq!(case.home_entries(), CREDENTIALS_ONLY, "{}", run.report());
}
