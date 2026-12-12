"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const qs = require("../lib/legacy");
const D = qs.DEFAULTS.delimiter;

test("legacy parse nested", () => {
  assert.deepEqual(qs.parse("a[b]=1" + D + "a[c]=2"), { a: { b: "1", c: "2" } });
});
test("legacy stringify", () => {
  assert.equal(qs.stringify({ a: ["x", "y"] }), "a%5B0%5D=x" + D + "a%5B1%5D=y");
});
test("legacy parseAsync", (t, done) => {
  qs.parseAsync("a=1", (err, v) => {
    assert.equal(err, null);
    assert.deepEqual(v, { a: "1" });
    done();
  });
});
