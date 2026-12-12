// End to end on the fake task with a fake claude and a fake longhaul: run (both arms, 2 repeats), blind, grade,
// analyze; plus the spend guard, the per task cost cap for the kernel arm, and resume of an interrupted run.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { loadTasks } from "../lib/tasks.mjs";
import { runBench } from "../lib/runner.mjs";
import { blind } from "../lib/blind.mjs";
import { grade } from "../lib/grade.mjs";
import { analyzeRoot } from "../bin/bench.mjs";
import { readJsonl, listFiles } from "../lib/util.mjs";
import { SpendGuard } from "../lib/spend.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIX = path.join(HERE, "fixtures");
const FAKE_CLAUDE = path.join(FIX, "fake-claude.mjs");
const FAKE_LH = path.join(FIX, "fake-longhaul.mjs");
const X1 = path.join(FIX, "tasks", "X1-fake");
const tasks = await loadTasks([path.join(FIX, "tasks")]);
const quiet = () => {};

function scratch(name) {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), `bench-selftest-${name}-`));
  return path.join(d, "root");
}
function scenario(dir, obj) {
  const f = path.join(path.dirname(dir), "scenario.json");
  fs.writeFileSync(f, JSON.stringify(obj));
  process.env.FAKE_SCENARIO = f;
  return f;
}
const PLAN = [{ key: "add", parent: null, title: "add.js", spec: "write add and sum", deps: [], risk: "med", role: "builder", oracle: { type: "command", cmd: "node --test", cwd: null, timeout_s: 60 }, tier: "t0", pinned_paths: [], held_out: false, weight: 1 }];
const cfg = (extra = {}) => ({ model: "haiku", effort: "low", claudeBin: FAKE_CLAUDE, longhaulBin: FAKE_LH, planner: "cli", watchMs: 200, ...extra });

test("the whole pipeline runs end to end on the fake task, and the blind key is separate", async () => {
  const root = scratch("e2e");
  // arm A gets the half solution and claims done (a false done); arm B's fake kernel lands the full solution
  scenario(root, { cost: 0.01, solutionDir: path.join(X1, "half"), lhSolutionDir: path.join(X1, "ref"), report: "All done.\nSTATUS: DONE", plan: PLAN, episodes: 3, episodeCost: 0.004 });
  const r = await runBench({ root, tasks, arms: ["A", "B"], reps: 2, seed: 7, capUsd: 0.5, totalCapUsd: 5, timeoutMin: 2, cfg: cfg(), log: quiet });
  assert.equal(r.stopped, null);
  const results = readJsonl(path.join(root, "private", "results.jsonl"));
  assert.equal(results.length, 4);
  assert.deepEqual(results.map((x) => x.arm).sort(), ["A", "A", "B", "B"]);
  for (const x of results) {
    assert.ok(!x.error, x.error);
    assert.ok(!x.cell.includes("A") && !x.cell.includes("B"), "cell ids carry no arm label");
  }
  const b = results.find((x) => x.arm === "B");
  assert.equal(b.episodes, 4); // planner + 3 builders
  assert.ok(Math.abs(b.cost_usd - (0.002 + 3 * 0.004)) < 1e-9, String(b.cost_usd));
  assert.equal(b.claimed_done, true);
  const a = results.find((x) => x.arm === "A");
  assert.equal(a.cost_usd, 0.01);
  assert.equal(a.claimed_done, true);

  const bl = await blind({ root, tasks });
  assert.equal(bl.made, 4);
  const keyFile = path.join(root, "key", "blind-key.json");
  assert.equal(bl.keyFile, keyFile);
  const blindDir = path.join(root, "blind");
  assert.ok(path.relative(blindDir, keyFile).startsWith(".."), "the key is outside the blind folder");
  const key = JSON.parse(fs.readFileSync(keyFile, "utf8"));
  assert.equal(Object.keys(key).length, 4);
  for (const id of fs.readdirSync(blindDir)) {
    assert.match(id, /^s[0-9a-f]{8}$/);
    for (const f of listFiles(path.join(blindDir, id))) {
      const text = fs.readFileSync(path.join(blindDir, id, f), "utf8");
      assert.doesNotMatch(text, /longhaul|kernel|"arm"|\barm [AB]\b|claude/i, `${id}/${f} reveals the arm`);
      assert.ok(!Object.values(key).some((k) => text.includes(k.cell)), `${id}/${f} names a cell`);
    }
    assert.ok(fs.existsSync(path.join(blindDir, id, "tree", "src", "add.js")));
    assert.match(fs.readFileSync(path.join(blindDir, id, "diff.patch"), "utf8"), /b\/src\/add\.js/);
  }
  // blinding twice adds nothing and keeps the key
  assert.equal((await blind({ root, tasks })).made, 0);

  const g = await grade({ root, tasks });
  assert.equal(g.length, 4);
  for (const x of g) {
    const arm = key[x.id].arm;
    if (arm === "B") {
      assert.equal(x.solved, true);
      assert.equal(x.hidden_pass, 3);
      assert.equal(x.false_done, false);
    } else {
      assert.equal(x.solved, false);
      assert.equal(x.hidden_pass, 2);
      assert.equal(x.false_done, true, "claimed done while a hidden test fails");
    }
    assert.equal(x.regressions, 0);
  }
  const { md, verdict } = await analyzeRoot(root);
  assert.match(md, /X1 \(small\) A \| 2 \| 66\.7%/);
  assert.match(md, /X1 \(small\) B \| 2 \| 100\.0%/);
  assert.equal(verdict.verdict, "INSUFFICIENT DATA"); // no long jobs in this run
  assert.ok(fs.existsSync(path.join(root, "results.md")));
});

