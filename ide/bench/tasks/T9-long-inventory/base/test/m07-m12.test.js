"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { parseCsv } = require("../src/csv.js");
const { lowStock } = require("../src/report.js");
const { Inventory } = require("../src/inventory.js");

test("M7 csv", () => {
  assert.deepEqual(parseCsv("a,b\n1,2\n"), [["a", "b"], ["1", "2"]]);
});
test("M9 low stock", () => {
  const inv = new Inventory();
  inv.addItem({ sku: "ABC-0001", name: "Bolt", priceCents: 25, qty: 1 });
  inv.addItem({ sku: "ABC-0002", name: "Nut", priceCents: 5, qty: 50 });
  assert.deepEqual(lowStock(inv, 5), [{ sku: "ABC-0001", available: 1 }]);
});
