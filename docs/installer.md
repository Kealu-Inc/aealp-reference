# The installer

The installer, started with `cargo run -q -p aealp-install --`, copies the AEALP skill into the directories that Claude Code and Cursor read. This document covers what the installer copies and where, what it prints, the list of installed paths, update, uninstall, what it refuses and what it does not do.

For the first use, see [README.md](../README.md#use-it-with-an-agent). [checks.md](checks.md#the-installer) describes the program that runs the installer and checks its four steps.

## The skill

`skill/aealp/SKILL.md` is a Markdown file with YAML front matter: `name: aealp` and a `description` that says when an agent uses the skill.

It tells an agent how to follow AEALP 0.1:

- the task with its Policy Package of eight items (exchange A);
- the work product with its Evidence Record (exchange B);
- the handoff, where the child task carries the parent obligations that apply, each with its origin, and cannot weaken them (exchange C, the rule of section 08);
- the rules of behaviour of section 07 of the site, which no checker observes.

It names the fields of the schemas in `schemas/` and the command of the checker that checks a record. It does not enforce behaviour at run time. It does not check that work stays within the limits a task states.

## Run it

```
cargo run -q -p aealp-install --
cargo run -q -p aealp-install -- --uninstall
cargo run -q -p aealp-install -- --help
```

Run them from the repository root. The installer is the crate `crates/aealp-install`, and `cargo` builds and runs it. Its source is `skill/aealp/` below the current directory, so a current directory that is not the repository root holds no skill, and the installer refuses with a message that says to run it from the repository root.

The installer exits 0 when it is done and 1 when it refuses or fails, with a message on standard error. It cannot report a failed build of itself, so read any exit code other than 0 and 1 as a run that did not finish: a failed build exits 101, and a `cargo` that the shell cannot find exits 127.

## Where it copies

The installer copies the skill to two paths:

- `$CLAUDE_CONFIG_DIR/skills/aealp` when `CLAUDE_CONFIG_DIR` is set and not empty, `$HOME/.claude/skills/aealp` otherwise.
- `$HOME/.cursor/skills/aealp`.

When the two are one path, one line is printed for it.

The environment must meet these rules:

- `HOME` must be set and not empty.
- `HOME`, `CLAUDE_CONFIG_DIR` and `XDG_DATA_HOME` must be absolute paths with no `..` component.
- `HOME` and `CLAUDE_CONFIG_DIR` must not hold a newline, because the skill paths are recorded one to a line. `XDG_DATA_HOME` may hold one, because the path of the list file is not recorded.

A `.` component or an empty component is removed from the path.

## What it prints

The installer prints one line for each path. The Claude path comes first. A line has the format of `printf '%-9s %s\n'`: a word padded to nine characters, a space and the path. Every control character of the path is written as an escape (`\n`, `\r`, `\xNN`), as the checks write them.

| Word | Meaning |
| --- | --- |
| `installed` | The path was absent. |
| `updated` | The path was present and differed from the source. It is now equal to it. |
| `unchanged` | The path was equal to the source. Nothing was touched: no byte, mode or modification time changes, and no temporary file is made. |
| `removed` | `--uninstall` removed the path. |

Equal means:

- the same directories and files;
- the same bytes in each file;
- directories of mode 755;
- files of mode 755 where the source file has an executable bit, and 644 otherwise.

The modes of the target do not depend on the umask of the checkout.

The installer writes a file to a temporary name beside its target. It creates the temporary file with its mode less what the umask takes away, sets the mode, and renames the file onto the target. A directory that the installer makes above the skill path or the list gets mode 755 less what the umask takes away, so no such directory is writable by the group or by others.

## The list of installed paths

The installer records the paths in `${XDG_DATA_HOME:-$HOME/.local/share}/aealp/installed`, one absolute path to a line.

- A run writes the list before it writes the first target.
- It records every path it prints, each once, after the lines that stood in the list.
- It does not write a list that would read as the one that is there.

The list is the only record of what `--uninstall` may remove.

## Update

An update makes the target directory equal to the source.

- A file that the source does not have is removed.
- An entry of another kind is replaced: a directory where the source has a file, a file where it has a directory, or a symbolic link.
- A symbolic link inside the target is removed or replaced and never followed.
- A symbolic link in a directory above the skill path is followed. An example is a `~/.claude/skills` that points to a shared directory. Only the skill path is checked.

## Uninstall

`--uninstall` reads the list. It removes each recorded path that is there, with what it holds, and nothing beside it. A file or a directory that stands next to `skills/aealp` stays. So do the `skills` directory, the directories above it and the directory that held the list.

It prints `removed` and the path for each path it removes, and then removes the list. A recorded path that is absent is skipped without a line.

With no list it prints this line and exits 0:

```
aealp is not installed: there is no list of installed paths at <path>
```

The installer refuses a recorded line, with a message on standard error and nothing removed for it, when the line:

- is not an absolute path, or is empty;
- has a `..` component, or an empty or `.` component;
- does not end in `skills/aealp`;
- names a symbolic link, which is not followed, or a path that is not a directory.

The other lines are still processed. When the installer refused a line, the run exits 1 and keeps the list.

A recorded line that passes these rules names a directory that `--uninstall` removes. A list edited to name another directory that ends in `skills/aealp` has that directory removed. A symbolic link in a directory above the skill path is followed, as it is for an update. Only the skill path itself is checked.

## What it refuses

The installer exits 1 with a message on standard error, and writes nothing, for:

- `HOME` unset or empty, a path of the environment that is relative or has a `..` component, or a `HOME` or `CLAUDE_CONFIG_DIR` that holds a newline.
- A target that is a symbolic link, dangling or not, or that exists and is not a directory. The installer reads both targets before it writes the first.
- A source that is missing, is a symbolic link, or holds anything but regular files and directories.
- An unknown option. The message is `aealp-install: unknown option: <option>; --help lists the options`.

`--help` and `-h` print the usage and exit 0. They need no `HOME`.

## What it does not do

- It downloads nothing. The skill is copied from the repository whose root is the current directory.
- It installs no binary. `cargo run` builds the installer under `target/`, and the skill is the only thing copied.
- It edits no settings file of Claude Code or Cursor.
- It does not check that an agent follows the skill, or that the skill is loaded.
- It does not support two runs at once. Do not run two installs on the same targets at the same time. One of them can fail with a message that a file it was writing or removing is gone. Also, `cargo run` links its binary again at the start of a run. On macOS that can end a run that has just started.
