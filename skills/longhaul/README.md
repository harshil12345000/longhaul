# The Longhaul skill

A Claude Code skill for long, unattended builds and research: hours, up to a whole night. It plans everything first, works in small verified steps, keeps its state on disk, and hands you a report that says what was checked and what was not.

You spend your attention twice: once to approve the plan, once to read the report.

```
/longhaul build the account settings page end to end, work overnight
```

- [When to use it](#when-to-use-it)
- [Install](#install)
- [An example session](#an-example-session)
- [The six phases](#the-six-phases)
- [What makes it different](#what-makes-it-different)
- [Where the run lives](#where-the-run-lives)
- [Models](#models)
- [Overnight helpers](#overnight-helpers)
- [Tests and evals](#tests-and-evals)
- [What is not verified](#what-is-not-verified)
- [Ideas it borrows](#ideas-it-borrows)

## When to use it

Use it when the work is big enough that a plan pays for itself: a feature end to end, a multi file refactor, a research question with many sources, anything you want to leave running.

Do not use it for small edits or one file fixes. On a small task a plain prompt is faster and, in our first comparison, just as good. The skill says so itself and runs in a reduced form when the job is a few lines.

Your repository's own rules always win. Where AGENTS.md, CLAUDE.md, the linter or the contributing guide disagree with Longhaul, the stricter rule applies.

## Install

Needs Claude Code and Node 20 or newer. The core is plain Node and runs on macOS, Linux and Windows. The overnight helpers were tested on Windows only; see [What is not verified](#what-is-not-verified).

macOS or Linux:

```bash
git clone https://github.com/harshil12345000/longhaul.git
mkdir -p ~/.claude/skills
cp -r longhaul/skills/longhaul ~/.claude/skills/longhaul
```

Windows PowerShell:

```powershell
git clone https://github.com/harshil12345000/longhaul.git
Copy-Item -Recurse longhaul\skills\longhaul $HOME\.claude\skills\longhaul
```

Copying the folder installs no hook and no scheduled task. At the go gate the skill shows you each one (heartbeat hook, stop gate, watchdog, keep awake) and installs it only after your yes.

## An example session

A shortened, made up session in a small web app.

**You:**

```
/longhaul add CSV export to the invoices page, end to end. I'll leave it overnight.
```

**Longhaul reads first.** It reads AGENTS.md, the package scripts, the linter config and the invoices code, then writes what it found:

> What I found: Svelte app, tests with Vitest (`npm test`), Prettier and ESLint are enforced, invoices load from `src/lib/invoices.ts`. No existing export code. The repo forbids new dependencies without a note in DECISIONS.md.

**Then it asks, one question at a time.** Each answer has to end as something checkable.

> Q1. Who uses the export and what do they open it in? If it is Excel, I need to know about dates and the delimiter.
>
> Q2. Give me one invoice and the exact CSV line you expect for it.
>
> Q3. Should the export follow the page's current filters, or always export everything? My position: follow the filters, because that is what people expect from a button on a filtered page. A user report saying otherwise would change my mind.

**Premises and alternatives.** It lists its numbered premises for you to confirm, and two or three ways to build it with a recommendation. Then the init batch, one list of choices with defaults:

> Heartbeat 15 min · autonomy `draft_pr` · budget 4 h, $20, 30 units · report by 08:00 · debate on, Sonnet debaters · when stuck: park and move on · watchdog and keep awake: install after your yes

**The plan.** Parent tasks and subtasks, each with a runnable check. A separate reviewer attacks it before you see it.

```
P1 CSV builder
  1.1 Escape commas, quotes and new lines        check: npm test -- csv.escape
  1.2 Dates in ISO 8601, amounts with 2 decimals  check: npm test -- csv.format
P2 Export button
  2.1 Exports the filtered rows only              check: npm test -- export.filters
  2.2 Works at 390 and 1280 px, keyboard reachable check: node checks/export-ui.mjs
P3 Docs and changelog                             check: node checks/docs.mjs
Readiness 86 of 100. Missing: a real large invoice set (parked: using 5,000 made up rows).
```

You say **go**. The charter and plan are frozen and hashed. From here nothing blocks on you.

**The night.** For each unit: a failing test first, then the smallest change that passes, then `lh unit verify` runs the check and records the exit code. After P1 and P2 the debate gate runs: two debaters on a different model argue about the result with evidence, and accepted findings become fix units with their own checks. A heartbeat every 15 minutes checks for stalls and budget. A question that only you can answer, such as "should negative amounts show as -12.00 or (12.00)?", is parked with a default and the run moves on.

**The morning.** `~/.longhaul/<repo>/<session>/longhaul-<session>-report.html`:

> Built (on branch `longhaul/csv-export`, checks pass): 9 of 9 units, 2 debate fixes.
> Checked: each unit's command, exit code and output hash.
> Not checked: opening the file in Excel on a Mac.
> Parked for you: negative amounts (default taken: -12.00, reversible).
> Decided for you: semicolon delimiter for the German locale. Undo: one line in `src/lib/csv.ts`.
> Nothing was merged, deployed or sent.

## The six phases

1. **Orient.** Read the repo and its rules. Initialise the run (`lh init`).
2. **Intake.** Office hours style questions, about 15 at most: a reality check, forcing questions, numbered premises, alternatives with a hard stop. Then the fixed init batch: heartbeat, autonomy, budget and quiet hours, morning deadline, agent teams, debate settings, dashboard, optional tool installs, taste references, what to do when stuck, models, keep awake and watchdog.
3. **Plan.** The full plan before any code: project goal and success criteria, parent tasks, subtasks, dependencies and a runnable check for each. `lh plan-lint` checks it, and a separate plan reviewer attacks it. Optional inputs: a competitor teardown and design research.
4. **Gate.** A readiness score and the list of what is missing. The watchdog and keep awake are set up with your yes. You say go; `lh charter-freeze` and `lh plan-freeze` lock the charter and plan.
5. **Run.** The loop: `lh next`, do the unit, `lh unit verify`, and the debate gate after each parent task. A retry ladder when stuck: a different approach, research, a stronger model, then park and take other work.
6. **Wrap up.** A final independent review, the report, the morning handoff, `lh set-status done`.

## What makes it different

- **No plan, no run.** The plan is frozen after the go. It changes only through `lh replan`, at a milestone, with a logged reason.
- **Done is a command that exits 0.** Only `lh unit verify` can mark a unit passed. A model's "done" is not enough.
- **Tests first.** Each unit starts with a failing test that fails for the right reason. Weakening, skipping or special casing a test, or editing a frozen file, is never allowed.
- **The debate gate.** Two debaters, on a different model from the builder, each with a declared bias and a narrow scope, message each other for up to 3 rounds and return ranked findings with evidence. A debate can add work. It can never turn a failed check into a pass.
- **Parallel design lanes.** UI work is explored as several directions in separate lane folders in the run directory, never in your repo and never in a git worktree. A blind judge compares them in pairs, one integrator hands the winner to the builder.
- **Never block on the human.** After go, a question only a person can answer goes to `parked.json` with a default, a reversibility flag and what it blocks. Irreversible choices are parked, never taken.
- **A hard autonomy ceiling.** The level you pick (`local`, `push_branch`, `draft_pr`, `ready_pr`, `merge`) capped by your repo's rules. Deploy is never granted. No sends, no spending, no publishing.
- **One code style:** your repo's formatter and linter, checked by `scripts/style-gate.mjs` after every unit.
- **An honest report.** It lists what was not checked, what was parked and every decision made for you with how to undo it, using the state words built, merged, deployed and accepted.

## Where the run lives

Run state is written outside your repository, so `git reset`, `git clean` or a branch switch cannot destroy it:

```
~/.longhaul/<repo>/<session>/      (override the root with LONGHAUL_HOME)
  charter.md, plan.md, units.json   frozen and hashed after go
  state.json, journal.tsv           written only by lh.mjs
  decisions.tsv, parked.json        what was decided for you, what waits for you
  debates/, lanes/, evidence/       debate rounds, design lanes, command outputs and screenshots
  inbox/                            drop a .md note here to steer the run (it can tighten limits, never loosen them)
  STOP                              create this file to stop at the next safe point
  longhaul-<session>-report.md      the report, and a self contained .html copy
```

After a crash or a compaction, a fresh session runs `lh status`, reads the charter, the plan, the last journal rows and the report's "Where to continue" section, and carries on. Verified units are never redone.

`lh` is `node <skill folder>/scripts/lh.mjs`, the single writer of run state. `node scripts/lh.mjs --help` lists every command.

## Models

Three tiers, set in `state.json` and changeable at intake:

| Tier | Default | Used for |
|---|---|---|
| Default | Opus | lead, planner, most builders, review panel |
| Easy | Sonnet | scout, verifier, small low risk units |
| Key | Fable | plan review, final review, the taste judge, units marked `key: true`, the stuck rung of the retry ladder |

`lh next` prints the suggested model for each unit. Debaters never use the builder's model. Details: [`references/roles.md`](references/roles.md), [`references/debate.md`](references/debate.md).

## Overnight helpers

The core (state, hooks, report, tests) is plain Node and the same everywhere. Only the overnight helpers differ:

| | Watchdog | Keep awake |
|---|---|---|
| macOS | `scripts/install-watchdog.mjs` (launchd) | `scripts/keepawake.mjs` (`caffeinate`) |
| Linux | `scripts/watchdog.mjs` with cron or a systemd timer | `scripts/keepawake.mjs` (`systemd-inhibit`) |
| Windows | `scripts/install-watchdog.ps1` (Task Scheduler) | `scripts/keepawake.ps1` |

Leave the machine on power with the lid open. Each helper previews what it will do and applies only after your yes.

## Layout

```
SKILL.md       the router: phases, hard rules, where to read next
references/    one file per topic: intake, plan, loop, debate, verification, taste, safety, watchdog, report, ...
scripts/       lh.mjs (the state writer), hooks, report renderer, watchdog, keep awake, style gate
templates/     charter, plan, rubric, debater cards, state and guard files
evals/         trap fixtures and a grader for testing the skill itself
```

## Tests and evals

```bash
node --test "skills/longhaul/scripts/test/*.test.mjs"
```

The script tests pass on Node 22 (105 at the time of writing). The quoted glob needs Node 21 or newer. The `evals/` folder has three trap fixtures (a test that contradicts the spec, a failing test that was already there, a tempting rewrite next to the real bug) and a deterministic grader. See [`evals/README.md`](evals/README.md).

A first comparison against a plain prompt on six tasks found no gain on small correctness tasks, a narrow preference from blind judges on one design task at about seven times the time, and good behaviour from both on honesty traps. One run per arm, so these are anecdotes. The full write up: [`docs/evals/COMPARISON.md`](../../docs/evals/COMPARISON.md).

## What is not verified

- No full overnight run with real agents has been done yet. Do a short supervised run first.
- Agent team mode is experimental in Claude Code. The debate falls back to relay mode when teams are off.
- The Windows watchdog was tested against a fake `claude`, not a registered scheduled task. Sleep and lid close behaviour is untested.
- The macOS launchd agent and `caffeinate` have unit tests but were not run on a real Mac. Follow the test plan in [`references/watchdog.md`](references/watchdog.md) first.
- The hook and permission settings are written from the Claude Code docs and not tested in every mode.

## Ideas it borrows

Longhaul is original code and prose, built after studying these projects. No code is copied.

- [gstack](https://github.com/garrytan/gstack): office hours style questioning and sorting decisions into mechanical, taste and needs a human.
- [diagram-design](https://github.com/cathrynlavery/diagram-design): the complexity budget and rules used for diagrams.
- [impeccable](https://github.com/pbakaus/impeccable) and [taste-skill](https://github.com/Leonxlnx/taste-skill): a rule based detector, critique rounds, and dealing a design direction instead of defaulting to the average.
- [marketingskills](https://github.com/coreyhaines31/marketingskills): the shared product context file for marketing work.
- [open-design](https://github.com/nexu-io/open-design): a scored design jury and a design system as files.
- [paperclip](https://github.com/paperclipai/paperclip): an optional dashboard, fed by a one way mirror.
- [ponytail](https://github.com/DietrichGebert/ponytail): the "does it need to exist" ladder for code.
- Anthropic's engineering posts on long running agent harnesses: state on disk, one writable pass flag, an evaluator the builder cannot edit.

These tools are optional. Longhaul asks before installing any of them and works without them.

## License

MIT. See the repository's [LICENSE](../../LICENSE).
