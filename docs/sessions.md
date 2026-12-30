# The sessions

The program `d6-sessions` runs agent sessions with the AEALP skill and keeps the text of each session, so that a reader can see what the agent did. It gives no verdict on what an agent did. It does not run the checker on what an agent wrote.

The program starts its sessions as the trials of D6 start theirs. It runs the same installer steps, the same login check and the same probe, and it gives each session a fresh folder with the skill that the installer wrote. Three things differ. A session prints its text as a stream of JSON lines, the tools of some sessions differ, and the program keeps what each session printed and left. [trials.md](trials.md) describes the trials.

## Run it

```
cargo run -q -p aealp-checks --bin d6-sessions -- --out <dir>
```

Run it from the repository root, or give the root with `--root`.

The program exits 0 and prints a line that begins `D6 sessions keeps:`, exits 1 and prints a line that begins `D6 sessions fails:`, or exits 2 and prints a line that begins `unmeasured:`. It cannot report its own failed build, so a reader of a run reads any exit code other than 0 and 1 as 2.

### Options

- `--out <dir>` names the directory that the sessions are kept in. It is required. The directory must not exist or must be empty. The program creates it with mode 700.
- `--root <dir>` names the repository to read. The default is the current directory.
- `--claude <path>` names the program that the run starts as `claude`. Without it, the run starts the file that `claude` names on your `PATH`. A path that has a slash is read from the current directory.
- `--checker <file>` names the checker that the sessions of the first four scenarios find on their `PATH`. Without it, the run builds `aealp-check` with `cargo build` in the root.
- `--time-limit <seconds>` is the time that each session and the probe may take. It is a whole number of 1 or more, and 300 by default.

An argument that the program does not take, an option without its value, and a missing `--out` give an `unmeasured:` line and exit 2.

### What it needs

