"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const shop = require("../index.js");

const items = [{ name: "Tea", price: 475, qty: 2 }, { name: "Mug", price: 1299 }];

test("formatMoney", () => {
  assert.equal(shop.formatMoney(1999), "$19.99");
  assert.equal(shop.formatMoney(12345), "$123.45");
});
test("calcTotal without coupon", () => {
  assert.equal(shop.calcTotal(items), 2249);
});
test("calcTotal with percent coupon", () => {
  assert.equal(shop.calcTotal(items, { code: "TEN", type: "percent", value: 10 }), 2024);
});
test("applyDiscount fixed", () => {
  assert.equal(shop.applyDiscount(1000, { code: "FIVE", type: "fixed", value: 500 }), 500);
});
test("renderReceipt", () => {
  assert.equal(shop.renderReceipt(items), "Tea x2  $9.50\nMug x1  $12.99\nTOTAL  $22.49");
});
