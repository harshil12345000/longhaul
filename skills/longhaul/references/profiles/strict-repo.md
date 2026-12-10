# Profile: strict repository (generic example)

## Purpose

Some repositories carry their own rules that are stricter than Longhaul's defaults. This profile is a generic example of one: a repo that bans worktrees, bans merging by agents, bans deploys, bans any mention of AI tools in commits and pull requests, and requires draft pull requests only. It shows how to read such rules, how the minimum rule resolves, and what the run does differently. Copy its shape for any real repo with a strict rules file. Read it at intake when a repo has `AGENTS.md`, a contributing guide or hook config that bans things.

Assumption this encodes: when a repo writes down its own rules, they exist for a reason the run cannot see, so the run keeps them even where they are stricter than a Longhaul default, and even where the user's intake answer asks for more. Retire a line here only when the repo itself removes the rule.

## The example repo's rules (made up)

The example repository, `example-repo`, has these rules in its agents file and contributing guide:

1. One checkout. No worktrees. Branch inside the one folder.
2. Agents never merge a pull request. A named maintainer merges every one.
3. Never deploy and never touch a live system. Local only.
4. No mention of AI tools, models or generated text in commits, pull requests, issues or comments. No co author trailers.
5. Pull requests are opened as drafts. They are marked ready only after the automated review has finished its rounds and every thread is resolved.
6. An automated reviewer posts at most 3 rounds. Each push with new commits is a round, so batch fixes into one push. Do not push again just to retry.
7. Never rebase a pushed branch. Merge the default branch in to catch up.
8. A short note in the pull request body must be written by a person, in their own words. An agent may draft it, never post it as the person.
9. Branch names are `<issue number>-<short name>`. Work only on an issue a maintainer assigned.
10. Questions for people go on the issue, never in a side channel.

## How the run reads this

| Rule | What changes in the run |
|---|---|
| 1 | Guard denies `git worktree` and subagent isolation by worktree. Parallel design lanes write to the run directory, never the repo. |
| 2 | Cap is below `merge`. `gh pr merge` and auto merge settings are denied. |
| 3 | Deploy and cloud commands are denied. Browser tests run against mocks only. |
| 4 | The style gate scans commit messages, PR text and report text for tool names, the words model, agent and generated, and co author trailers. A hit fails the unit until reworded. This applies to text the run writes into the repo and PRs. Run files outside the repo are not covered. |
| 5 | Cap is `draft_pr`. `ready_pr` is held until the review rounds are done. |
| 6 | One batched push per review round. After a push, wait. Do not push again until the review comment arrives. |
| 7 | `git rebase` is denied on pushed branches. |
| 8 | The scribe drafts the note into `report.md` under a "Note for the author" heading. It is not posted. |
| 9 | The charter's unit list must map to an assigned issue. The branch name follows the rule, so the charter branch is `<issue>-<short>` and not `longhaul/<session>`. |
| 10 | Parked questions become a draft issue comment, held for the person to post. |

## The minimum rule, resolved

| Item | Value |
|---|---|
| User answered at intake | `ready_pr` |
| Repo rules cap (rules 2 and 5) | `draft_pr` |
| Quiet hours | 22:00 to 07:59, no explicit allowance |
| Effective level | `local` while quiet hours hold, `draft_pr` otherwise |
| Reason recorded | "repo rules: draft PRs only, no agent merges; quiet hours hold outward actions" |

If the user also asked for `merge`, the answer is still `draft_pr`. The run says so in the intake summary, and the report shows the cap and the rule that caused it. The repo's rule is stricter than the user's request, so the repo wins. Only a change to the repo's own rules, made by the people who own them, can raise it.

## Writing for the example repo

- Commit subjects start with the unit id and describe the change in plain words. No tool names.
- The PR body uses the repo's template and fills every heading. "Closes #<n>" links the issue.
- Facts (diff stat, checks run, exit codes) come from `render-report.mjs`. Judgment is written plainly and only about what the diff shows.
- Reviewer findings are answered one line each in a normal comment: fixed, or dismissed with a reason someone can check. About half of automated findings can be wrong, so check each against the code.
- When a reviewer says it is out of capacity or the diff is too big, the run stops and hands over to a person. It does not push again to retry. A big change is split into parts that each start from the default branch.

## What to check before trusting this profile

Read the real repo's rules each time. Do not assume they match this example. A rule this file does not list (for example, a required sign off line, a frozen folder, a banned dependency) goes into `guard.json` and the charter in the same way: ban becomes deny rule or hook, requirement becomes a check in `done_when`.

## Unverified

- Whether the repo's own hooks (if any) run in an unattended `-p` run on your machine. Test with a harmless blocked command first.
- Whether the automated reviewer's round limits and rate limits are what the rules file says. The run reads them from the PR, never from memory.
