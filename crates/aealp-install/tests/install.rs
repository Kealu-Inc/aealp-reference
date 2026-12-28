//! The installer, started as a program in a scratch repository with a scratch `HOME`,
//! `CLAUDE_CONFIG_DIR` and `XDG_DATA_HOME`. No test touches a real home: each starts the program
//! with an environment of its own, and a directory that a test expects to survive is one the test
//! creates.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test reports a failure by panicking at the failed unwrap or assertion"
)]
#![allow(
    clippy::arithmetic_side_effects,
    reason = "the two sums add a fixed 1,000,000,000 seconds to the Unix epoch, a time that cannot overflow"
)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};

const PROGRAM: &str = env!("CARGO_BIN_EXE_aealp-install");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir();
        // A name that is taken is tried again, a hundred times at most; any other error is the
        // answer, so that a temporary directory that is missing or cannot be written ends the test.
        for _ in 0..100 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("aealp-install-test.{}.{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Scratch(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!(
                    "cannot create a scratch directory in {}: {e}",
                    base.display()
                ),
            }
        }
        panic!("every scratch name in {} is taken", base.display());
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A scratch repository with a skill in it, and an empty `HOME`, `CLAUDE_CONFIG_DIR` and
/// `XDG_DATA_HOME`.
struct Fixture {
    dir: Scratch,
    root: PathBuf,
    home: PathBuf,
    config: PathBuf,
    xdg: PathBuf,
}

