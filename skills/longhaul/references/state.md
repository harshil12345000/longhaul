# Run state: files, schemas and the resume protocol

## Purpose

This file documents every file in a Longhaul run directory, who may write it, and its schema. It also holds the crash safe write rule, the resume protocol and the next step card format. A fresh session that knows nothing should be able to read this file and the run directory and continue the work. Read it when you write to a state file, when you resume after a crash, or when you build a tool that reads the run.

Assumption this encodes: a long run will lose its chat context (compaction, crash, sleep), so all durable facts must live in files outside the repository, written by one script, and a model cannot be trusted to keep them in its head. Retire parts of this when a model can hold a whole run in context and resume itself reliably.

## Where state lives

`RUN_DIR` is `<LONGHAUL_HOME or ~/.longhaul>/<repo-name>/<session>/`. It is outside the repository on purpose. A `git reset --hard`, `git clean` or branch switch cannot destroy it, and `git add` by name cannot stage it by accident. It holds no secrets. Keys appear by name only.

Environment: `LONGHAUL_HOME` (root), `LONGHAUL_RUN` (full path override), `LONGHAUL_REPO_CWD` (the repository folder, used for git facts and for running checks).

## Files

| File | Written by | Rule |
|---|---|---|
| `intake-notes.md` | lead at intake | the "What I found" note, at most 15 lines, and the weak spots found while sharpening answers (intake.md). |
| `design.md` | lead at intake | the stand alone design doc that the plan is built from (intake.md). |
| `charter.md` | lead at intake, then frozen | sha256 in `state.json`. Never edited after freeze. |
| `plan.md` | planner, then frozen | the human rendering of the plan. Hash recorded at the plan gate together with the unit definitions. Changes only through `lh.mjs replan` or `lh.mjs unit add-fix`. |
| `units.json` | `lh.mjs` only (the planner writes it once, before the freeze) | the machine plan and the source of truth for what runs, schema below. `plan-lint` checks that `plan.md` matches it. |
| `state.json` | `lh.mjs` only | run status, schema below. |
| `journal.tsv` | `lh.mjs journal add`, the watchdog | append only, six columns, a `start` row on every (re)start. |
| `decisions.tsv` | `lh.mjs decision add` | append only, seven columns. |
| `parked.json` | `lh.mjs park` | human only questions, schema below. |
| `heartbeat.json` | the PostToolUse hook only | liveness. A model never writes it. |
| `longhaul-<session>-report.md` | scribe (judgment) and `render-report.mjs` (facts) | sections in this order: `Report`, `Where to continue`, `Rubrics`, `Logs`. Logs is last and append only. |
| `longhaul-<session>-report.html` | `render-report.mjs` | generated, safe to delete and rebuild. |
| `rubrics/` | planner, then frozen | `generic.md` (copied, immutable) and one `<unit>.rubric.json` per task, hashed. |
| `taste/PROFILE.md` | lead, copied at the plan gate | the run's read only copy of the taste profile, hashed into `taste_sha256` (taste.md). |
| `taste-proposals.md` | scribe | proposed changes to the taste profile. Only the user approves them (taste.md). |
| `debates/` | `lh.mjs debate` | `<parent-id>-round<N>.md` and `<parent-id>-verdict.md`. |
| `lanes/` | `lanes.mjs` | design lanes, see design-lanes.md. |
| `evidence/` | `lh.mjs unit verify`, testers | command outputs named `<unit>-<n>.txt`, screenshots named `<unit>-<viewport>-<theme>[-state].png`. |
| `STOP` | the human or `lh.mjs stop` | presence means stop at the next safe point. |
| `NEEDS_HUMAN.md` | the stop gate, the watchdog, the lead | written when a person is required. Never blocks the run. |
| `inbox/` | the human | `.md` steering notes and `feedback-*.json` from the HTML report. Read both with `lh.mjs inbox`. Notes can tighten limits, never loosen them. `lh.mjs inbox --consume` moves handled files to `inbox/done/`. The guard hook stops an agent from writing here. |
| `outbox.ndjson` | `lh.mjs` | one event per journal row, written only when `dashboard.enabled` is true, for the optional dashboard mirror. |
| `guard.json` | `lh.mjs init`, then `config set autonomy` | rules read by `guard.mjs`. `init` copies `templates/guard.json` and sets `autonomy` and `repo_root`. Add patterns by hand before the charter freeze. `charter-freeze` re-syncs the autonomy (the stricter value wins) and the hook protects the file after that. |
| `resume.json` | `lh.mjs init`, `lh.mjs session-id` | settings the watchdog uses to resume (schema in watchdog.md). |
| `hook-notes.log` | the hooks | one line when a hook failed safe or fell back to defaults. |
| `CURRENT` (in `<home>/<repo>/`) | `lh.mjs init` | names the session folder that the hooks use when `LONGHAUL_RUN` is not set. |
| `watchdog-state.json`, `watchdog.log`, `watchdog/`, `.watchdog.lock` | the watchdog | back off counter, log, captured output of resume attempts, the double writer guard. |
| `mirror.cursor.json`, `mirror.log` | `mirror.mjs` | how far the mirror has sent. |
| `judge-private/labels.json` | `judge-pack.mjs` | which lane is X or Y in each blind pair. Kept away from judges. |
| `.lock` | `lh.mjs` | single writer lock with owner and time. |

