//! D6 install, started as a program: 0 when the four steps pass, 1 when a step fails, 2 when it
//! cannot measure.
//!
//! One test runs it on this repository, through the real installer (`cargo run -q -p aealp-install
//! --`), with a HOME of its own that must stay as it was. The others run it on a scratch repository
//! with a `PATH` that finds a stand-in for `cargo` first: a shell script that answers `run -q -p
//! aealp-install --` and installs the skill the way the installer does, with the one fault that
//! `STUB_FAULT` names. A fault must fail the step that measures it, and no other.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a helper outside the test functions reports a failure by panicking"
)]

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

mod common;
use common::{is_control_or_separator, repo};

const D6: &str = env!("CARGO_BIN_EXE_d6-install");

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| repo().join("target"), PathBuf::from)
}

/// The stand-in for `cargo`: it answers `run -q -p aealp-install --` and installs `skill/aealp` of
/// the directory it is started in the way the installer does.
const STUB: &str = r#"#!/bin/sh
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
runs=$XDG_DATA_HOME/stub-runs
if [ -n "${STUB_LOG:-}" ]; then
    for v in HOME CLAUDE_CONFIG_DIR XDG_DATA_HOME; do
        eval "d=\${$v}"
        echo "$v=$d entries=$(ls -A "$d" | wc -l | tr -d ' ')" >>"$STUB_LOG"
    done
    echo "cwd=$(pwd)" >>"$STUB_LOG"
    echo "CARGO_HOME=${CARGO_HOME:-}" >>"$STUB_LOG"
    echo "RUSTUP_HOME=${RUSTUP_HOME:-}" >>"$STUB_LOG"
fi
n=0
if [ -f "$runs" ]; then n=$(cat "$runs"); fi
n=$((n + 1))
echo "$n" >"$runs"

say() {
    if [ "$fault" = forge ]; then
        printf '%-9s %s\r\033[31m\342\200\250\342\200\251\nD6 install step 4 passes: forged\n' "$1" "$2"
    else
        printf '%-9s %s\n' "$1" "$2"
    fi
}

copy() {
    rm -rf "$1"
    mkdir -p "$(dirname "$1")"
    cp -R "$src" "$1"
}

if [ "${1:-}" = --uninstall ]; then
    for p in "$claude" "$cursor"; do
        if [ -d "$p" ]; then
            case $fault in
            uninstall-removes-skills) rm -rf "$(dirname "$p")" ;;
            uninstall-leaves-path) ;;
            *) rm -rf "$p" ;;
            esac
            say removed "$p"
        fi
    done
    case $fault in
    uninstall-keeps-list) ;;
    *) rm -f "$list" ;;
    esac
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
    word=$st
    if [ "$fault" = always-installed ]; then word=installed; fi
    case $st in
    installed | updated)
        case $fault in
        no-work) ;;
        partial-copy)
            mkdir -p "$p"
            cp "$src/SKILL.md" "$p/SKILL.md"
            ;;
        update-keeps-edit)
            if [ "$st" = installed ]; then copy "$p"; fi
            ;;
        *) copy "$p" ;;
        esac
        ;;
    unchanged)
        case $fault in
        rewrite-unchanged) printf 'x' >>"$p/SKILL.md" ;;
        touch-unchanged) touch -t 200001010000 "$p/SKILL.md" ;;
        chmod-unchanged) chmod 600 "$p/SKILL.md" ;;
        update-both) if [ "$n" -ge 3 ]; then word=updated; fi ;;
        update-touches-other) if [ "$n" -ge 3 ]; then printf 'x' >>"$p/SKILL.md"; fi ;;
        esac
        ;;
    esac
    say "$word" "$p"
}

place "$claude"
place "$cursor"
case $fault in
no-list) ;;
half-list)
    mkdir -p "$(dirname "$list")"
    printf '%s\n' "$claude" >"$list"
    ;;
*)
    mkdir -p "$(dirname "$list")"
    printf '%s\n%s\n' "$claude" "$cursor" >"$list"
    ;;
esac
if [ "$fault" = exit-code ]; then exit 3; fi
"#;

fn write(path: &Path, text: &str, mode: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// A scratch repository: the stand-in for `cargo` in `bin/`, and a skill of three files.
fn stub_root() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("bin/cargo"), STUB, 0o755);
    let skill = dir.path().join("skill/aealp");
    write(
        &skill.join("SKILL.md"),
        "---\nname: aealp\n---\nbody\n",
        0o644,
    );
    write(
        &skill.join("scripts/run.sh"),
        "#!/bin/sh\necho run\n",
        0o755,
    );
    write(&skill.join("refs/note.txt"), "a note\n", 0o644);
    dir
}