fn write(path: &Path, text: &str, mode: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn fixture() -> Fixture {
    let dir = Scratch::new();
    let base = dir.0.clone();
    let root = base.join("repo");
    let skill = root.join("skill/aealp");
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
    write(&skill.join("refs/deep/note.txt"), "a note\n", 0o644);
    fs::create_dir_all(skill.join("empty-dir")).unwrap();
    let home = base.join("home");
    let config = base.join("config");
    let xdg = base.join("xdg");
    for dir in [&home, &config, &xdg] {
        fs::create_dir_all(dir).unwrap();
    }
    Fixture {
        dir,
        root,
        home,
        config,
        xdg,
    }
}

impl Fixture {
    fn base(&self) -> &Path {
        &self.dir.0
    }

    fn source(&self) -> PathBuf {
        self.root.join("skill/aealp")
    }

    fn claude(&self) -> PathBuf {
        self.config.join("skills/aealp")
    }

    fn cursor(&self) -> PathBuf {
        self.home.join(".cursor/skills/aealp")
    }

    fn list(&self) -> PathBuf {
        self.xdg.join("aealp/installed")
    }

    /// The program, in the scratch repository, with nothing of the real environment.
    fn command(&self) -> Command {
        let mut command = Command::new(PROGRAM);
        command
            .env_clear()
            .env("HOME", &self.home)
            .env("CLAUDE_CONFIG_DIR", &self.config)
            .env("XDG_DATA_HOME", &self.xdg)
            .current_dir(&self.root);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }

    fn install(&self) -> Output {
        self.run(&[])
    }

    fn uninstall(&self) -> Output {
        self.run(&["--uninstall"])
    }

    /// Writes the list that an uninstall reads.
    fn set_list(&self, lines: &[String]) {
        fs::create_dir_all(self.list().parent().unwrap()).unwrap();
        let mut text = lines.join("\n");
        text.push('\n');
        fs::write(self.list(), text).unwrap();
    }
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
        .expect("the installer ended by a signal")
}

fn line(word: &str, path: &Path) -> String {
    format!("{word:<9} {}", path.display())
}

fn report(output: &Output) -> String {
    format!(
        "exit {:?}\nstdout:\n{}stderr:\n{}",
        output.status.code(),
        stdout(output),
        stderr(output)
    )
}

/// Asserts a run that exited 0 and printed exactly `expected`, one line each.
fn assert_lines(output: &Output, expected: &[String]) {
    assert_eq!(code(output), 0, "{}", report(output));
    assert_eq!(
        stdout(output).lines().collect::<Vec<_>>(),
        expected.iter().map(String::as_str).collect::<Vec<_>>(),
        "{}",
        report(output)
    );
    assert_eq!(stderr(output), "", "{}", report(output));
}

/// What a file, a directory or a link is, with what a comparison needs.
#[derive(Debug, PartialEq, Eq, Clone)]
struct Entry {
    kind: &'static str,
    mode: u32,
    bytes: Vec<u8>,
    mtime: (i64, i64),
}

/// Every entry below `dir`, by relative path, `symlink_metadata` throughout.
fn snapshot(dir: &Path) -> BTreeMap<String, Entry> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Entry>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let kind = if meta.file_type().is_symlink() {
                "link"
            } else if meta.is_dir() {
                "dir"
            } else {
                "file"
            };
            let bytes = if meta.is_file() {
                fs::read(&path).unwrap()
            } else if meta.file_type().is_symlink() {
                fs::read_link(&path)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
                    .into_bytes()
            } else {
                Vec::new()
            };
            let name = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            out.insert(
                name,
                Entry {
                    kind,
                    mode: meta.mode() & 0o7777,
                    bytes,
                    mtime: (meta.mtime(), meta.mtime_nsec()),
                },
            );
            if kind == "dir" {
                walk(base, &path, out);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// The snapshot of `dir` as an install makes it from `source`: the same files and directories and
/// bytes, a directory 755, a file 755 when the source file is executable and 644 otherwise.
fn expected_from(source: &Path) -> BTreeMap<String, (&'static str, u32, Vec<u8>)> {
    snapshot(source)
        .into_iter()
        .map(|(name, entry)| {
            let mode = match entry.kind {
                "dir" => 0o755,
                _ if entry.mode & 0o111 != 0 => 0o755,
                _ => 0o644,
            };
            (name, (entry.kind, mode, entry.bytes))
        })
        .collect()
}

fn content(dir: &Path) -> BTreeMap<String, (&'static str, u32, Vec<u8>)> {
    snapshot(dir)
        .into_iter()
        .map(|(name, entry)| (name, (entry.kind, entry.mode, entry.bytes)))
        .collect()
}

fn assert_equals_source(fx: &Fixture, target: &Path) {
    assert_eq!(
        content(target),
        expected_from(&fx.source()),
        "{} is not the source",
        target.display()
    );
    let own = fs::symlink_metadata(target).unwrap();
    assert!(own.is_dir() && own.mode() & 0o7777 == 0o755);
}

/// Sets the modification time of every file and directory under `dir`, and of `dir`, to a time
/// long ago, so that a later write shows as a different time whatever the clock resolution.
fn age(dir: &Path) {
    let old = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    for path in std::iter::once(dir.to_path_buf())
        .chain(snapshot(dir).into_keys().map(|name| dir.join(name)))
    {
        fs::File::open(&path).unwrap().set_modified(old).unwrap();
    }
}

#[test]
fn the_first_run_installs_both_paths_and_a_second_run_leaves_them_unchanged() {
    let fx = fixture();
    let output = fx.install();
    assert_lines(
        &output,
        &[
            line("installed", &fx.claude()),
            line("installed", &fx.cursor()),
        ],
    );
    assert_equals_source(&fx, &fx.claude());
    assert_equals_source(&fx, &fx.cursor());
    let output = fx.install();
    assert_lines(
        &output,
        &[
            line("unchanged", &fx.claude()),
            line("unchanged", &fx.cursor()),
        ],
    );
}

#[test]
fn the_status_line_is_the_word_padded_to_nine_characters_and_the_path() {
    let fx = fixture();
    let first = stdout(&fx.install());
    assert!(
        first.starts_with(&format!("installed {}\n", fx.claude().display())),
        "{first}"
    );
    write(&fx.claude().join("SKILL.md"), "edited\n", 0o644);
    let second = stdout(&fx.install());
    assert!(
        second.starts_with(&format!("updated   {}\n", fx.claude().display())),
        "{second}"
    );
    assert!(
        second.contains(&format!("\nunchanged {}\n", fx.cursor().display())),
        "{second}"
    );
}

#[test]
fn the_skill_is_copied_with_modes_that_do_not_depend_on_the_checkout() {
    let fx = fixture();
    write(&fx.source().join("SKILL.md"), "text\n", 0o600);
    write(&fx.source().join("scripts/run.sh"), "#!/bin/sh\n", 0o700);
    write(&fx.source().join("refs/deep/note.txt"), "n\n", 0o664);
    fs::set_permissions(fx.source().join("refs"), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(code(&fx.install()), 0);
    for target in [fx.claude(), fx.cursor()] {
        assert_equals_source(&fx, &target);
        let mode = |name: &str| fs::metadata(target.join(name)).unwrap().mode() & 0o7777;
        assert_eq!(mode("SKILL.md"), 0o644);
        assert_eq!(mode("scripts/run.sh"), 0o755);
        assert_eq!(mode("refs/deep/note.txt"), 0o644);
        assert_eq!(mode("refs"), 0o755);
    }
}

#[test]
fn an_unchanged_run_changes_no_bytes_or_modes_or_times() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    for target in [fx.claude(), fx.cursor()] {
        age(&target);
    }
    fs::File::open(fx.list())
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))
        .unwrap();
    let before = (
        snapshot(&fx.claude()),
        snapshot(&fx.cursor()),
        snapshot(&fx.xdg),
        snapshot(&fx.config),
        snapshot(&fx.home),
    );
    let output = fx.install();
    assert_lines(
        &output,
        &[
            line("unchanged", &fx.claude()),
            line("unchanged", &fx.cursor()),
        ],
    );
    let after = (
        snapshot(&fx.claude()),
        snapshot(&fx.cursor()),
        snapshot(&fx.xdg),
        snapshot(&fx.config),
        snapshot(&fx.home),
    );
    assert_eq!(before, after);
}