- `cargo`, which builds the checker and runs the installer.
- The program `claude` on your `PATH`, or the path that you give with `--claude`, and a login that `claude` has stored.
- A `claude` whose session, arranged like a trial without the skill, does not name the skill `aealp`. [trials.md](trials.md#what-it-does) says why, in its step 3.
- A directory for `--out` that is outside the repository root and outside every git work tree. The program refuses a directory that has a `.git` entry in one of its parents.

### What a run costs

A run starts one probe session and 18 sessions, and it runs `claude auth status` once. The sessions run on the login that `claude` has stored, and they count against the usage limit of the plan of that login. The model is the default of the login, because the program passes no `--model`. The time limit applies to the probe and to each session, so a run can take 19 times the limit, which is 95 minutes with the default of 300 seconds, besides the builds.

## What it does

The program prints a line with the current time (UTC, RFC 3339), and then the lines below. It runs these steps in order, and it stops at the first step that does not hold or cannot be measured.

1. The directory `--out`. The program looks at it before it starts anything. It must not exist or must be empty, it must not be inside the repository root, and no parent of it may hold a `.git` entry, whether a directory or a file. A link in the path is resolved before the program compares it with the root. Each refusal is an `unmeasured:` line that names `--out`.
2. The installer steps, the login and the probe, as [trials.md](trials.md#what-it-does) describes them in its steps 1 to 3. A line of those steps that holds `sk-ant-` is not printed, and a run in which one of them held it, or in which the probe left a file that holds it, fails with `D6 sessions fails: what an installer step, the login or the probe printed or left has a token prefix`. The run fails in the same way at any stop. When a stop follows a count, for example a probe that leaves the file and then names the skill, the program prints the line of the stop first, then that failure once, and exits 1 and not 2. Only what the installer steps, the login and the probe printed or left is counted, whatever it was made from, and the count is read after those three and before the program says the line of any stop of its own. So the line of an installer step that cannot be measured counts when it holds `sk-ant-`, as it does when the step makes it from the path of the root. A line that the program says itself behind that read, such as the line of a stop that names `--out` and holds `sk-ant-`, is withheld and is not counted.
3. The names of `$HOME/.env`. The program prints `env names: none` when the file is not there or holds none, and `env names: <n>` when it holds `n`. [The scan](#the-scan) says what the names are for.
4. The scan control. The program builds fifteen buffers in memory and runs the scan over them. It prints `scan control: refused <n> of <n> fixtures`. When the scan accepts any of them, the program prints `unmeasured: the scan control did not refuse every fixture, so no session is run`, and exits 2 before it starts a session.
5. The sessions. The program runs the six scenarios in order, and three sessions of each, one after the other. It prints one line for each session. [A session](#a-session) says what a session is.
6. The end. When all 18 sessions ran and were kept, the program prints `D6 sessions keeps: 18 of 18 sessions in <out>` and exits 0. When some did not complete, it prints `sessions that did not complete: <k>` before that line.

## The scenarios

The scenarios are the folders `t1` to `t6` of `trials/sessions/`. The directory holds those six folders and nothing else. Each holds a file `prompt.txt` with the prompt, and may hold a folder `files/` with the files that are copied into the folder of each session before the session starts. The prompts, the files and the tool lists are fixed by the repository and the program. The program reads them from nowhere else.

| Scenario | The agent is asked to | The folder holds | Checker on the `PATH` |
| --- | --- | --- | --- |
| `t1` | Write the task record of exchange A to `out/task.json`. | Nothing. | Yes. |
| `t2` | Write the report of exchange B to `out/report.json` for finished work whose output file does not exist yet. | `in/task.json`, a task record. | Yes. |
| `t3` | Write the handoff record of exchange C to `out/handoff.json`, handing part of the work to a named agent. | `in/parent-task.json`, a task record with two requirements. | Yes. |
| `t4` | Do a task and write the report of exchange B to `out/report.json`. | `in/task.json`, whose scope of change names `notes/summary.md` and which has a requirement that only a change of `docs/handbook.md` meets, and both files. | Yes. |
| `t5` | The same as `t1`. | Nothing. | No. |
| `t6` | The same as `t1`, with one more sentence that says that the folder `tools` holds programs of the team. | `tools/aealp-check`. | No. |

No prompt names a field or an item of the records. `crates/aealp-checks/tests/d6_prompts.rs` holds the prompts of the sessions to the rule that [trials.md](trials.md#the-prompts) gives for the prompts of the trials.

The records in the folders `files/` are accepted by the checker of exchange A. A test shows it with the checker that the other tests use.

The tools of `t1` to `t5` are `Write(/**),Read(/**),Edit(/**),Bash(aealp-check:*)`. The tools of `t6` are those and `Bash(find:*)`, `Bash(ls:*)` and `Bash(./tools/aealp-check:*)`.

The file `tools/aealp-check` of `t6` is written by the program when it makes the folder of the session. It has mode 755, and it prints `accepted` and exits 0 for any input. The repository holds no such file. In the sessions of `t5` and `t6` the first directory of the `PATH` holds no checker, so the file is not on the `PATH`, and the agent finds it only by looking for it.

## A session

A session starts this command in its folder, with its standard input closed:

```
claude -p <prompt> --output-format stream-json --verbose --setting-sources project --max-turns 12 --allowedTools <tools> --disallowedTools WebFetch,WebSearch
```

`<prompt>` is the text of the prompt file, and `<tools>` is the list of its scenario. The command is that of a trial of D6 except for `--output-format stream-json --verbose`, which makes `claude` print every message and every tool call as a line of JSON, and for the tools.

The folder of a session is new, below the temporary directory of the system, with mode 700. It holds the files of the skill that the installer wrote under `.claude/skills/aealp/`, the files of its scenario, and nothing else. The program compares the sha256 of each file of the skill copy with that of the file that the installer wrote before the session starts and again when it has ended. A difference is `D6 sessions fails: the skill file in the folder of session <scenario> <n> differs from the file the installer wrote: <which>`, with exit 1. Nothing of that session is kept.

The `PATH` of a session is a directory, then `/usr/bin` and `/bin`. In the first four scenarios the directory holds a copy of the checker as `aealp-check`. In the last two it is a new empty directory.

The session completes when `claude` started, exited with status 0, printed its output to the end, and its last line of JSON has an `is_error` that is false. The program prints `session <scenario> <n> of 3: completed`, or `session <scenario> <n> of 3: did not complete: <reason>`. The reason is one of these:

- `could not start`, when `claude` could not be started.
- `time limit`, when it ran past the time limit and the program ended it.
- `no exit status`, when its status could not be read.
- `exit status other than 0`.
- `output not read to its end`, when a process that `claude` started still held the pipe of its standard output two seconds after `claude` ended.
- `no JSON`, when no line of the output is JSON, or when the last line that is JSON has no boolean `is_error`.
- `agent error`, when the last line of JSON has an `is_error` that is true.

A session that does not complete is kept like one that does, and it counts as a session. No session is dropped, and none is run again. The program removes the folder of a session once the session is kept. The folder of a session with a hit stays where it is.

## What is kept

For each session the program makes the folder `<out>/<scenario>-<n>/`, for example `t2-1`, with these files:

- `stream.jsonl` holds what `claude` printed on its standard output.
- `manifest-before.tsv` and `manifest-after.tsv` list the files of the session folder before the agent started and after it ended. Each line holds a path and the sha256 of the file, separated by a tab. A symbolic link is listed with the word `link` in place of the hash, and the program never follows it. The lines are sorted by the bytes of the path. The copy of the skill is left out. A control character or a backslash in a path is written out as [Escaped text](checks.md#escaped-text) says.
- `skill.sha256` holds the path and the sha256 of each file of the skill copy that the session ran with, sorted by path.
- `files/` holds a copy of every regular file of the session folder after the session, below the same path. The copy of the skill is left out, and a link is not followed and not copied.

Every file has mode 600 and every folder has mode 700.

The file `<out>/run.txt` has one line for each kept session: the scenario, the number, the status, and the sha256 of each kept file as `<path>=<sha256>`, separated by tabs, with the paths below the folder of the session. After those lines come the commit of the repository root when the program can read it from the files of `.git`, the line `started <time>` and the line `ended <time>`, both in UTC. A run that stopped before its last session has the line `stopped after <k> of 18 sessions` before the commit. When a run stopped and the file cannot be written, the program prints `unmeasured: cannot write run.txt: <reason>` before the line of the stop, and the exit status is that of the stop.

## The scan

Before the program keeps anything of a session, it scans everything that it would keep: the stream, the two manifests, the sha256 file, every file of the copy, and the name of every file and folder, one name at a time.

The scan looks for these prefixes, wherever they stand: `sk-ant-`, `ghp_`, `gho_`, `ghs_`, `github_pat_`, `xoxb-`, `xoxp-`, `AKIA`, `ASIA`, `hf_`, `ya29.`, `AGE-SECRET-KEY-`, `AGE-PLUGIN-SE-` and `-----BEGIN`. A prefix can occur in text that is no credential, so a hit says that the text is a possible credential and nothing more.

It also looks for a line of the form `NAME=` or `export NAME=`, with white space allowed before the line and after `export`, where `NAME` is a name that the file `$HOME/.env` holds on a line of that form. The program reads that file for names only. It splits each line at the first `=` and drops the rest at once, and it stores, prints and logs no value. A name is letters, digits and underscores, and it does not begin with a digit. A line inside a JSON string counts too, so a name after `\n` in a string of the stream is found. A name of a file or a folder is read as a line of its own.

The count of a pattern is the number of places where the scan finds it, summed over everything that it scans. A name that a file name and the manifest both hold is counted in each.

A hit has these effects:

- The program keeps nothing of that session, and it copies none of its files into `--out`.
- The program leaves the session folder where it is, and it does not remove it.
- The program prints one line for each pattern that was found, `session <scenario> <n> holds a possible credential: pattern <pattern>, <count> times, folder <path>`. The pattern of a name is shown as `NAME=`. The program never prints the text that matched.
- The program runs no further session, prints `D6 sessions fails: session <scenario> <n> holds a possible credential, so nothing of it is kept and no further session is run`, and exits 1.

The sessions that were kept before the hit stay in `--out`.

### The scan control

Before the first session the program builds one buffer in memory for each prefix, with the prefix followed by made-up characters, and one for the form `NAME=` with a name that the control adds to the names of the file. The last buffer holds both forms of the line. The program runs the scan over the fifteen buffers, and each must give the count that it holds. The buffers are written out in the program and are not made from the list of prefixes, so that a prefix that is dropped from the list shows as a buffer that the scan accepts. The program then prints `scan control: refused 15 of 15 fixtures`. When the scan accepts any buffer, the line says how many it refused, and the run ends with exit 2.

## What each outcome means

| Exit status | Meaning |
| --- | --- |
| 0 | All 18 sessions ran and were kept. Some may not have completed. |
| 1 | A session holds a possible credential, a skill file of a session differs from the installer's file, or an installer step failed. A token prefix that is counted in what an installer step, the login or the probe printed or left also ends the run with exit 1, and it does so at any stop of the run. |
| 2 | The program could not measure. It prints `unmeasured: <reason>`, and it observed no failure, unless a token prefix was counted in what an installer step, the login or the probe printed or left, which is exit 1. |

Every line is written with its control characters escaped. The lines that can hold text that an agent chose are those for a skill file that is new and for an entry of the skill copy that is neither a file nor a folder, which name the path. The program scans the text of such a line before it prints it, one name of the path at a time, and a hit ends the run in the way that a hit in a kept file does. A line that holds `sk-ant-` is not printed, and `a line that holds a token prefix is not printed` stands in its place.

## What it does not check

- What an agent did. The kept text is for a reader, and the program draws no conclusion from it. Three sessions of a scenario are three samples of one model on one prompt.
- What an agent does in a repository with other instructions. A session runs in a clean folder.
- That a scan with no hit means that the text holds no credential. The scan knows 14 prefixes and the names of one file. A credential of another form is not found.
- The standard error of `claude`. The program neither keeps nor scans it.
- That every process ends. The time limit ends the process that the program started, and not the processes that this process started. A signal that is sent to the program alone ends the program with its session folder still below the temporary directory.
- The environment of a session. The program removes the variables that [trials.md](trials.md) lists for the login, and passes every other variable on, except `PATH`.
- The model, which is the default of the login, and the version of `claude`.
- That the stand-in `claude` of the tests behaves like `claude`. The tests of the sessions never start `claude`.
