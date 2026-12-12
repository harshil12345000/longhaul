"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { parseDuration } = require("../src/duration.js");

test("units", () => {
  assert.equal(parseDuration("2s"), 2000);
  assert.equal(parseDuration("1h30m"), 5400000);
});
test("garbage throws", () => {
  assert.throws(() => parseDuration("abc"), TypeError);
});
