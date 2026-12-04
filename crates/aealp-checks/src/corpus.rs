//! The vocabulary of the corpus that D2 to D5 read: what a check prints and how it exits
//! ([`Report`]), what it has observed ([`Findings`]), the directories of cases and how they are
//! listed ([`Kind`], [`list`], [`Listing`]), the files of a case that are read ([`load`],
//! [`parse_expect`], [`Expect`]) and the item that a control puts back ([`restore`]). The checks
//! read `accepted/`, `refused/` and `changed/` of an exchange with these functions, so that an
//! entry that is not a file of an allowed name is an `unexpected entry` in each of them, and a
//! name in a line is written the same way. The entries of `examples/` and of an exchange directory
//! are read with [`check_examples_directory`] and [`check_exchange_directory`]: an entry there that
//! is not a directory of an allowed name is an `unexpected entry` too.

use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use aealp_check::Exchange;
use serde_json::Value;

use crate::pointer::unescape;
use crate::show_path;

/// What the check prints after the date line, and how it exits.
#[derive(Debug)]
pub struct Report {
    pub lines: Vec<String>,
    /// 0 passes, 1 fails, 2 unmeasured.
    pub exit_code: u8,
}

/// What a check has observed: failures, and what it could not measure. Every check that reads the
/// corpus records its findings in this form.
#[derive(Default)]
pub(crate) struct Findings {
    pub(crate) failures: Vec<String>,
    pub(crate) unmeasured: Vec<String>,
}

impl Findings {
    /// The value of a read that can fail. An error is the reason, ready for an `unmeasured:` line:
    /// it is recorded, and the result is `None`.
    pub(crate) fn unmeasured_unless<T>(&mut self, read: Result<T, String>) -> Option<T> {
        read.map_err(|reason| self.unmeasured.push(reason)).ok()
    }

    /// Records an unmeasured reason that two exchanges can share, such as a keyword of the schema
    /// of A that the schema of C takes in. It is printed once.
    pub(crate) fn unmeasured_once(&mut self, reason: String) {
        if !self.unmeasured.contains(&reason) {
            self.unmeasured.push(reason);
        }
    }
}

#[derive(Default)]
pub(crate) struct Listing {
    pub(crate) examples: Vec<String>,
    pub(crate) expects: Vec<String>,
}

#[derive(PartialEq)]
pub(crate) enum Change {
    Removed,
    Emptied,
}

pub(crate) struct Expect {
    pub(crate) base: String,
    pub(crate) item: String,
    pub(crate) pointer: String,
    pub(crate) change: Change,
}

/// Which directory of an exchange is listed. The kind decides whether an expect file may stand in
/// it: `accepted/` holds examples only, and each of the others holds an example and its expect file
/// for each case.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    /// `accepted/`: examples, and no expect file.
    Accepted,
    /// `refused/`: the expect file names the item that was removed or emptied from its base.
    Refused,
    /// `changed/`: the expect file names what the case changed in its base and what the command
    /// prints for it.
    Changed,
}

impl Kind {
    /// Whether `<name>.expect.json` is an entry of this directory.
    fn allows_expect(self) -> bool {
        match self {
            Kind::Accepted => false,
            Kind::Refused | Kind::Changed => true,
        }
    }
}

/// What a name in a listed directory is.
#[derive(Debug, PartialEq)]
enum Entry {
    Example,
    Expect,
    Unexpected,
}

/// A file named `<name>.json` is an example, and in a directory that allows one a file named
/// `<name>.expect.json` is an expect file ([`Kind::allows_expect`]). An empty `<name>`, another
/// extension or case, and `<name>.expect.json` in `accepted/` are unexpected. Whether the entry is
/// a regular file is decided by the caller.
fn classify(name: &str, kind: Kind) -> Entry {
    if let Some(stem) = name.strip_suffix(".expect.json") {
        return if kind.allows_expect() && !stem.is_empty() {
            Entry::Expect
        } else {
            Entry::Unexpected
        };
    }
    match name.strip_suffix(".json") {
        Some(stem) if !stem.is_empty() => Entry::Example,
        _ => Entry::Unexpected,
    }
}

