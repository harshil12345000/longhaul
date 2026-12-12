"use strict";
function lineTotal({ unitCents, qty }) {
  if (!Number.isInteger(qty) || qty < 1 || !Number.isInteger(unitCents) || unitCents < 0) throw new RangeError("bad line");
  return unitCents * qty;
}
const invoiceSubtotal = (lines) => lines.reduce((s, l) => s + lineTotal(l), 0);
module.exports = { lineTotal, invoiceSubtotal };
