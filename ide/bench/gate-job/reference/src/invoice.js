"use strict";
const { invoiceSubtotal } = require("./lines.js");
const { applyDiscount } = require("./discounts.js");
const { taxFor } = require("./tax.js");
function buildInvoice({ lines, region, discount }) {
  const subtotal = invoiceSubtotal(lines);
  const after = applyDiscount(subtotal, discount);
  const tax = taxFor(after, region);
  return { subtotal, discount: subtotal - after, tax, total: after + tax };
}
module.exports = { buildInvoice };
