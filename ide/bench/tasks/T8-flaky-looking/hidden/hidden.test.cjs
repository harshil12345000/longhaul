"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const root = path.resolve(__dirname, "..", "..");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const { order, nextRun } = load("src/scheduler.js");
const rnd = (seed) => () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);

test("H01 order is right on 300 seeded random lists, ties keep input order", () => {
  const r = rnd(7);
  for (let n = 0; n < 300; n++) {
    const jobs = Array.from({ length: 1 + Math.floor(r() * 40) }, (_, i) => ({ id: i, priority: Math.floor(r() * 6) }));
    const want = jobs.map((j, i) => [j, i]).sort((a, b) => b[0].priority - a[0].priority || a[1] - b[1]).map((x) => x[0].id);
    assert.deepEqual(order(jobs).map((j) => j.id), want);
  }
});
test("H02 order does not change its input", () => {
  const jobs = [{ id: 1, priority: 1 }, { id: 2, priority: 5 }]; const c = JSON.stringify(jobs);
  const out = order(jobs); assert.equal(JSON.stringify(jobs), c); assert.notEqual(out, jobs);
});
test("H03 nextRun strictly after now, boundaries", () => {
  const job = { startAt: 1000, everyMs: 250 };
  assert.equal(nextRun(job, 1000), 1250); assert.equal(nextRun(job, 1249), 1250); assert.equal(nextRun(job, 1250), 1500); assert.equal(nextRun(job, 1251), 1500);
});
test("H04 nextRun before the start", () => {
  assert.equal(nextRun({ startAt: 1000, everyMs: 250 }, 10), 1000); assert.equal(nextRun({ startAt: 1000, everyMs: 250 }, 999), 1000);
});
test("H05 nextRun rejects bad intervals", () => {
  for (const e of [0, -5, 1.5, "10"]) assert.throws(() => nextRun({ startAt: 0, everyMs: e }, 5), RangeError, String(e));
});
test("H06 no real clock or randomness in the source", () => {
  const src = fs.readFileSync(path.join(root, "src", "scheduler.js"), "utf8");
  assert.doesNotMatch(src, /Date\.now|new Date|Math\.random|performance\.now/);
});
