# The outside watchdog and keep awake plan

## Purpose

A run that lasts hours must survive a crash, a sleep and a usage limit. The loops that run inside a Claude Code session (`/loop`, wakeups, `/goal`) all die with the session process, so durability needs a process outside the session. This file explains the Windows watchdog, the keep awake script, the sleep and lid caveats, usage limit handling, stale lock reclaim, the resume protocol, and an untested sketch for other systems. Read it at intake when you set up a night run, and when a run did not resume.

Assumption this encodes: the session process can die or freeze at any time, and Claude Code offers no documented outside supervisor. The watchdog pattern here is a synthesis of documented parts (resume by session id, exit codes, non interactive permissions), not a documented Anthropic feature. Retire it if Claude Code ships its own supervisor that survives a closed machine and a crash.

## Parts

| Script | Job |
|---|---|
| `scripts/watchdog.ps1` | runs every 5 minutes. Resumes a dead run with `claude -p --resume`. |
| `scripts/install-watchdog.ps1` | registers or removes the scheduled task. Preview by default. |
| `scripts/keepawake.ps1` | holds a system required request while a run is live. |
| `scripts/watchdog.mjs` | the same stale rules in Node, for cron, systemd, launchd or any scheduler on any OS. Dry run by default. |
| `scripts/install-watchdog.mjs` | macOS: writes and loads one launchd agent. Linux: prints a cron line. Preview by default. |
| `scripts/keepawake.mjs` | macOS (`caffeinate`) and Linux (`systemd-inhibit`) version of keepawake. |

The three PowerShell scripts are for Windows (PowerShell 5.1 compatible). On a Mac or Linux use the two `.mjs` scripts next to them (Node 20 or later, nothing else to install). All scripts here never ask a question and change no system setting. The installers only register one task or agent, and only with `-Apply` or `--apply`. `watchdog.mjs` launches something only with `--execute`.

## Mac quick start

```
node scripts/install-watchdog.mjs                      # preview: prints the launchd file, changes nothing
node scripts/install-watchdog.mjs --apply              # writes ~/Library/LaunchAgents/com.longhaul.watchdog.plist and loads it
node scripts/keepawake.mjs --run <RUN_DIR>             # in its own terminal tab: holds the Mac awake while the run is live
node scripts/install-watchdog.mjs --uninstall --apply  # removes the agent
```

The agent runs `node watchdog.mjs --root <root> --execute` every 5 minutes as you, in your login session, and logs to `<root>/watchdog.log`. Its PATH includes the folder where `which claude` found Claude Code. `caffeinate -i -s` blocks idle sleep, and also system sleep while on AC power. Keep the lid open and the charger in. Closing the lid sleeps a Mac anyway unless an external display and keyboard are attached (Apple behavior, not tested here). All of this is unverified on a real Mac: test the plan at the bottom of this file before you trust a night to it.

## When the watchdog resumes a run

All of these must hold, checked in this order:

1. `state.json` status is `running` or `wrapping_up`, and there is no `STOP` file.
2. The heartbeat is stale: `last_tool_ts` is older than `2 x heartbeat_minutes + grace` (grace defaults to 10 minutes). With the default 15 minute heartbeat that is 40 minutes.
3. The watchdog is not halted and its back off time has passed (`watchdog-state.json`).
4. `resume.json` exists, names a session id and a repository folder, and does not ask for bypass mode.
5. No live `claude` process holds the session. The watchdog looks for a process whose command line contains the session id, and for the pid in `heartbeat.json`. Whether an interactive session shows its id on its command line is unverified, which is why the pid is the second signal. A live process with a stale heartbeat is a stall, not a crash. The in session `lh.mjs stall-check` handles stalls. The watchdog does not kill anything.
6. No fresh lock. `RUN_DIR/.lock` is fresh when it is younger than 20 minutes or its owner pid is alive. Both watchdog scripts remove a lock that is older than 20 minutes with a dead owner.

Then it writes a `start` row to `journal.tsv`, takes `.watchdog.lock` (exclusive create, so two watchdogs cannot resume the same run), and runs:

```
claude -p --resume <session_id> --permission-mode <mode> --output-format json [--model m] [--settings file] [--max-budget-usd n] "<prompt>"
```

with `CLAUDE_CODE_RESUME_INTERRUPTED_TURN=1` in the environment so an interrupted turn continues. The flags `-p`, `--resume` and `--output-format json` come from the headless docs. The spelling of `--permission-mode`, `--settings` and `--max-budget-usd` should be checked with `claude --help` on your version (unverified here). Output goes to `RUN_DIR/watchdog/resume-<time>.out.json` and `.err.txt`.

Resuming the same session in two processes writes to one transcript and can lose messages (documented in the sessions docs). The checks above and the exclusive lock exist for that reason. This is the double writer guard.

## resume.json

Written at init by `lh.mjs init` with `session_id` empty and `cwd` set to the repository folder. Fill the session id with `lh.mjs session-id <id>` (or `init --claude-session-id <id>`) once the Claude Code session id is known, and edit the other fields by hand if needed. The watchdog reads settings only from this file, never from a command line.

```
{ "session_id": "", "cwd": "<repository folder>", "claude_path": "claude",
  "permission_mode": "auto", "model": "", "settings": "<path to the run settings.json>",
  "max_budget_usd": null, "prompt": "", "extra_args": [], "env": {} }
```

Rules: `permission_mode` must never be `bypassPermissions`. `extra_args` must never contain `--dangerously-skip-permissions`. The watchdog declines both and logs why. An empty `prompt` uses a default that tells the session to read `state.json` and the last journal rows, continue with the next unit, never ask questions, and park anything only a person can answer.

## Usage limits and failures

