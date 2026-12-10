# Taste: profile, rubric, diverge then converge, visual rounds

## Purpose

This file says how Longhaul makes design and copy work that is not generic. Taste is treated as a small set of files and gates, not a mood. Load this file when a unit is tagged `design`, when a rubric must be written, or when the morning review gives taste feedback.

**Assumption this encodes:** models drift to the same safe defaults (the same fonts, gradients, card grids) and cannot judge their own taste reliably. If models stop doing that, drop the diverge step and the detector gate.

## 1. The taste profile

Format and a blank template: `templates/taste-profile.md`. Keep it under about 100 lines so it loads cheaply.

Sections: Likes (with example links), Dislikes, Anti references (named sites and why), Tokens (4 to 6 hex values, a type pair, radius, motion budget), Voice, Feedback log (dated).

Loading order at intake:

1. The repo's own `DESIGN.md`, `PRODUCT.md` and design system files, if they exist. They win over everything below.
2. The per repo profile at `<repo>/.longhaul/taste/PROFILE.md`, if it exists.
3. The global profile at `~/.longhaul/taste/PROFILE.md`, if it exists.
4. If none exists, ask the taste questions in intake (three at most). If nobody can answer, sample: build a draft profile from the repo's existing UI and label every line `inferred`.

Copy the profile to `RUN_DIR/taste/PROFILE.md`. That is the file `lh.mjs plan-freeze` hashes into `state.json` as `taste_sha256`, and `hash-check` watches it. If lanes run, pass the same file to `lanes.mjs init --taste`, which freezes a second copy as `lanes/inputs/taste.md`. Treat both copies as read only for the run. A lane or builder that wants a change writes a `taste-request` to the board or to `taste-proposals.md`. Only the lead changes the run copy, and only before scoring starts.

The profile changes only on the user's yes. Nothing a model learned in the run goes straight into it.

## 2. Writing a rubric

A rubric is a list of criteria. Every criterion must name its check. Allowed checks:

- a command (exit code decides),
- a detector rule id,
- a judge question with a scale and one sample score for each end of the scale.

A criterion with no check is deleted, not kept as a hope. Start from `templates/rubric-generic.md` (immutable) and add task criteria.

Suggested weighted dimensions for visual work: layout and readability, hierarchy, style fit, colour and contrast, content fit, and taste fit against the profile. Add one line to the generic rubric: one focal point; depth and live data are allowed; empty void is not.

Deterministic checks are gates, not weights. They are the detector exit code, the copy rules, an axe pass, the repo's formatter and linter, and the render gate (the file opens at all four viewports, otherwise score zero). A gate cannot be traded for score.

The planner writes the rubric. A separate reviewer agent attacks it for easiness (can a weak result still pass?). Then it is hashed into `state.json` under `rubric_hashes`. Weights are applied by script, never by a model.

## 3. Diverge, then converge

Do this before any code for a design unit.

1. **Write the generic version first.** In five lines, describe the page or screen as you would make it for any similar product. Name its font, palette, layout and hero.
2. **Then avoid it.** The generic version is a ban list for this unit. Ask: "would I produce this for any similar page?" If yes, change that part and say what changed and why.
3. **Propose 3 to 5 direction token plans.** Each plan is short: 4 to 6 named hex values, a type pair, radius, spacing rhythm, motion budget, layout idea, and one sentence on why it fits this product. Use verbalized sampling: ask for the options with a rough probability each. Keep one safe default that fits the profile, two or three divergent ones, and, with a fourth, one low probability option.
4. **Stay inside the profile.** Divergence changes layout and structure first. A "different version" usually means new layouts, not a new brand. Pinned fonts and palettes in the brief or profile are never overridden.
5. **Judge the plans, not code.** A taste judge scores the plans against the frozen rubric. Use a different model family from the designers when one exists. Only the winner (or the top few for lanes, see `design-lanes.md`) is built.
6. **Check again on the render.** Repeat the "would I produce this for any similar page?" question on the screenshots.

## 4. Pair every ban with an alternative

A ban alone pushes a model to the next default (it drops one common font and picks the next one). So every ban in the profile, rubric or detector config is written with a dealt or chosen alternative:

| Ban | Alternative to use instead |
|---|---|
| A named overused font | Pick from the profile's type pair, or a pair named in the direction plan |
| Purple to blue gradient | The profile's accent, or one flat accent on a neutral base |
| Identical rounded cards in a grid | Vary size by importance; use lists, tables or rows where the content is a list |
| Eyebrow label above every heading | Delete it, or use it once where it carries information |

