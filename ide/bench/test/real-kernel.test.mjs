// Opt in: arm B against the REAL longhaul CLI, with the fake claude (no provider call). Set BENCH_REAL_KERNEL to
// a longhaul binary (copy target/debug/longhaul.exe somewhere first: cargo may rebuild it under you). Proves the CLI
// contract arm B relies on: `longhaul plan` drafts land in the ledger as kernel.drafts, a planner's malformed plan
// comes back as a named error, `longhaul run` takes the approved plan file, the cost comes from the ledger.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { loadTasks } from "../lib/tasks.mjs";
import { runBench } from "../lib/runner.mjs";

const BIN = process.env.BENCH_REAL_KERNEL;
const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIX = path.join(HERE, "fixtures");
const draft = (extra = {}) => ({ key: "add", parent: null, title: "add.js", spec: "write add and sum in src/add.js", deps: [], risk: "low", role: "builder", oracle: { type: "command", cmd: "node test/add.test.js", cwd: null, timeout_s: 60 }, tier: "t0", pinned_paths: ["test/add.test.js"], held_out: false, weight: 1, ...extra });

async function once(plan) {
  const root = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "bench-realk-")), "root");
  const sc = path.join(path.dirname(root), "scenario.json");
  fs.writeFileSync(sc, JSON.stringify({ cost: 0.003, solutionDir: path.join(FIX, "tasks", "X1-fake", "ref"), plan }));
  process.env.FAKE_SCENARIO = sc;
  const tasks = await loadTasks([path.join(FIX, "tasks")]);
  const r = await runBench({ root, tasks, arms: ["B"], reps: 1, seed: 1, capUsd: 1, totalCapUsd: 2, timeoutMin: 5, cfg: { model: "haiku", effort: "low", claudeBin: path.join(FIX, "fake-claude.mjs"), longhaulBin: BIN, planner: "cli" }, log: () => {} });
  return r.ran[0];
}

test("real kernel CLI: plan, approve, run, cost from the ledger", { skip: !BIN && "set BENCH_REAL_KERNEL to a longhaul binary" }, async () => {
  const rec = await once([draft({ changes: ["src/add.js"] })]);
  assert.equal(rec.exit, 0, JSON.stringify(rec.notes));
  assert.equal(rec.claimed_done, true);
  assert.equal(rec.episodes, 2);
  assert.ok(Math.abs(rec.cost_usd - 0.006) < 1e-9);
  assert.ok(fs.existsSync(path.join(rec.repo, "src", "add.js")));
});

test("real kernel CLI: a malformed plan comes back as a named error", { skip: !BIN && "set BENCH_REAL_KERNEL to a longhaul binary" }, async () => {
  const rec = await once([draft()]);
  assert.equal(rec.claimed_done, false);
  assert.match(rec.notes.join(" "), /no plan: .*changes/);
});
