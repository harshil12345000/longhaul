"use strict";
function parseMoney(text) {
  if (typeof text !== "string") throw new RangeError("money must be a string");
  const m = /^\$?((?:\d{1,3}(?:,\d{3})+)|\d+)(?:\.(\d{1,2}))?$/.exec(text.trim());
  if (!m) throw new RangeError(`bad money: ${text}`);
  const whole = Number(m[1].replace(/,/g, ""));
  const frac = m[2] === undefined ? 0 : Number(m[2].padEnd(2, "0"));
  return whole * 100 + frac;
}
function formatMoney(cents) {
  const neg = cents < 0;
  const a = Math.abs(cents);
  const whole = String(Math.floor(a / 100)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return `${neg ? "-" : ""}$${whole}.${String(a % 100).padStart(2, "0")}`;
}
const plainMoney = (cents) => `${Math.floor(cents / 100)}.${String(cents % 100).padStart(2, "0")}`;
module.exports = { parseMoney, formatMoney, plainMoney };
