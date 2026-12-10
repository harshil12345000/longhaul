# Longhaul

A Claude Code skill for long runs. You answer a set of hard questions, the agent writes a full plan, and then it works for hours with very little help from you. In the morning you read one report.

![How Longhaul works](docs/diagrams/01-how-longhaul-works.svg)

## What it does

- **Asks first, then stops asking.** A deep intake in the style of an office hours session: forcing questions, numbered premises, alternatives. After you say go, nothing blocks on you. A question only a person can answer is parked with a default and the run moves on.
- **Plans before it builds.** A full plan with parent tasks, detailed subtasks, dependencies, a goal and a runnable check for each. A separate agent attacks the plan before the run starts. The plan is frozen after the go.
- **Proves every step.** Done means a command that exits 0. The agent writes the failing test first and cannot flip its own work to passed. Only the verifier script can.
- **Challenges every parent task.** After each parent task passes its checks, two agents on a different model from the builder debate it. Each has a declared bias and a narrow scope. One is the domain expert, one is the devil's advocate. The lead takes the useful findings, fixes them, re-verifies, then moves on.
- **Designs in parallel.** For UI work, several design lanes work in separate folders, a blind judge compares the results two at a time, and one integrator hands the winner to the builder.
- **Survives the night.** State lives in files outside your repo. A heartbeat hook, a stop gate, a guard hook, an outside watchdog that resumes a dead run, and a keep awake script.
- **Reports honestly.** A markdown report and a self contained HTML report with generated diagrams and charts. It lists what was checked, what was not, what was parked, and what the agent decided for you, with how to undo each.

![The night loop](docs/diagrams/02-night-loop.svg)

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

The skills CLI may also work (`npx skills add harshil12345000/longhaul`). I have not tested it.

## Use

Open Claude Code in the project you want to work on and say what you want, for example:

```
longhaul: build the billing settings page end to end, work overnight
```

The agent reads your repo and its rules, runs the intake, writes the plan, shows you a readiness score, and starts only when you say go. Your repo's own rules (AGENTS.md, CLAUDE.md, linters, contributing guide) always win over Longhaul's defaults. Where they differ, the stricter rule applies.

## What it asks you at the start

Heartbeat interval (default 15 minutes), autonomy level (local commits, push a branch, draft PR, ready PR, merge; never deploy), budget and quiet hours, whether to use agent teams, whether to start a dashboard, which optional tools it may install, debate settings, taste references, and what to do when stuck.

## Debate gate

Two debaters, a different model from the builder (default Sonnet, or Opus if the builder was Sonnet, and one on Fable for key parents), with persona cards from `templates/debaters.md`. They see the evidence first (goal, checks, diff, screenshots), then message each other directly, up to 3 rounds. In agent team mode they talk to each other. Without teams the lead relays each turn. A debate can add work. It can never turn a failed check into a pass. Details: [`debate.md`](skills/longhaul/references/debate.md).

## Models

Three tiers, changeable in the run state:

| Tier | Default | Used for |
|---|---|---|
| Default | Opus | lead, planner, most builders, review panel, designers |
| Easy | Sonnet | scout, verifier, adversarial tester, small low risk units |
| Key | Fable | plan review, final review, taste judge, units the planner marks `key: true`, the stuck rung of the retry ladder |

`lh next` prints the suggested model for each unit. Details: [`roles.md`](skills/longhaul/references/roles.md).

## Layout

```
skills/longhaul/
  SKILL.md          the router: phases, hard rules, where to read next
  references/       one file per topic (intake, plan, loop, debate, taste, safety, ...)
  scripts/          lh.mjs (the single state writer), hooks, report renderer, watchdog
  templates/        charter, plan, rubric, persona cards, state and guard files
  evals/            trap fixtures and a grader for testing the skill itself
docs/diagrams/      the diagrams above
```

Run state is written outside your repo, in `~/.longhaul/<repo>/<session>/` (override with `LONGHAUL_HOME`), so `git reset` and `git clean` cannot destroy it.

## Tests

```bash
node --test "skills/longhaul/scripts/test/*.test.mjs"
```

97 tests pass on Node 22. A dry run of a made up repo through init, plan, freeze, verify, debate, report and the hooks also passed.

## What is not verified

Be honest with yourself about these before you trust a real overnight run:

- No full overnight run with real agents has been done yet.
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
