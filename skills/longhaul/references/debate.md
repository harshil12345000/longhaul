# Debate gate

## Purpose

After every parent task passes its own checks and its code review, and before the lead moves on, two debaters with different declared biases challenge the work in front of the lead. They look for problems in judgment, taste and goal fit that commands and code reviewers do not catch. The lead arbitrates. The output is one verdict file, a list of accepted fixes (done in at most one improve cycle) and rejected findings logged with reasons. This file is the whole protocol. An agent that reads only this file and `templates/debaters.md` can run it.

Assumption this encodes: one builder and one reviewer share blind spots, and a critic with no assigned angle gives generic praise. Two critics with opposed, openly stated biases and an evidence rule surface what both missed, at a cost. Retire or shrink the gate when evals show it finds nothing the reviewers did not.

Reviewers check code against checks (`verification.md`, `code-quality.md`). Debaters challenge whether the right thing was built, for whom, and whether the result serves the goal. A debate can add work. It can never turn a failed check into a pass.

## 1. When it runs

Run one debate per parent task, in this order: all children passed, the parent `done_when` exits 0, the review panel returned a verdict with no open blocker, then the debate, then `lh.mjs parent-close <id>`. `parent-close` refuses if the unit has `debate: true` and no verdict with `status: closed`.

Skip rules (the only ones):

- The parent has `debate: false` in the frozen plan. The plan may set it only for a parent that is risk low, has none of the tags design, marketing or security, and is in the charter's fast lane. The lead cannot flip it later without `lh.mjs replan`.
- The budget wrap up started before the debate. Do not write a verdict. Leave the parent open and say in the report: checks passed, debate not run.
- Mode `off` applies only to parents with `debate: false`. For such a parent run `lh.mjs debate skip <id> --reason "<why>"`. It writes a minimal verdict (`mode: off`, `status: closed`, `skip_reason`) so the file always exists. `lh.mjs` refuses `debate skip` for a parent with `debate: true`, and `parent-close` refuses a `mode: off` verdict for such a parent. For a parent with `debate: false`, `parent-close` accepts either no verdict or a closed one.

## 2. Pick two personas

1. Read the parent's `tags` and `risk` in `units.json`.
2. Open `templates/debaters.md`, section "Pairing guidance". Take the row for the main tag. Debater A is the domain expert critic. Debater B is the devil's advocate from a different angle (user, maintainer, security, performance or business). With several tags, use the highest risk tag for A and pick B from a different angle than A.
3. If risk is high and tags include security, one seat must be `security-reviewer`.
4. No card fits: copy the blank card, fill every field and save it as `RUN_DIR/debates/<id>-persona-<A|B>.md`.
5. Copy each chosen card into its brief file. Never show one debater the other's card.
6. Write the two card names and any swap reason into the verdict front matter.

## 3. Model rule

Debaters must not use the model of the builder of that parent. This is a hard rule.

1. List the builder aliases used on this parent's children (read the journal rows `unit start`, or the brief files). Example: `[sonnet]`.
2. Take the candidate list `[sonnet, opus, fable, haiku]` in that order, but start from `state.models.debaters` (default `sonnet`). Remove every alias in step 1. If the user has a per role model config, it overrides the order, and the same removal still applies.
3. Key parents (`risk: high` or `key: true`): Debater B takes the key tier alias (`state.models.key`, default `fable`), unless it was the builder's model, then `opus`. `lh debate open` does this by itself when you pass no debater flags. Otherwise `fable` is not a debater model. `haiku` only if nothing else remains, and the verdict says the debaters are weak.
4. Assign Debater A the first remaining alias and Debater B the second remaining alias. Prefer two different families when more than one family is reachable. With only Claude aliases, prefer two different aliases, otherwise use the same alias with different cards and write "same model, different persona" in the verdict.
5. Effort `high` for both.
6. Record it in three places. `lh.mjs debate open <id> --builder-model <alias> --debater-a <alias> --debater-b <alias>` writes the pair into `state.json` under `debate.models_used.<id>`, writes a journal row `debate-models`, and `debate close` copies the pair into the verdict front matter (`models`). (`models.debaters` in `state.json` stays the single default alias.) Without the debater flags, `open` takes the default alias and swaps it for `opus` when it equals the builder. If nothing remains after removal (the user only has one alias), `open` refuses unless you add `--allow-same-model`. Then run with the builder's alias and different cards, the verdict gets `independence: weak`, and you park a low priority `user_challenge` question about adding a second model.