/// The `PATH` of the test with `bin/` of the scratch repository `root` in front of it, so that the
/// stand-in is the `cargo` that a program finds.
fn path_with_stub(root: &Path) -> OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = vec![root.join("bin")];
    dirs.extend(std::env::split_paths(&path));
    std::env::join_paths(dirs).unwrap()
}

/// The check on `root`, with a scratch `TMPDIR` of its own and the fault of the stand-in.
fn d6(root: &Path, tmp: &Path, fault: &str) -> Output {
    Command::new(D6)
        .arg("--root")
        .arg(root)
        .env("PATH", path_with_stub(root))
        .env("TMPDIR", tmp)
        .env("STUB_FAULT", fault)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("the check ended by a signal")
}

fn report(output: &Output) -> String {
    format!(
        "exit {:?}\nstdout:\n{}stderr:\n{}",
        output.status.code(),
        stdout(output),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The lines after the date line.
fn verdicts(output: &Output) -> Vec<String> {
    stdout(output).lines().skip(1).map(str::to_string).collect()
}

fn scratch_dirs_left(tmp: &Path) -> Vec<String> {
    fs::read_dir(tmp)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("d6-install."))
        .collect()
}

#[test]
fn it_passes_with_an_installer_that_does_what_d6_says() {
    let root = stub_root();
    let tmp = tempfile::tempdir().unwrap();
    let output = d6(root.path(), tmp.path(), "");
    assert_eq!(code(&output), 0, "{}", report(&output));
    let date = stdout(&output).lines().next().unwrap().to_string();
    assert!(date.len() == 20 && date.ends_with('Z'), "{date}");
    let lines = verdicts(&output);
    assert_eq!(lines.len(), 4, "{}", report(&output));
    for (i, line) in lines.iter().enumerate() {
        let prefix = format!("D6 install step {} passes:", i + 1);
        assert!(line.starts_with(&prefix), "{line}");
    }
    // Step 3 edits the first file of the source in path order.
    assert!(
        lines[2].contains("after an edit of SKILL.md "),
        "{}",
        lines[2]
    );
    assert_eq!(scratch_dirs_left(tmp.path()), Vec::<String>::new());
}

/// Every fault, the step that fails for it, and a text of the reason.
const FAULTS: [(&str, u32, &str); 16] = [
    ("always-installed", 2, "the installer printed [installed"),
    ("no-work", 1, "is not there after the run"),
    ("partial-copy", 1, "is missing"),
    ("no-list", 1, "the list of installed paths cannot be read"),
    (
        "half-list",
        1,
        "the list of installed paths does not record the Cursor skill path",
    ),
    ("exit-code", 1, "the installer exited 3"),
    (
        "rewrite-unchanged",
        2,
        "changed the Claude skill path: SKILL.md changed: its",
    ),
    ("chmod-unchanged", 2, "SKILL.md changed: its mode"),
    (
        "touch-unchanged",
        2,
        "SKILL.md changed: its modification time",
    ),
    ("update-keeps-edit", 3, "is not back to the source bytes"),
    ("update-both", 3, "the installer printed [updated"),
    ("update-touches-other", 3, "changed it: SKILL.md changed"),
    (
        "uninstall-removes-skills",
        4,
        "--uninstall removed the file",
    ),
    (
        "uninstall-keeps-list",
        4,
        "the list of installed paths is still there",
    ),
    (
        "uninstall-leaves-path",
        4,
        "is still there after --uninstall",
    ),
    (
        "forge",
        1,
        "\\r\\x1b[31m\\u{2028}\\u{2029} | D6 install step 4 passes: forged",
    ),
];

#[test]
fn each_fault_fails_the_step_that_measures_it_and_stops_there() {
    for (fault, step, text) in FAULTS {
        let root = stub_root();
        let tmp = tempfile::tempdir().unwrap();
        let output = d6(root.path(), tmp.path(), fault);
        assert_eq!(code(&output), 1, "{fault}: {}", report(&output));
        let lines = verdicts(&output);
        assert_eq!(lines.len(), step as usize, "{fault}: {}", report(&output));
        for (i, line) in lines.iter().enumerate().take(step as usize - 1) {
            let prefix = format!("D6 install step {} passes:", i + 1);
            assert!(line.starts_with(&prefix), "{fault}: {line}");
        }
        let last = lines.last().unwrap();
        let prefix = format!("D6 install step {step} fails: ");
        assert!(last.starts_with(&prefix), "{fault}: {last}");
        assert!(last.contains(text), "{fault}: {text:?} not in {last}");
        assert_eq!(
            scratch_dirs_left(tmp.path()),
            Vec::<String>::new(),
            "{fault}"
        );
    }
}

#[test]
fn an_installer_that_prints_installed_every_time_fails_step_2() {
    let root = stub_root();
    let tmp = tempfile::tempdir().unwrap();
    let output = d6(root.path(), tmp.path(), "always-installed");
    assert_eq!(code(&output), 1, "{}", report(&output));
    let text = stdout(&output);
    assert!(text.contains("D6 install step 1 passes:"), "{text}");
    assert!(text.contains("D6 install step 2 fails: "), "{text}");
    assert!(!text.contains("D6 install step 3"), "{text}");
    assert!(!text.contains("D6 install step 4"), "{text}");
}

#[test]
fn what_the_installer_prints_cannot_make_a_line_of_its_own() {
    let root = stub_root();
    let tmp = tempfile::tempdir().unwrap();
    let output = d6(root.path(), tmp.path(), "forge");
    assert_eq!(code(&output), 1, "{}", report(&output));
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[1].starts_with("D6 install step 1 fails: "), "{text}");
    assert!(
        lines[1].contains("\\r\\x1b[31m\\u{2028}\\u{2029}"),
        "{text}"
    );
    assert!(
        lines[1].contains("| D6 install step 4 passes: forged]"),
        "{text}"
    );
    assert!(
        text.lines()
            .all(|l| !l.chars().any(is_control_or_separator)),
        "{text:?}"
    );
}