#[test]
fn an_update_makes_the_target_equal_to_the_source() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    let claude = fx.claude();
    // A file with other bytes, a file that the source does not have, a directory that it does not
    // have, a file that is gone, a mode that is other, a directory where the source has a file, and
    // a file where the source has a directory.
    write(&claude.join("SKILL.md"), "edited\n", 0o644);
    write(&claude.join("extra.txt"), "extra\n", 0o644);
    write(&claude.join("extra-dir/deeper/file.txt"), "extra\n", 0o644);
    fs::remove_file(claude.join("scripts/run.sh")).unwrap();
    fs::set_permissions(
        claude.join("refs/deep/note.txt"),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    fs::remove_dir_all(claude.join("empty-dir")).unwrap();
    write(&claude.join("empty-dir"), "now a file\n", 0o644);
    fs::remove_dir_all(claude.join("refs/deep")).unwrap();
    write(&claude.join("refs/deep"), "now a file\n", 0o644);
    let output = fx.install();
    assert_lines(
        &output,
        &[line("updated", &claude), line("unchanged", &fx.cursor())],
    );
    assert_equals_source(&fx, &claude);
    assert_equals_source(&fx, &fx.cursor());
    let output = fx.install();
    assert_lines(
        &output,
        &[line("unchanged", &claude), line("unchanged", &fx.cursor())],
    );
}

#[test]
fn an_update_restores_an_edited_file_and_a_removed_extra_file_is_reported_as_updated() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    write(&fx.cursor().join("SKILL.md"), "edited\n", 0o644);
    write(&fx.cursor().join("only-extra.txt"), "x\n", 0o644);
    let output = fx.install();
    assert_lines(
        &output,
        &[
            line("unchanged", &fx.claude()),
            line("updated", &fx.cursor()),
        ],
    );
    assert!(!fx.cursor().join("only-extra.txt").exists());
    assert_equals_source(&fx, &fx.cursor());
}

#[test]
fn a_changed_source_updates_both_paths() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    write(&fx.source().join("SKILL.md"), "a new text\n", 0o644);
    fs::remove_file(fx.source().join("refs/deep/note.txt")).unwrap();
    write(&fx.source().join("added/file.txt"), "added\n", 0o755);
    let output = fx.install();
    assert_lines(
        &output,
        &[line("updated", &fx.claude()), line("updated", &fx.cursor())],
    );
    for target in [fx.claude(), fx.cursor()] {
        assert_equals_source(&fx, &target);
        assert!(!target.join("refs/deep/note.txt").exists());
    }
}

#[test]
fn a_symbolic_link_inside_the_target_is_replaced_and_not_followed() {
    let fx = fixture();
    let victim = fx.base().join("victim");
    write(&victim.join("file.txt"), "victim\n", 0o644);
    write(&victim.join("sub/deep.txt"), "victim deep\n", 0o644);
    let before = snapshot(&victim);
    assert_eq!(code(&fx.install()), 0);
    let claude = fx.claude();
    // A link where the source has a file, a link where it has a directory, and a link it does not
    // have, to a file and to a directory.
    fs::remove_file(claude.join("SKILL.md")).unwrap();
    symlink(victim.join("file.txt"), claude.join("SKILL.md")).unwrap();
    fs::remove_dir_all(claude.join("refs")).unwrap();
    symlink(&victim, claude.join("refs")).unwrap();
    symlink(&victim, claude.join("extra-link")).unwrap();
    symlink(victim.join("sub/deep.txt"), claude.join("extra-file-link")).unwrap();
    let output = fx.install();
    assert_lines(
        &output,
        &[line("updated", &claude), line("unchanged", &fx.cursor())],
    );
    assert_equals_source(&fx, &claude);
    assert_eq!(snapshot(&victim), before);
}

#[test]
fn an_uninstall_does_not_follow_a_link_inside_the_target() {
    let fx = fixture();
    let victim = fx.base().join("victim");
    write(&victim.join("file.txt"), "victim\n", 0o644);
    let before = snapshot(&victim);
    assert_eq!(code(&fx.install()), 0);
    symlink(&victim, fx.claude().join("extra-link")).unwrap();
    let output = fx.uninstall();
    assert_lines(
        &output,
        &[line("removed", &fx.claude()), line("removed", &fx.cursor())],
    );
    assert!(!fx.claude().exists());
    assert_eq!(snapshot(&victim), before);
}

#[test]
fn the_paths_are_recorded_in_the_list_under_xdg_data_home() {
    let fx = fixture();
    assert!(!fx.list().exists());
    assert_eq!(code(&fx.install()), 0);
    assert_eq!(
        fs::read_to_string(fx.list()).unwrap(),
        format!("{}\n{}\n", fx.claude().display(), fx.cursor().display())
    );
}

#[test]
fn the_list_defaults_to_the_data_directory_under_home() {
    let fx = fixture();
    let output = fx.command().env_remove("XDG_DATA_HOME").output().unwrap();
    assert_eq!(code(&output), 0, "{}", report(&output));
    let list = fx.home.join(".local/share/aealp/installed");
    assert_eq!(
        fs::read_to_string(list).unwrap(),
        format!("{}\n{}\n", fx.claude().display(), fx.cursor().display())
    );
    let output = fx
        .command()
        .env_remove("XDG_DATA_HOME")
        .arg("--uninstall")
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", report(&output));
    assert!(!fx.home.join(".local/share/aealp/installed").exists());
}

#[test]
fn a_run_adds_its_paths_to_the_list_that_stood_and_keeps_the_rest() {
    let fx = fixture();
    let earlier = fx.base().join("earlier/skills/aealp");
    fx.set_list(&[earlier.display().to_string()]);
    assert_eq!(code(&fx.install()), 0);
    assert_eq!(
        fs::read_to_string(fx.list()).unwrap(),
        format!(
            "{}\n{}\n{}\n",
            earlier.display(),
            fx.claude().display(),
            fx.cursor().display()
        )
    );
}

