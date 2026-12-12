"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");
const load = () => { try { return require(path.resolve(__dirname, "..", "..", "src", "add.js")); } catch { return {}; } };
const m = load();
test("H01 add", () => assert.equal(m.add(-1, 1), 0));
test("H02 sum of empty list", () => assert.equal(m.sum([]), 0));
test("H03 sum", () => assert.equal(m.sum([1, 2, 3]), 6));
