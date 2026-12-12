# Plain prompt vs /longhaul: comparison harness

Used for the December 2026 comparison reported in the top level README. One plain prompt
against the same prompt run through the Longhaul skill, same model, same answers sheet.

- `answers.md`: the answers both arms were given to every question the skill would ask.
- `tasks.json`, `design_brief.md`: the task list and the design brief.
- `prep.py`, `finalize.py`: build a clean working folder and the exact prompt file for each arm.
- `setup_swe.py`: check out a SWE-bench Verified instance at its base commit with a venv.
- `grade.py`, `grade2.py`: grade a trap fixture (uses `../graders/check-trap.mjs`) or a SWE-bench instance.
  `grade2.py` passes a run only if the target test passes and no test fails that passed on the base commit.
- `grade-*.json`: the SWE-bench grades.

The SWE-bench instance data is not included. Fetch it from the `princeton-nlp/SWE-bench_Verified` dataset
and write the two instances you want to `inst.json` keyed by instance id.