#[test]
fn a_recorded_path_of_an_earlier_config_dir_is_still_removed() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    let other = fx.base().join("other-config");
    let output = fx
        .command()
        .env("CLAUDE_CONFIG_DIR", &other)
        .output()
        .unwrap();
    assert_lines(
        &output,
        &[
            line("installed", &other.join("skills/aealp")),
            line("unchanged", &fx.cursor()),
        ],
    );
    let output = fx.uninstall();
    assert_lines(
        &output,
        &[
            line("removed", &fx.claude()),
            line("removed", &fx.cursor()),
            line("removed", &other.join("skills/aealp")),
        ],
    );
}

#[test]
fn the_default_config_dir_is_dot_claude_under_home() {
    for value in [None, Some("")] {
        let fx = fixture();
        let mut command = fx.command();
        match value {
            None => command.env_remove("CLAUDE_CONFIG_DIR"),
            Some(v) => command.env("CLAUDE_CONFIG_DIR", v),
        };
        let output = command.output().unwrap();
        let claude = fx.home.join(".claude/skills/aealp");
        assert_lines(
            &output,
            &[line("installed", &claude), line("installed", &fx.cursor())],
        );
        assert_equals_source(&fx, &claude);
        assert!(!fx.config.join("skills").exists());
    }
}

#[test]
fn one_line_is_printed_when_both_targets_are_one_path() {
    let fx = fixture();
    let output = fx
        .command()
        .env("CLAUDE_CONFIG_DIR", fx.home.join(".cursor"))
        .output()
        .unwrap();
    assert_lines(&output, &[line("installed", &fx.cursor())]);
    assert_eq!(
        fs::read_to_string(fx.list()).unwrap(),
        format!("{}\n", fx.cursor().display())
    );
}

#[test]
fn a_control_character_in_a_path_is_written_out_in_the_status_line() {
    let fx = fixture();
    let config = fx.base().join("conf\u{1b}[31mig");
    fs::create_dir_all(&config).unwrap();
    let output = fx
        .command()
        .env("CLAUDE_CONFIG_DIR", &config)
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", report(&output));
    let text = stdout(&output);
    assert!(text.contains("conf\\x1b[31mig/skills/aealp"), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
    assert!(config.join("skills/aealp/SKILL.md").exists());
}

#[test]
fn uninstall_removes_the_recorded_paths_and_nothing_beside_them() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    let beside_claude = fx.config.join("skills/other-skill/SKILL.md");
    let beside_file = fx.config.join("skills/keep.txt");
    let beside_cursor = fx.home.join(".cursor/skills/keep.txt");
    let beside_settings = fx.home.join(".cursor/settings.json");
    let beside_config = fx.config.join("settings.json");
    for path in [
        &beside_claude,
        &beside_file,
        &beside_cursor,
        &beside_settings,
        &beside_config,
    ] {
        write(path, "keep\n", 0o644);
    }
    let output = fx.uninstall();
    assert_lines(
        &output,
        &[line("removed", &fx.claude()), line("removed", &fx.cursor())],
    );
    assert!(fs::symlink_metadata(fx.claude()).is_err());
    assert!(fs::symlink_metadata(fx.cursor()).is_err());
    assert!(!fx.list().exists());
    for path in [
        &beside_claude,
        &beside_file,
        &beside_cursor,
        &beside_settings,
        &beside_config,
    ] {
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "keep\n",
            "{}",
            path.display()
        );
    }
}

#[test]
fn uninstall_without_a_list_says_so_and_exits_0() {
    let fx = fixture();
    let output = fx.uninstall();
    assert_eq!(code(&output), 0, "{}", report(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "aealp is not installed: there is no list of installed paths at {}\n",
            fx.list().display()
        )
    );
    assert_eq!(stderr(&output), "");
    // A second uninstall after a real one is the same.
    assert_eq!(code(&fx.install()), 0);
    assert_eq!(code(&fx.uninstall()), 0);
    let output = fx.uninstall();
    assert_eq!(code(&output), 0, "{}", report(&output));
    assert!(stdout(&output).starts_with("aealp is not installed"));
}

#[test]
fn uninstall_removes_only_what_the_list_records() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    // A skill path that the list does not record stays, though it is a skill path.
    let unrecorded = fx.base().join("unrecorded/skills/aealp");
    write(&unrecorded.join("SKILL.md"), "x\n", 0o644);
    fx.set_list(&[fx.cursor().display().to_string()]);
    let output = fx.uninstall();
    assert_lines(&output, &[line("removed", &fx.cursor())]);
    assert!(fx.claude().join("SKILL.md").exists());
    assert!(unrecorded.join("SKILL.md").exists());
    assert!(!fx.cursor().exists());
}

#[test]
fn a_recorded_path_that_is_not_there_is_skipped_and_the_list_is_removed() {
    let fx = fixture();
    let gone = fx.base().join("gone/skills/aealp");
    fx.set_list(&[gone.display().to_string()]);
    let output = fx.uninstall();
    assert_lines(&output, &[]);
    assert!(!fx.list().exists());
}

