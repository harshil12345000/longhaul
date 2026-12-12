"use strict";
// A coupon is { code, type: "percent" | "fixed", value }. Percent values are 0..100, fixed values are cents.
function applyCoupon(total, coupon) {
  if (!coupon) return total;
  if (coupon.type === "percent") return Math.round((total * (100 - coupon.value)) / 100);
  if (coupon.type === "fixed") return Math.max(0, total - coupon.value);
  throw new Error("unknown coupon type: " + coupon.type);
}
module.exports = { applyCoupon };
