"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { QueryCodec } = require("../src");
const D = QueryCodec.defaults.delimiter;

test("decode simple pairs", () => {
  assert.deepEqual(new QueryCodec().decode("a=1" + D + "b=two"), { a: "1", b: "two" });
});
test("decode nested and arrays", () => {
  assert.deepEqual(new QueryCodec().decode("u[name]=Ada" + D + "t[]=x" + D + "t[]=y"), { u: { name: "Ada" }, t: ["x", "y"] });
});
test("encode round trip", () => {
  const c = new QueryCodec();
  assert.deepEqual(c.decode(c.encode({ a: { b: "c" } })), { a: { b: "c" } });
});
test("unknown option throws", () => {
  assert.throws(() => new QueryCodec({ nope: 1 }), TypeError);
});
