"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { latencyReport, sizeReport } = require("../src/report.js");

test("latency report", () => {
  assert.deepEqual(latencyReport([3, 1, 2]), { count: 3, mean: 2, median: 2, p90: 3 });
});
test("size report", () => {
  assert.deepEqual(sizeReport([4, 2, 6, 8]), { count: 4, total: 20, mean: 5, median: 5, p90: 8 });
});
test("stats module exists", () => {
  const stats = require("../src/stats.js");
  assert.equal(stats.median([1, 2, 3]), 2);
});
