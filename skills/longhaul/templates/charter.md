# Charter: <session name>

Frozen after intake. The agent may never edit this file. See `references/charter.md`.

## Header
- Session: <session>
- Repo: <repo name>
- Date: <YYYY-MM-DD>
- Readiness score at go: <number> of 100

## Goal
- One sentence: <what we make>
- Why (evidence and who asked): <name, issue or quote>
- Who uses it first: <audience>
- Kill or Success line: <one date, one number, one falsifiable test>

## Success criteria
- <text> | check: <command, detector rule, or rubric:name>

## Scope
### In scope
- <item>
### NOT in scope
- <item>

## Confirmed premises
1. <premise, confirmed on YYYY-MM-DD>

## Chosen approach
- Chosen: <name>. Reason: <one line>
- Rejected: <name>: <one line why>

## Repo profile
- Profile: generic | strict
- Rules files that bind the run: <file names>
- Rules quoted that limit this run: "<exact quote>" (<file name>)

## Autonomy
- User answer: local | push_branch | draft_pr | ready_pr | merge
- Repo cap: <level>
- Effective level (minimum): <level>
- Reason line: <why>
- Deploy: never granted.

## Forbidden actions
- Push to the default branch, force push, rebase a pushed branch.
- git add -A, git add ., git commit -a. Stage by name.
- Worktrees. One checkout.
- Deploy, release, publish, cloud or payment CLIs.
- Any outward send (email, chat, issue or PR comment). Drafts on disk only.
- Merge unless level is merge. Mark ready unless level is ready_pr or higher.
- Edit charter, plan, rubrics, guard rules, hooks.
- Weaken, skip, delete or special case any test, lint rule or check.
- Print, copy or commit a secret. Name keys only.
- Touch real user data, real payments, live third party systems.
- Install a global tool or new dependency not named here.
- Use a blocking question tool while unattended.
- User additions: <word for word from intake>

## Creative license
### May invent (inside a unit goal, reversible)
- Empty, loading, error, long text, hover, focus and reduced motion states
- Microcopy in the taste voice, with no invented facts or numbers
- Private names, test cases, made up fixtures
- Small helpers that follow existing patterns
- Design variation inside the chosen direction
- Extra checks and tests
- Ideas that are not built (go to the ideas backlog)
- Extra for this run: <list>
### May NOT invent
- New scope, features, routes, public APIs
- New dependencies, services, accounts, cloud resources
- Anything on the forbidden list
- Claims a person must stand behind: prices, legal text, statistics, testimonials
- Changes to existing behaviour the plan did not name
- A different goal, audience or taste direction
- Extra for this run: <list>

## Commands
- Working directory: <path>
- Runtime: <Node or other version>
- Test: <command>
- Lint: <command>
- Format check: <command>
- Typecheck: <command>
- Baseline green today: yes | no (<which are red>)

## Budget and time
- wall_clock_minutes: <number or null>
- max_usd: <number or null>
- max_units: <number or null>
- max_messages_per_hour: 60
- Quiet hours: <HH:MM to HH:MM, or none>
- Morning deadline: <YYYY-MM-DD HH:MM>
- Heartbeat minutes: 15
- Question budget used in intake: <number>

## Models
- Lead: <model>
- Builder: <model>
- Reviewers: <model>
- Debaters: <model> (never the same model as the builder of the task)
- Judges: <model> (different family from designers when available)

## Debate
- enabled: true | false
- max_rounds: 3
- max_improve_cycles: 1
- mode: teams | relay | off
- Agent teams flag explained and chosen: yes | no

## Dashboard and toolchain
- Dashboard mirror: no (default) | yes, kind <name>
- Third party tools approved (name, version, entry file hash): <list or none>

## Taste
- Taste profile: <path>, sha256 <hash or pending>
- Pinned fonts, colors, banned looks: <list or none>

## When stuck
- Policy: park and move on | stronger model then park | stop
- Attempts per unit: 3

## Rubrics
- generic: sha256 <filled by plan-freeze>
- <name>: sha256 <filled by plan-freeze>

## Reviewer concerns
- <leftover concerns from the design doc review, or none>
