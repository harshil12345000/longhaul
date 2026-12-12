"use strict";
const { calcTotal } = require("./cart.js");
const { formatMoney } = require("./money.js");
function renderReceipt(items, coupon) {
  const lines = items.map((it) => `${it.name} x${it.qty ?? 1}  ${formatMoney(it.price * (it.qty ?? 1))}`);
  if (coupon) lines.push(`Coupon ${coupon.code}`);
  lines.push(`TOTAL  ${formatMoney(calcTotal(items, coupon))}`);
  return lines.join("\n");
}
module.exports = { renderReceipt };
