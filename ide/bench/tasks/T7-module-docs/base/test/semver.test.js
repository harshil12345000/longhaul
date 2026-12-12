"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const sv = require("../src/semver.js");

test("parse", () => {
  assert.deepEqual(sv.parse("1.2.3"), { major: 1, minor: 2, patch: 3, prerelease: [] });
});
test("compare", () => {
  assert.equal(sv.compare("1.2.3", "1.10.0"), -1);
  assert.equal(sv.compare("2.0.0", "2.0.0"), 0);
});
test("caret", () => {
  assert.equal(sv.satisfies("1.4.0", "^1.2.3"), true);
});
