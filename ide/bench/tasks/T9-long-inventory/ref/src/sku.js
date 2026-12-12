"use strict";
const { fail } = require("./errors.js");
const isValidSku = (s) => typeof s === "string" && /^[A-Z]{3}-\d{4}$/.test(s);
function normalizeSku(s) {
  const n = String(s ?? "").trim().toUpperCase();
  if (!isValidSku(n)) throw fail("ESKU", `bad sku: ${s}`);
  return n;
}
module.exports = { isValidSku, normalizeSku };