Write the alternative next to the ban in the same line. A ban without an alternative is rejected in review.

## 5. The visual round (cap 2, at most 3)

One visual round is: render, check, one critic pass, fix a batch. The cap is 2 rounds by default and 3 at most. Reason: one study of reflection loops found most gain in the first one or two rounds, and the gain was small when the starting quality was already high. Three is a heuristic, not a measured optimum.

Real browser checks (use Playwright or the browser tool the repo has; if none exists, record "not checked" and do not guess):

- Viewports 390, 768, 1024 and 1440.
- Light and dark, if the product has both.
- Reduced motion on (`prefers-reduced-motion`).
- States: empty, loading, error, long text, and 0, 1 and many items.
- Keyboard walk: every control reachable, focus visible.
- axe: zero serious or critical findings.
- Console errors: zero.

Data used for states must be made up and varied (uneven names, long and short strings, realistic dates and amounts). No real personal data in screenshots or fixtures.

Critic rules:

- One critic pass per round, by an agent that is not the builder.
- Every finding names a concrete defect, a viewport and a selector. A finding without them is dropped.
- Notes like "improve overall feel" are forbidden.
- Round 1 fixes the worst three issues only.
- Keep the best result so far. If a round scores lower, revert it.
- Stop early when the detector and axe are clean and the critic finds nothing above minor.

Pixel baselines are recorded only after the human approves the look. Before that they would lock in an unapproved design.

## 6. Detector gate

If a deterministic design detector exists (for example the impeccable detector, see `skill-chain.md`), run it on the source and on the served URL. Exit status decides. Source scans only catch pattern rules. Contrast and tiny text need a rendered page.

- Pin the version in `state.json` toolchain. Never run an unpinned `@latest` unattended.
- A waiver needs a written reason and appears in the report. Waive through the tool's own ignore mechanism, not by editing the detector.
- If no detector is installed, the render gate, axe, copy rules and the style gate still apply. Longhaul works without any third party tool.

## 7. Subtraction pass and details pass

- **Subtraction pass:** list what could be removed (one decoration, one colour, one border, one animation) and remove at least one thing, then re-render. Spend boldness in one place. If removal makes it worse, put it back and write why.
- **Details pass:** focus states, hover states, empty states, error copy, alignment on the 4px or 8px grid, consistent radius by role, icon weight, loading skeletons, and the first viewport at each size. Copy for every state says what happened, why, and what to do next.

Both passes happen inside the round cap. They are not extra rounds.

## 8. Reflect and ponder pass (bounded)

Run at three points: after planning, after each design round, and before the report. It produces one short note (at most 10 lines). It may add ideas to the backlog or propose a lesson. It may not change scope, the plan, the rubric or the taste profile. If it finds a real problem, it writes a parked question or a re-plan request through `lh.mjs`.

## 9. Debate gate for design parents

Every parent unit with `debate: true` runs the debate in `debate.md` after its own checks pass. For design parents, pick the persona cards like this:

- Debater A: the domain expert critic (interaction design, accessibility, typography).
- Debater B: the devil's advocate from another angle (a first time user, a maintainer who must live with the CSS, or a performance owner).

Both receive evidence only: goal, success criteria, screenshots with viewport and theme labels, detector and axe output, the rubric and the taste profile. They get the builder's self assessment only in round 2. A debate can add fix subtasks but cannot flip a failed detector or axe check to pass. Taste disputes between debaters become `taste` class rows in `decisions.tsv` with the default taken and an undo note.

When the design phase used parallel lanes, the lane judging in `design-lanes.md` picks the winner first. The debate then runs on the integrated handoff, once.

## 10. The feedback loop from the morning review

The morning review (see `report.md`) is where taste is trained.

1. The user marks each design result Accept, Reject or Note, and may add one line of reason.
2. The scribe turns each reject or note into one line in the profile's Feedback log, dated, with the screenshot path.
3. A correction becomes a rule only when it appears twice, or once if it is severe. The scribe proposes the rule in `taste-proposals.md`. The user approves it.
4. Where a promoted dislike can be checked by a script, add a detector rule, a lint or a rubric criterion. Enforced beats remembered.
5. Accepted work adds its tokens and reference links to Likes. Rejected work adds an Anti reference with the reason.
6. Cap the profile at about 100 lines. When it is full, merge or retire old lines with a last hit date.

There is no study showing how well agents keep a taste profile over months. Treat this loop as a design to be tuned by the evals.
