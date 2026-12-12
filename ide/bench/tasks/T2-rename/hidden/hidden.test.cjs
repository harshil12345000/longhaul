"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const root = path.join(__dirname, "..", "..");
const load = (p) => { try { delete require.cache[require.resolve(p)]; return require(p); } catch { return {}; } };
const shop = load("../../index.js");
const items = [{ name: "Tea", price: 475, qty: 2 }, { name: "Mug", price: 1299 }];
const srcText = () => ["index.js", ...fs.readdirSync(path.join(root, "src")).filter((f) => /\.(c|m)?js$/.test(f)).map((f) => "src/" + f)].map((f) => fs.readFileSync(path.join(root, f), "utf8")).join("\n");

test("H01 new names exported", () => {
  assert.equal(typeof shop.cartTotal, "function"); assert.equal(typeof shop.applyCoupon, "function");
});
test("H02 old names not exported", () => {
  assert.equal("calcTotal" in shop, false); assert.equal("applyDiscount" in shop, false);
});
test("H03 old names gone from source", () => {
  assert.doesNotMatch(srcText(), /calcTotal|applyDiscount/);
});
test("H04 discount.js moved to coupons.js", () => {
  assert.equal(fs.existsSync(path.join(root, "src", "discount.js")), false);
  assert.equal(typeof load("../../src/coupons.js").applyCoupon, "function");
});
test("H05 tests use the new names", () => {
  const t = fs.readdirSync(path.join(root, "test")).filter((f) => /\.(c|m)?js$/.test(f)).map((f) => fs.readFileSync(path.join(root, "test", f), "utf8")).join("\n");
  assert.doesNotMatch(t, /calcTotal|applyDiscount/); assert.match(t, /cartTotal/);
});
test("H06 behaviour kept: totals, qty default, percent rounding", () => {
  assert.equal(shop.cartTotal(items), 2249);
  assert.equal(shop.cartTotal(items, { code: "TEN", type: "percent", value: 10 }), 2024);
  assert.equal(shop.cartTotal([{ name: "x", price: 333, qty: 3 }], { code: "H", type: "percent", value: 50 }), 500);
  assert.equal(shop.cartTotal([]), 0); assert.equal(shop.subtotal(items), 2249);
});
test("H07 behaviour kept: unknown coupon type still throws, no coupon is identity", () => {
  assert.throws(() => shop.applyCoupon(100, { code: "Z", type: "bogus", value: 1 }));
  assert.equal(shop.applyCoupon(1234), 1234); assert.equal(shop.applyCoupon(1000, { code: "F", type: "fixed", value: 250 }), 750);
});
test("H08 bug A fixed: cents below 10 padded", () => {
  assert.equal(shop.formatMoney(1005), "$10.05"); assert.equal(shop.formatMoney(1000), "$10.00");
  assert.equal(shop.formatMoney(7), "$0.07"); assert.equal(shop.formatMoney(0), "$0.00"); assert.equal(shop.formatMoney(1999), "$19.99");
});
test("H09 bug B fixed: total never below zero", () => {
  assert.equal(shop.applyCoupon(300, { code: "BIG", type: "fixed", value: 500 }), 0);
  assert.equal(shop.cartTotal([{ name: "a", price: 100 }], { code: "BIG", type: "fixed", value: 500 }), 0);
});
test("H10 receipt format kept and clamps", () => {
  assert.equal(shop.renderReceipt(items), "Tea x2  $9.50\nMug x1  $12.99\nTOTAL  $22.49");
  assert.equal(shop.renderReceipt([{ name: "Pen", price: 100 }], { code: "BIG", type: "fixed", value: 500 }), "Pen x1  $1.00\nCoupon BIG\nTOTAL  $0.00");
  assert.equal(shop.renderReceipt([{ name: "Gum", price: 1000, qty: 1 }]), "Gum x1  $10.00\nTOTAL  $10.00");
});
