//! The launcher `checks/d2` and its exit codes: 0 holds, 1 does not hold, 2 cannot measure.
//!
//! Each failing mode runs in a scratch copy of the workspace, never in the repository itself.
//! The scratch copies build into the target directory of this workspace, so that the registry
//! crates are not built again.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("target"))
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            // fs::copy keeps the permission bits, so the launcher stays executable.
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A scratch copy of everything the launcher needs, without `target/` and `.git/`.
fn scratch_workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(repo().join(file), dir.path().join(file)).unwrap();
    }
    for part in ["crates", "checks", "schemas", "examples"] {
        copy_tree(&repo().join(part), &dir.path().join(part));
    }
    dir
}

fn run_launcher(root: &Path) -> Output {
    let mut command = Command::new(root.join("checks/d2"));
    command.env("CARGO_TARGET_DIR", target_dir());
    command.output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output
        .status
        .code()
        .expect("the launcher ended by a signal")
}

#[test]
fn the_launcher_passes_on_a_status_of_0() {
    let output = run_launcher(&repo());
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D2 passes: "),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_1() {
    let dir = scratch_workspace();
    let refused = dir.path().join("examples/exchange-a/refused");
    fs::remove_file(refused.join("missing-task-id.json")).unwrap();
    fs::remove_file(refused.join("missing-task-id.expect.json")).unwrap();
    let output = run_launcher(dir.path());
    assert_eq!(code(&output), 1, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D2 fails: no refused example for /task_id in exchange A"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_passes_on_a_status_of_2() {
    let dir = scratch_workspace();
    fs::remove_file(dir.path().join("schemas/exchange-b-report.schema.json")).unwrap();
    let output = run_launcher(dir.path());
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cannot read "),
        "{}",
        stdout(&output)
    );
    assert!(
        !stdout(&output).contains("cargo exited"),
        "the program's own status of 2 is passed on as it is: {}",
        stdout(&output)
    );
}

#[test]
fn without_cargo_the_launcher_exits_2() {
    // A PATH that holds dirname, which the launcher needs, and nothing else.
    let bin = tempfile::tempdir().unwrap();
    let dirname = ["/usr/bin/dirname", "/bin/dirname"]
        .into_iter()
        .map(Path::new)
        .find(|path| path.exists())
        .expect("this test needs dirname in /usr/bin or /bin");
    std::os::unix::fs::symlink(dirname, bin.path().join("dirname")).unwrap();
    let output = Command::new(repo().join("checks/d2"))
        .env("PATH", bin.path())
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 127"),
        "{}{}",
        stdout(&output),
        stderr(&output)
    );
}

/// Gives the copy its own package version. Cargo names build artifacts of workspace crates by
/// their relative path and version, not by the place of the workspace, so a copy with the same
/// version could be taken as up to date because a build of another copy is newer than its sources.
/// A copy that must be compiled has to be compiled.
fn give_the_copy_its_own_version(dir: &Path) {
    const OWN: &str = "0.1.0-launcher-test";
    let manifest = dir.join("Cargo.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(text.contains("version = \"0.1.0\""));
    fs::write(
        &manifest,
        text.replace("version = \"0.1.0\"", &format!("version = \"{OWN}\"")),
    )
    .unwrap();
    let lock = dir.join("Cargo.lock");
    let mut text = fs::read_to_string(&lock).unwrap();
    for name in ["aealp-check", "aealp-checks"] {
        let old = format!("name = \"{name}\"\nversion = \"0.1.0\"");
        assert!(text.contains(&old), "Cargo.lock has no {name} 0.1.0");
        text = text.replace(&old, &format!("name = \"{name}\"\nversion = \"{OWN}\""));
    }
    fs::write(&lock, text).unwrap();
}

#[test]
fn a_compile_error_in_the_check_makes_the_launcher_exit_2() {
    let dir = scratch_workspace();
    give_the_copy_its_own_version(dir.path());
    let source = dir.path().join("crates/aealp-checks/src/bin/d2.rs");
    let mut text = fs::read_to_string(&source).unwrap();
    text.push_str("\nfn broken() {\n    let _x: u32 = \"text\";\n}\n");
    fs::write(&source, text).unwrap();
    let output = run_launcher(dir.path());
    assert_eq!(code(&output), 2, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stderr(&output).contains("E0308"),
        "the build failed for another reason: {}",
        stderr(&output)
    );
    assert!(
        stdout(&output).contains("unmeasured: cargo exited 101"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn the_launcher_runs_from_any_current_directory() {
    let output = Command::new(repo().join("checks/d2"))
        .current_dir(std::env::temp_dir())
        .env("CARGO_TARGET_DIR", target_dir())
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}{}", stdout(&output), stderr(&output));
    assert!(
        stdout(&output).contains("D2 passes: "),
        "{}",
        stdout(&output)
    );
}
