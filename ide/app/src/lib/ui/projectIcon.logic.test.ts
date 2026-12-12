import { test } from "node:test";
import assert from "node:assert/strict";
import { hueFor, initials } from "./projectIcon.logic.ts";

test("initials", () => {
  assert.equal(initials("demo-shop"), "DS");
  assert.equal(initials("ledger"), "LE");
  assert.equal(initials("My App 2"), "MA");
  assert.equal(initials("--"), "?");
});

test("hue is stable and in range", () => {
  assert.equal(hueFor("demo-shop"), hueFor("demo-shop"));
  for (const s of ["a", "pricing-lab", "ledger-tools", "x".repeat(50)]) {
    const h = hueFor(s);
    assert.ok(h >= 0 && h < 360 && h % 30 === 0);
  }
  assert.notEqual(new Set(["demo-shop", "pricing-lab", "ledger-tools", "api", "web"].map(hueFor)).size, 1);
});