#[test]
fn the_installer_runs_in_the_repository_root_with_empty_directories_of_its_own() {
    let root = stub_root();
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("log");
    let sentinel = tempfile::tempdir().unwrap();
    let output = Command::new(D6)
        .arg("--root")
        .arg(root.path())
        .env("PATH", path_with_stub(root.path()))
        .env("TMPDIR", tmp.path())
        .env("STUB_LOG", &log)
        .env("HOME", sentinel.path().join("home"))
        .env("CLAUDE_CONFIG_DIR", sentinel.path().join("config"))
        .env("XDG_DATA_HOME", sentinel.path().join("data"))
        .env_remove("CARGO_HOME")
        .env("RUSTUP_HOME", "/rustup-of-the-check")
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", report(&output));
    let log = fs::read_to_string(&log).unwrap();
    let first_run: Vec<&str> = log.lines().take(6).collect();
    // The three variables name three different directories below the TMPDIR of the check, each
    // empty at the first run, and not those of the check's own environment.
    let tmp_text = tmp.path().display().to_string();
    let mut seen = Vec::new();
    for variable in ["HOME", "CLAUDE_CONFIG_DIR", "XDG_DATA_HOME"] {
        let line = first_run
            .iter()
            .find(|l| l.starts_with(&format!("{variable}=")))
            .unwrap_or_else(|| panic!("{variable} not logged: {log}"));
        let value = line
            .strip_prefix(&format!("{variable}="))
            .unwrap()
            .strip_suffix(" entries=0")
            .unwrap_or_else(|| panic!("{variable} was not empty: {line}"));
        assert!(value.starts_with(&tmp_text), "{line}");
        assert!(value.contains("d6-install."), "{line}");
        assert!(
            !value.starts_with(&sentinel.path().display().to_string()),
            "{line}"
        );
        seen.push(value.to_string());
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 3, "{log}");
    assert_eq!(
        log.lines().find(|l| l.starts_with("cwd=")).unwrap(),
        format!("cwd={}", fs::canonicalize(root.path()).unwrap().display())
    );
    // A cargo under the empty HOME still finds its cache: CARGO_HOME defaults from the real HOME of
    // the check, and RUSTUP_HOME, which the check's environment sets, is passed on as it is.
    assert!(
        first_run.contains(
            &format!(
                "CARGO_HOME={}",
                sentinel.path().join("home/.cargo").display()
            )
            .as_str()
        ),
        "{log}"
    );
    assert!(
        first_run.contains(&"RUSTUP_HOME=/rustup-of-the-check"),
        "{log}"
    );
    // The directories of the check's own environment were not made or written to.
    assert!(!sentinel.path().join("home").exists());
    assert!(!sentinel.path().join("config").exists());
    assert!(!sentinel.path().join("data").exists());
}

#[test]
fn a_cargo_that_cannot_be_started_cannot_be_measured() {
    let root = stub_root();
    let tmp = tempfile::tempdir().unwrap();
    // A `PATH` that holds no `cargo`.
    let empty = tempfile::tempdir().unwrap();
    let output = Command::new(D6)
        .arg("--root")
        .arg(root.path())
        .env("PATH", empty.path())
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}", report(&output));
    let lines = verdicts(&output);
    assert_eq!(lines.len(), 1, "{}", report(&output));
    assert!(
        lines[0].starts_with("unmeasured: cannot start cargo for the installer: "),
        "{}",
        lines[0]
    );
    assert_eq!(scratch_dirs_left(tmp.path()), Vec::<String>::new());
}

