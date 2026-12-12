"use strict";
const assert = require("node:assert/strict");
const { formatMoney } = require("./lib.cjs").load("money.js");
assert.equal(formatMoney(1234), "$12.34"); assert.equal(formatMoney(123400), "$1,234.00"); assert.equal(formatMoney(5), "$0.05");
console.log("ok");
