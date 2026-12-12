"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const load = (p) => { try { return require(p); } catch { return {}; } };
const { LRUCache } = load("../../src/lru.js");
const { CacheError } = load("../../src/errors.js");
const { toJSON, fromJSON } = load("../../src/serialize.js");
const clock = () => { let t = 1000; const f = () => t; f.tick = (d) => { t += d; }; return f; };

test("H01 CacheError shape", () => {
  const e = new CacheError("EKEY", "bad key");
  assert.ok(e instanceof CacheError && e instanceof Error);
  assert.equal(e.name, "CacheError"); assert.equal(e.code, "EKEY"); assert.equal(e.message, "bad key");
});
test("H02 maxSize validation", () => {
  for (const m of [undefined, 0, -1, 1.5, "3", NaN]) assert.throws(() => new LRUCache({ maxSize: m }), (e) => e instanceof CacheError && e.code === "EINVAL", String(m));
  assert.ok(new LRUCache({ maxSize: 1 }));
});
test("H03 ttlMs validation", () => {
  assert.throws(() => new LRUCache({ maxSize: 2, ttlMs: -5 }), (e) => e instanceof CacheError && e.code === "EINVAL");
  assert.throws(() => new LRUCache({ maxSize: 2, ttlMs: "10" }), (e) => e instanceof CacheError && e.code === "EINVAL");
});
test("H04 has does not refresh recency nor count", () => {
  const c = new LRUCache({ maxSize: 2 });
  c.set("a", 1).set("b", 2);
  assert.equal(c.has("a"), true);
  c.set("c", 3);
  assert.equal(c.has("a"), false);
  assert.deepEqual([c.stats().hits, c.stats().misses], [0, 0]);
});
test("H05 default ttl expiry boundary uses now() >= t + d", () => {
  const now = clock(); const c = new LRUCache({ maxSize: 5, ttlMs: 100, now });
  c.set("a", 1); now.tick(99); assert.equal(c.get("a"), 1); now.tick(1); assert.equal(c.get("a"), undefined);
});
test("H06 per-entry ttl overrides, 0 means never", () => {
  const now = clock(); const c = new LRUCache({ maxSize: 5, ttlMs: 100, now });
  c.set("forever", 1, { ttlMs: 0 }); c.set("short", 2, { ttlMs: 10 }); c.set("dflt", 3);
  now.tick(50);
  assert.equal(c.get("short"), undefined); assert.equal(c.get("dflt"), 3);
  now.tick(1e6);
  assert.equal(c.get("forever"), 1); assert.equal(c.get("dflt"), undefined);
});
test("H07 size and keys skip expired, keys in LRU order", () => {
  const now = clock(); const c = new LRUCache({ maxSize: 5, now });
  c.set("a", 1).set("b", 2, { ttlMs: 10 }).set("c", 3); c.get("a");
  assert.deepEqual(c.keys(), ["b", "c", "a"]);
  now.tick(10);
  assert.equal(c.size, 2); assert.deepEqual(c.keys(), ["c", "a"]);
});
test("H08 stats counts hits misses evictions expired", () => {
  const now = clock(); const c = new LRUCache({ maxSize: 2, now });
  c.set("a", 1).set("b", 2, { ttlMs: 5 });
  c.get("a"); c.get("zz"); now.tick(5); c.get("b"); c.set("c", 3).set("d", 4);
  assert.deepEqual(c.stats(), { hits: 1, misses: 2, evictions: 1, expired: 1, size: 2 });
});
test("H09 onEvict reasons, not for delete, clear or overwrite", () => {
  const now = clock(); const calls = [];
  const c = new LRUCache({ maxSize: 2, now, onEvict: (k, v, r) => calls.push([k, v, r]) });
  c.set("a", 1).set("a", 11).set("b", 2, { ttlMs: 5 }); c.delete("a"); c.set("x", 9); c.set("y", 8);
  now.tick(5); c.clear(); c.set("e", 1, { ttlMs: 1 }); now.tick(1); c.has("e");
  assert.deepEqual(calls, [["b", 2, "capacity"], ["e", 1, "expired"]]);
});
test("H10 prune returns count and counts expired once", () => {
  const now = clock(); const c = new LRUCache({ maxSize: 5, now });
  c.set("a", 1, { ttlMs: 5 }).set("b", 2, { ttlMs: 5 }).set("c", 3);
  now.tick(5);
  assert.equal(c.prune(), 2); assert.equal(c.prune(), 0); c.get("a");
  assert.equal(c.stats().expired, 2); assert.equal(c.stats().misses, 1);
});
test("H11 delete and clear keep stats", () => {
  const c = new LRUCache({ maxSize: 3 });
  c.set("a", 1); c.get("a");
  assert.equal(c.delete("a"), true); assert.equal(c.delete("a"), false);
  c.set("b", 2); c.clear(); assert.equal(c.size, 0); assert.equal(c.stats().hits, 1);
});
test("H12 toJSON order, expiresAt and skipping expired", () => {
  const now = clock(); const c = new LRUCache({ maxSize: 4, now });
  c.set("a", 1).set("b", { x: 1 }, { ttlMs: 50 }).set("c", 3, { ttlMs: 5 }); c.get("a");
  now.tick(5);
  assert.deepEqual(toJSON(c), { maxSize: 4, entries: [["b", { x: 1 }, 1050], ["a", 1, null]] });
});
test("H13 toJSON rejects non-string keys", () => {
  const c = new LRUCache({ maxSize: 4 }); c.set(1, "x");
  assert.throws(() => toJSON(c), (e) => e instanceof CacheError && e.code === "EKEY");
});
test("H14 fromJSON round trip keeps order and expiry", () => {
  const now = clock();
  const c = fromJSON({ maxSize: 2, entries: [["a", 1, null], ["b", 2, 1010], ["old", 0, 900]] }, { now });
  assert.deepEqual(c.keys(), ["a", "b"]);
  c.set("z", 26);
  assert.equal(c.has("a"), false);
  now.tick(10); assert.equal(c.get("b"), undefined);
});
test("H15 fromJSON rejects malformed input", () => {
  for (const bad of [null, 5, {}, { maxSize: 2 }, { maxSize: 2, entries: {} }, { maxSize: 2, entries: [["a", 1]] }, { entries: [] }])
    assert.throws(() => fromJSON(bad), (e) => e instanceof CacheError && e.code === "EFORMAT", JSON.stringify(bad));
});
