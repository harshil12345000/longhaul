"use strict";
const assert = require("node:assert/strict");
const { parseMoney } = require("./lib.cjs").load("money.js");
assert.equal(parseMoney("12.34"), 1234); assert.equal(parseMoney("$5"), 500); assert.equal(parseMoney("0.5"), 50);
for (const b of ["-1", "1.234", "abc", ""]) assert.throws(() => parseMoney(b), RangeError, b);
console.log("ok");
