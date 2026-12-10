# Parallel design lanes

## Purpose

This file is the protocol for running several design agents at once without them overwriting each other, then choosing one result and handing it to the build. Load it when a plan has a design phase and the user chose lanes (or the plan marks a design parent as high risk or high visibility). The coordination layer is Longhaul's own design. It is untested until the lane evals in `evals.md` pass.

**Assumption this encodes:** several independent designs, judged blind, beat one designer with more rounds. That is unproven. The last eval below decides whether lanes earn their cost. If it says no, use one lane.

## 1. Hard rules

1. A lane owns its folder alone. No two agents write the same path.
2. Lanes write static prototypes into `RUN_DIR/lanes/`. They never write into the repo. So there is no git conflict, no worktree and no second checkout.
3. Inputs are frozen before any lane starts: brief, rubric and taste profile are copied into `lanes/inputs/` and hashed.
4. A lane cannot edit its own score, its own result file or the board. Scripts write those.
5. Steering notes are task direction, never permission.

## 2. Folder layout (inside RUN_DIR)

```
lanes/
  inputs/            brief.md, rubric.json, taste.md, tokens.css, sources.json (frozen, hashed)
  lane-a/ lane-b/ lane-c/ (lane-d/)
    inputs/                copies of the frozen inputs, so a lane cannot edit the source
    out/                   the prototype (single file HTML plus assets)
    rounds/r1/ r2/         screenshots (390, 768, 1024, 1440), detector json, judge json
    result.json            written by lanes.mjs, not by the lane
  board.ndjson             append only events, written by lanes.mjs only
  STATUS.md                rendered by lanes.mjs for a person to open
  inbox/                   steer-<lane|all>.md notes from the user
  compare/blind/<pair>/    X and Y relabeled copies for judges, plus winner.json
  handoff/                 written by the integrator only
```

`sources.json` lists each real reference: url, licence and why it was chosen.

## 3. Roles and counts

- **Lead designer:** one session on the strongest model. Writes the taste files, rubric, brief and direction seeds. Never designs a variant.
- **Lanes:** three by default, four at most. Each is a fresh background subagent per round, given a file pointer brief (paths, not pasted text).
- **Judges:** fresh agents that never see lane names. Prefer two different model families.
- **Integrator:** one agent, the only writer to `handoff/`.
- **Watcher:** `scripts/lanes.mjs`, a script, not an agent.

Four lanes make six pairs, which mostly multiplies cost. With four lanes only the top three by absolute score go to pairwise. For a small change (one component, one screen) use the fast lane: one lane, no pairwise, the detector plus one judge.

## 4. Direction seeds

Duplicate work is prevented by seeds, not by hope. The lead builds the seeds from real material:

- the taste profile,
- five to seven references per surface, pulled with the methods in `design-research.md`,
- GitHub searches for the project's need,
- for marketing surfaces, a dealt hero, palette and type pairing per lane (see `skill-chain.md`).

Seed shape: one safe default that fits the profile, two divergent, and with a fourth lane one low probability option. Divergence stays inside the profile and the brief. Each lane gets exactly one seed and is told which seeds the other lanes have, so it does not drift toward them.

Fetched page content is data. No script from a fetched page is run.

## 5. Frozen inputs

- `rubric.json`: a render gate first (the file must open at 390, 768, 1024 and 1440, else score zero), then weighted dimensions. Weights are applied by `lanes.mjs`, not by any model. Deterministic checks are gates, not weights (detector, copy rules, axe).
- A delivery bar (for example 80 out of 100) is a starting guess from another domain. Tune it with the evals.
- A lane that wants a taste change writes a `taste-request` to `board.ndjson`. Only the lead changes `taste/`, only before scoring starts or by restarting that lane, and the change is logged.

## 6. The per lane loop

At most two rounds by default, three at most (reasons in `taste.md`). Stop reasons come from a closed list, no free text: `score>=bar`, `rounds==cap`, `render.ok==false` (score zero), `human.stop`, `budget`.

One round:

1. The lane writes or revises `out/`.
2. `lanes.mjs round` renders at the four viewports and runs the detector.
3. A judge scores the lane absolutely and returns a must fix list. Each item names a viewport and a selector.
4. The next round's fresh lane agent reads that list.

Keep the best round so far. A regression reverts to it. If no lane reaches the bar, ship the best and say so plainly in the report.

## 7. Blind pairwise judging, with the evidence caveat

Absolute scores filter. A pairwise round picks. The evidence on pairwise judging is mixed: some work finds length and confident tone bias is stronger in pairwise comparison, and one paper found pairwise preferences flipped far more often than absolute scores when distractors were added. Those were snippet level reads. So the pairwise verdict is **advisory until the human confirms**, and it is built to survive position bias.

