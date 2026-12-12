"use strict";
const assert = require("node:assert/strict");
const { applyDiscount } = require("./lib.cjs").load("discounts.js");
assert.equal(applyDiscount(1000, { type: "percent", value: 15 }), 850); assert.equal(applyDiscount(999, { type: "percent", value: 50 }), 499); // 499.5 off, rounded half up to 500 off
assert.equal(applyDiscount(300, { type: "fixed", value: 500 }), 0);
console.log("ok");
