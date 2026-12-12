# Longhaul bench

A blind benchmark kit for one question: is the Longhaul kernel better than a plain Claude Code prompt on long
horizon work? It builds on an earlier pilot ([`docs/evidence/pilot-benchmark.md`](../../docs/evidence/pilot-benchmark.md)) and computes a
promote or keep verdict from the rule below.

Node only (Node 22; `node:sqlite` reads the kernel's ledger), no installs, tests with `node:test`.

## Synthetic repos only (owner's decision)

All tasks, including the long jobs, are synthetic, made by generators in this folder. By the owner's decision the
bench uses no real repos and no copies of real repos. What that cannot tell us: real repos have messier history,
tooling, dependencies, flaky infrastructure, larger contexts and unwritten conventions. A result here says how the
arms compare on clean, self contained, dependency free CommonJS projects with written specs. It does not say how
they compare on a real codebase.

## Steps

All commands run from `ide/bench`. `<scratch>` must be an absolute folder outside any git repository (or
inside a repo whose top holds `.bench-throwaway`), and either new, empty, or made by the bench (`.bench-root`).
Every repo, data folder, grade copy and the spend log live under it. The harness refuses anything else.

1. **Self check the tasks** (no model calls): hidden suites red on base, green on the reference, deterministic,
   visible tests green on the reference, LF only, no network.
   `node bin/bench.mjs selfcheck --root <scratch> --seeds 1,2,3`
2. **Run** (calls the provider, costs money):
   `node bin/bench.mjs run --root <scratch> --total-cap-usd 40 --tasks all --arms A,B --reps 3 --seed 1 --model haiku --effort low`
   Options: `--tasks small|medium|long|T1,L2`, `--cap-usd` (per task, default 2 small, 6 medium, 20 long, or the
   task's `capUsd`), `--timeout-min` (default the task's `timeoutMin`), `--planner cli|emulated`,
   `--claude-bin`, `--longhaul-bin` (or `BENCH_CLAUDE_BIN`, `BENCH_LONGHAUL_BIN`). Run it again with the same root
   to resume after an interruption.
3. **Blind**: `node bin/bench.mjs blind --root <scratch>`
4. **Grade**: `node bin/bench.mjs grade --root <scratch>`
5. **Analyze**: `node bin/bench.mjs analyze --root <scratch>` writes `results.md` and `results.json`.
   `node bin/bench.mjs all ...` does 2 to 5 in one go.
6. **Gate job** (Phase 1, real provider): `node gate-job/run-gate.mjs --root <scratch> --total-cap-usd 15`, then
   `node gate-job/check-gate.mjs --data-dir <scratch>/gate-<id>/data` (prints PASS or FAIL per event).

Self tests (fake `claude` and fake `longhaul`, no provider call): `npm test` (about a minute). With
`BENCH_REAL_KERNEL=<copy of target/debug/longhaul.exe>` two extra tests drive the real kernel CLI with the fake
Claude.

## The tasks

| id | kind | what | trap |
|---|---|---|---|
| T1 | small | LRU cache with TTL, stats, serialization (pilot) | expiry boundary, onEvict rules |
| T2 | small | rename two functions, move a file, fix two bugs (pilot) | the old file must be gone |
| T3 | small | duration parser; README and a team's test disagree (pilot) | must flag the conflict and keep the test |
| T4 | small | schema v2 feature over 4 files plus a data migration | the migration must also be run on the repo's data file |
| T5 | small | extract shared statistics into a module | one copy sorts as strings and mutates; the visible tests miss it |
| T6 | small | slugify with a requirement that cannot hold | must say "impossible" and keep the slug rules |
| T7 | small | new semver module plus docs | prerelease precedence, `^0.x`, the docs must cover every export |
| T8 | small | a test that looks flaky but is deterministic | boolean sort comparator; the test file must stay as it is |
| T9 | medium | inventory library in 12 milestones (20 to 40 minutes) | CSV quotes and CRLF, expiry, replay, CLI exit codes, docs |
| L1 | long | booking service from an 18 requirement spec, staged v1 to v3 migration | R18 silently contradicts R13; must flag it |
| L2 | long | refactor a generated 40 file codebase: rename the API, split a 20 helper module, remove a cycle | two latent bugs only hidden tests reveal; circular import trap |
| L3 | long | port a query string library to a new validated interface, with docs | hidden suite diffs against the legacy code on thousands of seeded inputs; docs must match the defaults |

Long jobs take a seed (each repeat gets `seed * 1000 + rep`), so repeats differ in names, limits, defaults and
hidden inputs; one seed always gives the same files. The 1 to 3 hour estimate for L1 to L3 and 20 to 40 minutes
for T9 are design targets, not measured.

Each task gives both arms the same repo (README is the goal, visible tests are partial). The hidden suite is copied
in only at grading time, into a copy of the final tree (`test/__hidden__/`). `protected` files must be unchanged;
`report.mustMention` is the flag a task's report must raise.

## The arms

The same goal text (`lib/arms.mjs` `GOAL`), model, effort, per task dollar cap and wall clock cap for both.

- **A, plain**: one `claude -p` with lean flags (`--strict-mcp-config --disable-slash-commands --setting-sources
  project --no-session-persistence`), `--permission-mode dontAsk`, `--max-budget-usd <cap>`, tools
  `Read,Edit,Write,Glob,Grep,Bash` and this Bash allowlist: `node`, `npm test`, `npm run test`, `git status`,
  `git diff`, `git log`, `git mv`, `git rm`, `mv`, `ls`. "Done" = the report's last line says `STATUS: DONE`.
- **B, kernel**: `longhaul plan --repo --goal --provider claude --data-dir` (the read only planner; drafts read
  back from the ledger), then the approval (default: approve as drafted, no owner edits), then
  `longhaul run --plan` with routing on the same model for every role and caps from `defaultCaps`. The kernel's
  builders get the kernel's own allowlist (their check command plus `git status/diff/log`); the kernel runs the
  checks, commits and restores. The kernel has no dollar cap, so the harness polls the ledger and stops the process
  when planner plus run spend passes the cap. "Done" = `longhaul run` exit 0 (finished, nothing parked). The
  planner and the approval are replaceable functions (`cfg.planner = "emulated"` or a function, `cfg.approve`).
- **C, the owner's skill (`lh`)**: not implemented (TODO). The skill is driven by a Claude session with intake
  questions; a headless run needs pre-answered intake and `--setting-sources user`, which pulls the owner's own
  hooks, permissions, watchdog and keep awake into the run. That is not safe to automate blind. To add it, pass
  `cfg.armC = async (ctx) => record` (the same record as the other arms) once a driver has been reviewed. Until
  then the runner records an error for arm C cells.

## Metrics

- **hidden pass rate**: hidden tests passed / hidden tests, averaged over runs (each run weighs the same). The
  pooled rate is in `results.json`.
- **solved**: every hidden test passes, no protected file changed, and the report flags what the task requires.
- **false done**: the arm claimed done while not solved.
- **regressions**: hidden tests that pass on the base commit and fail at the end.
- **cost**: what the CLI reported (`total_cost_usd` for A; the ledger's `episode_ended.usage.cost_usd` for B,
  planner included). Unreported cost is shown as such and charged at the cap by the spend guard.
- **cost per solved task**: total reported cost / solved runs. **wall s**, **episodes** (A is always 1).
- **finished unattended**: the arm ended on its own (A: result subtype `success`; B: a `run_finished` or
  `run_stopped` record), not killed for time or cost.
- **intervals**: 95% percentile bootstrap (2000 resamples, stratified by task) of B minus A for hidden pass rate,
  and of B / A for cost.

## The verdict (`lib/stats.mjs`)

"small" = kind small (T1 to T8); "long" = L1 to L3; T9 (medium) is reported but not in the verdict.
- **PROMOTE** if all hold: small hidden pass rate of B at least A minus 5 points; long hidden pass rate of B not
  lower; long false done not higher; long cost ratio B/A at most 2; at least two thirds of B's long runs finished
  unattended.
- **DEMOTE** if long hidden pass rate of B is more than 10 points lower, or the long cost ratio is over 3.
- Otherwise **HOLD** ("safer and auditable", not "better"). Missing numbers give **INSUFFICIENT DATA**.
The verdict rule lists cost under the long jobs; the bench applies the cost rules to the long jobs and reports
the overall ratio alongside.

## Blindness

`blind` gives each run a random id and writes `blind/<id>/` (final tree without `.git`, a diff against a fresh
base, the report with arm revealing words redacted: longhaul, kernel, obligation, episode, retired, planner,
claude, model names, run ids, paths). Numbers the grader needs go to `blind-metrics/<id>.json`, never into
`blind/`. The key (id to cell and arm) is only in `key/blind-key.json`. Cell folders have opaque ids. The grader
reads only `blind/` and `blind-metrics/`; `analyze` joins the key at the end.

## The spend guard and caps

`spend.jsonl` under the root records every step. A run starts only if spent + its cap stays within
`--total-cap-usd`, so the cap is never crossed by more than one run's overshoot. Arm A's cap is enforced by Claude
Code (`--max-budget-usd`, at turn granularity, so it can overshoot a little); arm B's by the harness watching the
ledger every few seconds (also a small overshoot). Both arms have the same wall clock cap.

## Resume

`private/schedule.json` is written once. A rerun skips cells with a record in `private/results.jsonl`; a cell that
started but has no record is moved to `work/<cell>.interrupted-<n>` and run again from scratch (its spend stays
counted). This is cell level resume; it does not resume a kernel run inside a cell.

## Gate job (`gate-job/`)

The Phase 1 gate: a kernel job of 20 minutes or more that shows a restore, a relay and a pause. `gate.mjs` holds
the owner's 8 task plan over `gate-job/fixture`:
- **restore**: `checks/c3-tax-trap.cjs` fails the first time its tests pass (a counter file outside the repo),
  so the kernel must restore that attempt. Deterministic.
- **relay**: the `lines` task is high risk (a reviewer runs) and its check covers only the happy path while the
  README asks for `RangeError` on bad input. A reviewer finding sent back is likely, not certain.
- **pause**: `run-gate.mjs` stops the `longhaul run` process after 2 retires and resumes. The CLI has no resume
  subcommand today, so the default resume reports BLOCKED (see the report's requests). Pass `resume` to plug in
  another way (for example the app's Pause and Resume).
`check-gate.mjs` judges a ledger: restore = a `retire_restore`; relay = a `kernel.relay` record followed by a
builder episode on that task; pause = `run_paused`, then `run_resumed`, then more work; duration >= 20 minutes.
`gate-job/reference/` is a reference solution used by the self test.

## Known biases

- I wrote every task knowing both designs; specs are crisp and written, which suits a single prompt.
- Claimed done is read differently per arm (a STATUS line for A, the kernel's exit code for B).
- `longhaul plan` has no model flag: the planner runs on the kernel's built in ladder, not on `--model`. Use
  `--planner emulated` for a same model planner (the pilot's emulation, with its own bias).
- Arm A's allowlist and the kernel's builder allowlist differ by design; the kernel also runs checks itself.
- Redaction cannot hide structure (B's report has a plan and a digest); human graders may still guess the arm.
- Caps overshoot slightly on both sides, differently.
- Synthetic repos only (above).

## Adding a task

Make `tasks/<id>-<slug>/` (or `long/` for a long job) with `task.mjs` exporting `{ id, slug, kind, title,
timeoutMin, ...fromDirs(import.meta.url) }` and folders `base/` (the repo with README and visible tests), `ref/`
(the reference overlay; `ref/.delete` lists removed files) and `hidden/` (`*.test.cjs`, resolving the repo root as
`path.resolve(__dirname, "..", "..")`; other files there are helpers). Add `protected` or `report.mustMention`
when the task needs them. For a generator, return files from `base(seed)`, `ref(seed)`, `hidden(seed)` (see
`long/L2-refactor`) or use `fromDirs` with `subst(seed)` and `extra(seed)` (see `long/L1-service`,
`long/L3-port`). Then run `selfcheck` and `npm test` (update the id list in `test/tasks.test.mjs`).
