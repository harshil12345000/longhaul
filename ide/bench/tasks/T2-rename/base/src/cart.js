"use strict";
const { applyDiscount } = require("./discount.js");
// An item is { name, price (cents), qty }.
function subtotal(items) {
  return items.reduce((sum, it) => sum + it.price * (it.qty ?? 1), 0);
}
function calcTotal(items, coupon) {
  return applyDiscount(subtotal(items), coupon);
}
module.exports = { subtotal, calcTotal };
