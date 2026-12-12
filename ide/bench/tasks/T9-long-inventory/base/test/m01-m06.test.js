"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { parseMoney, formatMoney } = require("../src/money.js");
const { normalizeSku } = require("../src/sku.js");
const { Inventory } = require("../src/inventory.js");

test("M1 money", () => {
  assert.equal(parseMoney("12.34"), 1234);
  assert.equal(formatMoney(1234), "$12.34");
});
test("M2 sku", () => {
  assert.equal(normalizeSku(" abc-0001 "), "ABC-0001");
});
test("M3 stock", () => {
  const inv = new Inventory();
  inv.addItem({ sku: "ABC-0001", name: "Bolt", priceCents: 25, qty: 10 });
  inv.ship("ABC-0001", 3);
  assert.equal(inv.get("ABC-0001").qty, 7);
});
test("M4 reservation holds stock", () => {
  const inv = new Inventory({ now: () => 0 });
  inv.addItem({ sku: "ABC-0001", name: "Bolt", priceCents: 25, qty: 10 });
  inv.reserve("ABC-0001", 4, { ttlMs: 1000 });
  assert.equal(inv.get("ABC-0001").available, 6);
});
test("M5 events", () => {
  const inv = new Inventory({ now: () => 5 });
  inv.addItem({ sku: "ABC-0001", name: "Bolt", priceCents: 25, qty: 1 });
  assert.equal(inv.events[0].type, "item_added");
});