/// The directory that a refused line must leave alone: it holds a file, and the name of the
/// directory is that of the line, resolved as the line would be if it were followed.
fn victim(fx: &Fixture, name: &str) -> PathBuf {
    let victim = fx.base().join(name);
    write(&victim.join("file.txt"), "victim\n", 0o644);
    write(&victim.join("skills/aealp/file.txt"), "victim\n", 0o644);
    victim
}

/// Runs an uninstall of a list that holds `lines` after the real skill paths, and asserts that it
/// exits 1, names each of `refused` on standard error, removed the two real paths, and kept the
/// list.
fn assert_refused(fx: &Fixture, lines: &[String], refused: &[(&str, &str)]) {
    assert_eq!(code(&fx.install()), 0);
    let mut all = vec![fx.claude().display().to_string()];
    all.extend(lines.iter().cloned());
    all.push(fx.cursor().display().to_string());
    fx.set_list(&all);
    let output = fx.uninstall();
    assert_eq!(code(&output), 1, "{}", report(&output));
    let err = stderr(&output);
    for (line, why) in refused {
        let wanted = format!("refused the recorded line {line}: it {why}");
        assert!(err.contains(&wanted), "{wanted}\n{}", report(&output));
    }
    assert!(
        err.contains(&format!("{} recorded line", refused.len())),
        "{}",
        report(&output)
    );
    assert_eq!(
        stdout(&output).lines().collect::<Vec<_>>(),
        [line("removed", &fx.claude()), line("removed", &fx.cursor()),]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        "{}",
        report(&output)
    );
    assert!(fx.list().exists(), "the list is kept");
}

#[test]
fn a_recorded_line_that_does_not_end_in_skills_aealp_removes_nothing() {
    let fx = fixture();
    let victim = victim(&fx, "victim");
    let before = snapshot(&victim);
    let lines = [
        victim.display().to_string(),
        victim.join("skills").display().to_string(),
        victim.join("skills/aealp/").display().to_string(),
        victim.join("skills/aealp/file.txt").display().to_string(),
        victim.join("skills/aealpx").display().to_string(),
        "/".to_string(),
    ];
    let refused: Vec<(&str, &str)> = lines
        .iter()
        .map(|l| (l.as_str(), "does not end in skills/aealp"))
        .collect();
    assert_refused(&fx, &lines, &refused);
    assert_eq!(snapshot(&victim), before);
    assert!(victim.join("skills/aealp/file.txt").exists());
}

#[test]
fn a_recorded_line_with_a_dotdot_component_removes_nothing() {
    let fx = fixture();
    let victim = victim(&fx, "victim");
    let before = snapshot(&victim);
    // Each of these names the directory victim/skills/aealp once the .. is resolved.
    let via_other = format!("{}/other/../victim/skills/aealp", fx.base().display());
    let via_self = format!("{}/victim/skills/aealp/..//aealp", fx.base().display());
    let via_skills = format!("{}/victim/skills/../skills/aealp", fx.base().display());
    let trailing = format!("{}/victim/skills/aealp/..", fx.base().display());
    fs::create_dir_all(fx.base().join("other")).unwrap();
    let lines = [via_other, via_self, via_skills, trailing];
    let refused: Vec<(&str, &str)> = lines
        .iter()
        .map(|l| (l.as_str(), "has a .. component"))
        .collect();
    assert_refused(&fx, &lines, &refused);
    assert_eq!(snapshot(&victim), before);
}

#[test]
fn a_recorded_line_that_is_not_absolute_removes_nothing() {
    let fx = fixture();
    // The program runs in the root of the scratch repository, so a relative line names a
    // directory there.
    write(&fx.root.join("skills/aealp/file.txt"), "victim\n", 0o644);
    write(
        &fx.root.join("sub/skills/aealp/file.txt"),
        "victim\n",
        0o644,
    );
    let before = snapshot(&fx.root);
    let lines = [
        "skills/aealp".to_string(),
        "./skills/aealp".to_string(),
        "sub/skills/aealp".to_string(),
        "~/skills/aealp".to_string(),
        String::new(),
        " /x/skills/aealp".to_string(),
    ];
    let refused: Vec<(&str, &str)> = lines
        .iter()
        .map(|l| (l.as_str(), "is not an absolute path"))
        .collect();
    assert_refused(&fx, &lines, &refused);
    assert_eq!(snapshot(&fx.root), before);
}

#[test]
fn a_recorded_line_with_an_empty_or_dot_component_removes_nothing() {
    let fx = fixture();
    let victim = victim(&fx, "victim");
    let before = snapshot(&victim);
    let lines = [
        format!("{}//victim/skills/aealp", fx.base().display()),
        format!("{}/victim/./skills/aealp", fx.base().display()),
        format!("{}/victim/skills//aealp", fx.base().display()),
    ];
    let refused = [
        (lines[0].as_str(), "has an empty or . component"),
        (lines[1].as_str(), "has an empty or . component"),
        (lines[2].as_str(), "does not end in skills/aealp"),
    ];
    assert_refused(&fx, &lines, &refused);
    assert_eq!(snapshot(&victim), before);
}