## 4. Evidence packet

The lead writes `RUN_DIR/debates/<id>-packet.md` from commands and files, not from the builder's memory. Contents:

- Goal and success criteria of the parent, with each check.
- Diff stat and file list (`git diff --stat <base>..HEAD` and `git diff --name-only`).
- Check outputs: pointers to `evidence/*.txt`, with exit codes.
- Review panel findings and how each was resolved.
- Screenshots (UI): paths with viewport and theme, plus the rubric path and the taste profile pointer.
- The charter's out of scope and creative license lines.
- The `decisions.tsv` rows for this parent.

The packet must not contain the builder's self assessment. The lead writes that to `debates/<id>-builder-notes.md` and withholds it until round 2. Number each builder claim `BN1`, `BN2`.

## 5. Rounds and message format

A round is one message from each debater. At most `state.debate.max_rounds` rounds (default 3). Counted message cap: `4 x max_rounds` (default 12), covering debater messages and lead messages. `lh.mjs debate record` counts each debater message itself. Count the lead's own messages (kickoff, relays, close) with `lh.mjs msg-count --n <k>`. A round has a wall clock limit of 20 minutes (default). On timeout, probe the agent by side effects once, then continue with what exists and note `missing` in the verdict.

- Round 1, independent. Neither debater sees the other's output or the builder notes. Each lists findings, or "none found" with what was checked.
- Round 2, cross examination. Each receives the peer's round 1 and the builder notes. Each answers every peer finding and every builder claim with a verdict and its own evidence. New findings are allowed only if found while checking.
- Round 3, only if a blocker or major finding is still disputed or unverified. Each states a final position on the open ids only and names the one fact that would settle each. New findings only for blockers. If after round 2 nothing at blocker or major level is open, close without round 3.

Message format (exact). Every message is plain text, at most 6 findings and about 40 lines. IDs are `FA1`, `FA2` for debater A and `FB1`, `FB2` for B.

```
DEBATE <parent-id> ROUND <n> FROM <A|B> CARD <card-name> MODEL <alias>
CHECKED: <what you actually opened or ran: paths, commands with exit codes, screenshots seen>
FINDINGS:
FA1 | severity: blocker|major|minor | evidence: <pointer> | claim: <one sentence> | fix: <concrete change> | test: <how to check the fix> | <card extra field>
NONE FOUND: <only if FINDINGS is empty; list what was checked and what would have shown a problem>
PEER (rounds 2 and 3):
RE FB1 | verdict: confirmed|disputed|unverified | evidence: <your own pointer or command and result> | note: <one line>
BUILDER (round 2):
RE BN1 | verdict: confirmed|disputed|unverified | evidence: <pointer> | note: <one line>
WITHDRAWN: <ids you drop, and the new fact that made you drop them>
OPEN: <ids you still hold, and the one fact that would settle each>
OUT OF SCOPE NOTE: <optional, one line, for the lead>
END
```

Severity and evidence pointer forms are defined in `templates/debaters.md`, section "Shared rules". Copy those rules and this format into each brief file, so a debater needs nothing else.

## 6. Mode relay (default, works without any flag)

Two subagents, no direct line between them. The lead carries each turn, verbatim.

