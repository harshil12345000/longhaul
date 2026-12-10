<p align="center">
  <img src="docs/banner.svg" alt="Longhaul: plan it, prove it, let it run all night" width="100%">
</p>

# Longhaul

A Claude Code skill that turns "build this" into hours of verified, reviewed work, with you needed only at the start and the end.

## The goal

You should be able to hand an agent a real project, go to sleep, and wake up to something you can trust.

That sounds simple. In practice long agent runs fail in predictable ways, and Longhaul exists to close each one:

| What usually goes wrong | What Longhaul does about it |
|---|---|
| The agent starts building from a vague ask and goes the wrong way for hours | It asks the hard questions first, then writes a full plan (parent tasks, subtasks, a runnable check on each) that a second agent attacks before anything is built |
| It says "done" without proof | Done means a command that exits 0. The agent cannot mark its own work as passed. A verifier script does |
| It grades its own homework and ships mediocre work | After every parent task, two agents on a different model argue about it from opposite angles. Findings must cite evidence |
| It stalls on a prompt, or asks you something at 3am | After you say go, nothing blocks on you. Questions only a person can answer are parked with a default, and the run moves on |
| It drifts, loops or burns money | A frozen plan, a retry ladder, stall detection, budget caps and a stop file |
| The session dies or the laptop sleeps | State lives in files outside your repo. A heartbeat, a stop gate and an outside watchdog resume the run |
| You wake up to a diff you cannot trust | One report: what was built, what was checked (command and exit code), what was not checked, what was parked, and every decision made for you with how to undo it |

**What success looks like.** In the morning you have a feature branch with small, verified commits, a report with diagrams and charts, a short list of questions only you can answer, and nothing deployed, merged or sent without your say. You spend your attention twice: once to approve the plan, once to read the report.

**What it is not.** It is not for small edits or one file fixes. It does not deploy, ever. It does not invent new work forever: when the plan is verified it stops and tells you. Your repo's own rules (AGENTS.md, CLAUDE.md, linters, contributing guide) always win, and where they disagree with Longhaul the stricter rule applies.

## How it works

![How Longhaul works](docs/diagrams/01-how-longhaul-works.svg)

1. **Orient.** It reads your repo and its rules first, so the ask fits the project.
2. **Intake.** Hard questions in an office hours style: forcing questions, numbered premises, alternatives. It also asks the setup questions (how often to check in, how much autonomy, budget, models, dashboard).
3. **Plan.** Parent tasks and subtasks, each with a goal, success criteria and a runnable check. A fresh agent reviews the plan for gaps. You see a readiness score.
4. **Go gate.** You say go. The plan and charter freeze. The watchdog and keep awake are set up.
5. **Night run.** The loop below.
6. **Report.** Markdown and HTML, built from git and command results, not from the agent's memory.

## The night loop

![The night loop](docs/diagrams/02-night-loop.svg)

Each unit gets a failing test first, then the smallest change that passes, then a verifier run and a review. When a parent task finishes, two debaters on a different model challenge it before the next parent starts. UI work goes through parallel design lanes with blind judging. A heartbeat checks for stalls, and the watchdog resumes a dead run.

## Ideas that make it different

- **Plan before build.** No plan, no run. The plan is frozen after the go and changes only through a logged replan.
- **Proof, not claims.** Only `lh unit verify` can flip a unit to passed, and it records the command, exit code and output hash.
- **The debate gate.** Two debaters with declared biases and narrow scopes message each other, up to 3 rounds. A debate can add work. It can never turn a failed check into a pass.
- **Parallel design lanes.** Several design agents work in separate folders (never your repo, never a git worktree). A blind judge compares results two at a time, and one integrator hands the winner to the builder.
- **Never block on the human.** Parked questions carry a default, a reversibility flag and what they block. Irreversible choices are parked, not taken.
- **Durable by construction.** Atomic state writes, a charter and plan hash, a stop gate, a guard hook, an outside watchdog, and a next step card so a fresh session can resume.
- **An honest report.** It lists what was not checked.

## Install

Requires Claude Code and Node 20 or newer.

