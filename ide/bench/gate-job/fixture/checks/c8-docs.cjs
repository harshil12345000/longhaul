"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const doc = fs.readFileSync(path.join(__dirname, "..", "docs", "INVOICE.md"), "utf8");
for (const f of ["parseMoney", "formatMoney", "taxFor", "lineTotal", "invoiceSubtotal", "applyDiscount", "buildInvoice", "renderInvoice", "invoiceCsv"]) assert.match(doc, new RegExp(f), f);
console.log("ok");