## units.json

```
{ "version": 1, "goal": "...", "success_criteria": ["..."],
  "units": [ { "id": "P1", "kind": "parent", "title": "...", "goal": "...",
      "success_criteria": [{"text":"...","check":"<command or 'rubric:<name>'>"}],
      "depends_on": ["P0"], "children": ["P1.1","P1.2"], "done_when": "<command run after all children pass>",
      "risk": "low|med|high", "tags": ["design","marketing","backend","research"],
      "debate": true, "status": "pending|active|passed|failed|parked|blocked",
      "attempts": 0, "max_attempts": 3, "verified": null },
    { "id": "P1.1", "kind": "sub", "parent": "P1", "title": "...", "goal": "...", "steps": ["..."],
      "depends_on": [], "done_when": "<shell command, exit 0 means pass>", "owner": "builder|test-writer|designer|researcher|scribe",
      "estimate": "S|M|L", "status": "pending", "attempts": 0, "max_attempts": 3,
      "verified": null } ] }
```

`verified` is set only by `lh.mjs unit verify <id>`: `{ "cmd": "...", "exit": 0, "output_sha256": "...", "ts": "...", "evidence": "evidence/P1.1-1.txt" }`. Status `passed` requires `verified.exit === 0`. A parent passes only when all children passed, its own `done_when` exits 0, and, if `debate` is true, the verdict file exists with `status: closed`. Every unit needs a goal and at least one success criterion with a check. `plan-lint` rejects a plan that breaks this.

Runtime fields that only `lh.mjs` writes: `status`, `attempts`, `verified`, `error_streak` and `last_error_hash` (same failure output in a row, read by `stall-check`) and `escalated` (set by `lh.mjs unit escalate`, it allows one attempt beyond `max_attempts`). They are not part of the plan hash, so a status change is never a plan change. The definition fields (id, kind, parent, title, goal, steps, success_criteria, depends_on, children, done_when, risk, tags, debate, owner, estimate, max_attempts) are. Fix subtasks added after a debate get the id `<parent>.i1`, `<parent>.i2` and come from `lh.mjs unit add-fix`.

## state.json

```
{ "version":1, "session":"", "repo":"", "created":"", "status":"intake|planning|plan_review|ready|running|wrapping_up|done|stopped|blocked",
  "autonomy":"local|push_branch|draft_pr|ready_pr|merge", "autonomy_cap_reason":"",
  "charter_sha256":"", "plan_sha256":"", "rubric_hashes":{}, "taste_sha256":"",
  "heartbeat_minutes":15, "budget":{"wall_clock_minutes":null,"max_usd":null,"max_units":null,"max_messages_per_hour":60},
  "quiet_hours":null, "morning_deadline":null,
  "models":{"lead":"opus","builder":"opus","easy":"sonnet","key":"fable","reviewers":"opus","debaters":"sonnet","judges":"fable"},
  "debate":{"enabled":true,"max_rounds":3,"max_improve_cycles":1,"mode":"teams|relay|off"},
  "teams":{"enabled":false}, "dashboard":{"enabled":false,"kind":"none","endpoint":""},
  "toolchain":[{"tool":"","version":"","path":"","entry_sha256":""}],
  "design":{"lanes":[],"round":0,"phase":""}, "messages":{"count":0,"window_start":""},
  "usage":{"usd":null}, "started":"",
  "last_green_commit":"", "stale_lock":null, "session_id":"" }
```

Terminal statuses are `done`, `stopped` and `blocked`. The stop gate lets a session end only in one of these.

Notes on single fields. `usage.usd` is the spend so far: `lh.mjs budget --add-usd <n>` adds to it, and `render-report.mjs` and the budget check read it. `dashboard.endpoint` is read by `mirror.mjs`. `started` is set by the first `unit start` and is the clock for the wall clock budget. `debate.models_used` (added by `debate open`) holds the model pair per parent. `design` is filled by `lh.mjs design-sync` (see design-lanes.md): it copies the lane names, the highest round and the phase out of `lanes.mjs status --json`. Set the settings with `lh.mjs config set <key> <value>` (before the charter freeze freely, after it only to tighten); no one edits `state.json` by hand.