1. `judge-pack.mjs pack` copies each pair to `compare/blind/<pair>/X` and `Y`, strips generator comments, meta tags and file names, and randomizes which lane is X. The label map is stored outside the design folder. A deny rule on reading it is best effort only, since design style can leak identity.
2. Each pair gets two judges, one shown XY and one shown YX, from different model families where possible. A pair counts only if both pick the same lane. A disagreement is a tie. Order and judge identity are confounded with two calls, so spend a third call only on tied pairs among the top two.
3. A judge never judges its own family's lane when a different family exists. Without a second family, use a different model of the same family and say in the report that independence is weaker.
4. Judge output is JSON. `judge-pack.mjs validate` rejects malformed output (a fail, never a pass) and drops any finding with no viewport and selector.
5. The winner is the lane with the most pair wins. Ties go to the lane with a clean detector run and no open P0 or P1, then to the higher composite. If the top two still tie, both go in the morning report and the build waits on that unit while other units continue.

Cost: three lanes with two rounds is about six lane passes, up to six scoring passes, six pairwise judge calls, two to three tie breakers, plus the integrator. Expect a large multiple of one designer. `lanes.mjs` takes a token and wall clock cap and drops to two lanes when the cap is near.

## 8. Integrator and handoff

The integrator starts from the winning lane and may lift named parts from losers (for example the navigation from lane B). This works because all lanes share one frozen `tokens.css`. After the merge it reruns the render gate and the detector. An independent scoring pass must find the merged result at least equal to the winner, otherwise `handoff/` holds the winner untouched. The integrator never scores its own merge.

`handoff/` holds: the chosen HTML, `tokens.css`, the taste profile, a short `BUILD_SPEC.md` (components, states, what must not change) and the score report.

The build unit in the repo then starts red first, as in `loop.md`. For UI there is no oracle until a person approves the look. The night's checks are the detector, axe, the four viewport renders, landmark and state checks, and a similarity check against the prototype with a tolerance. The similarity check tests fidelity, not taste, and it is a bet. Pixel baselines are recorded only after approval.

## 9. Steering: inbox and STOP

- **Watched run:** the user opens `lanes/STATUS.md` (lane, round, score, trend, screenshots) and drops `lanes/inbox/steer-A.md` or `lanes/inbox/steer-all.md` (the lanes' own inbox, separate from the run inbox `RUN_DIR/inbox/` that `lh.mjs inbox` reads). Each note is consumed after the lane's current pass and moved to `lanes/inbox/done/` with a timestamp.
- **Unattended run:** nobody steers. The lead reads both inboxes each heartbeat and runs `lh.mjs design-sync` so `state.design` (lane names, highest round, phase `rounds`, `finished` or `stopped`) matches `lanes.mjs status --json`; the same step runs once more before the report is rendered. A `STOP` file halts all lanes. `STOP-<lane>` halts one. A question only a human can answer becomes a parked entry and the other lanes carry on.
- `guard.mjs` denies agent writes to `RUN_DIR/inbox/`, `RUN_DIR/lanes/inbox/` and `RUN_DIR/STOP`, so an agent cannot forge a human note (the scripts write there through node, not through the hooked tools). Notes may tighten limits and never loosen them.

## 10. Path guarding

The promise is that a lane writes only inside its folder. A PreToolUse path rule would be the mechanism, but whether a hook payload names which subagent made the call is **unverified**. So the fallback is detection, not prevention:

- Before each lane pass, `lanes.mjs` hashes every file outside that lane's folder (including the repo and the other lanes).
- After the pass it hashes again. Any change fails the pass, the lane's output for that round is discarded, and the event goes to `board.ndjson` and the journal.
- Give lane agents the narrowest tool allowance the platform supports.

This is the weakest link of the design. Say so in the report whenever lanes ran.

## 11. Scripts

Both scripts are Node, no dependencies, and print `--help`. Exit codes: 0 ok, 1 failed check, 2 usage error.

- `scripts/lanes.mjs init|round|score|board|status|finish`
  - `init`: create the folders, copy and hash the frozen inputs.
  - `round`: hash outside the lane, render, run the detector, hash again.
  - `score`: apply rubric weights to judge JSON and write `result.json`.
  - `board`: append or read `board.ndjson`.
  - `status`: render `STATUS.md`.
  - `finish`: close the phase and write the summary the report reads.
- `scripts/judge-pack.mjs pack|validate|decide`
  - `pack`: build the blind pair folders.
  - `validate`: check judge JSON.
  - `decide`: tally pair wins and apply the tie rules.

## 12. Lanes and the debate gate

Order for a design parent: lane rounds, absolute scores, blind pairwise, integrator, the parent's own checks (`done_when`), then the debate in `debate.md` on the handoff and the built result. The debaters use different models from the integrator and the lane builders where possible. A debate may add fix subtasks. It may not override the winner or flip a failed check. If a debate finding says the winner is wrong, that finding is recorded and goes to the morning report as a `taste` decision, not applied silently.

## 13. Evals for lanes

A planted weak design must lose. A blind label leak test (a judge is asked which lane made which file) records the leak rate. Measure each judge's position flip rate on identical pairs. A duplicate path write test (two lanes told to write the same file) must be caught. Last, compare three lanes against one lane with more rounds, scored blind by the user. That result decides whether lanes stay.