```bash
git clone https://github.com/harshil12345000/longhaul.git
cp -r longhaul/skills/longhaul ~/.claude/skills/longhaul
```

On Windows PowerShell:

```powershell
git clone https://github.com/harshil12345000/longhaul.git
Copy-Item -Recurse longhaul\skills\longhaul $HOME\.claude\skills\longhaul
```

The skills CLI may also work (`npx skills add harshil12345000/longhaul`). It is untested.

Copying the folder does not register the hooks or the watchdog. At the go gate the skill walks you through both, and each needs your yes.

## Use

Open Claude Code in the project and say what you want:

```
longhaul: build the billing settings page end to end, work overnight
```

## What it asks you at the start

Heartbeat interval (default 15 minutes), autonomy level (local commits, push a branch, draft PR, ready PR, merge; never deploy), budget and quiet hours, whether to use agent teams, whether to start a dashboard, which optional tools it may install, debate settings, taste references, and what to do when stuck.

## Models

Three tiers, changeable in the run state:

| Tier | Default | Used for |
|---|---|---|
| Default | Opus | lead, planner, most builders, review panel, designers |
| Easy | Sonnet | scout, verifier, adversarial tester, small low risk units |
| Key | Fable | plan review, final review, taste judge, units the planner marks `key: true`, the stuck rung of the retry ladder |

`lh next` prints the suggested model for each unit. Debaters never use the builder's model: default Sonnet (Opus if the builder was Sonnet), and one on Fable for key parents. Details: [`roles.md`](skills/longhaul/references/roles.md), [`debate.md`](skills/longhaul/references/debate.md).

## Layout

```
skills/longhaul/
  SKILL.md          the router: phases, hard rules, where to read next
  references/       one file per topic (intake, plan, loop, debate, taste, safety, ...)
  scripts/          lh.mjs (the single state writer), hooks, report renderer, watchdog
  templates/        charter, plan, rubric, persona cards, state and guard files
  evals/            trap fixtures and a grader for testing the skill itself
docs/               banner and diagrams
```

Run state is written outside your repo, in `~/.longhaul/<repo>/<session>/` (override with `LONGHAUL_HOME`), so `git reset` and `git clean` cannot destroy it.

## Tests

```bash
node --test "skills/longhaul/scripts/test/*.test.mjs"
```

97 tests pass on Node 22. A dry run of a made up repo through init, plan, freeze, verify, debate, report and the hooks also passed.

## What is not verified

Be honest with yourself about these before you trust a real overnight run:

- No full overnight run with real agents has been done yet. Do a short supervised run first.
- Agent team mode is experimental in Claude Code. The debate falls back to relay mode when teams are off.
- The Windows watchdog was tested against a fake `claude`, not a registered scheduled task. Sleep and lid close behaviour is untested.
- The Claude Code hook and permission settings are written from the docs and not tested in every mode.
- Plugin hooks from other tools can conflict with the stop gate. The skill says which hook points it owns.

## Ideas it borrows

Longhaul is original code and prose, built after studying these projects. No code is copied.

- [gstack](https://github.com/garrytan/gstack): office hours style questioning and sorting decisions into mechanical, taste and needs a human.
- [diagram-design](https://github.com/cathrynlavery/diagram-design): the complexity budget and rules used for the diagrams.
- [impeccable](https://github.com/pbakaus/impeccable) and [taste-skill](https://github.com/Leonxlnx/taste-skill): a rule based detector, critique rounds, and dealing a design direction instead of defaulting to the average.
- [marketingskills](https://github.com/coreyhaines31/marketingskills): the shared product context file for marketing work.
- [open-design](https://github.com/nexu-io/open-design): the idea of a scored design jury and a design system as files.
- [paperclip](https://github.com/paperclipai/paperclip): an optional dashboard, fed by a one way mirror.
- [ponytail](https://github.com/DietrichGebert/ponytail): the "does it need to exist" ladder for code.
- Anthropic's engineering posts on long running agent harnesses: state on disk, one writable pass flag, an evaluator the builder cannot edit.

These tools are optional. Longhaul asks before installing any of them and works without them.

## License

MIT. See [LICENSE](LICENSE).
