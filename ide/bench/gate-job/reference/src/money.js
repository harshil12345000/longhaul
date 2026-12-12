"use strict";
function parseMoney(t) {
  const m = /^\$?(\d+)(?:\.(\d{1,2}))?$/.exec(String(t).trim());
  if (!m) throw new RangeError(`bad money: ${t}`);
  return Number(m[1]) * 100 + (m[2] ? Number(m[2].padEnd(2, "0")) : 0);
}
function formatMoney(c) {
  return "$" + String(Math.floor(c / 100)).replace(/\B(?=(\d{3})+(?!\d))/g, ",") + "." + String(c % 100).padStart(2, "0");
}
module.exports = { parseMoney, formatMoney };
