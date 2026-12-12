#!/usr/bin/env node
"use strict";
const fs = require("node:fs");
const { Inventory } = require("../src/inventory.js");
const { importItems } = require("../src/csv.js");
const { lowStock, totalValue } = require("../src/report.js");
const { formatMoney } = require("../src/money.js");
const USAGE = "usage: inv report <file.csv> | inv low <file.csv> <threshold>";
const [cmd, file, th, extra] = process.argv.slice(2);
const okReport = cmd === "report" && file && th === undefined;
const okLow = cmd === "low" && file && /^\d+$/.test(th || "") && extra === undefined;
if (!okReport && !okLow) {
  console.error(USAGE);
  process.exit(2);
}
let text;
try {
  text = fs.readFileSync(file, "utf8");
} catch (e) {
  console.error(`cannot read ${file}: ${e.message}`);
  process.exit(1);
}
const inv = new Inventory();
const r = importItems(inv, text);
if (r.errors.length) {
  console.error(r.errors.map((e) => `line ${e.line}: ${e.message}`).join("\n"));
  process.exit(1);
}
if (cmd === "report") console.log(`${inv.list().length} items, total value ${formatMoney(totalValue(inv))}`);
else for (const x of lowStock(inv, Number(th))) console.log(x.sku);
