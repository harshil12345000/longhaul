"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { slugify, unslugify } = require("../src/slug.js");

test("basic slug", () => {
  assert.equal(slugify("Hello World"), "hello-world");
});
test("unslugify", () => {
  assert.equal(unslugify("hello-world"), "hello world");
});
