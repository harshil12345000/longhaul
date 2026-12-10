# Intake

## Purpose

The intake is the only time Longhaul talks to the user at length. It turns a vague wish into a charter and a design doc that a cold reader (the unattended lead, hours later, maybe after a context reset) can run from. It borrows the mechanics of an office hours interview: read first, one question at a time, push on weak answers, numbered premises, forced alternatives with a hard stop. It then adds what unattended work needs: a computed readiness score and a rule that after the user says go, nothing blocks on a human. Intake writes no product code.

Assumption this encodes: a model that builds for hours without a person drifts or guesses wrong unless the goal, the checks and the fences were pinned down first. If a future model keeps a goal reliably over a long run from a short brief, shrink the question list. Do not remove the readiness score or the premise confirmation until evals show they add nothing.

## Ground rules

1. Ask one question at a time. Number them Q1, Q2 and so on. Never post a wall of questions, except the fixed init batch in Phase 6, which is a list of choices with defaults.
2. Read before asking. Skip any question the repo already answers (smart skip). Say what you found, then ask only what is left.
3. Every answer to a goal question must end as something checkable. "Intent is not an acceptance test": ask for a concrete example input and the exact expected output.
4. The answer "use your defaults" is always allowed. Log each defaulted item in `decisions.tsv` as `taste` or `mechanical`.
5. Take a position on every answer. Say what evidence would change your mind. Do not write "that could work".
6. Budget: about 15 questions in Phases 2 and 3 together (tunable with the charter field `question_budget`). The premise confirmation, the alternatives choice and the init batch do not count. If you need more, the task is too big. Say so and propose splitting it into several runs.
7. Never skip the reality check (Phase 2, Q1).
8. If the user is impatient, say that the questions are the value, ask the two most critical remaining ones, and on a second push move on and record each gap as a parked assumption.

## Phase 1: read the repo and its rules

Before any question, read, in this order, whatever exists: the repo's rules files (AGENTS.md, CLAUDE.md, CONTRIBUTING.md, a rules folder), README files of the areas the task touches, the manifest and lockfile, the test, lint, format and typecheck commands, CI config, the last 30 git log lines, open TODO files, and any taste or design file (DESIGN.md, PRODUCT.md, a taste profile). Also run `git status` to check the tree is clean and note the default branch.

Write a "What I found" note of at most 15 lines in `RUN_DIR/intake-notes.md`:
- repo rules that limit Longhaul (worktrees, merging, deploys, attribution, commit style), each quoted by file name;
- the runnable baseline commands, and whether each one is green today (run them now; a red baseline is a finding, not a surprise for hour three);
- what exists today that partly solves the task;
- facts the user does not need to be asked.

Then pick the strict repo profile or the generic profile (see `profiles/`). Compute the effective autonomy later with the minimum rule in `charter.md`.

## Phase 2: reality check and forcing questions

Start with a mode question (one choice): build a feature, fix a bug, design work, marketing work, research and plan only. The mode decides which references load later.

Then run these in order, one at a time, skipping any the repo already answered. Push each until it is specific.

- Q1 Reality check (never skipped). "What is the strongest evidence this is wanted, and who asked for it?" A name, an issue, a ticket or a quote counts. "It would be nice" does not. If there is no real source, say so plainly and ask whether this is a deliberate experiment. Record the answer as the Why line of the goal.
- Q2 Goal and audience. "In one sentence, what are we making, and who uses it first?" Rewrite the answer in your words and ask for a yes or a fix.
- Q3 Done. "What does done look like? Give one concrete example: an input and the exact output, or a screen and what is on it." Each requirement gets a checkable example. These become `done_when` commands in the plan.
- Q4 What exists today. "How is this done now, and which existing code, helper or page covers part of it?" Compare with what you found in Phase 1 and correct the user if the code disagrees.
- Q5 Narrowest first slice. "If the night ended after two hours, what is the smallest piece that would still be useful?" That slice becomes parent P1.
- Q6 Observation. "What command or screenshot would convince you it works? Have you seen the current failure yourself?" The answer feeds the success criteria checks.
- Q7 Must never happen. "What must never happen, even if it would make the work easier?" Examples: touch a payment path, change a public API, delete data, send a message, add a dependency. These become forbidden actions in the charter.
- Q8 What is about to change. "What in this area is about to change, so we must not lock it in?"

### Forced push

The first answer is the polished one. Push back at least once per run, and once on every requirement that carries risk (money, auth, personal data, deletion, anything that leaves the machine). Use concrete pushes, for example:

