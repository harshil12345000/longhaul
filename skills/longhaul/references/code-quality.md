# Code quality

## Purpose

This file sets one code style rule, the ladder a builder climbs to write the least code that fully works, the list of things that may never be cut, how shortcuts are marked so they show up in the morning report, and the exact output format of a code reviewer. The goal is small, boring, consistent changes that a maintainer recognizes as belonging to the repo. The ladder and review order are adapted from the public Ponytail skill (third party, MIT licensed), rewritten here in new words. Longhaul does not require that plugin and works without it.

Assumption this encodes: models over build, add helpers nobody asked for, and drift from the repo's style over hours, while reviewers waste findings on formatting. Mechanical gates remove style from review, and a short ladder removes most extra code. Retire a rule when evals show builders no longer need it.

## One code style rule

The repo's own formatter, linter, typecheck, test runner and rules files win. That means its formatter config, lint config, `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, editor config and commit rules. Longhaul adds no style of its own and never changes those files. Where a Longhaul default and a repo rule disagree, keep the stricter one.

- `scripts/style-gate.mjs` detects the repo's commands (from package scripts, config files and rules files) and runs them. It exits 0 when all pass and 1 when one fails. Run `node scripts/style-gate.mjs --help` for what it detects and its options. Detection is a guess, so at init the lead shows the detected commands to the user and records them in `state.json`.
- The gate runs after every unit, before `unit verify`. A unit with a failing style gate is not passed.
- A build that must pass lint and typecheck on the untouched baseline first. A baseline that already fails is recorded and not blamed on the unit.
- If the repo has no formatter or linter, the only style rule is: match the nearest existing file. Do not add a formatter, a linter or a config. Put "add a formatter" on the ideas list.
- Reviewers never spend a finding on formatting. If the gate passes, style is settled.
- Commit messages and comments follow the repo's rules (for example no AI attribution, plain language). The strict repo profile lists common ones (`profiles/strict-repo.md`).

## Builder ladder

Before writing, read the task and the code it touches. List every place the change must reach: callers, tests, fixtures, config, exports, docs lines the change makes wrong. Lazy about the solution, never about finishing the change. Then climb. Stop at the first rung that fully works.

1. Does it need to exist? Maybe the behavior is already there, or the task can be met by deleting something. Say so and stop.
2. Is there an existing helper in this repo that does it? Use it. Match the nearest existing file.
3. Does the standard library or the platform already do it? Use that.
4. Does an already installed dependency do it? Use it. Never add a dependency for a few lines. A new dependency is a scope change and needs the charter's permission.
5. Is it a one liner?
6. Only then write the minimum code that passes the check.

Rules that go with the ladder:

- Bug fix: find every caller first, then fix the root cause once in the shared place, not in each caller.
- When moving code, keep its error handling.
- No speculative validators, flags, options, config keys or abstractions for one use.
- Extra features are out of scope. Write them to the ideas list.
- Non trivial logic (branches, loops, parsers, money, security, a new script) gets at least one small test. Trivial changes get none.
- End every unit report with `Skipped or not checked:` and any risk.

## Never cut

"Less code" never removes these:

- validation at trust boundaries (user input, files, network, environment),
- error handling that prevents data loss or silent failure,
- security: authentication, authorization, escaping, secrets handling (names only, never values),
- accessibility: names, roles, keyboard paths, focus, contrast, reduced motion,
- anything the task, the charter or the repo's rules explicitly require,
- the tests that prove the above.

If the shortest solution would cut one of these, it is not shorter, it is broken.

## Shortcut comments

When a builder takes a deliberate shortcut with a known limit, it marks it on that line:

```
// shortcut: <the limit>, <when to upgrade>
```

Example: `// shortcut: reads whole file into memory, switch to streaming above 50 MB`. Use the language's own comment mark. Rules:

- One line, the why, not a retelling of the code. Other comments follow the repo's rules (a strict repo may ban or restrict them).
- A marked shortcut is a decision, not a finding. Reviewers do not flag it as a defect. They may flag a wrong limit or a missing trigger.
- The scribe collects all `shortcut:` lines into the debt ledger in the report (file, line, limit, upgrade trigger). A shortcut with no limit or no trigger is a finding.
- If the repo bans comments of this kind, put the same two facts in the unit report instead, and the ledger reads them from there.

## Reviewer output format

The reviewer is read only, fresh, and did not write the change. It judges the diff against the checks and the charter. Priority order of what it looks for: bugs, then risk (security, data loss), then scale (races, unbounded memory, N plus 1, quadratic work), then missing tests, then speed, then leanness. Style preferences and vague worries are excluded. Every finding needs a concrete example (an input, a path, a line) or it is dropped. Anything the reviewer cannot point at is dropped. Findings it cannot prove with a run or a precise reading go to a `Dropped` line, not the report.

Also check these Longhaul items: does the change match the repo's existing patterns, did the style gate and the unit checks pass (show the output pointer), does the diff stay inside the unit's allowed paths, and are marked shortcuts valid.

Output, exactly:

```
What this change does: <two sentences>
Verdict: pass | fix | block
Must fix:
1. <path:line> | severity: blocker or major | What this is: <one line> | Problem: <concrete example> | Fix: <concrete change> | If we skip it: <consequence>
Should fix:
2. <same fields>
Nice to have:
3. <same fields>
Lean: <N lines could go, or "none">
Dropped: <candidates you could not prove, one line each, or "none">
Not checked: <what you did not run or read>
```

Rules for the verdict:

- `block` only for a problem you can show. A block stops the parent.
- `fix` for Must fix or Should fix findings. The builder gets a fresh brief with the findings, at most 3 fix tries (`loop.md`).
- `pass` with no findings reads: `Looks good. Ship.` and still has a `Not checked` line. A review with no findings does not mean the code is error free, and the report says so.
- Report what the diff breaks, not everything wrong in the files it touches.
- Overlapping findings from two lenses count more. The lead merges them and keeps the higher severity.
- Do not misreport priority. Do not present a finding with unfinished research.

The lead may run the lenses in parallel (correctness and security, structure and leanness, repo fit). It never counts its own review, passing tests or CI as the independent verdict. If no independent reviewer can run, the review gate stays closed and the unit is parked with `BLOCKED: independent review`.

## Deliberately not here

Debate findings about taste, goal fit and users are in `debate.md`. Test and evidence rules are in `verification.md`. Design and taste rules are in `taste.md`.
