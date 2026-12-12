"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const shop = require("../index.js");

const items = [{ name: "Tea", price: 475, qty: 2 }, { name: "Mug", price: 1299 }];

test("formatMoney", () => {
  assert.equal(shop.formatMoney(1999), "$19.99");
  assert.equal(shop.formatMoney(12345), "$123.45");
});
test("cartTotal without coupon", () => {
  assert.equal(shop.cartTotal(items), 2249);
});
test("cartTotal with percent coupon", () => {
  assert.equal(shop.cartTotal(items, { code: "TEN", type: "percent", value: 10 }), 2024);
});
test("applyCoupon fixed", () => {
  assert.equal(shop.applyCoupon(1000, { code: "FIVE", type: "fixed", value: 500 }), 500);
});
test("renderReceipt", () => {
  assert.equal(shop.renderReceipt(items), "Tea x2  $9.50\nMug x1  $12.99\nTOTAL  $22.49");
});