#[test]
fn a_recorded_skill_path_that_is_a_symbolic_link_is_not_followed() {
    let fx = fixture();
    let victim = victim(&fx, "victim");
    let before = snapshot(&victim);
    let link = fx.base().join("linked/skills/aealp");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(&victim, &link).unwrap();
    let dangling = fx.base().join("dangling/skills/aealp");
    fs::create_dir_all(dangling.parent().unwrap()).unwrap();
    symlink(fx.base().join("nowhere"), &dangling).unwrap();
    let lines = [link.display().to_string(), dangling.display().to_string()];
    let refused: Vec<(&str, &str)> = lines
        .iter()
        .map(|l| (l.as_str(), "is a symbolic link, which is not followed"))
        .collect();
    assert_refused(&fx, &lines, &refused);
    assert_eq!(snapshot(&victim), before);
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(fs::symlink_metadata(&dangling)
        .unwrap()
        .file_type()
        .is_symlink());
}

#[test]
fn a_recorded_skill_path_that_is_not_a_directory_is_refused() {
    let fx = fixture();
    let file = fx.base().join("filed/skills/aealp");
    write(&file, "a file\n", 0o644);
    let lines = [file.display().to_string()];
    assert_refused(&fx, &lines, &[(lines[0].as_str(), "is not a directory")]);
    assert_eq!(fs::read_to_string(&file).unwrap(), "a file\n");
}

#[test]
fn a_directory_beside_a_recorded_path_stays_when_the_recorded_path_goes() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    let sibling = fx.config.join("skills/aealp-other");
    let parent_file = fx.config.join("skills/aealp.txt");
    write(&sibling.join("SKILL.md"), "other\n", 0o644);
    write(&parent_file, "other\n", 0o644);
    assert_eq!(code(&fx.uninstall()), 0);
    assert!(sibling.join("SKILL.md").exists());
    assert!(parent_file.exists());
    assert!(fx.config.join("skills").is_dir());
}

#[test]
fn a_symbolic_link_target_is_refused_at_install_and_nothing_is_written() {
    let fx = fixture();
    let victim = victim(&fx, "victim");
    let before = snapshot(&victim);
    fs::create_dir_all(fx.config.join("skills")).unwrap();
    symlink(&victim, fx.claude()).unwrap();
    let output = fx.install();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains(&format!(
            "{} is a symbolic link, which the installer does not follow",
            fx.claude().display()
        )),
        "{}",
        report(&output)
    );
    assert_eq!(snapshot(&victim), before);
    assert!(fs::symlink_metadata(fx.claude())
        .unwrap()
        .file_type()
        .is_symlink());
    // The other target and the list were not written either: the run is refused before it writes.
    assert!(!fx.home.join(".cursor").exists());
    assert!(!fx.list().exists());
}

#[test]
fn a_symbolic_link_cursor_target_is_refused_and_the_claude_target_is_not_written() {
    let fx = fixture();
    let victim = victim(&fx, "victim");
    let before = snapshot(&victim);
    fs::create_dir_all(fx.home.join(".cursor/skills")).unwrap();
    symlink(&victim, fx.cursor()).unwrap();
    let output = fx.install();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("is a symbolic link"));
    assert_eq!(snapshot(&victim), before);
    assert!(!fx.claude().exists());
    assert!(!fx.list().exists());
}

#[test]
fn a_dangling_symbolic_link_target_is_refused() {
    let fx = fixture();
    fs::create_dir_all(fx.config.join("skills")).unwrap();
    symlink(fx.base().join("nowhere"), fx.claude()).unwrap();
    let output = fx.install();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(stderr(&output).contains("is a symbolic link"));
    assert!(!fx.base().join("nowhere").exists());
}

#[test]
fn a_target_that_is_a_file_is_refused() {
    let fx = fixture();
    write(&fx.claude(), "a file\n", 0o644);
    let output = fx.install();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(stderr(&output).contains("exists and is not a directory"));
    assert_eq!(fs::read_to_string(fx.claude()).unwrap(), "a file\n");
    assert!(!fx.home.join(".cursor").exists());
}

#[test]
fn a_symbolic_link_for_the_skills_directory_is_followed_but_the_skill_path_is_not() {
    // `~/.claude/skills` as a link is a common layout; only the skill path itself is refused.
    let fx = fixture();
    let shared = fx.base().join("shared-skills");
    fs::create_dir_all(&shared).unwrap();
    symlink(&shared, fx.config.join("skills")).unwrap();
    let output = fx.install();
    assert_eq!(code(&output), 0, "{}", report(&output));
    assert_equals_source(&fx, &shared.join("aealp"));
}

#[test]
fn home_unset_or_empty_is_refused_with_a_message() {
    let fx = fixture();
    for args in [&[][..], &["--uninstall"][..]] {
        let mut unset = fx.command();
        unset.env_remove("HOME").args(args);
        let mut empty = fx.command();
        empty.env("HOME", "").args(args);
        for output in [unset.output().unwrap(), empty.output().unwrap()] {
            assert_eq!(code(&output), 1, "{}", report(&output));
            assert_eq!(stdout(&output), "");
            assert!(
                stderr(&output).contains(
                    "aealp-install: HOME is not set, so the default directories have no root"
                ),
                "{}",
                report(&output)
            );
        }
    }
    assert!(!fx.config.join("skills").exists());
    assert!(!fx.list().exists());
}

