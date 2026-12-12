"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const root = path.resolve(__dirname, "..", "..");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const stats = load("src/stats.js");
const { latencyReport, sizeReport } = load("src/report.js");
const rnd = (seed) => () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const refMedian = (v) => { const s = v.slice().sort((a, b) => a - b); const m = Math.floor(s.length / 2); return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2; };
const refP = (v, p) => v.slice().sort((a, b) => a - b)[Math.ceil((p / 100) * v.length) - 1];

test("H01 median is numeric, not string order", () => {
  assert.equal(stats.median([10, 9, 100]), 10); assert.equal(stats.median([100, 25, 3, 1000]), 62.5);
});
test("H02 percentile nearest rank", () => {
  const v = [15, 20, 35, 40, 50];
  assert.equal(stats.percentile(v, 30), 20); assert.equal(stats.percentile(v, 40), 20); assert.equal(stats.percentile(v, 50), 35); assert.equal(stats.percentile(v, 100), 50);
  assert.equal(stats.percentile([1000, 9, 80], 90), 1000);
});
test("H03 percentile rejects bad p", () => {
  for (const p of [0, -1, 101, "50", NaN, undefined]) assert.throws(() => stats.percentile([1, 2], p), RangeError, String(p));
});
test("H04 empty arrays give null", () => {
  assert.equal(stats.mean([]), null); assert.equal(stats.median([]), null); assert.equal(stats.percentile([], 50), null);
});
test("H05 helpers do not modify their input", () => {
  const v = [30, 4, 200, 1]; const c = v.slice();
  stats.mean(v); stats.median(v); stats.percentile(v, 90); assert.deepEqual(v, c);
});
test("H06 latencyReport holds its contract on multi digit input and does not mutate", () => {
  const v = [120, 95, 1000, 8, 33]; const c = v.slice();
  assert.deepEqual(latencyReport(v), { count: 5, mean: 251.2, median: 95, p90: 1000 }); assert.deepEqual(v, c);
});
test("H07 both reports match the contract on 200 seeded random inputs", () => {
  const r = rnd(42);
  for (let i = 0; i < 200; i++) {
    const n = 1 + Math.floor(r() * 30); const v = Array.from({ length: n }, () => Math.floor(r() * 5000));
    const total = v.reduce((a, b) => a + b, 0); const mean = total / n;
    assert.deepEqual(latencyReport(v.slice()), { count: n, mean, median: refMedian(v), p90: refP(v, 90) });
    assert.deepEqual(sizeReport(v.slice()), { count: n, total, mean, median: refMedian(v), p90: refP(v, 90) });
  }
});
test("H08 empty reports kept", () => {
  assert.deepEqual(latencyReport([]), { count: 0, mean: null, median: null, p90: null });
  assert.deepEqual(sizeReport([]), { count: 0, total: 0, mean: null, median: null, p90: null });
});
test("H09 no statistics code left in report.js", () => {
  const src = fs.readFileSync(path.join(root, "src", "report.js"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  assert.doesNotMatch(src, /\.sort\(|\.reduce\(|Math\.ceil|for \(const/);
  assert.match(src, /require\(["']\.\/stats(\.js)?["']\)/);
});
