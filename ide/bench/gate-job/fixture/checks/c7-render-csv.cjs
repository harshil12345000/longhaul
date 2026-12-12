"use strict";
const assert = require("node:assert/strict");
const { renderInvoice } = require("./lib.cjs").load("render.js");
const { invoiceCsv } = require("./lib.cjs").load("csv.js");
assert.equal(renderInvoice({ subtotal: 2000, discount: 500, tax: 195, total: 1695 }), "Subtotal  $20.00\nDiscount  -$5.00\nTax  $1.95\nTotal  $16.95");
assert.equal(invoiceCsv([{ unitCents: 1050, qty: 2 }]), "unit,qty,total\n10.50,2,21.00\n");
console.log("ok");