- Vague: "make it feel modern". Push: "Name one product whose feel you mean and one thing on it you would copy. What would make you reject the result?"
- Unmeasurable: "it should be fast". Push: "Fast as in what number, on which page, measured how?"
- Scope sprawl: "and also add X, Y, Z". Push: "Which one of these would you cut first? What is NOT in scope tonight?"
- Platform talk: "build it so it can scale to anything". Push: "What is the one case that must work on day one?"

Record the weak spot and the sharpened answer in `intake-notes.md`. If an answer stays vague after two pushes, write it as a parked assumption (see `decisions.md`) with a default.

### Evidence ladder

When the user says something works or matters, rank the proof: a passing command or test, a screenshot or recording, a log, a user run, then prose. Prefer the top. Tell the user which rung their current answer sits on.

## Phase 3: premises

Ask four things in order: Is this the right problem, or would a different framing be simpler? What happens if nothing is done? What existing code already partly solves it? What is the narrowest wedge?

Then write numbered premises, each one sentence, each falsifiable, for example "P-1: The checkout page can be changed without touching the payment provider code." Show them as a list and require an explicit "confirmed" or a correction for each. Revise and re-confirm until every premise is confirmed. Unconfirmed premises block the go.

Optional second opinion: send a structured summary (not the chat) to a different model or a fresh subagent and ask for a steelman, the one premise it thinks is wrong, and a smaller first slice. Synthesize in 3 to 5 bullets. If the second opinion is unavailable, write "unreviewed by a second model". A failed call is never a pass.

## Phase 4: alternatives and a hard stop

Propose two or three approaches. Each gets: a name, a two line summary, effort (S, M, L, XL), risk, what it reuses, one pro, one con. One must be the minimal version. One must be the ideal version. A third may be lateral (a different way to solve the same need).

Recommend one and say why, tied to the stated goal. Then ask a single choice question and stop. Do not write the design doc, the charter or the plan until the user answers. Writing the recommendation in prose and carrying on is the failure this step prevents.

## Phase 5: design doc and fresh review

Write `RUN_DIR/design.md`. It must stand alone for a cold reader. Sections: Goal and why, Who it is for, What exists today, Chosen approach and rejected approaches, Numbered premises (all confirmed), Requirements each with a checkable example, First slice, NOT in scope, Risks, Kill or Success line (one date, one number, one falsifiable test), Creative license (see `charter.md`), Reviewer concerns.

Then start a fresh reviewer subagent with no chat history. Give it only the doc and ask for JSON: `{"scores":{"completeness":1-5,"consistency":1-5,"clarity":1-5,"scope":1-5,"feasibility":1-5},"blocking":[{"finding":"","fix":""}],"concerns":[""]}`. Validate the JSON with a script or by hand. Malformed output counts as a fail, never a pass. At most 3 rounds, and only blocking findings trigger another round. Stop on PASS (no blocking), CONVERGENCE (same findings twice) or MAX_ITERATIONS. Copy leftover concerns into the doc under Reviewer concerns. If no reviewer is available, mark the doc "unreviewed".

## Phase 6: the init questions (mandatory, one batch of choices)

Ask these as a single numbered list with the default shown. The user can answer "defaults". Record every answer in the charter and in `state.json` with `lh.mjs config set <key> <value>` (for example `config set heartbeat_minutes 15`, `config set autonomy draft_pr`, `config set budget.max_usd 40`, `config set models.key fable`; `lh.mjs config show` lists every key). Use `lh.mjs init --claude-session-id <id>` or `lh.mjs session-id <id>` to record the session id the watchdog will resume.