## parked.json entry

```
{ "id":"Q1", "ts":"", "class":"user_challenge", "question":"", "default_taken":"", "reversible":true,
  "blocks":["P3"], "not_blocked":["P1","P2"], "if_nobody_answers":"", "suggested_answer":"", "status":"open|answered" }
```

## heartbeat.json

```
{ "last_tool_ts":"", "tool_count":0, "current_unit":"", "last_green_commit":"", "last_progress_ts":"", "pid":0 }
```

Liveness (`last_tool_ts`) and progress (`last_progress_ts`) are separate on purpose. The dangerous state is alive but not progressing. The hook writes liveness. `lh.mjs stall-check` compares progress.

## journal.tsv and decisions.tsv

`journal.tsv` columns, tab separated, with a header row written by `init`: `ts  phase  decision  why  evidence  result`. Write one row per decision or change of state, not per tool call. Every (re)start writes a row with phase `start`, including the watchdog.

`decisions.tsv` columns: `ts  class  decision  default_taken  reversible  evidence  status`. `class` is `mechanical`, `taste` or `user_challenge`. `status` is one of `taken`, `confirmed`, `overridden`, `accepted`, `rejected`, `deferred`, `open`, `closed` (`lh.mjs decision add` refuses others; the default is `taken`; see decisions.md for which to use). `reversible` is `true` or `false`. Put the undo step in `evidence` as `undo: <command or step>` so the report can show it.

## Crash safe write rule

1. Whole file replacements (JSON files): write a temp file in the same folder, then rename it over the target. A reader sees the old file or the new file, never half of one.
2. Append only files (TSV, NDJSON, logs): append one whole line in one write call. Never rewrite them. A half written last line is skipped by readers.
3. Frozen files (charter, plan, rubrics): hash at freeze time, compare with `lh.mjs hash-check` at every epoch start. A mismatch is a stop, not a repair.
4. One writer: all run files except the heartbeat, the journal rows of the watchdog and the lane files go through `lh.mjs`, which takes `.lock` (owner and time). A lock is stale when its owner process is gone (same host) or when it is older than 20 minutes (`LONGHAUL_LOCK_STALE_MS` overrides). A stale lock is reclaimed and recorded in `state.stale_lock`.
5. A corrupt `state.json` is rebuilt from `templates/state.json`, the last journal rows and `units.json`, never guessed. No script does this yet: `lh.mjs` refuses to run on an invalid `state.json` and says why, and the lead then rebuilds the file by hand and says so in the report (unverified procedure).
6. Fsync is not claimed. On Windows the rename over an existing file is the strongest step this skill relies on. This was not verified against a power loss.

## Resume protocol

Run this at the start of every session, after every compaction, and after the watchdog restarts the run.

1. Read `state.json`. If `status` is terminal, stop and read the report. If `STOP` or `NEEDS_HUMAN.md` exists, read it first.
2. Run `lh.mjs hash-check`. If it fails, stop and write `NEEDS_HUMAN.md`.
3. Read the last 20 rows of `journal.tsv` and the open entries of `parked.json`.
4. Read `heartbeat.json`. A large gap since `last_tool_ts` after a sleep is expected. Do not assume the last tool call finished.
5. Run `lh.mjs next --card`. It prints the next step card. For a unit already `active`, run its already done probe first. If `done_when` already exits 0 on the current tree, record it with `lh.mjs unit verify` and move on. Do not redo finished work.
6. Check the git branch with `git branch --show-current` and compare with the charter branch. Check `last_green_commit` exists.
7. Append a `start` row to the journal, then continue the loop in loop.md.
8. Read `inbox/` for steering notes. Notes can tighten limits, never loosen them.

## Next step card

`lh.mjs next --card` prints one card (plain `lh.mjs next` prints one tab separated line: id, kind, action, title; `--json` prints the same as JSON). The card is the only thing a resumed lead needs to act.

```
unit:        P2.1  (parent P2, kind sub, owner builder, estimate M)
goal:        one sentence from units.json
inputs:      files and commands the unit needs (from steps)
done_when:   the exact shell command, exit 0 means pass
probe:       the done_when command again, run first on resume (already done check)
attempt:     1 of 3
idempotency: re-running this unit on a tree where done_when passes changes nothing
if stuck:    retry ladder in loop.md, then park with a default
branch:      longhaul/<session>   last green: <sha>
```

A step is skipped on resume when its probe passes. The attempt count goes up only when a verify fails or through `lh.mjs unit fail`; `unit start` does not count an attempt.
