"use strict";
const { parseMoney, plainMoney } = require("./money.js");
function parseCsv(text) {
  const rows = [];
  const s = String(text);
  let row = [];
  let field = "";
  let q = false;
  let any = false;
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (q) {
      if (c === '"') {
        if (s[i + 1] === '"') {
          field += '"';
          i++;
        } else q = false;
      } else field += c;
      continue;
    }
    if (c === '"') {
      q = true;
      any = true;
    } else if (c === ",") {
      row.push(field);
      field = "";
      any = true;
    } else if (c === "\r" && s[i + 1] === "\n") {
      // the LF ends the row
    } else if (c === "\n") {
      row.push(field);
      rows.push(row);
      row = [];
      field = "";
      any = false;
    } else {
      field += c;
      any = true;
    }
  }
  if (any) {
    row.push(field);
    rows.push(row);
  }
  return rows;
}
function importItems(inv, text) {
  const rows = parseCsv(text);
  const errors = [];
  let added = 0;
  rows.slice(1).forEach((r, i) => {
    const line = i + 2;
    try {
      if (r.length !== 4) throw new Error(`expected 4 fields, got ${r.length}`);
      if (!/^\d+$/.test(r[3].trim())) throw new Error(`bad qty: ${r[3]}`);
      inv.addItem({ sku: r[0], name: r[1], priceCents: parseMoney(r[2]), qty: Number(r[3]) });
      added++;
    } catch (e) {
      errors.push({ line, message: e.message });
    }
  });
  return { added, errors };
}
const quote = (f) => (/[",\r\n]/.test(f) ? `"${f.replace(/"/g, '""')}"` : f);
function toCsv(rows) {
  return rows.map((r) => r.map((f) => quote(String(f))).join(",") + "\n").join("");
}
function exportItems(inv) {
  return toCsv([["sku", "name", "price", "qty"], ...inv.list().map((it) => [it.sku, it.name, plainMoney(it.priceCents), String(it.qty)])]);
}
module.exports = { parseCsv, importItems, toCsv, exportItems };