1. Heartbeat interval in minutes. Default 15. The heartbeat is a periodic check by the lead and the outside watchdog uses it to judge a stale session.
2. Autonomy level: `local`, `push_branch`, `draft_pr`, `ready_pr`, `merge`. Default `draft_pr` if the repo allows it, else `local`. Deploy is never granted. The effective level is the minimum of this answer and the repo rules (see `charter.md`).
3. Budget: wall clock minutes, maximum dollars, maximum units, maximum agent messages per hour (default 60). Quiet hours (no outward action, for example pushing, between two clock times). Default none.
4. Morning deadline: the time by which the report must exist. Default: 8 hours after go.
5. Agent teams for debates: yes or no. Teams need the experimental flag `CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS=1` and are unverified for long runs: experimental, not resumable, about 7 times the cost, interactive only, and the permission mode spreads to teammates, so never use bypass mode. Default no, which uses `relay` (two named subagents, the lead passes the messages).
6. Debate settings: on or off, max rounds (default 3), debater model (default `sonnet`, never the same model as the builder of that task; one debater on `fable` for key parents). See `debate.md`. Model tiers: default `opus`, easy tasks `sonnet`, key tasks `fable` (see `roles.md`); the user may change the three aliases.
7. Dashboard mirror: yes or no. Default no. It is one way, the state files stay the source of truth, and it can only tighten limits. If yes, say what the init check will need (a Node version, a localhost port).
8. Third party tool installs: list each optional tool that fits the task (diagram, marketing, design taste, code leanness, dashboard). For each: install now, skip, or ask later. Nothing is installed during the night. Each install is recorded with version and entry file hash in the `toolchain` list of `state.json`. Longhaul works without any of them.
9. Taste references: links, screenshots, products you like and dislike, fonts or colors you pin. Default: sample from the repo's own design files, else a neutral default taste profile.
10. When stuck: pick one: park the unit and move on (default), try one stronger model then park, or stop the run. Never "ask me", because nobody will be there.
11. Models: lead, builder, reviewers, debaters, judges. Default: inherit the session model for the lead, a faster model for builders, a different model family for judges when available.
12. Keep awake and outside watchdog: install now (needs a yes), skip, or later. Tell the user to leave the machine on power with the lid open. Pick the scripts by system: Windows uses `install-watchdog.ps1` and `keepawake.ps1`, a Mac uses `install-watchdog.mjs` (launchd) and `keepawake.mjs` (caffeinate), Linux uses `watchdog.mjs` with cron or a systemd timer and `keepawake.mjs`. Preview first, apply only after the yes.

## Phase 7: readiness score and go

Compute the score from this table. Show the number, the weight of each missing item and the single next action for each. Items marked "n/a" with a one line reason count as full weight. Tune weights through `charter.md` field `readiness_weights` only before the freeze.

| # | Item | Weight | Computed at |
|---|---|---|---|
| 1 | Repo and its rules read, summary written | 5 | intake |
| 2 | One sentence goal, audience, Kill or Success line | 8 | intake |
| 3 | Every requirement has a checkable example | 10 | intake |
| 4 | Premises numbered and all confirmed | 6 | intake |
| 5 | Alternative chosen by the user | 5 | intake |
| 6 | Design doc reviewed by a fresh reviewer, or marked unreviewed | 5 | intake |
| 7 | Every parent and subtask has a runnable done_when (plan-lint passes) | 12 | plan gate |
| 8 | Test, lint and typecheck commands run green on the untouched baseline | 8 | intake |
| 9 | Forbidden actions set, effective autonomy computed by the minimum rule | 7 | intake |
| 10 | Budget, quiet hours and morning deadline set | 5 | intake |
| 11 | Heartbeat set | 2 | intake |
| 12 | Every unknown has a written default with its reversibility | 5 | plan gate |
| 13 | User challenge decisions collected, or listed as parked | 4 | plan gate |
| 14 | Taste profile loaded or sampled (UI and marketing work) | 4 | intake |
| 15 | Toolchain manifest and third party answers recorded | 3 | intake |
| 16 | Stop gate and guard hook dry run works | 5 | init |
| 17 | Watchdog and keep awake installed or declined on record | 3 | init |
| 18 | Debate and teams settings recorded | 2 | intake |
| 19 | Dashboard question answered | 1 | intake |

Total 100. The default go rule: score at least 85 and no missing item of weight 7 or more. Below that, show the list and fix, or ask the user to accept a named gap in writing (the gap is then logged as a parked assumption with a default). The score is a tool for the user, not a promise. Self reported confidence is not an input.

The go is an explicit message from the user in the chat, such as "go". Anything else is not a go. The plan gate (see `plan.md`) must also pass before the go counts.

## After go: no blocking questions

Once the user says go:
- Freeze the charter and plan (see `charter.md`, `plan.md`).
- Never call a question tool. The guard hook blocks it during a running run.
- A question only a human can answer becomes a parked entry with a default, a reversibility flag, the units it blocks and the units it does not. The lead continues with independent units. See `decisions.md`.
- If the user returns and drops a note in `RUN_DIR/inbox/`, the lead reads it each heartbeat. Notes can tighten limits, never loosen them.

## Three decision classes

Every choice during intake and the run is mechanical, taste or user challenge. The full rules, defaults and file mappings are in `decisions.md`. Intake's job is to turn as many user challenge items as possible into answers before go, so the night asks nothing.
