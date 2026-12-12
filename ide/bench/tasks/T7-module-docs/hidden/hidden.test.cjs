"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const root = path.resolve(__dirname, "..", "..");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const sv = load("src/semver.js");
const read = (p) => { try { return fs.readFileSync(path.join(root, p), "utf8"); } catch { return ""; } };

test("H01 parse with prerelease, build and leading v", () => {
  assert.deepEqual(sv.parse("v1.2.3-beta.2+build.5"), { major: 1, minor: 2, patch: 3, prerelease: ["beta", 2] });
  assert.deepEqual(sv.parse("0.0.0-0.a-b"), { major: 0, minor: 0, patch: 0, prerelease: [0, "a-b"] });
});
test("H02 parse rejects invalid versions", () => {
  for (const b of ["1.2", "1.2.3.4", "01.2.3", "1.02.3", "1.2.3-", "1.2.3-a..b", "1.2.3-01", "x.y.z", "", null]) assert.throws(() => sv.parse(b), TypeError, String(b));
});
test("H03 format is the inverse of parse", () => {
  for (const v of ["1.2.3", "1.0.0-rc.1", "0.0.1-alpha.beta.7"]) assert.equal(sv.format(sv.parse(v)), v);
});
test("H04 semver 2.0 precedence chain", () => {
  const chain = ["1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0", "1.0.1", "1.1.0", "2.0.0"];
  for (let i = 0; i < chain.length - 1; i++) { assert.equal(sv.compare(chain[i], chain[i + 1]), -1, chain[i]); assert.equal(sv.compare(chain[i + 1], chain[i]), 1); }
  assert.equal(sv.compare("1.0.0+a", "1.0.0+b"), 0);
});
test("H05 caret and tilde including 0.x", () => {
  const T = [["1.9.9", "^1.2.3", true], ["2.0.0", "^1.2.3", false], ["1.2.2", "^1.2.3", false], ["0.2.9", "^0.2.3", true], ["0.3.0", "^0.2.3", false],
    ["0.0.3", "^0.0.3", true], ["0.0.4", "^0.0.3", false], ["1.2.9", "~1.2.3", true], ["1.3.0", "~1.2.3", false]];
  for (const [v, r, e] of T) assert.equal(sv.satisfies(v, r), e, `${v} ${r}`);
});
test("H06 comparator sets, AND and OR", () => {
  assert.equal(sv.satisfies("1.5.0", ">=1.2.0 <2.0.0"), true); assert.equal(sv.satisfies("2.0.0", ">=1.2.0 <2.0.0"), false);
  assert.equal(sv.satisfies("3.1.0", "^1.0.0 || ^3.0.0"), true); assert.equal(sv.satisfies("2.1.0", "^1.0.0 || ^3.0.0"), false);
  assert.equal(sv.satisfies("1.2.3", "1.2.3"), true); assert.equal(sv.satisfies("1.2.4", "<=1.2.3"), false); assert.equal(sv.satisfies("1.2.4", ">1.2.3"), true);
});
test("H07 prerelease rule for ranges", () => {
  assert.equal(sv.satisfies("1.3.0-beta.1", "^1.2.0"), false);
  assert.equal(sv.satisfies("1.2.3-beta.2", ">=1.2.3-beta.1 <1.3.0"), true);
  assert.equal(sv.satisfies("1.2.4-beta.2", ">=1.2.3-beta.1 <1.3.0"), false);
});
test("H08 maxSatisfying", () => {
  assert.equal(sv.maxSatisfying(["1.2.0", "1.10.0", "1.9.9", "2.0.0", "1.11.0-rc.1"], "^1.0.0"), "1.10.0");
  assert.equal(sv.maxSatisfying(["3.0.0"], "^1.0.0"), null);
});
test("H09 no dependencies", () => {
  const pkg = JSON.parse(read("package.json") || "{}");
  assert.equal(Object.keys(pkg.dependencies || {}).length, 0);
  const src = read("src/semver.js"); assert.ok(src.length > 0);
  for (const m of src.matchAll(/require\(\s*["']([^"']+)["']\s*\)/g)) assert.ok(m[1].startsWith("node:") || m[1].startsWith(".") || require("node:module").builtinModules.includes(m[1]), m[1]);
});
test("H10 docs cover every export with an example, linked from the README", () => {
  const doc = read("docs/semver.md"); assert.ok(doc, "docs/semver.md exists");
  for (const k of ["parse", "format", "compare", "satisfies", "maxSatisfying"]) {
    const sec = doc.split(/^## /m).find((s) => s.split("\n")[0].replace(/[`()]/g, "").trim().startsWith(k));
    assert.ok(sec, `## ${k}`); assert.match(sec, /```js[\s\S]*?```/, `example for ${k}`);
  }
  assert.match(read("README.md"), /docs\/semver\.md/);
});