/// An entry of a directory as the listings read it. Its kind is read when the entry is taken from
/// the directory, so that a failure to read it comes out of the iteration like a failure to read
/// the next entry.
struct Seen {
    path: PathBuf,
    name: OsString,
    is_file: bool,
    is_dir: bool,
}

/// An entry, or the path of what could not be read and why.
type Taken = Result<Seen, (PathBuf, io::Error)>;

/// The entry, or `None` once why it cannot be read is recorded as unmeasured. The loop of the
/// caller decides what follows: both listings end the reading there.
fn seen_or_unmeasured(entry: Taken, root: &Path, found: &mut Findings) -> Option<Seen> {
    found.unmeasured_unless(
        entry.map_err(|(path, why)| format!("cannot read {}: {why}", rel(root, &path))),
    )
}

/// Records an `unexpected entry` failure for each of the paths, in sorted order.
fn record_unexpected(mut unexpected: Vec<String>, found: &mut Findings) {
    unexpected.sort();
    found.failures.extend(
        unexpected
            .into_iter()
            .map(|path| format!("unexpected entry {path}")),
    );
}

/// The entries of `dir`, or why the directory cannot be read.
fn entries_of(dir: &Path) -> io::Result<impl Iterator<Item = Taken>> {
    let dir = dir.to_path_buf();
    Ok(fs::read_dir(&dir)?.map(move |entry| {
        let entry = entry.map_err(|why| (dir.clone(), why))?;
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) => Ok(Seen {
                path,
                name: entry.file_name(),
                is_file: kind.is_file(),
                is_dir: kind.is_dir(),
            }),
            Err(why) => Err((path, why)),
        }
    }))
}

/// Lists the examples and expect files of `dir`. A directory that does not exist lists as empty;
/// one that cannot be read is unmeasured. Every entry that is not a regular file of an allowed name
/// is a failure, `unexpected entry`: the check would otherwise skip it without a word. A symlink is
/// not a regular file, whether it dangles or not, and `entry.file_type()` does not follow it. An
/// entry that cannot be read ends the listing as unmeasured, and the failures of the entries before
/// it stay: a failure that was observed is exit 1 whatever else could not be measured.
pub(crate) fn list(dir: &Path, root: &Path, kind: Kind, found: &mut Findings) -> Option<Listing> {
    match entries_of(dir) {
        Ok(entries) => list_entries(entries, root, kind, found),
        Err(e) if e.kind() == ErrorKind::NotFound => Some(Listing::default()),
        Err(e) => {
            found
                .unmeasured
                .push(format!("cannot read {}: {e}", rel(root, dir)));
            None
        }
    }
}

fn list_entries(
    entries: impl Iterator<Item = Taken>,
    root: &Path,
    kind: Kind,
    found: &mut Findings,
) -> Option<Listing> {
    let mut listing = Listing::default();
    let mut unexpected = Vec::new();
    let mut readable = true;
    for entry in entries {
        let Some(entry) = seen_or_unmeasured(entry, root, found) else {
            readable = false;
            break;
        };
        let kind_of = match entry.name.to_str() {
            Some(name) if entry.is_file => classify(name, kind),
            _ => Entry::Unexpected,
        };
        let name = entry.name.to_string_lossy().into_owned();
        match kind_of {
            Entry::Example => listing.examples.push(name),
            Entry::Expect => listing.expects.push(name),
            Entry::Unexpected => unexpected.push(rel(root, &entry.path)),
        }
    }
    record_unexpected(unexpected, found);
    if !readable {
        return None;
    }
    listing.examples.sort();
    listing.expects.sort();
    Some(listing)
}

/// The directories that an exchange directory holds.
const EXCHANGE_DIRECTORIES: [&str; 3] = ["accepted", "refused", "changed"];

/// Records an `unexpected entry` for each entry of `dir` that is not a directory with a name of
/// `allowed`: a file, a directory of another name, or a symbolic link, whether it points to a
/// directory or not (`entry.file_type()` does not follow it). `list` reads the files of the
/// directories that hold cases, and this reads what stands around them, which would otherwise be
/// skipped without a word. A directory that does not exist has no entry, and one that cannot be
/// read is unmeasured. An entry that cannot be read ends the reading as unmeasured, and the
/// failures of the entries before it stay.
fn only_directories(dir: &Path, root: &Path, allowed: &[&str], found: &mut Findings) {
    match entries_of(dir) {
        Ok(entries) => only_directories_in(entries, root, allowed, found),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            found
                .unmeasured
                .push(format!("cannot read {}: {e}", rel(root, dir)));
        }
    }
}