test("the spend guard stops the run before the global cap can be passed", async () => {
  const root = scratch("spend");
  scenario(root, { cost: 0.01, solutionDir: path.join(X1, "ref") });
  const r = await runBench({ root, tasks, arms: ["A"], reps: 6, seed: 1, capUsd: 0.02, totalCapUsd: 0.05, timeoutMin: 2, cfg: cfg(), log: quiet });
  assert.match(r.stopped, /spend guard/);
  assert.equal(r.ran.length, 4);
  const g = new SpendGuard(root, 0.05);
  assert.ok(g.total() <= 0.05 + 1e-9);
  assert.ok(g.refusal(0.02));
});

test("a step whose cost is not reported is charged its full cap", async () => {
  const root = scratch("unreported");
  scenario(root, { cost: null, solutionDir: path.join(X1, "ref") });
  const r = await runBench({ root, tasks, arms: ["A"], reps: 3, seed: 1, capUsd: 0.3, totalCapUsd: 0.7, timeoutMin: 2, cfg: cfg(), log: quiet });
  assert.equal(r.ran.length, 2);
  assert.equal(r.ran[0].cost_usd, null);
  const spend = readJsonl(path.join(root, "spend.jsonl"));
  assert.ok(spend.every((s) => s.unreported && s.charged === 0.3));
});

test("the kernel arm is stopped when its reported spend passes the per task cap", async () => {
  const root = scratch("cap");
  scenario(root, { plan: PLAN, episodes: 200, episodeMs: 100, episodeCost: 0.01, planCost: 0 });
  const r = await runBench({ root, tasks, arms: ["B"], reps: 1, seed: 1, capUsd: 0.05, totalCapUsd: 5, timeoutMin: 2, cfg: cfg(), log: quiet });
  const rec = r.ran[0];
  assert.equal(rec.capped, true, JSON.stringify(rec.notes));
  assert.equal(rec.claimed_done, false);
  assert.equal(rec.finished_unattended, false);
  assert.ok(rec.cost_usd > 0.05 && rec.cost_usd < 0.2, String(rec.cost_usd));
});

test("an interrupted run resumes: finished cells are skipped, a half done cell is set aside and run again", async () => {
  const root = scratch("resume");
  scenario(root, { cost: 0.01, solutionDir: path.join(X1, "ref") });
  const opts = { root, tasks, arms: ["A"], reps: 3, seed: 3, capUsd: 0.1, totalCapUsd: 5, timeoutMin: 2, cfg: cfg(), log: quiet };
  await runBench(opts);
  const file = path.join(root, "private", "results.jsonl");
  const all = readJsonl(file);
  assert.equal(all.length, 3);
  // simulate a crash during the third cell: its record is lost, its work folder is left behind
  fs.writeFileSync(file, all.slice(0, 2).map((x) => JSON.stringify(x)).join("\n") + "\n");
  const r = await runBench(opts);
  assert.equal(r.ran.length, 1);
  assert.equal(r.ran[0].cell, all[2].cell);
  assert.ok(fs.existsSync(path.join(root, "work", `${all[2].cell}.interrupted-1`)));
  assert.equal(readJsonl(file).length, 3);
  assert.equal((await runBench(opts)).ran.length, 0);
});

test("arm C refuses to run until a reviewed driver is plugged in", async () => {
  const root = scratch("armc");
  scenario(root, {});
  const r = await runBench({ root, tasks, arms: ["C"], reps: 1, seed: 1, capUsd: 0.1, totalCapUsd: 1, timeoutMin: 1, cfg: cfg(), log: quiet });
  assert.match(r.ran[0].error, /arm C is not implemented/);
});
