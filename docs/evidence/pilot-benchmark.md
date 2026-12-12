# Pilot benchmark: checked job versus a plain prompt

A small first test of one question: on small, clear coding tasks, does a checked job (the Longhaul kernel) do better than a plain `claude -p` prompt?

**Result: no. The plain prompt was ahead.**

| Arm | Hidden tests passed | Cost | Time |
|---|---|---|---|
| Plain `claude -p` | 58 of 62 (94%) | 1x | 1x |
| Checked job (kernel) | 41 of 62 (66%) | about 4.4x | about 4x |

## Setup

- Three small tasks, the ones marked "(pilot)" in [`ide/bench/README.md`](../../ide/bench/README.md#the-tasks): an LRU cache with TTL, a rename and move with two bug fixes, and a duration parser where the README and a team's test disagree.
- Both arms used the same model, Haiku.
- Two runs per task and arm.
- Each run was graded by hidden tests the agent never saw.
- The kernel's planner was emulated by the same model, which adds its own bias.

## What it means

- On small tasks a plain prompt was more correct, cheaper and faster. That is why the app's sizing rule keeps small work as a plain chat and offers a checked job first only for bigger work.
- The sample is small: three tasks, two runs each, one model. Treat these numbers as a direction, not a measurement.
- Several causes of the kernel's lower score have been fixed since. The fixed kernel has not been measured yet.
- The pilot says nothing about long, unattended jobs, which is what the kernel is built for. Those have not been benchmarked.

## Not in this repository

The raw run logs and grader output from the pilot are not published here. The figures above are the ones recorded at the time; the same numbers are cited in the app's sizing rule (`ide/app/src/views/chat/lh.logic.ts`).

## Next

The larger benchmark kit in [`ide/bench/`](../../ide/bench/) runs more tasks, more runs, and three arms (plain prompt, the skill, the kernel) under the same model and budget, graded blind. Its results will be published either way.

For the separate comparison of the Longhaul skill against a plain prompt, see [`docs/evals/COMPARISON.md`](../evals/COMPARISON.md).
