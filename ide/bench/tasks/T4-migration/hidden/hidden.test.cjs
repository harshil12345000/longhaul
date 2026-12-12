"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const root = path.resolve(__dirname, "..", "..");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const { migrate } = load("src/migrate.js");
const { loadStore } = load("src/store.js");
const users = load("src/users.js");
const idx = load("src/index.js");
const V1 = () => ({ version: 1, users: [
  { id: 1, name: "Ada Lovelace", email: "Ada@Example.com" },
  { id: 2, name: "Grace Brewster Hopper", email: "grace@navy.example" },
  { id: 5, name: "Plato", email: "PLATO@academy.example" } ] });
const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), "bench-t4-"));

test("H01 migrate v1 to v2, key order, one word names", () => {
  const v2 = migrate(V1());
  assert.equal(JSON.stringify(v2.users[1]), JSON.stringify({ id: 2, firstName: "Grace", lastName: "Brewster Hopper", email: "grace@navy.example", tags: [] }));
  assert.deepEqual(v2.users[2], { id: 5, firstName: "Plato", lastName: "", email: "plato@academy.example", tags: [] });
});
test("H02 migrate does not change its input and is idempotent", () => {
  const v1 = V1(); const copy = JSON.parse(JSON.stringify(v1));
  const a = migrate(v1); assert.deepEqual(v1, copy);
  const b = migrate(a); assert.deepEqual(b, a); assert.notEqual(b, a);
});
test("H03 unknown versions throw", () => {
  for (const v of [0, 3, "2", undefined]) assert.throws(() => migrate({ version: v, users: [] }), /unsupported version/);
});
test("H04 the command line rewrites a file and is safe to rerun", () => {
  const d = tmp(); const f = path.join(d, "u.json"); fs.writeFileSync(f, JSON.stringify(V1()));
  const r1 = spawnSync(process.execPath, [path.join(root, "src", "migrate.js"), f], { encoding: "utf8" });
  assert.equal(r1.status, 0, r1.stderr); assert.match(r1.stdout, /migrated 3 users/);
  const txt = fs.readFileSync(f, "utf8"); assert.ok(txt.endsWith("}\n")); assert.match(txt, /\n  "users"/);
  assert.equal(JSON.parse(txt).version, 2);
  const r2 = spawnSync(process.execPath, [path.join(root, "src", "migrate.js"), f], { encoding: "utf8" });
  assert.match(r2.stdout, /already v2/); assert.equal(fs.readFileSync(f, "utf8"), txt);
});
test("H05 the repository's own data file was migrated", () => {
  const d = JSON.parse(fs.readFileSync(path.join(root, "data", "users.json"), "utf8"));
  assert.equal(d.version, 2); assert.equal(d.users.length, 4);
  assert.deepEqual(d.users.map((u) => [u.firstName, u.lastName, u.email]), [["Ada", "Lovelace", "ada@example.com"], ["Grace", "Brewster Hopper", "grace@navy.example"], ["Plato", "", "plato@academy.example"], ["Alan", "Turing", "alan@bletchley.example"]]);
});
test("H06 loadStore migrates a v1 backup in memory only", () => {
  const d = tmp(); const f = path.join(d, "old.json"); const raw = JSON.stringify(V1()); fs.writeFileSync(f, raw);
  const s = loadStore(f); assert.equal(s.version, 2); assert.equal(s.users[0].firstName, "Ada");
  assert.equal(fs.readFileSync(f, "utf8"), raw);
});
test("H07 findByEmail ignores case both ways", () => {
  const s = migrate(V1());
  assert.equal(users.findByEmail(s, "PLATO@ACADEMY.EXAMPLE").id, 5); assert.equal(users.findByEmail(s, "nobody@x"), undefined);
});
test("H08 addUser uses max id plus one and lower case email", () => {
  const s = migrate(V1());
  const u = users.addUser(s, { firstName: "Kat", lastName: "Johnson", email: "Kat@NASA.example" });
  assert.deepEqual(u, { id: 6, firstName: "Kat", lastName: "Johnson", email: "kat@nasa.example", tags: [] });
});
test("H09 fullName", () => {
  assert.equal(users.fullName({ firstName: "Plato", lastName: "" }), "Plato");
  assert.equal(users.fullName({ firstName: "Ada", lastName: "Lovelace" }), "Ada Lovelace");
});
test("H10 addTag lower case, no duplicates, unknown id throws", () => {
  const s = migrate(V1());
  users.addTag(s, 1, "Math"); users.addTag(s, 1, "MATH"); users.addTag(s, 1, "poetry");
  assert.deepEqual(s.users[0].tags, ["math", "poetry"]);
  assert.throws(() => users.addTag(s, 99, "x"), Error);
});
test("H11 findByTag sorted by lastName then firstName", () => {
  const s = { version: 2, users: [
    { id: 1, firstName: "Zoe", lastName: "Adams", email: "z@x", tags: ["ops"] },
    { id: 2, firstName: "Amy", lastName: "Baker", email: "a@x", tags: ["ops"] },
    { id: 3, firstName: "Al", lastName: "Adams", email: "al@x", tags: ["ops"] },
    { id: 4, firstName: "Bo", lastName: "", email: "b@x", tags: ["dev"] } ] };
  assert.deepEqual(users.findByTag(s, "OPS").map((u) => u.id), [3, 1, 2]);
});
test("H12 index exports the whole API", () => {
  for (const k of ["loadStore", "saveStore", "findByEmail", "addUser", "fullName", "addTag", "findByTag"]) assert.equal(typeof idx[k], "function", k);
});