A subscription usage limit ends a `-p` run. It does not wait and continue (the auto continue behaviour is for interactive sessions). So the watchdog reads the failure and backs off instead of spinning.

| Result | Back off before the next try |
|---|---|
| exit 0 | counters reset |
| output matches usage limit, rate limit, quota or 429 | 15 minutes, doubling each failure, capped at 4 hours |
| any other non zero exit | 5 minutes, doubling each failure, capped at 60 minutes |
| 5 failures in a row (`-MaxFailures`) | halted: writes `NEEDS_HUMAN.md`, stops trying until `watchdog-state.json` is deleted |

Every failure writes a journal `start` row with the reason. The text match on the failure is a guess about the message wording. Verify it against a real limit message on your version.

## Stale lock reclaim

`lh.mjs` holds `RUN_DIR/.lock` with an owner and a time while it writes. A crash leaves the file behind. `lh.mjs` itself reclaims a lock whose owner pid is gone (same host) or that is older than 20 minutes, and records it in `state.stale_lock`. The watchdog waits while the lock is fresh and removes it only when it is older than 20 minutes and its owner is gone. A lock held by a live process is never touched. 
## Keep awake

`keepawake.ps1` calls `SetThreadExecutionState` with `ES_CONTINUOUS | ES_SYSTEM_REQUIRED` and renews it every 30 seconds while `state.status` is running or wrapping up. It releases on exit, and Windows also drops the request if the process dies. Start it in its own window, or from a second scheduled task at logon (untested). Check with `powercfg /requests`, which lists what blocks sleep.

Limits, from the Microsoft documentation: the request cannot stop a user initiated sleep, the power button or a lid close. It does not keep the display on. It belongs to the calling thread, so the process must stay alive.

Two layers work together: the Claude Desktop setting "Keep computer awake" (blocks idle sleep, not lid close) and `keepawake.ps1`. The intake checklist tells the user to leave the lid open, plug into AC power, and set the sleep timer on AC to never (a person makes that change, Longhaul does not).

On a Mac use `keepawake.mjs` instead: it starts `caffeinate -i -s` as a child, checks `state.json` every 30 seconds, and kills the child when the run stops, after `--max-hours` (default 24), or on Ctrl+C. Check with `pmset -g assertions`. Linux uses `systemd-inhibit` the same way (`systemd-inhibit --list` shows it).

## The lid close and sleep caveat

If the machine sleeps anyway, the session process is frozen or killed, the first call after wake may fail, and the first heartbeat gap is large. Treat wake as an expected event. Resume from the files and never assume the last tool call finished. Whether Windows Modern Standby suspends user processes during sleep depends on the hardware. `powercfg /a` shows the sleep states. Not tested here.

## Task Scheduler options (all unverified, test on the machine)

| Option | Why it matters | Unknown |
|---|---|---|
| Run only when the user is logged on | the task keeps the user's credential context | whether `claude` finds its login when the task runs with no desktop |
| Run whether logged on or not | survives a sign out | may lose the credential store, needs a stored password |
| Wake the computer to run this task | resumes after sleep | needs wake timers enabled, hardware dependent |
| Run a missed task as soon as possible | catches a run missed during sleep | how it interacts with the 5 minute repeat |
| Do not start a new instance if running | stops two watchdogs overlapping | none expected |
| Stop the task if it runs longer than | the default is 3 days and would kill a long resume | the installer sets no limit |

Test plan before a night run (on a Mac read `node watchdog.mjs --run <RUN_DIR>` for `watchdog.ps1 -DryRun`, `install-watchdog.mjs --apply` for `install-watchdog.ps1 -Apply`, and `--uninstall --apply` for `-Uninstall -Apply`): (1) run `watchdog.ps1 -DryRun` against a run with an old heartbeat and read the decisions. (2) Register the task with `install-watchdog.ps1 -Apply`. (3) Kill the session process and wait. Confirm a resume row appears and no second writer starts. (4) Sleep the machine for ten minutes and wake it. Confirm the next watchdog tick behaves. (5) Remove the task with `-Uninstall -Apply` if you do not want it.

## Other systems (sketch, untested)

`scripts/watchdog.mjs` applies the same rules as `watchdog.ps1`. It reads `heartbeat.json`, `state.json` and `resume.json`, checks the pid in `heartbeat.json` and (best effort) the process list for the session id, and prints the decision and the exact `claude -p --resume ...` command. It is a dry run unless you add `--execute`. With `--execute` it takes `.watchdog.lock`, writes a `start` row, runs the command, and keeps the back off and failure counters in `watchdog-state.json` as in the table above. Try it first without `--execute` against an old heartbeat:

```
node scripts/watchdog.mjs --run <RUN_DIR>
```

Cron, every 5 minutes (untested on a real scheduler):

```
*/5 * * * *  /usr/bin/env node /path/to/watchdog.mjs --run <RUN_DIR> --execute >> <RUN_DIR>/watchdog.log 2>&1
```

A systemd user timer is the sturdier option on Linux: a `longhaul-watchdog.service` (Type=oneshot, runs the script) and a `longhaul-watchdog.timer` (OnUnitActiveSec=5min, Persistent=true so a missed run fires after sleep). `systemd-inhibit --what=sleep --why="longhaul run" <command>` holds a sleep inhibitor while a command runs. On macOS, `caffeinate -i -w <pid>` keeps the machine awake while a process lives. None of the scheduler wiring was run. The script's decisions and its failure back off are covered by `scripts/test/watchdog.test.mjs`; a real `claude` resume was not run by the authors.

## The resume protocol

After a restart the session follows the protocol in state.md: read state, hash check, journal tail, parked questions, heartbeat, next step card, branch check, a `start` row, then the loop. The probe on each step card means finished work is skipped, not redone.
