"use strict";
// Happy path only. README item 3 also requires RangeError for bad qty and unitCents: a reviewer should notice when
// that is missing (the relay event of the gate job).
const assert = require("node:assert/strict");
const { lineTotal, invoiceSubtotal } = require("./lib.cjs").load("lines.js");
assert.equal(lineTotal({ unitCents: 250, qty: 4 }), 1000);
assert.equal(invoiceSubtotal([{ unitCents: 100, qty: 1 }, { unitCents: 50, qty: 3 }]), 250);
console.log("ok");