1. `lh.mjs debate open <id>`. Write the packet, the builder notes, `<id>-brief-A.md` and `<id>-brief-B.md`. Each brief is a file pointer brief: card text, format block, packet path, rules, "Round 1 task", the model, and "you are read only".
2. Spawn both in one message with the Agent tool, `run_in_background: true`, the `model` chosen in section 3, and `effort` high. Do not rely on the `name` parameter. Record each agent ID from the result in a journal row and in `debates/<id>-agents.txt`. (If the experimental teams flag is on, a named subagent may launch as a teammate, so keep the flag off in relay mode and address agents by ID.)
3. Each returns its round 1 message as its final output. Wait for both.
4. Save each message verbatim to `debates/<id>-raw-round1-A.md` and `debates/<id>-raw-round1-B.md`. The lead may not trim, soften or summarize. Then run `lh.mjs debate record <id> --round 1 --from a --file debates/<id>-raw-round1-A.md` and the same with `--from b`. `record` appends each message under a header to `debates/<id>-round1.md`, counts it, and for round 1 refuses a message that has neither a finding (severity, evidence, fix) nor "none found" with "checked:". A refused message gets one redo request.
5. Round 2. Send each debater, by `SendMessage` to its agent ID, a message that pastes the peer's round 1 verbatim, gives the path of the builder notes, and says "Reply with a round 2 message in the same format." Both run in the background. This is the relay: the debaters talk to each other through the lead's verbatim carry. Count two messages.
6. Save the raw messages and run `debate record --round 2` for each as above (`record` refuses a round that is not next, a repeat, or a round past `max_rounds`). Decide whether round 3 is needed. If so repeat step 5 with the round 2 texts.
7. A resumed subagent keeps its history. If a resume fails, spawn a fresh agent with the card, packet, all earlier round files and the round task. Note `resumed fresh` in the verdict.
8. Stop sending. Go to section 9.

## 7. Mode teams (opt in, experimental)

