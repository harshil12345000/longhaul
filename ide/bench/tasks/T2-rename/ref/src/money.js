"use strict";
// Formats an integer number of cents as dollars, e.g. 1999 -> "$19.99".
function formatMoney(cents) {
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(cents);
  const dollars = Math.floor(abs / 100);
  const rest = abs % 100;
  return sign + "$" + dollars + "." + String(rest).padStart(2, "0");
}
module.exports = { formatMoney };
