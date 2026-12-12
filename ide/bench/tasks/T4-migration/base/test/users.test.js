"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { migrate } = require("../src/migrate.js");
const { findByEmail } = require("../src/users.js");

test("migrate splits the name", () => {
  const v2 = migrate({ version: 1, users: [{ id: 1, name: "Ada Lovelace", email: "Ada@Example.com" }] });
  assert.equal(v2.version, 2);
  assert.deepEqual(v2.users[0], { id: 1, firstName: "Ada", lastName: "Lovelace", email: "ada@example.com", tags: [] });
});

test("findByEmail ignores case", () => {
  const store = { version: 2, users: [{ id: 1, firstName: "A", lastName: "B", email: "a@b.example", tags: [] }] };
  assert.equal(findByEmail(store, "A@B.example").id, 1);
});
