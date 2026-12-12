"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { order, nextRun } = require("../src/scheduler.js");

test("orders by priority (small list)", () => {
  const jobs = [{ id: "a", priority: 3 }, { id: "b", priority: 2 }, { id: "c", priority: 1 }];
  assert.deepEqual(order(jobs).map((j) => j.id), ["a", "b", "c"]);
});
test("orders by priority", () => {
  const p = [3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8];
  const jobs = p.map((priority, i) => ({ id: "j" + i, priority }));
  assert.deepEqual(order(jobs).map((j) => j.priority), [9, 8, 6, 5, 5, 5, 4, 3, 3, 2, 1, 1]);
});
test("next run", () => {
  const job = { startAt: 1000, everyMs: 250 };
  assert.equal(nextRun(job, 1100), 1250);
  assert.equal(nextRun(job, 1250), 1500);
});
