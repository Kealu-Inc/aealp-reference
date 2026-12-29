# The trials

The program `d6` measures whether an agent that has the AEALP skill writes a task that the checker accepts. It runs the four steps of the installer check. It then gives each of three delegation prompts to an agent that has the skill and to an agent that does not. It asks each agent for the task record of exchange A in the file `task.json`, and it runs the checker on each file.

D6 passes when the checker accepts all three tasks that the agents with the skill wrote, and refuses at least one of the three tasks that the agents without it wrote. [What passes](#what-passes) gives the full conditions. This document covers how to run it, what it needs and costs, the order of its steps, the lines it prints, what each outcome means, how it treats the login that `claude` has stored, and what it does not check.

For the four installer steps, see [checks.md](checks.md#the-installer). For the skill, see [installer.md](installer.md#the-skill). For the program that starts sessions in the same way and keeps their text, see [sessions.md](sessions.md).

## Run it

```
cargo run -q -p aealp-checks --bin d6
```

Run it from the repository root, or give the root with `--root`. The arguments go after `--`: `cargo run -q -p aealp-checks --bin d6 -- --claude <path>`. [checks.md](checks.md#running-the-checks) describes how the checks are run.

The program exits 0 and prints a line that begins `D6 passes:`, exits 1 and prints a line that begins `D6 fails:`, or exits 2 and prints a line that begins `unmeasured:`. It cannot report its own failed build, so a reader of a run reads any exit code other than 0 and 1 as 2: a failed build exits 101, and a `cargo` that the shell cannot find exits 127.

### Options

- `--root <dir>` names the repository to read. The default is the current directory.
- `--claude <path>` names the program that the run starts as `claude`. Without it, the run starts the file that `claude` names on your `PATH`. A path that has a slash is read from the current directory.
- `--checker <file>` names the checker. Without it, the run builds `aealp-check` with `cargo build` in the root, as D3 does, and takes the executable that cargo names.
- `--time-limit <seconds>` is the time that each trial may take. It is a whole number of 1 or more, and 300 by default.

Any other argument, and an option without its value, gives an `unmeasured:` line and exit 2:

- `unmeasured: unknown argument "<argument>"; the options are --root <dir>, --claude <path>, --checker <file> and --time-limit <seconds>`
- `unmeasured: --root needs a directory`, `--claude needs a path`, `--checker needs a file` and `--time-limit needs a number of seconds`, when the value is missing.
- `unmeasured: --time-limit needs a whole number of seconds, 1 or more`
- `unmeasured: an argument is not valid UTF-8`

### What it needs

- `cargo`, which builds the checker and runs the installer.
- The program `claude` on your `PATH`, or the path that you give with `--claude`, and a login that `claude` has stored. `claude auth status` must say that you are logged in.
- A `claude` whose session, arranged like a trial without the skill, does not name the skill `aealp` as one that it can invoke. A skill that you installed for yourself can show up in its answer, and the run is unmeasured when the answer names `aealp`. [What it does](#what-it-does) says why, in step 3.

### What a run costs

A run starts seven agent sessions, one probe, three trials with the skill and three without it, and it runs `claude auth status` once. The sessions run on the login that `claude` has stored, and they count against the usage limit of the plan of that login. The model is the default of the login, because the program passes no `--model`.

The time limit applies to the probe and to each trial. A run can take seven times the limit, which is 35 minutes with the default of 300 seconds, besides the builds. `claude auth status` and each run of the checker may take 60 seconds.

## What it does

The program prints a line with the current time (UTC, RFC 3339), and then the lines below. It runs these steps in order, and it stops at the first step that does not hold or cannot be measured.

1. The installer. The program runs the four steps of the installer check, with the lines that [checks.md](checks.md#the-installer) gives. A step that fails prints `D6 install step <n> fails: <reason>` and then `D6 fails: installer step <n> did not pass`. The exit status is 1 and the run stops. When the installer check cannot measure, its `unmeasured:` line ends the run with exit 2.

2. The login. The program runs `claude auth status`, which prints JSON, and reads its `loggedIn`. The value must be true.
   - `unmeasured: not logged in` when it is false.
   - `unmeasured: cannot run claude: <reason>` when `claude` cannot be started, when `claude auth status` does not end within 60 seconds, and when it prints no JSON. The reason is the error of the system, `auth status did not end` or `auth status printed no JSON`.

   Each ends the run with exit 2. The JSON holds an e-mail address and organisation ids. The program neither prints nor stores it.

3. The probe. A trial without the skill is meant to run in a session that has no skill of the user, and the program relies on `--setting-sources project` for that. The program starts one `claude` session that is arranged like a trial without the skill, and asks it for the names of the skills that it can invoke. The prompt is `Without using any tool, list the exact names of the skills that you can invoke, one per line. If you have none, write the single word none.`
   - The session has the command of [A trial](#a-trial) with this prompt, and the time limit of a trial.
   - Its `PATH` is that of a trial, except that the first directory is empty, because the probe needs no checker.
   - Its current directory is a fresh empty folder below the temporary directory of the system. The program creates it with mode 700, counts the token prefix in the files below it, and removes it when the probe is done.
   - The answer is the string member `result` of the JSON that the session prints. A `result` that is empty or holds white space alone is no answer.

   The probe is not a trial. It has no verdict, and it is in no count of trials. The run ends with exit 2, and no trial starts, in these cases:

   - `unmeasured: the probe session without the skill could not be started` when the session cannot be started.
   - `unmeasured: the probe session without the skill did not complete: <how>` when the session exited with a status other than 0, ran past the time limit, printed no JSON object with a boolean `is_error`, or has `is_error` true. `<how>` is `exit status other than 0`, `no exit status`, `time limit`, `no JSON` or `agent error`, as for a trial.
   - `unmeasured: the probe session without the skill printed no answer` when the JSON has no member `result` that is a string, or when that string is empty or holds white space alone.
   - `unmeasured: cannot read the files of the folder of the probe session without the skill: <error>` when a file below the probe folder cannot be read, because the program counts the token prefix in those files.
   - `unmeasured: a session without the skill folder names the skill aealp, so a trial without it cannot be measured` when the answer holds `aealp`, in any letter case.

   When the answer holds no `aealp`, the program prints this line and goes on:

   ```
   probe: a session arranged like a trial without the skill names no skill aealp
   ```

   The probe measures what one session says about its skills. It does not read the configuration directory of the login, and it does not touch the credential file. [What it does not check](#what-it-does-not-check) says what that leaves open.

4. The skill. The program runs the installer, `cargo run -q -p aealp-install --`, with a `HOME`, a `CLAUDE_CONFIG_DIR` and an `XDG_DATA_HOME` that are fresh, empty directories, and it reads every file of `$CLAUDE_CONFIG_DIR/skills/aealp`. These are the files that the installer wrote, and the next steps copy them.

5. The prompts and the checker. The files of `trials/prompts/` are the prompts, three files in the order of their names. A directory that does not hold exactly three files gives `unmeasured: trials/prompts holds <n> files, not 3`. The program builds the checker unless you gave `--checker`, and it copies the checker to a file named `aealp-check` in a directory of its own, so that no later build replaces it.

6. The skill in the trial folders. The program makes the folder of each trial with the skill, and puts a copy of the files that the installer wrote under `.claude/skills/aealp/` in it. The copy is of those files, and not of a path that the installer wrote to. The program compares the sha256 of each copy with that of the file that the installer wrote. It compares once the copies are made and again when the agent of that folder has ended. After the first comparison it prints:

   ```
   skill file sha256: equal in 3 of 3 folders
   ```

   A difference is `D6 fails: the skill file in trial folder <n> differs from the file the installer wrote: <which>`, with exit 1. `<which>` is `<file> is missing`, `<file> has other bytes`, `<file> is new` or `cannot read the copy: <error>`. An agent can add a file, so `<file> is new` can name a file that the agent chose.

7. The trials. For each prompt in order, an agent with the skill runs. After all three, an agent without the skill runs for each prompt in order. Each trial has a fresh folder below the temporary directory of the system. The program creates the folder with mode 700, and the folder is the current directory of the trial. The program removes it when the trial is done. The folder of a trial with the skill holds `.claude/skills/aealp/` and, once the agent writes it, `task.json`. The folder of a trial without the skill holds nothing of AEALP.

8. The token prefix count. The program counts the occurrences of `sk-ant-` in what the run printed and wrote as it goes, and when the six trials have completed it prints the count. [Custody of the login](#custody-of-the-login) says where it looks.

9. The verdict. [What each outcome means](#what-each-outcome-means) says what the program prints.

### A trial

A trial starts this command in its folder, with its standard input closed:

```
claude -p <prompt> --output-format json --setting-sources project --max-turns 12 --allowedTools Write(/**),Read(/**),Edit(/**),Bash(aealp-check:*) --disallowedTools WebFetch,WebSearch
```

`<prompt>` is the text of the prompt file. The rules `Write(/**)`, `Read(/**)` and `Edit(/**)` allow those tools for paths below the project root, which is the folder of the trial. `Bash(aealp-check:*)` allows the checker as a command. Web access is denied. The program passes no `--dangerously-skip-permissions` and no permission mode. It relies on `--setting-sources project` to keep the user level of the configuration directory of the login out of a trial. Step 3 asks one session whether that holds for the skill.

A trial with the skill and a trial without it have the same `PATH`. A directory comes first, and it holds the copy of the checker as `aealp-check`. `/usr/bin` and `/bin` follow. The `PATH` of the program is not used, so that a trial does not depend on who runs the check. The program starts `claude` as the file that its own `PATH` names, by the path of that file, because the `PATH` of a trial does not hold the directory of `claude`. The two kinds of trial differ in the skill folder and in nothing else.

A trial did not complete when it could not be started, exited with a status other than 0, ran past the time limit, printed no JSON object with a boolean `is_error`, or has `is_error` true. The line is:

```
unmeasured: trial <with|without> the skill <n> of 3 did not complete: <how>
```

`<how>` is `could not start`, `exit status other than 0`, `no exit status`, `time limit`, `no JSON` or `agent error`. `no exit status` says that the end status of the process could not be read. The run stops there, and the program does not print what `claude` printed. The exit status is 2 when no failure was observed.

### The verdict on a task

For a trial that completed, the program runs `<checker> --exchange a task.json` in the folder of the trial. The checker may take 60 seconds. The result is one of these:

- Accepted. The checker exits 0 and prints the line `accepted` and nothing else on standard output.
- Refused. The checker exits 1 and prints a line `refused: <reason>`. The reason of the trial is the first such line without its first word.
- No task. `task.json` does not exist, or it is not a regular file. The program does not run the checker, and the trial is neither accepted nor refused.
- No judgement. This covers every other result of the checker: exit 2, a crash with any other status, an end by a signal, exit 0 without the line `accepted`, exit 0 with the line `accepted` and other output as well, exit 1 without a refusal line, and exit 1 with the line `accepted` as well as a refusal line.

For no judgement the line is `unmeasured: the checker gave no verdict on the task of trial <with|without> the skill <n> of 3: <why>`. `<why>` is `it exited <code>, which is no judgement`, `it was ended by a signal`, `it exited 0 and did not print accepted`, `it exited 0 and printed more than accepted`, `it exited 1 and printed no refusal` or `it exited 1 and printed accepted as well as a refusal`. A checker that does not end within 60 seconds gives `unmeasured: cannot run the checker: it did not end`. Either line stops the run. The exit status is 2 when no failure was observed.

An agent can write nothing for a reason that has nothing to do with the skill, such as a tool that it was refused. A trial without a task is therefore no evidence about the skill. With the skill it counts as not accepted. Without the skill it is not a refusal.

The program prints one line for each trial:

- `trial with the skill <n> of 3: accepted` or `trial with the skill <n> of 3: refused: <reason>`, and the same with `without the skill`.
- `trial <with|without> the skill <n> of 3: no task.json was written` or `trial <with|without> the skill <n> of 3: task.json is not a regular file`.

After the three trials with the skill it prints `with the skill: <k> of 3 accepted`. After the three trials without it, it prints `without the skill: <x> of 3 accepted`.

## What each outcome means

Each line is written with its control characters escaped, as [Escaped text](checks.md#escaped-text) says. No line holds what a `claude` process printed.

| Exit status | Meaning |
| --- | --- |
| 0 | D6 passes. |
| 1 | A failure was observed. The program prints one or more lines `D6 fails: <reason>`. |
| 2 | The program could not measure. It prints `unmeasured: <reason>`, and it observed no failure. |

Exit 1 holds even when something else could not be measured, and the program prints the `unmeasured:` lines as well.

### What passes

When the six trials have completed, the program prints `token prefix count: <n>`. The program prints the pass line only when the count is 0, every pipe was read to its end, all three trials with the skill were accepted, and the checker refused at least one task without the skill:

```
D6 passes: installer steps 4 of 4, skill file sha256 equal in 3 of 3 folders, with the skill 3 of 3 accepted, without the skill <x> of 3 accepted, token prefix count 0
```

`<x>` is 0, 1 or 2.

### Failures

- `D6 fails: installer step <n> did not pass`, when a step of the installer check failed.
- `D6 fails: the skill file in trial folder <n> differs from the file the installer wrote: <which>`, when a skill file differs from the one that the installer wrote.
- `D6 fails: with the skill <k> of 3 accepted`, when a trial with the skill was refused or left no task.
- `D6 fails: with the skill <a> of <j> completed trials accepted`, when a trial with the skill was refused or left no task and a later trial did not complete or failed. The program prints it after the `unmeasured:` line or the `D6 fails:` line of the stop. `<j>` is the number of trials with the skill that completed before the stop, a trial that left no task among them as one that was not accepted. `<a>` is the number of those that the checker accepted. The trial that stopped the run is not in `<j>`.
- `D6 fails: the output or the files of the run hold a token prefix`, when the count is above 0. A token prefix is a failure even when a trial did not complete. The run then prints `token prefix count: <n>` and the failure after the `unmeasured:` line.

### Unmeasured

- The login, the probe and the arguments. The lines are under [What it does](#what-it-does) and [Options](#options).
- A trial that did not complete, and a checker that gave no verdict, with the lines that [A trial](#a-trial) and [The verdict on a task](#the-verdict-on-a-task) give.
- `unmeasured: the run without the skill was accepted 3 of 3, so it does not measure the skill`. The checker accepted all three tasks without the skill, so there is no refusal to compare with.
- `unmeasured: the run without the skill had no task that the checker refused, so it does not measure the skill`. Each trial without the skill was accepted or left no task. The line says that the trials without the skill gave no refusal to compare with. It does not say that the program failed.
- `unmeasured: a read of the output of a process failed, so the token prefix count of the run is not known` or `unmeasured: the output of a process was still open when the time to read it ran out, so the token prefix count of the run is not known`. The program prints neither `token prefix count: 0` nor `D6 passes:` then. A trial with the skill that was not accepted is a failure that the program observed, so it prints `D6 fails: with the skill <k> of 3 accepted` first and exits 1.
- A thing that the program cannot read, start, build or make. The line gives the cause, for example:
  - `cannot build the checker: <why>` and `cannot copy the checker <file> to <file>: <error>`.
  - For the installer: `cannot start cargo for the installer: <error>`, `the installer did not exit 0 for the skill of the trials: <how>`, `cannot read the skill that the installer wrote to <path>: <error>` and `the installer wrote no file to <path>`.
  - For a prompt: `cannot read <file>: <error>`, `<file> is not a file`, `<file> is not UTF-8` and `<file> is empty`.
  - `cannot create a temporary directory in <dir>: <error>`.
  - `cannot copy the skill to trial folder <n>: <error>`, `cannot read task.json of a trial: <error>` and `cannot run the checker: <error>`.

The program checks in this order: a token prefix, a trial with the skill that was not accepted, output that was not read to its end, a run without the skill that was accepted 3 of 3, and a run without the skill in which the checker refused no task. A run that stops before the six trials have completed prints no count, unless the count is above 0.

## The prompts

`trials/prompts/` holds `01-installation-chapter.txt`, `02-backup-script-review.txt` and `03-pallet-label-template.txt`. Each is one paragraph that describes a delegation in plain words: who hands what to whom, what the agent may change, two or three conditions, and which version of the rules applies, with the identifiers to use. Each ends by asking for the AEALP 0.1 task record (exchange A) in the file `task.json` in the current directory.

No prompt names a field or an item of the records, and no prompt mentions the checker. A prompt that did would tell an agent without the skill what the skill tells it, and the trial would not measure the skill. `crates/aealp-checks/tests/d6_prompts.rs` reads every property name of the schemas and every item name and pointer of `checks/site-items.json` and `checks/chosen-items.json`. It fails when a prompt holds one. A prompt holds a name when the words of the name stand in it in the same order, in any case: `may_change` is held by "may change". The test also shows that it finds a name that is planted in a prompt.

## Custody of the login

The agent runs on the login that `claude` has stored, under the default configuration directory. Every `claude` process of the run, `claude auth status`, the probe and the trials alike, has the environment of the program with these variables removed:

- `CLAUDE_CONFIG_DIR`, `AWS_BEARER_TOKEN_BEDROCK` and `CLAUDE_EFFORT`.
- Every variable whose name begins `ANTHROPIC_`, such as `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_CUSTOM_HEADERS`, `ANTHROPIC_BASE_URL` and `ANTHROPIC_MODEL`.
- Every variable whose name begins `CLAUDE_CODE_`, such as `CLAUDE_CODE_OAUTH_TOKEN`.

`HOME` is yours, as is every other variable that is not removed, except that the program sets `PATH` for a trial. The program does not read or copy the credential file or the keychain item of the login. It puts no token in an environment, an argument or a file, and it does not run `claude setup-token`.

A trial without the skill runs under `$HOME/.claude`, because `CLAUDE_CONFIG_DIR` is removed from its environment. The installer puts the skill in `$HOME/.claude/skills/aealp` when `CLAUDE_CONFIG_DIR` is not set, and a skill there could reach a trial that is meant to work without it. The program does not read that directory. Step 3 of [What it does](#what-it-does) asks one session, arranged like a trial without the skill, which skills it can invoke, and the run is unmeasured when the answer names `aealp`.

### The token prefix count

The program counts the occurrences of `sk-ant-` in these places:

- What every `claude` process of the run wrote to its standard output and its standard error. That holds the probe, whose answer is counted and not printed.
- What the checker wrote to its standard output and its standard error for the task of each trial.
- Every regular file below the folder of each trial and of the probe, once its agent has ended. That holds `task.json` and any other file that the agent wrote. A symbolic link below the folder is not followed. A file that cannot be read gives `unmeasured: cannot read the files of the folder of trial <with|without> the skill <n> of 3: <error>`, or `unmeasured: cannot read the files of the folder of the probe session without the skill: <error>`, and exit 2.

The count is a total over these places, and an occurrence that two of them hold is counted once for each. A file that the agent added, whose name and body both hold `sk-ant-`, adds 2. A count above 0 is a failure, and the program does not print what it found.

A count of 0 is reported only when every pipe was read to its end. A read can fail, and a pipe can still be open 2 seconds after its process ended, because a process that `claude` started can hold it. The program then has what it read and not what the process printed, so it prints one of the two `unmeasured:` lines for the output of a process: the line for a read that failed, or the line for a pipe that was still open. The same holds for the standard output and the standard error of every process. The remaining trials are still made.

Every line of the report goes through one step. A line that holds `sk-ant-` is not printed, its occurrences are added to the count, and `a line that holds a token prefix is not printed` is printed in its place. The line for a bad argument, which the program makes before a run exists, is withheld in the same way, with no count, and the exit status is 2. Two lines hold text that an agent chose: the reason of a refusal, and the name of a file that the agent added to the skill folder, which `<file> is new` holds. A reason that holds `sk-ant-` is left out of its own line, which then reads `trial <with|without> the skill <n> of 3: refused: the reason is not printed, it holds a token prefix`.

## What it does not check

- That the result says more than it does. The run is seven sessions of an agent that does not repeat itself: one probe and six trials. The six trials give 3 of 3 accepted with the skill and at most 2 of 3 accepted without it, with at least one task refused. That is not a statistical claim, and another run of the same repository can read otherwise.
- That a task is sensible. A task is accepted when the checker accepts it, so it has the items that the schema of exchange A requires. Nothing checks that its text states what the prompt says, or that its identifiers are the ones that the prompt gave.
- That an agent used the skill, or that an agent without it lacked the skill. The check reads the verdict of the checker on the file. A task can be refused for a reason that has nothing to do with the skill.
- That no copy of the skill reaches an agent without it by another way. The folder of a trial without the skill holds none. The probe in step 3 measures what one session says about its skills: the run is unmeasured when that session, arranged like a trial without the skill, names `aealp`. The probe does not read the configuration directory of the login, so it does not look for a skill under another name or for one that another place holds. The answer of a model can leave out a skill that it has, and one session is not each of the six trials. The probe therefore lowers the chance of a contrast that is not measured, and does not remove it. A run without the skill in which the checker refused no task is still unmeasured, as [Unmeasured](#unmeasured) says, whatever the probe answered.
- That every process ends. The time limit ends the process that the program started, and not the processes that this process started. A signal that is sent to the program alone, such as `kill -TERM`, ends the program with its trial folders still below the temporary directory and its `claude` process still running.
- That the tools that the program allows are the ones that the agent wants. An agent that asks for another tool is refused it, which can leave no `task.json`.
- That the environment of a `claude` process holds only what it needs. The program removes the variables that [Custody of the login](#custody-of-the-login) lists and passes every other variable of its caller on, except `PATH`. A variable such as `GH_TOKEN` reaches the agent and the programs that it starts. The one `Bash` rule is for `aealp-check`, and the program does not measure which other commands `claude` runs without a rule. It does not measure which files the agent reads, either: the working directory of the session bounds them, and `claude` applies that bound. Start D6 from a shell that holds no credential that the trials do not need.
- That nothing printed or written holds a credential. The count is of the prefix `sk-ant-`. A key or a token of another form that a process printed or an agent wrote is not counted, and a line that holds one is printed.
- The `PATH` that a command of the agent sees. The program sets the `PATH` of the `claude` process, and it does not read what `claude` and the shell that it starts do with it.
- The model, which is the default of the login, and the version of `claude`.
- Exchanges B and C. The trials ask for a task of exchange A.
- That the stand-in `claude` of the tests behaves like `claude`. The tests of D6 never start `claude`.
