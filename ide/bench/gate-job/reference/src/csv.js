"use strict";
const plain = (c) => `${Math.floor(c / 100)}.${String(c % 100).padStart(2, "0")}`;
const invoiceCsv = (lines) => "unit,qty,total\n" + lines.map((l) => `${plain(l.unitCents)},${l.qty},${plain(l.unitCents * l.qty)}\n`).join("");
module.exports = { invoiceCsv };
