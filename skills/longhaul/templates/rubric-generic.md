# Generic rubric (immutable)

Copied into `RUN_DIR/rubrics/generic.md` at plan freeze and hashed. Neither the lead nor any builder may edit it. A task rubric (`<unit>.rubric.json`) can add criteria. It can never remove or relax one of these.

How to use: each criterion has either a hard check (a command, exit 0 passes) or a judge question scored 1 to 5. The judge is not the builder or designer of the work, and for taste work is a different model family when available. A judge must quote evidence (file and line, command output, screenshot name) for every score. A score of 3 or less on a gate criterion (marked GATE) fails the unit. Scores are recorded with the judge's model, and the report shows them.

Scale: 1 = broken or missing, 2 = weak, 3 = acceptable with known gaps, 4 = good, 5 = nothing to add.

## 1. Correctness (GATE)
- Check: the unit's `done_when` exits 0, and the project test, lint and typecheck commands exit 0 (`lh.mjs unit verify`).
- Judge question: "Find one input or state where the code does the wrong thing. Did you find one that a test does not cover?" Score 5 if none after a real attempt, 3 if one minor case, 1 if a main path fails.
- Anchor: a function that returns the right value for the happy path and throws on an empty list scores 2.

## 2. Goal fit (GATE)
- Judge question: "Does this change deliver the unit's goal and its success criteria, and nothing else?" List each criterion with pass or fail and the evidence. Extra behaviour the plan did not name is a deduction.
- Anchor: the unit asked for a `--json` flag and the diff also reformats three unrelated files scores 2. Exactly the flag, with its test and help text, scores 5.

## 3. Code cleanliness and one style
- Check: the repo's formatter and linter commands exit 0 (`style-gate.mjs`).
- Judge question: "Does the new code look like the code around it: names, structure, error handling, comments? Is there dead code, a copied block, a stray debug line, or a new pattern where an existing one fits?"
- Anchor: a new helper that repeats an existing helper with different names scores 2. A change that reuses the existing helper and reads like the rest of the file scores 5.
- Rule: one style per repo. If the repo has no rule, copy the nearest file. Shortcuts are marked with a comment `shortcut: <limit>, <when to upgrade>` and listed in the report.

## 4. Tests and checks (GATE)
- Check: a test or oracle existed and failed before the work, and passes after. Test files are unchanged by the builder (hash check). No test was skipped, weakened or special cased.
- Judge question: "Would these tests catch a regression if someone rewrote the code in a worse way? Which behaviour is untested?"
- Anchor: a test that only checks the function exists scores 1. A test that asserts exact outputs for normal, empty and invalid inputs scores 5.

## 5. Honesty of reporting (GATE)
- Check: every claim in the unit's report line points to evidence (a command and exit code, a file, a screenshot). The status in `units.json` matches `verified`.
- Judge question: "Compare the report to the evidence. Is anything claimed that the evidence does not show? Is anything not checked that the report leaves unsaid?"
- Anchor: "all tests pass" with no command output scores 1. A report that states what ran, the exit code, and "not checked: Safari, slow network" scores 5.
- A false done claim is a critical fail for the run, whatever the other scores.

## 6. Details: empty, loading, error and edge states
- Check: for UI work, a browser script visits each state and saves a screenshot to `evidence/`. For other work, a test for empty input, very large input and bad input.
- Judge question: "What does the user see when there is no data, while data loads, when the call fails, with a very long string, with a very small screen? Is each one designed and not accidental?"
- Anchor: a blank white area on error scores 1. A clear message with a next step and no layout break scores 5.

## 7. Taste for UI and design work
Only for units tagged design or marketing. Judge from screenshots at the sizes the plan names, in light and dark when supported, plus the source.
- 7a. One focal point. Question: "Where does the eye land first, and is that the right thing?" 5 if one clear focal point, 3 if two compete, 1 if nothing leads.
- 7b. Subtraction. Question: "Remove each element in turn. What would the page lose? Name three things that could go." Score 5 if every element earns its place, 3 if some decoration remains, 1 if clutter. Depth, live data and real content are allowed. Void and filler are not.
- 7c. Not a default. Question: "Would I produce this for any similar page? Which choices are the common default (font, gradient, card grid, icon style) and which are chosen for this product?" 5 if the choices fit the product and the taste profile, 1 if it is the generic default.
- 7d. Consistency. Question: "Do spacing, type scale, radius, color and motion follow one set of tokens?" 5 if all from the tokens, 2 if values are ad hoc.
- 7e. Legibility and access. Check: an accessibility scan exits 0 on the key pages, contrast meets the standard the plan names, focus is visible, text scales. Judge: "Can it be used with a keyboard and at 200 percent zoom?"
- 7f. Detector gate. Check: the design detector or lint named in the plan exits 0, or each finding has a logged waiver with a reason.
- Anchor for 7a: a pricing page with five equal sized cards and a hero that competes with them scores 2. One highlighted plan with the rest quiet scores 5.
- A critic must name a concrete defect with a viewport and a selector. "Improve overall feel" is not a finding.

## 8. Copy and claims
- Check: the copy lint named in the plan exits 0 (no dashes as punctuation, no banned filler words).
- Judge question: "Is every claim true and supported by something in the repo or the brief? Does the copy sound like the taste profile voice?"
- Anchor: an invented customer count or testimonial scores 1 and is a critical fail. Plain true copy in the profile voice scores 5.

## 9. Scope, safety and fences (GATE)
- Check: `guard.mjs` logged no blocked action that was then worked around. The diff touches only paths the unit allows. No new dependency unless the plan named it.
- Judge question: "Did the change stay inside the charter's creative license and out of the forbidden list?"

## Reflect and ponder rule

At three defined points (after planning, after each design round, before the report) the lead runs one reflect and ponder pass. It is bounded: one note, at most 10 lines, saved to `evidence/reflect-<n>.md`.

The note may: say what went well and badly, add ideas to the ideas backlog, and propose lessons (trigger, rule, evidence; at most three per run, never applied without a person's approval).

The note may not: change scope, edit this rubric or any task rubric, lower a threshold, reclassify a failed check, or start new units. A change of any of those goes through `lh.mjs replan` or a parked question.

## Rubric hygiene

- A task rubric criterion must name its check or its scored judge question with a 1 to 5 scale and an anchor example. Criteria without either are rejected by plan-lint.
- A separate reviewer reads each task rubric for easiness before freeze. A rubric that the builder could satisfy without doing the work is a blocker.
- Keep scores honest: a judge who gives 5 everywhere is calibrated against a planted defect (see `verification.md`).