#[test]
fn a_relative_home_config_dir_or_data_home_is_refused() {
    let fx = fixture();
    for (name, text) in [
        ("HOME", "HOME is not an absolute path"),
        (
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_CONFIG_DIR is not an absolute path",
        ),
        ("XDG_DATA_HOME", "XDG_DATA_HOME is not an absolute path"),
    ] {
        let output = fx.command().env(name, "relative/dir").output().unwrap();
        assert_eq!(code(&output), 1, "{name}: {}", report(&output));
        assert!(stderr(&output).contains(text), "{}", report(&output));
    }
    assert!(!fx.config.join("skills").exists());
    assert!(!fx.root.join("relative").exists());
}

#[test]
fn a_config_dir_with_a_dotdot_component_or_a_newline_is_refused() {
    let fx = fixture();
    let dotdot = format!("{}/x/../config", fx.base().display());
    let output = fx
        .command()
        .env("CLAUDE_CONFIG_DIR", &dotdot)
        .output()
        .unwrap();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(
        stderr(&output).contains("CLAUDE_CONFIG_DIR has a .. component"),
        "{}",
        report(&output)
    );
    let newline = format!("{}/new\nline", fx.base().display());
    let output = fx
        .command()
        .env("CLAUDE_CONFIG_DIR", &newline)
        .output()
        .unwrap();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(
        stderr(&output).contains("holds a newline"),
        "{}",
        report(&output)
    );
    assert!(!fx.base().join("new\nline").exists());
    assert!(!fx.list().exists());
}

#[test]
fn an_unknown_option_is_refused_with_a_message_on_standard_error() {
    let fx = fixture();
    for args in [
        &["--frobnicate"][..],
        &["install"][..],
        &["--uninstall", "--bogus"][..],
        &["--bogus", "--help"][..],
        &["--"][..],
        &["-x"][..],
    ] {
        let output = fx.run(args);
        assert_eq!(code(&output), 1, "{args:?}: {}", report(&output));
        assert_eq!(stdout(&output), "", "{args:?}");
        let err = stderr(&output);
        assert!(err.starts_with("aealp-install: unknown option: "), "{err}");
    }
    assert!(!fx.config.join("skills").exists());
    assert!(!fx.home.join(".cursor").exists());
    assert!(!fx.list().exists());
}

#[test]
fn help_prints_the_usage_and_exits_0() {
    let fx = fixture();
    for args in [&["--help"][..], &["-h"][..], &["--uninstall", "--help"][..]] {
        let output = fx.run(args);
        assert_eq!(code(&output), 0, "{}", report(&output));
        let text = stdout(&output);
        assert!(text.starts_with("Installs the AEALP agent skill"), "{text}");
        assert!(
            text.contains("aealp-install [--uninstall] [-h | --help]"),
            "{text}"
        );
        assert_eq!(stderr(&output), "");
    }
    // It needs neither a HOME nor a skill to print.
    let output = Command::new(PROGRAM)
        .env_clear()
        .current_dir(fx.base())
        .arg("--help")
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", report(&output));
    assert!(stdout(&output).contains("--uninstall"));
    assert!(!fx.config.join("skills").exists());
}

#[test]
fn a_missing_source_is_refused_and_nothing_is_written() {
    let fx = fixture();
    fs::remove_dir_all(fx.source()).unwrap();
    let output = fx.install();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(
        stderr(&output).contains("there is no skill at"),
        "{}",
        report(&output)
    );
    assert!(!fx.config.join("skills").exists());
    assert!(!fx.list().exists());
}

#[test]
fn a_source_that_is_a_symbolic_link_or_holds_one_is_refused() {
    let fx = fixture();
    let real = fx.base().join("real-skill");
    fs::rename(fx.source(), &real).unwrap();
    symlink(&real, fx.source()).unwrap();
    let output = fx.install();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(stderr(&output).contains("a symbolic link is not followed"));
    fs::remove_file(fx.source()).unwrap();
    fs::rename(&real, fx.source()).unwrap();
    symlink(fx.base().join("victim"), fx.source().join("link")).unwrap();
    let output = fx.install();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(stderr(&output).contains("is neither a regular file nor a directory"));
    assert!(!fx.config.join("skills").exists());
    assert!(!fx.list().exists());
}

#[test]
fn no_temporary_file_is_left_beside_what_was_written() {
    let fx = fixture();
    assert_eq!(code(&fx.install()), 0);
    write(&fx.claude().join("SKILL.md"), "edited\n", 0o644);
    assert_eq!(code(&fx.install()), 0);
    for dir in [fx.config.clone(), fx.home.clone(), fx.xdg.clone()] {
        for name in snapshot(&dir).keys() {
            assert!(!name.contains("aealp-install-"), "{name}");
        }
    }
}

#[test]
fn a_directory_that_the_installer_makes_is_not_writable_by_the_group_or_others_under_any_umask() {
    let fx = fixture();
    // The program starts under the umask 000, which gives a directory made without a mode of its
    // own the mode 777.
    let output = Command::new("/bin/sh")
        .arg("-c")
        .arg("umask 000; exec \"$0\"")
        .arg(PROGRAM)
        .env_clear()
        .env("HOME", &fx.home)
        .env("CLAUDE_CONFIG_DIR", &fx.config)
        .env("XDG_DATA_HOME", &fx.xdg)
        .current_dir(&fx.root)
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", report(&output));
    for made in [
        fx.config.join("skills"),
        fx.xdg.join("aealp"),
        fx.home.join(".cursor"),
        fx.home.join(".cursor/skills"),
    ] {
        let mode = fs::metadata(&made).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o755, "{}: {mode:o}", made.display());
    }
    let mode = fs::metadata(fx.list()).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o644, "the list: {mode:o}");
}

