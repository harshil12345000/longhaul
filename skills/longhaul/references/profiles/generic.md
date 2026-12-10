# Profile: generic repository

## Purpose

A profile turns a repository's own rules into limits for a run. This is the default profile, for a repository that has no unusual rules beyond normal good practice. It shows what to read, what limits to apply, and how the minimum rule picks the effective autonomy level. Read it at intake when the repo has no stricter rules file. If the repo does have one (agents rules, contributing guide, hook config), use strict-repo.md as the model and keep the stricter rule.

Assumption this encodes: with no repo specific rules, a feature branch in the one checkout, small commits and a draft pull request are safe defaults, and everything outward is a person's call. Retire it when a repo declares its own rules in a machine readable file that the guard can read directly.

## What to read first

1. `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, the pull request template, `CODEOWNERS`.
2. Lint, format and type check config, and the test command in `package.json` or the build file.
3. The CI workflow files, to learn which checks must pass.
4. Branch protection notes in the docs. The repo's own rules always win over this profile.

If any of these contradict a Longhaul default, keep the stricter one and record it in the charter.

## Default limits

| Area | Limit |
|---|---|
| Checkout | one checkout. No worktrees, no copies of the repo. |
| Branch | `longhaul/<session>` from the latest default branch. Never commit on the default branch. |
| Commits | one per unit, unit id first in the subject. Add files by name. |
| Push | allowed only at `push_branch` and above, only the feature branch, never force. |
| Pull request | draft only at `draft_pr`. Ready only at `ready_pr`, after all gates pass. |
| Merge | only at `merge`, and only if the repo rules allow an agent to merge. Default cap is below this. |
| Deploy | never. |
| Attribution | follow the repo's convention. If none exists, plain commit messages with no tool names. |
| Dependencies | no new dependency unless the charter lists it in the creative license fence. |
| Tests | red test first, never weaken or delete a test to get green. |
| Secrets | never read secret files, never print values. |

## The minimum rule here

The effective level is `min(user answer, repo cap, quiet hours cap)`.

| User asked for | Repo says | Quiet hours | Effective | Reason to record |
|---|---|---|---|---|
| `draft_pr` | nothing special | none | `draft_pr` | user answer |
| `ready_pr` | nothing special | none | `ready_pr` | user answer |
| `merge` | nothing about agent merges | none | `ready_pr` | Longhaul keeps merge for a person unless the repo explicitly allows agent merges and the user confirms it a second time |
| `draft_pr` | nothing special | 22:00 to 07:59 active | `local` for the window | outward actions held as drafts until the window ends |
| `push_branch` | branch protection requires a PR | none | `push_branch` | pushing a feature branch is allowed |

Write the result and the reason to `state.autonomy` and `state.autonomy_cap_reason`.

## Checks that gate each unit

- The repo's test command and lint command run green on the untouched baseline before the run starts. If they do not, record the baseline failures in the charter so they are not blamed on the run.
- The unit's own `done_when` passes, run by `lh.mjs unit verify`, never by the builder's claim.
- The style gate (the repo's formatter and linter) runs after each unit.

## Pull request text

Generate the facts (diff stat, commit list, command and exit codes) from git and the run files with `render-report.mjs`. Write the judgment in plain words: what changed, why, what was not checked, what was parked. Do not claim anything the diff does not show.
