# Decisions

## Purpose

Over a long run the agent makes hundreds of small choices and meets a few that only a person should make. This file sorts every choice into one of three classes, says where each is recorded, what the default is, and what the morning report shows. The rule is simple: decide what is safe to decide, say what you chose and how to undo it, and never decide what cannot be undone. Nothing here blocks the run.

Assumption this encodes: an agent left alone will either stop at every doubt (and waste the night) or quietly decide big things (and surprise the user). A written class system and a parked list fix both. If a future model reliably separates reversible from irreversible choices by itself, the table can shrink, but the park file and the morning list stay.

## The three classes

| Class | Meaning | During the run | In the morning |
|---|---|---|---|
| `mechanical` | One answer follows from the code, tests, repo rules or the charter | Decide silently. One row in `decisions.tsv`. | In the log only |
| `taste` | Reasonable people differ, and the choice is reversible | Take the default or the taste profile value. One row with the undo step. Keep working. | Listed under "Decisions made for you", each with how to undo it |
| `user_challenge` | Changes scope, touches money, auth, personal data, deletion, anything outward, or anything irreversible, or contradicts a confirmed premise | Never decide. Park it. Skip only the units it blocks. | Top of the report under "Decisions only you can make" |

Examples. Mechanical: use the repo's formatter settings, name a test file after the module, pick the existing error helper. Taste: which of two spacing scales, the wording of an empty state, whether a helper lives in a new file or the existing one. User challenge: add a dependency, change a public API, delete data, change a price or legal text, pick a payment flow, contradict a premise, widen scope, send a message to a person.

When unsure between two classes, take the higher one (mechanical to taste, taste to user challenge). When a taste choice is hard to reverse, it is a user challenge.

## decisions.tsv

Append only. One tab separated row per decision, written through `lh.mjs decision add`. Columns: `ts`, `class`, `decision`, `default_taken`, `reversible`, `evidence`, `status`.

- `ts`: ISO time.
- `decision`: one plain sentence of what was chosen.
- `default_taken`: the default or the profile value used, or `none` for a choice made on evidence.
- `reversible`: `true` with the undo step in `evidence` (for example `undo: git revert <commit>`), or `false`. `lh.mjs decision add --reversible true|false` writes it. A row with `reversible=false` and class other than `user_challenge` is a bug: the lead reclassifies it and parks it (`decision add` prints a warning).
- `evidence`: a pointer, such as `evidence/P1.2-1.txt`, a file path, or a rule file name.
- `status`: one of these eight, and `lh.mjs decision add --status` refuses anything else. Default `taken`.
  - `taken`: the lead made the choice and moved on. `confirmed`: the user confirmed it. `overridden`: the user changed it.
  - `accepted`, `rejected`, `deferred`: the lead's ruling on a debate or review finding (`rejected` and `deferred` always carry the reason in `decision` or `evidence`). These three are the same words the verdict file uses (`debate.md`).
  - `open`, `closed`: a decision that is still pending, and one that was settled later. `lh.mjs replan` and `unit add-fix` write `closed` and `accepted` rows for their own scope changes.

Rejected debate findings, accepted or rejected review findings, and every waiver of a deterministic gate go here too.

## parked.json

A JSON array of human only questions, written through `lh.mjs park add`. Each entry:

```
{ "id":"Q1", "ts":"", "class":"user_challenge", "question":"", "default_taken":"",
  "reversible":true, "blocks":["P3"], "not_blocked":["P1","P2"],
  "if_nobody_answers":"", "suggested_answer":"", "status":"open" }
```

How to write one:
- `question`: one sentence, answerable with yes, no or a pick. Plain words. No file paths in the question itself.
- `default_taken`: what the run does until someone answers. If the choice is irreversible there is no default: the blocked units wait and `default_taken` says "none, units skipped".
- `blocks` and `not_blocked`: unit ids. Be exact. The point is that the run keeps going on everything in `not_blocked`.
- `if_nobody_answers`: what the final state will be (for example "P3 stays pending, P1 and P2 are delivered").
- `suggested_answer`: your recommendation and one reason.

`lh.mjs park answer <id>` marks it answered and unblocks the units. The lead re-reads `parked.json` and `inbox/` at each heartbeat.

When a unit hits its attempt cap, or a check can only be made to pass by weakening it, the unit is parked as a `user_challenge` with the evidence. The lead then moves to the next ready unit whose dependencies are met.

## Irreversible choices: park, never decide

Irreversible means a person cannot undo it with one revert or one file change on the local branch. Examples: anything sent, published or deployed, deleting data that is not in version control, rotating a key, changing a contract, spending money, a database migration against a shared database, a public API removal.

Rules:
1. Never take the action. Write the park entry with `reversible:false` and no default.
2. Prepare everything up to the action: the draft, the migration file, the command, the diff. Put the exact command in the entry's `suggested_answer` as text. The user runs it.
3. Skip only the dependent units. Do not stop the run unless nothing independent remains.
4. If a forbidden action from the charter is the only way forward, that is a hard dead end: mark the unit `blocked`, write `NEEDS_HUMAN.md` if nothing independent is left, and stop at the next safe point.

## Defaults and reversibility

A default is allowed only if it is reversible and inside the creative license. Where a taste profile exists, its values are the default. Otherwise use the repo's existing pattern, then the simplest option that works, then the one that changes the fewest files. Write the default and the undo step at the time of the choice, not later. Intake should write a default for every unknown it can foresee (readiness item 12) so the night rarely has to invent one.

## Batching into one morning list

The report has one section, "Decisions only you can make", built from `parked.json` entries with status `open`, ordered by how many units each blocks. Each item shows: the question, what was done in the meantime, what is blocked, what happens if nobody answers, the suggested answer and the exact command or reply that applies it. The scribe writes it in plain words, at most 80 words per item above any details. There is one list, one place, one pass. No drip of questions during the night, and no outward message to ask them. The `taste` decisions follow in a second list, with undo steps. Mechanical decisions are only in the log.

## Classifying during intake

Intake moves as many user challenge items as possible into answers before go. Ask for them in the init batch and in the forcing questions. Whatever stays open is written to `parked.json` before the freeze with a default or a skip rule. A user answer of "use your defaults" turns taste items into logged decisions. It never turns an irreversible item into a decision.
