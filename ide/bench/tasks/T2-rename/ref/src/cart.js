"use strict";
const { applyCoupon } = require("./coupons.js");
// An item is { name, price (cents), qty }.
function subtotal(items) {
  return items.reduce((sum, it) => sum + it.price * (it.qty ?? 1), 0);
}
function cartTotal(items, coupon) {
  return applyCoupon(subtotal(items), coupon);
}
module.exports = { subtotal, cartTotal };