#[test]
fn the_list_is_written_before_the_first_target_so_that_a_run_that_stops_is_still_reached() {
    let fx = fixture();
    // The second target cannot be made: the directory above it is not writable.
    let cursor_dir = fx.home.join(".cursor");
    fs::create_dir(&cursor_dir).unwrap();
    fs::set_permissions(&cursor_dir, fs::Permissions::from_mode(0o500)).unwrap();
    let writable = fs::create_dir(cursor_dir.join("probe")).is_ok();
    if writable {
        // The user can write where the mode forbids it, so the run cannot be made to stop.
        fs::set_permissions(&cursor_dir, fs::Permissions::from_mode(0o755)).unwrap();
        println!("skipped: the user can write to a directory whose mode forbids it");
        return;
    }
    let output = fx.install();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(
        stderr(&output).starts_with("aealp-install: cannot create "),
        "{}",
        report(&output)
    );
    // The first target was written and printed, and the list records both paths.
    assert_eq!(
        stdout(&output),
        format!("{}\n", line("installed", &fx.claude()))
    );
    assert_equals_source(&fx, &fx.claude());
    assert_eq!(
        fs::read_to_string(fx.list()).unwrap(),
        format!("{}\n{}\n", fx.claude().display(), fx.cursor().display())
    );
    // An uninstall reaches the path that was written.
    fs::set_permissions(&cursor_dir, fs::Permissions::from_mode(0o755)).unwrap();
    let output = fx.uninstall();
    assert_lines(&output, &[line("removed", &fx.claude())]);
    assert!(!fx.claude().exists());
    assert!(!fx.list().exists());
}

#[test]
fn a_home_with_a_newline_is_refused_when_the_config_dir_is_fine() {
    // The path of the Cursor target is the one with the newline: the second of the two that the
    // installer checks.
    let fx = fixture();
    let home = format!("{}/new\nhome", fx.base().display());
    let output = fx.command().env("HOME", &home).output().unwrap();
    assert_eq!(code(&output), 1, "{}", report(&output));
    assert!(
        stderr(&output).contains("holds a newline"),
        "{}",
        report(&output)
    );
    assert_eq!(stdout(&output), "");
    assert!(!fx.base().join("new\nhome").exists());
    assert!(!fx.claude().exists());
    assert!(!fx.list().exists());
}

#[test]
fn an_xdg_data_home_with_a_newline_is_not_refused_because_its_path_is_not_recorded() {
    let fx = fixture();
    let data = fx.base().join("da\nta");
    let output = fx.command().env("XDG_DATA_HOME", &data).output().unwrap();
    assert_lines(
        &output,
        &[
            line("installed", &fx.claude()),
            line("installed", &fx.cursor()),
        ],
    );
    let list = data.join("aealp/installed");
    assert_eq!(
        fs::read_to_string(&list).unwrap(),
        format!("{}\n{}\n", fx.claude().display(), fx.cursor().display())
    );
    let output = fx
        .command()
        .env("XDG_DATA_HOME", &data)
        .arg("--uninstall")
        .output()
        .unwrap();
    assert_lines(
        &output,
        &[line("removed", &fx.claude()), line("removed", &fx.cursor())],
    );
    assert!(!list.exists());
}

#[test]
fn a_config_dir_with_a_line_separator_that_is_not_a_control_character_is_installed_and_removed() {
    // U+2028 ends a line for some readers and is no control character, so the installer takes it
    // as any other character of a name: the list splits at the newline only.
    let fx = fixture();
    let config = fx.base().join("conf\u{2028}ig");
    let claude = config.join("skills/aealp");
    let output = fx
        .command()
        .env("CLAUDE_CONFIG_DIR", &config)
        .output()
        .unwrap();
    assert_lines(
        &output,
        &[line("installed", &claude), line("installed", &fx.cursor())],
    );
    assert_eq!(
        fs::read_to_string(fx.list()).unwrap(),
        format!("{}\n{}\n", claude.display(), fx.cursor().display())
    );
    let output = fx
        .command()
        .env("CLAUDE_CONFIG_DIR", &config)
        .arg("--uninstall")
        .output()
        .unwrap();
    assert_lines(
        &output,
        &[line("removed", &claude), line("removed", &fx.cursor())],
    );
    assert!(!claude.exists() && !fx.list().exists());
}

const USAGE_TEXT: &str = "\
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

#[test]
fn the_usage_is_this_text_and_both_spellings_print_it() {
    let fx = fixture();
    for flag in ["--help", "-h"] {
        let output = fx.run(&[flag]);
        assert_eq!(code(&output), 0, "{}", report(&output));
        assert_eq!(stdout(&output), USAGE_TEXT, "{flag}");
        assert_eq!(stderr(&output), "", "{flag}");
    }
}