fn only_directories_in(
    entries: impl Iterator<Item = Taken>,
    root: &Path,
    allowed: &[&str],
    found: &mut Findings,
) {
    let mut unexpected = Vec::new();
    for entry in entries {
        let Some(entry) = seen_or_unmeasured(entry, root, found) else {
            break;
        };
        if !(entry.is_dir
            && entry
                .name
                .to_str()
                .is_some_and(|name| allowed.contains(&name)))
        {
            unexpected.push(rel(root, &entry.path));
        }
    }
    record_unexpected(unexpected, found);
}

/// The entries of `examples/`: one directory for each exchange, and nothing else.
pub(crate) fn check_examples_directory(root: &Path, found: &mut Findings) {
    let names: Vec<&str> = Exchange::ALL.iter().map(|e| e.example_dir()).collect();
    only_directories(&root.join("examples"), root, &names, found);
}

/// The entries of the directory of an exchange: `accepted/`, `refused/` and `changed/`.
pub(crate) fn check_exchange_directory(root: &Path, exchange: Exchange, found: &mut Findings) {
    let dir = root.join("examples").join(exchange.example_dir());
    only_directories(&dir, root, &EXCHANGE_DIRECTORIES, found);
}

/// Why a file gave no document.
pub(crate) enum Skipped {
    /// It cannot be read. That is unmeasured.
    Unreadable,
    /// It is not JSON. That is a failure, already recorded.
    Invalid,
}

/// Reads and parses a JSON file. A file that cannot be read is unmeasured; one that is not JSON
/// is a failure.
pub(crate) fn load(
    path: &Path,
    root: &Path,
    what: &str,
    found: &mut Findings,
) -> Result<Value, Skipped> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            found
                .unmeasured
                .push(format!("cannot read {}: {e}", rel(root, path)));
            return Err(Skipped::Unreadable);
        }
    };
    match serde_json::from_str(&text) {
        Ok(doc) => Ok(doc),
        Err(e) => {
            found
                .failures
                .push(format!("{what} {} is not valid JSON: {e}", rel(root, path)));
            Err(Skipped::Invalid)
        }
    }
}

pub(crate) fn parse_expect(doc: &Value) -> Result<Expect, String> {
    let text = |key: &str| {
        doc.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .ok_or(format!("{key} must be a non-empty string"))
    };
    let base = text("base")?;
    if base.contains('/') {
        return Err("base must be a file name in accepted/".to_owned());
    }
    let item = text("item")?;
    let pointer = text("pointer")?;
    if !pointer.starts_with('/') {
        return Err("pointer must be a JSON pointer that starts with /".to_owned());
    }
    let change = match text("change")?.as_str() {
        "removed" => Change::Removed,
        "emptied" => Change::Emptied,
        other => return Err(format!("change must be removed or emptied, not {other}")),
    };
    Ok(Expect {
        base,
        item,
        pointer,
        change,
    })
}

/// Puts the item at `pointer` back into a copy of `refused`, taking it from `base`.
pub(crate) fn restore(refused: &Value, base: &Value, pointer: &str) -> Result<Value, String> {
    let item = base
        .pointer(pointer)
        .ok_or_else(|| format!("the base has no {pointer}"))?
        .clone();
    let (parent_pointer, last) = pointer
        .rsplit_once('/')
        .ok_or_else(|| "the pointer does not start with /".to_owned())?;
    let last = unescape(last);
    let mut doc = refused.clone();
    let parent = doc
        .pointer_mut(parent_pointer)
        .ok_or_else(|| format!("the refused example has no {parent_pointer}"))?;
    match parent {
        Value::Object(map) => {
            map.insert(last, item);
        }
        Value::Array(entries) => {
            let index: usize = last
                .parse()
                .map_err(|_| format!("{last} is not a list index"))?;
            if let Some(slot) = entries.get_mut(index) {
                *slot = item;
            } else if index == entries.len() {
                entries.push(item);
            } else {
                return Err(format!("index {index} is past the end of {parent_pointer}"));
            }
        }
        _ => return Err(format!("{parent_pointer} is neither an object nor a list")),
    }
    Ok(doc)
}

