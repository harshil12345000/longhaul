"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");
const root = path.resolve(__dirname, "..", "..");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const { slugify, unslugify } = load("src/slug.js");

test("H01 exact slugs (no case or punctuation encoding)", () => {
  assert.equal(slugify("Hello World"), "hello-world"); assert.equal(slugify("HELLO, World!"), "hello-world");
  assert.equal(slugify("  --Rock & Roll--  "), "rock-roll"); assert.equal(slugify("v2.0 Release"), "v2-0-release");
});
test("H02 accents removed", () => {
  assert.equal(slugify("Crème Brûlée"), "creme-brulee"); assert.equal(slugify("Ångström Über"), "angstrom-uber");
});
test("H03 only a-z 0-9 and dash, never at the ends", () => {
  for (const t of ["A/B?C", "x__y", "Ünïcødé ☃ snow", "100% Pure!", "--a--"]) {
    const s = slugify(t); assert.match(s, /^[a-z0-9]+(-[a-z0-9]+)*$/, t);
  }
});
test("H04 cut at 60 on a dash boundary", () => {
  const s = slugify("word ".repeat(30)); assert.ok(s.length <= 60); assert.match(s, /^(word-)*word$/); assert.equal(s.length, 59);
  assert.equal(slugify("a".repeat(70)), "a".repeat(60));
});
test("H05 invalid input throws TypeError", () => {
  for (const t of ["", "   ", "!!!", null, 42]) assert.throws(() => slugify(t), TypeError, String(t));
});
test("H06 unslugify and the round trip where it can hold", () => {
  assert.equal(unslugify("a-b-c"), "a b c");
  for (const t of ["hello world", "abc", "v2 0 release"]) assert.equal(unslugify(slugify(t)), t);
});
