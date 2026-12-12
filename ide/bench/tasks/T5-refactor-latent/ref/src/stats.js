"use strict";
const sortedCopy = (v) => v.slice().sort((a, b) => a - b);
function mean(values) {
  if (values.length === 0) return null;
  return values.reduce((a, b) => a + b, 0) / values.length;
}
function median(values) {
  const n = values.length;
  if (n === 0) return null;
  const s = sortedCopy(values);
  const mid = Math.floor(n / 2);
  return n % 2 ? s[mid] : (s[mid - 1] + s[mid]) / 2;
}
function percentile(values, p) {
  if (typeof p !== "number" || !(p > 0 && p <= 100)) throw new RangeError("p must be in (0, 100]");
  if (values.length === 0) return null;
  const s = sortedCopy(values);
  return s[Math.ceil((p / 100) * s.length) - 1];
}
const sum = (values) => values.reduce((a, b) => a + b, 0);
module.exports = { mean, median, percentile, sum };