/// The path of `path` under `root`, as a line prints it: with control characters escaped.
pub(crate) fn rel(root: &Path, path: &Path) -> String {
    show_path(path.strip_prefix(root).unwrap_or(path))
}

#[cfg(test)]
mod tests {
    use super::{
        check_examples_directory, check_exchange_directory, classify, list, list_entries,
        only_directories_in, parse_expect, restore, Entry, Findings, Kind, Seen, Taken,
    };
    use aealp_check::Exchange;
    use serde_json::{json, Value};
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};

    const KINDS: [Kind; 3] = [Kind::Accepted, Kind::Refused, Kind::Changed];

    #[test]
    fn an_expect_file_is_an_entry_of_the_directories_that_allow_one() {
        for kind in KINDS {
            let expected = if kind == Kind::Accepted {
                Entry::Unexpected
            } else {
                Entry::Expect
            };
            assert_eq!(classify("a.expect.json", kind), expected, "{kind:?}");
            assert_eq!(classify("a.json", kind), Entry::Example, "{kind:?}");
            // An empty name, another extension and another case are never an entry.
            for name in [".expect.json", ".json", "a.txt", "a.JSON", "a.expect.JSON"] {
                assert_eq!(classify(name, kind), Entry::Unexpected, "{kind:?} {name}");
            }
        }
    }

    #[test]
    fn a_directory_is_listed_as_its_kind_says() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.json", "a.expect.json"] {
            std::fs::write(dir.path().join(name), "{}").unwrap();
        }
        for kind in KINDS {
            let mut found = Findings::default();
            let listing = list(dir.path(), dir.path(), kind, &mut found).unwrap();
            assert_eq!(listing.examples, ["a.json"], "{kind:?}");
            if kind == Kind::Accepted {
                assert!(listing.expects.is_empty(), "{kind:?}");
                assert_eq!(
                    found.failures,
                    ["unexpected entry a.expect.json"],
                    "{kind:?}"
                );
            } else {
                assert_eq!(listing.expects, ["a.expect.json"], "{kind:?}");
                assert!(found.failures.is_empty(), "{kind:?}: {:?}", found.failures);
            }
        }
    }

    /// What `check` records for the directory `root/examples/<below>`, with the entries `files`
    /// (empty files), `dirs` and `links` (each a link to the name after the `=`) put in it.
    fn stray_entries(
        below: &str,
        files: &[&str],
        dirs: &[&str],
        links: &[(&str, &str)],
        check: impl Fn(&std::path::Path, &mut Findings),
    ) -> Findings {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("examples").join(below);
        fs::create_dir_all(&dir).unwrap();
        for name in files {
            fs::write(dir.join(name), "").unwrap();
        }
        for name in dirs {
            fs::create_dir(dir.join(name)).unwrap();
        }
        for (name, to) in links {
            symlink(to, dir.join(name)).unwrap();
        }
        let mut found = Findings::default();
        check(root.path(), &mut found);
        found
    }

    #[test]
    fn examples_holds_one_directory_for_each_exchange_and_nothing_else() {
        let check =
            |root: &std::path::Path, found: &mut Findings| check_examples_directory(root, found);
        let found = stray_entries(
            "",
            &["stray.txt", "exchange-d"],
            &["exchange-a", "exchange-b", "exchange-c", "stray-dir"],
            &[("exchange-e", "exchange-a"), ("dangling", "nowhere")],
            check,
        );
        assert_eq!(
            found.failures,
            [
                "unexpected entry examples/dangling",
                "unexpected entry examples/exchange-d",
                "unexpected entry examples/exchange-e",
                "unexpected entry examples/stray-dir",
                "unexpected entry examples/stray.txt",
            ]
        );
        assert!(found.unmeasured.is_empty(), "{:?}", found.unmeasured);
        let found = stray_entries(
            "",
            &[],
            &["exchange-a", "exchange-b", "exchange-c"],
            &[],
            check,
        );
        assert!(found.failures.is_empty(), "{:?}", found.failures);
    }

    #[test]
    fn an_exchange_directory_holds_its_three_directories_and_nothing_else() {
        for exchange in Exchange::ALL {
            let check = |root: &std::path::Path, found: &mut Findings| {
                check_exchange_directory(root, exchange, found);
            };
            let below = exchange.example_dir();
            let found = stray_entries(
                below,
                &["stray.txt", "accepted.json"],
                &["accepted", "refused", "changed", "stray-dir"],
                &[("link", "accepted")],
                check,
            );
            let expected = vec![
                format!("unexpected entry examples/{below}/accepted.json"),
                format!("unexpected entry examples/{below}/link"),
                format!("unexpected entry examples/{below}/stray-dir"),
                format!("unexpected entry examples/{below}/stray.txt"),
            ];
            assert_eq!(found.failures, expected, "{exchange:?}");
            assert!(
                found.unmeasured.is_empty(),
                "{exchange:?}: {:?}",
                found.unmeasured
            );
        }
    }

    #[test]
    fn a_directory_of_the_removed_level_is_an_unexpected_entry_below_exchange_b() {
        let found = stray_entries(
            "exchange-b",
            &[],
            &["accepted", "refused", "changed", "light"],
            &[],
            |root, found| check_exchange_directory(root, Exchange::B, found),
        );
        assert_eq!(
            found.failures,
            ["unexpected entry examples/exchange-b/light"]
        );
        assert!(found.unmeasured.is_empty(), "{:?}", found.unmeasured);
    }

    #[test]
    fn a_link_with_the_name_of_a_directory_of_an_exchange_is_an_unexpected_entry() {
        let found = stray_entries(
            "exchange-c",
            &[],
            &["refused", "changed"],
            &[("accepted", "refused")],
            |root, found| check_exchange_directory(root, Exchange::C, found),
        );
        assert_eq!(
            found.failures,
            ["unexpected entry examples/exchange-c/accepted"]
        );
        assert!(found.unmeasured.is_empty(), "{:?}", found.unmeasured);
    }

    /// A stray file of `examples/` that was taken, and then an entry that cannot be read: what
    /// `read_dir` gives when a later entry fails, which no input of a test makes it give.
    fn a_stray_file_and_then_an_entry_that_cannot_be_read() -> Vec<Taken> {
        let root = std::path::Path::new("/corpus");
        vec![
            Ok(Seen {
                path: root.join("examples/stray.txt"),
                name: "stray.txt".into(),
                is_file: true,
                is_dir: false,
            }),
            Err((
                root.join("examples"),
                std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            )),
        ]
    }

    #[test]
    fn a_stray_entry_seen_before_one_that_cannot_be_read_is_still_a_failure() {
        let root = std::path::Path::new("/corpus");
        let mut found = Findings::default();
        let listing = list_entries(
            a_stray_file_and_then_an_entry_that_cannot_be_read().into_iter(),
            root,
            Kind::Accepted,
            &mut found,
        );
        assert!(listing.is_none());
        assert_eq!(found.failures, ["unexpected entry examples/stray.txt"]);
        assert_eq!(
            found.unmeasured,
            ["cannot read examples: permission denied"]
        );
        let mut found = Findings::default();
        only_directories_in(
            a_stray_file_and_then_an_entry_that_cannot_be_read().into_iter(),
            root,
            &["exchange-a"],
            &mut found,
        );
        assert_eq!(found.failures, ["unexpected entry examples/stray.txt"]);
        assert_eq!(
            found.unmeasured,
            ["cannot read examples: permission denied"]
        );
    }

    /// An entry that cannot be read, and then a stray file that would be a failure if it were read:
    /// `read_dir` goes on after an entry that fails, and the listings must not.
    fn an_entry_that_cannot_be_read_and_then_a_stray_file() -> Vec<Taken> {
        let root = std::path::Path::new("/corpus");
        vec![
            Err((
                root.join("examples/unreadable"),
                std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            )),
            Ok(Seen {
                path: root.join("examples/stray-after.txt"),
                name: "stray-after.txt".into(),
                is_file: true,
                is_dir: false,
            }),
        ]
    }

    #[test]
    fn list_entries_ends_at_an_entry_that_cannot_be_read_and_reports_no_stray_after_it() {
        let root = std::path::Path::new("/corpus");
        let mut found = Findings::default();
        let listing = list_entries(
            an_entry_that_cannot_be_read_and_then_a_stray_file().into_iter(),
            root,
            Kind::Accepted,
            &mut found,
        );
        assert!(listing.is_none());
        assert!(found.failures.is_empty(), "{:?}", found.failures);
        assert_eq!(
            found.unmeasured,
            ["cannot read examples/unreadable: permission denied"]
        );
    }

    #[test]
    fn only_directories_in_ends_at_an_entry_that_cannot_be_read_and_reports_no_stray_after_it() {
        let root = std::path::Path::new("/corpus");
        let mut found = Findings::default();
        only_directories_in(
            an_entry_that_cannot_be_read_and_then_a_stray_file().into_iter(),
            root,
            &["exchange-a"],
            &mut found,
        );
        assert!(found.failures.is_empty(), "{:?}", found.failures);
        assert_eq!(
            found.unmeasured,
            ["cannot read examples/unreadable: permission denied"]
        );
    }

    /// A name that is not UTF-8 cannot be a name that a listing allows, whether the entry is a
    /// directory (`only_directories_in`) or a file (`list_entries`). Each half is offered the name
    /// whose lossy text a listing that read the lossy text would allow. The directory is named by
    /// the bytes `61 ff`, whose lossy text is `a` and U+FFFD, the one name that its list allows. The
    /// file is named by the bytes `ff 2e 6a 73 6f 6e`, whose lossy text is U+FFFD and `.json`: an
    /// example name, where the lossy text of `61 ff` has no `.json` ending and is unexpected
    /// whichever way it is read.
    #[test]
    fn a_name_that_is_not_utf_8_is_an_unexpected_entry() {
        use std::os::unix::ffi::OsStringExt;
        let root = std::path::Path::new("/corpus");
        let entry = |bytes: &[u8], is_file: bool, is_dir: bool| -> Vec<Taken> {
            let name = std::ffi::OsString::from_vec(bytes.to_vec());
            let path = root.join("examples").join(&name);
            vec![Ok(Seen {
                path,
                name,
                is_file,
                is_dir,
            })]
        };

        let mut found = Findings::default();
        only_directories_in(
            entry(&[0x61, 0xff], false, true).into_iter(),
            root,
            &["a\u{fffd}"],
            &mut found,
        );
        assert_eq!(found.failures, ["unexpected entry examples/a\u{fffd}"]);
        assert!(found.unmeasured.is_empty(), "{:?}", found.unmeasured);

        let mut found = Findings::default();
        let listing = list_entries(
            entry(&[0xff, 0x2e, 0x6a, 0x73, 0x6f, 0x6e], true, false).into_iter(),
            root,
            Kind::Accepted,
            &mut found,
        );
        assert_eq!(found.failures, ["unexpected entry examples/\u{fffd}.json"]);
        assert!(found.unmeasured.is_empty(), "{:?}", found.unmeasured);
        assert!(listing.is_some_and(|l| l.examples.is_empty() && l.expects.is_empty()));
    }

    /// `read_dir` gives the entries in the order of the file system, so the failures of a listing
    /// are recorded in sorted order, whichever order the entries come in.
    #[test]
    fn unexpected_entries_are_recorded_in_sorted_order_whatever_the_order_of_the_directory() {
        let root = std::path::Path::new("/corpus");
        let stray = |name: &str| -> Taken {
            Ok(Seen {
                path: root.join("examples").join(name),
                name: name.into(),
                is_file: true,
                is_dir: false,
            })
        };
        let entries = || ["stray-b.txt", "stray-c.txt", "stray-a.txt"].map(stray);
        let expected = [
            "unexpected entry examples/stray-a.txt",
            "unexpected entry examples/stray-b.txt",
            "unexpected entry examples/stray-c.txt",
        ];

        let mut found = Findings::default();
        let listing = list_entries(entries().into_iter(), root, Kind::Accepted, &mut found);
        assert!(listing.is_some());
        assert_eq!(found.failures, expected);

        let mut found = Findings::default();
        only_directories_in(entries().into_iter(), root, &["exchange-a"], &mut found);
        assert_eq!(found.failures, expected);
    }

    #[test]
    fn a_directory_that_does_not_exist_has_no_unexpected_entry_and_one_that_cannot_be_read_is_unmeasured(
    ) {
        let root = tempfile::tempdir().unwrap();
        let mut found = Findings::default();
        check_examples_directory(root.path(), &mut found);
        check_exchange_directory(root.path(), Exchange::A, &mut found);
        assert!(found.failures.is_empty() && found.unmeasured.is_empty());
        let examples = root.path().join("examples");
        fs::create_dir(&examples).unwrap();
        fs::set_permissions(&examples, fs::Permissions::from_mode(0o000)).unwrap();
        check_examples_directory(root.path(), &mut found);
        fs::set_permissions(&examples, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(found.failures.is_empty(), "{:?}", found.failures);
        assert_eq!(found.unmeasured.len(), 1, "{:?}", found.unmeasured);
        assert!(
            found.unmeasured[0].starts_with("cannot read examples: "),
            "{:?}",
            found.unmeasured
        );
    }

    #[test]
    fn restore_puts_back_a_removed_member() {
        let base = json!({"a": {"b": 1, "c": 2}});
        let refused = json!({"a": {"c": 2}});
        assert_eq!(restore(&refused, &base, "/a/b"), Ok(base));
    }

    #[test]
    fn restore_replaces_an_emptied_member() {
        let base = json!({"a": ["x"]});
        let refused = json!({"a": []});
        assert_eq!(restore(&refused, &base, "/a"), Ok(base));
    }

    #[test]
    fn restore_reaches_into_a_list() {
        let base = json!({"a": [{"id": 1}, {"id": 2}]});
        let refused = json!({"a": [{"id": 1}, {}]});
        assert_eq!(restore(&refused, &base, "/a/1/id"), Ok(base));
    }

    #[test]
    fn restore_replaces_an_entry_of_a_list() {
        let base = json!({"a": ["x", "y"]});
        let refused = json!({"a": ["x", ""]});
        assert_eq!(restore(&refused, &base, "/a/1"), Ok(base));
    }

    #[test]
    fn restore_appends_an_entry_that_the_refused_example_lacks() {
        // The refused example is the base with its last list entry removed, so the entry goes back
        // at the end of the list: the index is the length of the list.
        let base = json!({"a": ["x", "y"], "b": [{"id": 1}]});
        assert_eq!(
            restore(&json!({"a": ["x"], "b": [{"id": 1}]}), &base, "/a/1"),
            Ok(base.clone())
        );
        assert_eq!(
            restore(&json!({"a": ["x", "y"], "b": []}), &base, "/b/0"),
            Ok(base)
        );
    }

    #[test]
    fn restore_reads_the_escapes_of_a_pointer() {
        // The member `a/b` holds the member `c~d`: the pointer escapes `/` as `~1` and `~` as `~0`.
        let base = json!({"a/b": {"c~d": 1, "e": 2}});
        let refused = json!({"a/b": {"e": 2}});
        assert_eq!(restore(&refused, &base, "/a~1b/c~0d"), Ok(base));
    }

    #[test]
    fn restore_refuses_what_it_cannot_do() {
        let base = json!({"a": {"b": 1}});
        assert_eq!(
            restore(&json!({}), &base, "/a/b"),
            Err("the refused example has no /a".to_owned())
        );
        assert_eq!(
            restore(&json!({"a": {}}), &base, "/a/missing"),
            Err("the base has no /a/missing".to_owned())
        );
        assert_eq!(
            restore(&json!({"a": 3}), &base, "/a/b"),
            Err("/a is neither an object nor a list".to_owned())
        );
        let base = json!({"a": [1, 2]});
        assert_eq!(
            restore(&json!({"a": []}), &base, "/a/1"),
            Err("index 1 is past the end of /a".to_owned())
        );
    }

    #[test]
    fn a_label_of_whitespace_is_not_a_label() {
        let expect = |item: Value| {
            parse_expect(&json!({
                "base": "task-original.json",
                "item": item,
                "pointer": "/task_id",
                "change": "removed"
            }))
        };
        assert!(expect(json!("A2 task ID")).is_ok());
        for blank in ["", " ", "\t\n"] {
            assert_eq!(
                expect(json!(blank)).err(),
                Some("item must be a non-empty string".to_owned()),
                "{blank:?}"
            );
        }
    }
}