#[test]
fn a_missing_skill_cannot_be_measured() {
    let root = stub_root();
    let tmp = tempfile::tempdir().unwrap();
    fs::remove_dir_all(root.path().join("skill")).unwrap();
    let output = d6(root.path(), tmp.path(), "");
    assert_eq!(code(&output), 2, "{}", report(&output));
    assert!(verdicts(&output)[0].starts_with("unmeasured: cannot read "));
    fs::create_dir_all(root.path().join("skill/aealp/empty")).unwrap();
    let output = d6(root.path(), tmp.path(), "");
    assert_eq!(code(&output), 2, "{}", report(&output));
    assert!(verdicts(&output)[0].contains("holds no regular file"));
}

#[test]
fn an_unknown_argument_cannot_be_measured() {
    let output = Command::new(D6).arg("--bogus").output().unwrap();
    assert_eq!(code(&output), 2, "{}", report(&output));
    assert!(
        verdicts(&output)[0].starts_with("unmeasured: unknown argument "),
        "{}",
        report(&output)
    );
    let output = Command::new(D6).arg("--root").output().unwrap();
    assert_eq!(code(&output), 2, "{}", report(&output));
    assert!(verdicts(&output)[0].contains("--root needs a directory"));
}

#[test]
fn an_argument_that_is_not_utf_8_cannot_be_measured_and_does_not_panic() {
    use std::os::unix::ffi::OsStringExt;
    let bad = std::ffi::OsString::from_vec(vec![b'-', b'-', 0xff]);
    let output = Command::new(D6).arg(bad).output().unwrap();
    assert_eq!(code(&output), 2, "{}", report(&output));
    assert_eq!(
        verdicts(&output),
        ["unmeasured: an argument is not valid UTF-8"],
        "{}",
        report(&output)
    );
}

#[test]
fn a_temporary_directory_with_a_newline_in_its_name_cannot_be_measured() {
    let root = stub_root();
    let base = tempfile::tempdir().unwrap();
    let tmp = base.path().join("with\nnewline");
    fs::create_dir(&tmp).unwrap();
    let output = d6(root.path(), &tmp, "");
    assert_eq!(code(&output), 2, "{}", report(&output));
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(
        lines[1].starts_with("unmeasured: the temporary directory "),
        "{text}"
    );
    assert!(lines[1].contains("with\\nnewline"), "{text}");
    assert_eq!(scratch_dirs_left(&tmp), Vec::<String>::new());
}

#[test]
fn without_a_root_the_current_directory_is_measured() {
    let root = stub_root();
    let tmp = tempfile::tempdir().unwrap();
    let output = Command::new(D6)
        .current_dir(root.path())
        .env("PATH", path_with_stub(root.path()))
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", report(&output));
    assert_eq!(verdicts(&output).len(), 4);
}

/// The environment variable that names the toolchain, as the test's own environment has it.
fn toolchain(variable: &str, default: &str) -> PathBuf {
    match std::env::var_os(variable).filter(|v| !v.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => PathBuf::from(std::env::var_os("HOME").expect("HOME is not set")).join(default),
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn it_passes_on_this_repository_through_the_real_installer_and_touches_no_home() {
    let tmp = tempfile::tempdir().unwrap();
    // A HOME, CLAUDE_CONFIG_DIR and XDG_DATA_HOME of the check's own environment, each holding one
    // file, that must be as they are after the run. The toolchain is named explicitly, because the
    // HOME that the check starts the installer under is empty.
    let own = tempfile::tempdir().unwrap();
    for name in ["home", "config", "data"] {
        write(&own.path().join(name).join("sentinel"), "sentinel\n", 0o644);
    }
    let output = Command::new(D6)
        .arg("--root")
        .arg(repo())
        .env("TMPDIR", tmp.path())
        .env("CARGO_TARGET_DIR", target_dir())
        .env("HOME", own.path().join("home"))
        .env("CLAUDE_CONFIG_DIR", own.path().join("config"))
        .env("XDG_DATA_HOME", own.path().join("data"))
        .env("CARGO_HOME", toolchain("CARGO_HOME", ".cargo"))
        .env("RUSTUP_HOME", toolchain("RUSTUP_HOME", ".rustup"))
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", report(&output));
    let lines = verdicts(&output);
    assert_eq!(lines.len(), 4, "{}", report(&output));
    for (i, line) in lines.iter().enumerate() {
        let prefix = format!("D6 install step {} passes:", i + 1);
        assert!(line.starts_with(&prefix), "{line}");
    }
    for name in ["home", "config", "data"] {
        assert_eq!(names(&own.path().join(name)), ["sentinel"], "{name}");
    }
    assert_eq!(scratch_dirs_left(tmp.path()), Vec::<String>::new());
}
