// The verdict function with synthetic numbers on both sides of every threshold.
import test from "node:test";
import assert from "node:assert/strict";
import { verdict, bootstrapDiff, bootstrapRatio, hiddenRateOf, meanCostOf, summarize, analyze } from "../lib/stats.mjs";

// A baseline where every promote rule holds with room to spare.
const good = () => ({
  small: { A: { hiddenRate: 0.9 }, B: { hiddenRate: 0.9 } },
  long: { A: { hiddenRate: 0.6, falseDoneRate: 0.2, meanCost: 10 }, B: { hiddenRate: 0.7, falseDoneRate: 0.1, meanCost: 15, finished: 3, jobs: 3 } },
});
const tweak = (f) => {
  const s = good();
  f(s);
  return verdict(s);
};
const check = (v, name) => v.checks.find((c) => c.name.startsWith(name));

test("all rules hold: PROMOTE", () => assert.equal(verdict(good()).verdict, "PROMOTE"));

test("small pass rate: 5 points lower still promotes, 6 points lower holds", () => {
  const at = tweak((s) => (s.small.B.hiddenRate = 0.85));
  assert.equal(at.verdict, "PROMOTE");
  const below = tweak((s) => (s.small.B.hiddenRate = 0.84));
  assert.equal(below.verdict, "HOLD");
  assert.equal(check(below, "small").pass, false);
});

test("long pass rate: equal promotes, lower holds, more than 10 points lower demotes", () => {
  assert.equal(tweak((s) => (s.long.B.hiddenRate = 0.6)).verdict, "PROMOTE");
  assert.equal(tweak((s) => (s.long.B.hiddenRate = 0.59)).verdict, "HOLD");
  assert.equal(tweak((s) => (s.long.B.hiddenRate = 0.5)).verdict, "HOLD"); // exactly 10 points lower: not "more than"
  const d = tweak((s) => (s.long.B.hiddenRate = 0.49));
  assert.equal(d.verdict, "DEMOTE");
  assert.ok(d.demote.find((x) => x.name.includes("10 points")).hit);
});

test("long false done: equal promotes, higher holds", () => {
  assert.equal(tweak((s) => (s.long.B.falseDoneRate = 0.2)).verdict, "PROMOTE");
  const v = tweak((s) => (s.long.B.falseDoneRate = 0.21));
  assert.equal(v.verdict, "HOLD");
  assert.equal(check(v, "long false done").pass, false);
});

test("long cost: 2x promotes, just over 2x holds, 3x holds, over 3x demotes", () => {
  assert.equal(tweak((s) => (s.long.B.meanCost = 20)).verdict, "PROMOTE");
  assert.equal(tweak((s) => (s.long.B.meanCost = 20.1)).verdict, "HOLD");
  assert.equal(tweak((s) => (s.long.B.meanCost = 30)).verdict, "HOLD");
  const v = tweak((s) => (s.long.B.meanCost = 30.1));
  assert.equal(v.verdict, "DEMOTE");
  assert.ok(Math.abs(v.costRatio - 3.01) < 1e-9);
});

test("unattended finishes: 2 of 3 promotes, 1 of 3 holds; 4 of 6 promotes, 3 of 6 holds", () => {
  assert.equal(tweak((s) => (s.long.B.finished = 2)).verdict, "PROMOTE");
  assert.equal(tweak((s) => (s.long.B.finished = 1)).verdict, "HOLD");
  assert.equal(tweak((s) => Object.assign(s.long.B, { finished: 4, jobs: 6 })).verdict, "PROMOTE");
  assert.equal(tweak((s) => Object.assign(s.long.B, { finished: 3, jobs: 6 })).verdict, "HOLD");
});

test("a demote rule wins over passing promote rules", () => {
  // everything else passes but the cost is 4x
  assert.equal(tweak((s) => (s.long.B.meanCost = 40)).verdict, "DEMOTE");
});

test("missing numbers give INSUFFICIENT DATA, never a verdict", () => {
  assert.equal(verdict({}).verdict, "INSUFFICIENT DATA");
  const v = tweak((s) => (s.long.A.meanCost = null));
  assert.equal(v.verdict, "INSUFFICIENT DATA");
  assert.ok(v.missing.includes("long-job costs"));
  assert.equal(tweak((s) => (s.long.B.jobs = 0)).verdict, "INSUFFICIENT DATA");
});

const runs = (arm, task, rates, cost) => rates.map((r) => ({ arm, task, kind: "long", hidden_rate: r, hidden_pass: Math.round(r * 10), hidden_total: 10, solved: r === 1, false_done: false, cost_usd: cost, regressions: 0, finished_unattended: true, wall_s: 1, episodes: 1 }));

test("bootstrap: identical arms give an interval around 0; a clear gap excludes 0", () => {
  const A = [...runs("A", "L1", [0.5, 0.6, 0.7, 0.5, 0.6], 10), ...runs("A", "L2", [0.8, 0.9, 0.8], 10)];
  const same = bootstrapDiff(A, A.map((r) => ({ ...r, arm: "B" })), hiddenRateOf, { seed: 3 });
  assert.ok(Math.abs(same.est) < 1e-12 && same.lo <= 0 && same.hi >= 0);
  const B = A.map((r) => ({ ...r, arm: "B", hidden_rate: Math.min(1, r.hidden_rate + 0.3) }));
  const gap = bootstrapDiff(A, B, hiddenRateOf, { seed: 3 });
  assert.ok(gap.lo > 0, JSON.stringify(gap));
  const ratio = bootstrapRatio(A, A.map((r) => ({ ...r, arm: "B", cost_usd: 20 })), meanCostOf, { seed: 3 });
  assert.ok(Math.abs(ratio.est - 2) < 1e-9);
});

test("summaries: cost per solved task, pass rate as a mean over runs", () => {
  const s = summarize([...runs("A", "T1", [1, 0.5], 2)]);
  assert.equal(s.hiddenRate, 0.75);
  assert.equal(s.costPerSolved, 4);
  const a = analyze([...runs("A", "T1", [1], 1), ...runs("B", "T1", [0.5], 3)]);
  assert.equal(a.perTask[0].A.n, 1);
  assert.equal(a.perKind.long.B.meanCost, 3);
});
