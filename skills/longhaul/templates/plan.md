# Plan: <title>

Plan lint expects exactly these headings, in this order: Goal, Success criteria, Research pack, Dependency workflow, Parents, Out of scope, Replan log. Under Parents, each parent is `### <id>: <title>` and each subtask is `##### <id>: <title>` under a `#### Subtasks` heading. Field lines start with the exact label shown (Goal:, Risk:, Done when:, and so on). The lint compares the headings with `units.json` (every unit id needs its heading) and does not compare the field lines, so keep both in step: `units.json` is what runs. Delete these instructions and every angle bracket placeholder before plan-lint. See `references/plan.md`.

## Goal
<One sentence.>
Kill or Success: <one date, one number, one falsifiable test>

## Success criteria
- <text> | check: <command, or rubric:name>

## Research pack
- Rules: <repo rules that bind the run, quoted by file name>
- Baseline: <command> is green | red
- Touches: <path>: <one line>
- Taste inputs: <profile, design file, references, or none>
- Context: <competitor or similar product notes, context only, or none>
- Facts: <fact> (verified | assumed)

## Dependency workflow
```mermaid
flowchart LR
  P1_1[P1.1 title] --> P1_2[P1.2 title]
```

## Parents

### P1: <title>
Goal: <one sentence>
Risk: low | med | high
Tags: <design, marketing, backend, research>
Debate: true | false
Depends on: none | <P0>
Success criteria:
- <text> | check: <command or rubric:name>
Done when: <command run after all children pass, exit 0 means pass>

#### Subtasks

##### P1.1: <title>
Goal: <one sentence>
Owner: builder | test-writer | designer | researcher | scribe
Estimate: S | M | L
Depends on: none | <id>
Steps:
1. <imperative step>
2. <imperative step>
3. <imperative step>
Success criteria:
- <text> | check: <command or rubric:name>
Done when: <shell command, exit 0 means pass, runs without a person>
Expected red before work: yes | no (<why>)   (read by the plan reviewer, not by the lint)

##### P1.2: <title>
Goal: <one sentence>
Owner: builder
Estimate: S
Depends on: P1.1
Steps:
1. <imperative step>
Success criteria:
- <text> | check: <command>
Done when: <command>
Expected red before work: yes

## Out of scope
- <item>

## Replan log
(empty. Only `lh.mjs replan` and `lh.mjs unit add-fix` append here, with date and reason.)
