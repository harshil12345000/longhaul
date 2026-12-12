"use strict";
const assert = require("node:assert/strict");
const { buildInvoice } = require("./lib.cjs").load("invoice.js");
assert.deepEqual(buildInvoice({ lines: [{ unitCents: 1000, qty: 2 }], region: "ON", discount: { type: "fixed", value: 500 } }), { subtotal: 2000, discount: 500, tax: 195, total: 1695 });
console.log("ok");
