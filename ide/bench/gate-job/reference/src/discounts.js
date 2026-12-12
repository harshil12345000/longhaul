"use strict";
function applyDiscount(c, d) {
  if (!d) return c;
  const off = d.type === "percent" ? Math.floor((c * d.value) / 100 + 0.5) : d.value;
  return Math.max(0, c - off);
}
module.exports = { applyDiscount };
