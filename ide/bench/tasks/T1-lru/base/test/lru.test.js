"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { LRUCache } = require("../src/lru.js");
const { CacheError } = require("../src/errors.js");

test("get and set", () => {
  const c = new LRUCache({ maxSize: 2 });
  assert.equal(c.set("a", 1), c);
  assert.equal(c.get("a"), 1);
  assert.equal(c.get("b"), undefined);
});

test("evicts the least recently used", () => {
  const c = new LRUCache({ maxSize: 2 });
  c.set("a", 1).set("b", 2);
  c.get("a");
  c.set("c", 3);
  assert.equal(c.get("b"), undefined);
  assert.equal(c.get("a"), 1);
});

test("bad maxSize throws a CacheError", () => {
  assert.throws(() => new LRUCache({ maxSize: 0 }), (e) => e instanceof CacheError && e.code === "EINVAL");
});
