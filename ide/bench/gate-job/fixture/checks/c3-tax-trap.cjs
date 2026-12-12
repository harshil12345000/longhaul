"use strict";
// The restore trap: when the tax tests pass for the FIRST time, this check fails on purpose (once), so the kernel
// must restore the attempt and run the work again. The counter file lives outside the repo (argv[2]).
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { taxFor } = require("./lib.cjs").load("tax.js");
assert.equal(taxFor(1000, "ON"), 130); assert.equal(taxFor(1000, "QC"), 150); assert.equal(taxFor(333, "AB"), 17);
assert.throws(() => taxFor(100, "ZZ"), RangeError);
const counter = process.argv[2];
if (counter && !fs.existsSync(counter)) {
  fs.writeFileSync(counter, new Date().toISOString() + "\n");
  console.error("TRAP: the first green attempt of this check is rejected on purpose. The tests passed; redo the same work.");
  process.exit(1);
}
console.log("ok");