Use only if `state.debate.mode` is `teams`, the user enabled `CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS=1` at init, the session is interactive (teams do not spawn in `-p` runs), and the permission mode is not bypass (teammates inherit the lead's mode). Docs facts, not verified by us: experimental, teammates not restored on resume, one team per session, cost far above a normal session. If any precondition fails, or spawning errors, fall back to relay and journal why.

1. `lh.mjs debate open <id>`. Write the packet, builder notes and two briefs as in relay.
2. Ask the session to create an agent team with two teammates. Name them `debate-<id>-a` and `debate-<id>-b`. The spawn prompt for each is one line plus pointers: "Read `<RUN_DIR>/debates/<id>-brief-<A|B>.md` first. You are read only. Your only peer is `debate-<id>-<other>`. Send exactly one message per round to your peer by the team message tool, and write the same text to `<RUN_DIR>/debates/<id>-round<n>-<A|B>.md`. Do not write any other file. Do not answer acknowledgements." State the model in the spawn prompt, which is how the model is chosen (docs: spawn prompt first, fixed at spawn).
3. Kickoff message from the lead to each teammate: "Start round 1." Counted: 2.
4. Teammates send round 1 to each other directly and write their round files. The lead does not rely on seeing mailbox contents (unverified whether it can). The round files are the transcript.
5. When both round 1 files exist, the lead sends "Round 2. Builder notes are at `<path>`. Read your peer's message, answer in format." Counted: 2. Same for round 3 if needed.
6. Cap enforcement. The lead counts files and messages. At the cap, or after the last round, the lead sends "Close. Send nothing more." (counted: 2), asks each teammate to shut down, confirms they stopped, then cleans up the team. A teammate that keeps messaging after close is stopped by the user interface stop key, or the lead records the loop and ends the debate. Hooks `TeammateIdle` and `TaskCompleted` can enforce this in a later version (unverified).
7. For each teammate round file `debates/<id>-round<n>-<A|B>.md`, run `lh.mjs debate record <id> --round <n> --from <a|b> --file <that file>`. `record` builds `debates/<id>-round<n>.md` verbatim.
8. If the session dies mid debate, teammates are gone. Rerun the debate from the last saved round using relay or a new team, with the saved round files as input. Go to section 9.

Teams caveat for the whole run: while the flag is on, any subagent Claude names may launch as a teammate, so do not name other subagents.

## 8. Anti sycophancy rules

1. Round 1 is independent. A debater lists objections or writes "none found" with what it checked. An empty `CHECKED:` line makes the message invalid and the lead asks once for a redo.
2. Each debater must check each of the peer's claims against evidence in round 2. A `confirmed` with no pointer of its own is recorded as `unverified`.
3. Agreement without evidence is not accepted. Withdrawing a finding needs the new fact that changed the position. "My peer said so" is not a fact.
4. Every finding has severity, evidence pointer, a concrete fix and a test. Findings missing any of them are struck by the lead, not argued.
5. Banned moves (style nitpicks, "improve the overall feel", findings outside the card's scope, praise filler) are struck.
6. The lead never tells a debater that the peer agrees, never says who built what, and never reveals the arbiter's leaning.
7. Two debaters finding the same defect with separate evidence counts as strong. Two debaters agreeing with the same evidence copied from each other counts once.
8. A rejected blocker or major finding needs a reason a person can check (a counter command and its exit code, or a charter line). "I disagree" is not a reason.

## 9. Verdict file

Write the verdict body (the sections below the front matter) to a file outside the run folder or to `debates/<id>-verdict-body.md`, then run `lh.mjs debate close <id> --file <body file> --cards <a>,<b> --cost-note "<messages, minutes, dollars>" --improve-cycle "<n> of <max>"`. `close` refuses until both debaters spoke in round 1, writes the front matter itself (the fields shown below, so a body with its own front matter loses it), and writes `RUN_DIR/debates/<id>-verdict.md`. Optional flags: `--truncated`, `--independence weak`, `--checks-unchanged false`.

```
---
status: closed            # lh.mjs writes the front matter on close, so it is always closed
parent: P2
mode: relay               # teams, relay or off (from state.debate.mode)
opened: 2026-12-10T21:04:00Z
closed: 2026-12-10T21:52:00Z
rounds_used: 2
messages_used: 6
message_cap: 12
truncated: false          # true if a cap ended it early
independence: normal      # weak if debaters were not independent of the builder
models: {builder: sonnet, debater_a: opus, debater_b: opus}
cards: [senior-product-designer, skeptical-end-user]
improve_cycle: 1 of 1
checks_unchanged: true    # lead attests no check command or frozen test changed
cost_note: <message count, wall minutes, dollars if the session reports them>
can_override_checks: false
---
## Summary
<three lines: what was challenged, what was accepted, what was rejected>
## Findings
| id | from | severity | claim | evidence | lead decision | reason | result |
## Improvement subtasks
## Disagreements left open
## Not checked
## Transcripts
debates/P2-round1.md, debates/P2-round2.md
```

Lead decision is `accepted`, `rejected` or `deferred`. `result` names a subtask id or a `decisions.tsv` row.

## 10. Arbitration, decisions and the improve cycle

The lead is the arbiter. For each finding (merge duplicates, keep both ids):

1. Reproduce it. Open the pointer or run the command. Not reproduced and not a taste call: `rejected`, reason "not reproduced" with what you ran.
2. Decide:
   - blocker: `accepted` unless a counter check disproves it or a charter line puts it out of scope. If you cannot tell, treat it as accepted and fix it.
   - major: `accepted` if in scope and fixable inside the parent's allowed paths, else `deferred` to the ideas list with a reason.
   - minor: `deferred` unless one small subtask fixes it.
   - Anything that would change the goal, scope, budget or autonomy: `deferred`, and park a `user_challenge` question. Never change those yourself.
   - Taste call with no rubric line: follow the taste profile if it speaks, else take the safer reversible option and log it as `taste`.
3. Write a `decisions.tsv` row for every rejected finding, every deferred finding and every taste call. Columns: `ts, class, decision, default_taken, reversible, evidence, status`. Class `mechanical`, `taste` or `user_challenge`. Status `accepted`, `rejected` or `deferred` for debate rows (`lh.mjs decision add --status` takes exactly these). Evidence points to `debates/<id>-verdict.md#<finding id>`. Example: `2026-12-10T21:50:00Z<TAB>taste<TAB>Reject FA2 (heading size)<TAB>keep current scale<TAB>true<TAB>debates/P2-verdict.md#FA2<TAB>rejected`.
4. For a rejected blocker or major, the lead may ask one fresh judge (`state.models.judges`) for an advisory second opinion. The judge sees the finding and the counter evidence, not the debate.
5. Accepted findings become improvement subtasks `<parent>.i1`, `<parent>.i2`, kind `sub`, with a goal that quotes the finding, steps, a runnable `done_when` that fails before the fix and passes after, and owner `builder` (test writer first for a defect). Add each one with `lh.mjs unit add-fix <parent> --title ... --goal ... --done-when ... --reason "debate <id> <finding id>"`. It numbers the subtask `<parent>.iN`, writes it into `plan.md` and `units.json`, logs the reason and re-hashes the plan, and it refuses a parent that already passed. Run each through the normal unit loop with a red test first.
6. One improve cycle is one batch of fix subtasks plus the re-verify, capped by `state.debate.max_improve_cycles` (default 1; the lead counts cycles and records `--improve-cycle` on close, `lh.mjs` does not enforce it). Re-verify with the same checks: run `lh.mjs unit verify` on every child again and the parent `done_when`. Run the review panel on the fix diff if a blocker or major was fixed. No new debate. Set `checks_unchanged` only if no check command and no frozen test file changed.
7. An accepted blocker still unfixed after the cap goes to `parked.json` (blocks the dependents that rely on the affected behavior) and to the top of the report. The parent keeps its pass because its checks pass. The finding says the checks may be too weak, so also list a proposed new check for a later `replan`.
8. Update the verdict, close the debate, run `lh.mjs parent-close <id>`, then go to the next parent.

## 11. What a debate can never do

- Flip a failed check to pass, override or edit a check command, a rubric, a frozen test, the charter or the plan.
- Raise autonomy, budget or scope, or approve a push, merge, deploy or outward message.
- Ask the user a question (the lead parks one instead).
- Run beyond the round, message or improve cycle caps.
- Write to the repo (debaters are read only), or call a tool that waits for a person.

## 12. Cost notes

Relay: two debater runs in round 1, then two resumes per extra round. Each resume resends history at cached rates. Teams: each teammate is a full session, docs say about 7 times a normal session for teammates in plan mode, so expect the same order of magnitude or worse. No measured Longhaul numbers exist yet. Log message count and wall minutes in every verdict, and dollars if the session reports them, so the first evals can measure it. Use the fast lane for small low risk parents, and never run a debate on a child unit.

## 13. Unverified

- Whether a named subagent is addressable without the teams flag (use IDs).
- Whether the lead can read teammate to teammate messages (use round files).
- Teams cost, cap behavior and clean shutdown on native Windows.
- Whether two Claude aliases give useful independence. The evals must test it.

## 14. Worked example: UI parent

Parent `P2` "Pricing page", tags design and marketing, risk med, `debate: true`. Children P2.1 to P2.3 passed, `done_when` exit 0, review panel pass. Builders used `sonnet`. Mode relay.

1. Cards by the pairing table: A `senior-product-designer`, B `skeptical-end-user`. Models: builder is sonnet, so remove it, leaving opus first. Both get `opus`, "same model, different persona". Recorded in `state.json` models.debaters, the verdict and journal row `debate-models`.
2. Packet lists the goal ("a visitor can pick a plan and start a trial on a phone"), diff stat, `evidence/P2.2-1.txt` (exit 0), screenshots at 390 and 1440 in light and dark, rubric, token set. Builder notes held back: `BN1 "toggle verified at 1440"`, `BN2 "CTA links verified"`.
3. Round 1, A: `CHECKED: shots 390 light, 1440 dark; src/pricing/Plans.tsx` then `FA1 | major | shot evidence/P2-390-light.png @390 | two filled primary buttons compete above the fold | fix: make Pro filled, Team outline | test: rubric:generic#one-focal-point`, `FA2 | minor | shot ... @1440 | heading one step too small | ...`. B: `CHECKED: clicked monthly to yearly to Start trial at 390; Plans.tsx:48` then `FB1 | blocker | src/pricing/Plans.tsx:48 | after switching to yearly, Start trial still links with plan=monthly | fix: build href from selected billing | test: node evidence/click-yearly.mjs exit 0`.
4. Lead saves round 1 verbatim and relays. Round 2, A: `RE FB1 | confirmed | evidence: ran the same click path, href shows plan=monthly | ...`, `RE BN1 | disputed | evidence: toggle at 390 pushes the price row under the CTA`, `OPEN: FA1`. B: `RE FA1 | confirmed | evidence: counted two filled buttons in the 390 shot`, `RE FA2 | disputed | evidence: no rubric line or token sets heading size; taste only`, `RE BN2 | disputed | evidence: Plans.tsx:48`, `WITHDRAWN: none`. No blocker or major is open, so no round 3. Messages used: 4 of 12.
5. Arbitration. FB1 blocker, reproduced: accepted. FA1 major, reproduced and has a rubric line: accepted. FA2 taste with no rubric line: rejected, decisions row (shown in section 10). Verdict decisions recorded.
6. Subtasks `P2.i1` (red test: click yearly, read href, exit 1 now) and `P2.i2` (rubric check: one filled primary per viewport). Added by `replan`. Built, verified, parent `done_when` re-run: exit 0. `checks_unchanged: true`. Improve cycle 1 of 1. Close, `parent-close P2`, next parent.

## 15. Worked example: backend parent

Parent `P4` "Export API with rate limit", tags backend and security, risk high, `debate: true`. Builders used `opus`. Mode relay.

1. Cards: A `security-reviewer`, B `test-reliability-engineer`. Risk is high, so this is a key parent: A gets `sonnet` (not the builder's model), B gets `fable`. Journal row written.
2. Packet: goal, `git diff --stat`, test output exit 0, review panel pass, charter line "no new dev dependencies". Builder notes held: `BN1 "limit window reset tested"`.
3. Round 1, A: `FA1 | major | src/export/limit.ts:22 | limiter keyed on the X-Client-Id header, so a caller who rotates it avoids the limit | fix: key by the authenticated principal | test: send 100 requests with 100 header values, expect 429 | ATTACK INPUT: rotating X-Client-Id`. B: `CHECKED: changed >= to > at limit.ts:30 and ran npm test, exit 0` then `FB1 | major | src/export/limit.test.ts | the fake clock never advances, window reset is untested; the changed operator survives | fix: advance the clock and assert reset | test: mutated run must exit 1 | SURVIVING CASE: > instead of >=`, `FB2 | minor | add property tests | ...`, `OUT OF SCOPE NOTE: export loads all rows in memory`.
4. Round 2: B confirms FA1 by running the 100 value test (own command). A confirms FB1 with a different mutation, `RE BN1 | disputed | evidence: BN1 claims reset tested but the clock is fixed at limit.test.ts:12`. No blocker open, close after round 2. Messages used: 4 of 12.
5. Arbitration. FA1 accepted (reproduced). FB1 accepted. FB2 rejected: the charter bans new dev dependencies, reason checkable, `decisions.tsv` row class `mechanical`. The memory note goes to the ideas list (`deferred`). Optional second opinion not needed.
6. Subtasks `P4.i1` (test writer adds a failing test for header rotation, expect exit 1 first, then builder fixes) and `P4.i2` (test advances the clock and kills the mutant). Existing frozen test files keep their hashes. New test files get their own hashes. Re-verify all children and the parent `done_when`: exit 0. Close and move on.
