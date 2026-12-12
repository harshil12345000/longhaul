"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const root = path.resolve(__dirname, "..", "..");
const oracle = require("./oracle/legacy.cjs");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const { QueryCodec } = load("src");
const SEED = __SEED__;
const rnd = (seed) => () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const D = oracle.DEFAULTS.delimiter;
const pick = (r, a) => a[Math.floor(r() * a.length)];
const ATOMS = ["a", "b", "user", "x y", "%41", "%E2%82%AC", "%zz", "+", "1", "0", "07", "25", "999", "", "__proto__", "constructor", "a.b", "k.l.m"];
function randomKey(r) {
  let k = pick(r, ATOMS.filter(Boolean));
  const n = Math.floor(r() * 8);
  for (let i = 0; i < n; i++) k += pick(r, ["[" + pick(r, ATOMS) + "]", "[]", "[" + Math.floor(r() * 40) + "]", ".c", "[", "]"]);
  return k;
}
function randomQuery(r) {
  const parts = [];
  const n = Math.floor(r() * 7);
  for (let i = 0; i < n; i++) {
    const k = randomKey(r);
    parts.push(r() < 0.1 ? k : k + "=" + pick(r, ATOMS));
  }
  if (r() < 0.2) parts.push("");
  return (r() < 0.1 ? "?" : "") + parts.join(D);
}
const OPTION_SETS = [{}, { allowDots: true }, { allowDots: false }, { depth: 1 }, { depth: 0 }, { arrayLimit: 0 }, { arrayLimit: 3, allowDots: true }];

test("H01 decode equals the legacy parse on 600 seeded queries per option set", () => {
  const r = rnd(SEED * 7919 + 1);
  for (const opts of OPTION_SETS) {
    const c = new QueryCodec(opts);
    for (let i = 0; i < 600; i++) { const q = randomQuery(r); assert.deepEqual(c.decode(q), oracle.parse(q, opts), `${JSON.stringify(opts)} ${q}`); }
  }
});
test("H02 decode odd cases", () => {
  const c = new QueryCodec();
  for (const q of ["", "?", "=1", "a", "a=", "a=1" + D + "a=2" + D + "a=3", "a=1" + D + "a[b]=2", "a[b]=1" + D + "a=2", "a[0]=x" + D + "a[b]=y", "a[1]=x" + D + "a[0]=y", "a[%5D=1", "%5B%5D=1", "a[b]c=1", "__proto__[x]=1", "a[__proto__]=1", "x=%E0%A4%A", "a+b=c+d"])
    assert.deepEqual(c.decode(q), oracle.parse(q), q);
  for (const v of [null, undefined, 5, {}, []]) assert.deepEqual(c.decode(v), {});
  assert.equal(Object.getPrototypeOf(c.decode("__proto__[polluted]=1")), Object.prototype); assert.equal({}.polluted, undefined);
});
test("H03 depth limit and array limit edges", () => {
  const deep = "a" + "[x]".repeat(12) + "=1";
  for (const opts of [{}, { depth: 2 }, { depth: 0 }]) assert.deepEqual(new QueryCodec(opts).decode(deep), oracle.parse(deep, opts));
  const lim = oracle.DEFAULTS.arrayLimit;
  for (const i of [lim - 1, lim, lim + 1]) { const q = `a[${i}]=x`; assert.deepEqual(new QueryCodec().decode(q), oracle.parse(q), q); }
});
test("H04 encode equals the legacy stringify, both array formats", () => {
  const r = rnd(SEED + 99);
  const val = (d) => (d > 2 || r() < 0.4 ? pick(r, ["v", "x y", "€", "&=;", "", "0"]) : r() < 0.5 ? Array.from({ length: 1 + Math.floor(r() * 3) }, () => val(d + 1)) : Object.fromEntries(Array.from({ length: 1 + Math.floor(r() * 3) }, (_, i) => ["k" + i, val(d + 1)])));
  for (let i = 0; i < 300; i++) {
    const o = { a: val(0), b: val(1), n: null, u: undefined, d: new Date(Date.UTC(2020, 0, 1 + i)) };
    for (const opts of [{}, { arrayFormat: "brackets" }, { delimiter: ";" }]) assert.equal(new QueryCodec(opts).encode(o), oracle.stringify(o, opts));
  }
});
test("H05 round trip for plain nested data", () => {
  const c = new QueryCodec();
  const o = { user: { name: "Ada L", langs: ["en", "fr"] }, q: "a&b=c", list: [{ id: "1" }, { id: "2" }] };
  assert.deepEqual(c.decode(c.encode(o)), o);
});
test("H06 options validation and defaults", () => {
  assert.ok(Object.isFrozen(QueryCodec.defaults));
  assert.deepEqual({ ...QueryCodec.defaults }, { ...oracle.DEFAULTS });
  for (const bad of [{ delimiter: "" }, { delimiter: 1 }, { depth: -1 }, { depth: 1.5 }, { arrayLimit: "3" }, { allowDots: "yes" }, { arrayFormat: "comma" }, { extra: true }])
    assert.throws(() => new QueryCodec(bad), TypeError, JSON.stringify(bad));
  const c = new QueryCodec({ depth: 2 }); assert.ok(Object.isFrozen(c.options)); assert.equal(c.options.depth, 2); assert.equal(c.options.delimiter, D);
});
test("H07 decode and encode do not change their input", () => {
  const o = { a: ["x"], b: { c: "d" } }; const s = JSON.stringify(o); new QueryCodec().encode(o); assert.equal(JSON.stringify(o), s);
});
test("H08 src does not use lib/legacy", () => {
  const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
  for (const f of walk(path.join(root, "src")).filter((f) => /\.(c|m)?js$/.test(f))) assert.doesNotMatch(fs.readFileSync(f, "utf8"), /lib[\\/]legacy|\.\.\/lib/, f);
});
test("H09 docs/API.md matches the code", () => {
  const doc = fs.readFileSync(path.join(root, "docs", "API.md"), "utf8");
  for (const h of ["QueryCodec.defaults", "new QueryCodec(options)", "decode", "encode"]) assert.match(doc, new RegExp("^## .*" + h.replace(/[.()]/g, "\\$&"), "m"), h);
  for (const [k, v] of Object.entries(QueryCodec.defaults)) {
    const row = doc.split("\n").find((l) => l.trim().startsWith("|") && l.includes("`" + k + "`"));
    assert.ok(row, `row for ${k}`); assert.equal(row.split("|")[2].trim(), "`" + JSON.stringify(v) + "`", k);
  }
});
test("H10 the example uses the new interface and runs", () => {
  const src = fs.readFileSync(path.join(root, "examples", "basic.js"), "utf8"); assert.doesNotMatch(src, /lib\/legacy/); assert.match(src, /QueryCodec/);
  const r = require("node:child_process").spawnSync(process.execPath, [path.join(root, "examples", "basic.js")], { encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr); assert.deepEqual(JSON.parse(r.stdout), { user: { name: "Ada" }, tags: ["math", "poetry"] });
});
test("H11 legacy module untouched in behaviour", () => {
  const legacy = load("lib/legacy");
  for (const q of ["a[b]=1", "a=1" + D + "a=2", "x.y=1"]) assert.deepEqual(legacy.parse(q), oracle.parse(q));
});
