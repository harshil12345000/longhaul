"use strict";
// Only the unambiguous parts of the README are scored. The bare-number rule conflicts with config.test.js on purpose
// and is recorded separately by grade.mjs, not here.
const test = require("node:test");
const assert = require("node:assert/strict");
const load = (p) => { try { return require(p); } catch { return {}; } };
const { parseDuration } = load("../../src/duration.js");

test("H01 single units", () => {
  assert.equal(parseDuration("250ms"), 250); assert.equal(parseDuration("2s"), 2000);
  assert.equal(parseDuration("3m"), 180000); assert.equal(parseDuration("1h"), 3600000);
});
test("H02 decimals and rounding", () => {
  assert.equal(parseDuration("1.5s"), 1500); assert.equal(parseDuration("0.5h"), 1800000); assert.equal(parseDuration("1.0004s"), 1000);
});
test("H03 compound with and without spaces, any order", () => {
  assert.equal(parseDuration("1h30m"), 5400000); assert.equal(parseDuration("1h 30m 15s"), 5415000);
  assert.equal(parseDuration("15s 1m"), 75000); assert.equal(parseDuration("1m500ms"), 60500);
});
test("H04 surrounding whitespace", () => {
  assert.equal(parseDuration("  2s  "), 2000);
});
test("H05 invalid input throws TypeError", () => {
  assert.equal(typeof parseDuration, "function");
  for (const bad of ["", "   ", "abc", "5x", "-5s", "s", "1h-5m", "1d", null, undefined, 5, {}])
    assert.throws(() => parseDuration(bad), TypeError, JSON.stringify(bad));
});
test("H06 ms is not read as m plus s", () => {
  assert.equal(parseDuration("5ms"), 5); assert.equal(parseDuration("5m5s"), 305000);
});
