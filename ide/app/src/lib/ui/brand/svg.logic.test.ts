import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { parseLogo, unsafeReason } from "./svg.logic.ts";

const dir = fileURLToPath(new URL("./", import.meta.url));
const files = readdirSync(dir).filter((f) => f.endsWith(".svg"));

test("the four logo files are there and every one is a plain logo", () => {
  assert.deepEqual(files.sort(), ["api.svg", "claude.svg", "codex.svg", "generic.svg"]);
  for (const f of files) {
    const raw = readFileSync(dir + f, "utf8");
    assert.equal(unsafeReason(raw), null, `${f} is refused: ${unsafeReason(raw)}`);
    const parsed = parseLogo(raw);
    assert.ok(parsed.paths.length >= 1, f);
    assert.match(parsed.viewBox, /^[-\d. ]+$/, f);
  }
});

test("the real marks keep their shape data", () => {
  const claude = parseLogo(readFileSync(dir + "claude.svg", "utf8"));
  assert.equal(claude.viewBox, "0 0 24 24");
  assert.ok(claude.paths[0].d.startsWith("m4.7144 15.9555"));
  const codex = parseLogo(readFileSync(dir + "codex.svg", "utf8"));
  assert.equal(codex.fillRule, "evenodd", "the rule is on the root: without it the arrow and the bar fill in instead of cutting out");
  assert.equal(codex.paths[0].fillRule, undefined);
  assert.equal(codex.paths[0].clipRule, "evenodd");
  assert.ok(codex.paths[0].d.length > 500);
});

test("anything that could run code or load something is refused", () => {
  const wrap = (inner: string, root = 'xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"') => `<svg ${root}>${inner}</svg>`;
  const bad: Array<[string, string]> = [
    [wrap('<script>alert(1)</script><path d="M0 0h1v1z"/>'), "script"],
    [wrap('<path d="M0 0h1v1z" onclick="x()"/>'), "event handler"],
    [wrap('<path d="M0 0h1v1z"/>', 'viewBox="0 0 24 24" onload="x()"'), "event handler"],
    [wrap('<a href="https://evil.test"><path d="M0 0h1v1z"/></a>'), "link"],
    [wrap('<use xlink:href="#a"/>'), "link"],
    [wrap('<image href="https://evil.test/x.png"/>'), "link"],
    [wrap('<path d="M0 0h1v1z" fill="url(https://evil.test/p)"/>'), "url"],
    [wrap('<foreignObject><div/></foreignObject>'), "foreignobject"],
    [wrap('<style>path{fill:red}</style><path d="M0 0h1v1z"/>'), "style"],
    [wrap('<path d="M0 0h1v1z" style="fill:red"/>'), "path attribute style"],
    [wrap('<path d="M0 0h1v1z"/>', 'viewBox="0 0 24 24" style="background:url(x)"'), "url"],
    [`<?xml version="1.0"?>${wrap('<path d="M0 0h1v1z"/>')}`, "processing"],
    [`<!DOCTYPE svg [<!ENTITY a "b">]>${wrap('<path d="M0 0h1v1z"/>')}`, "doctype"],
    [wrap('<!-- hi --><path d="M0 0h1v1z"/>'), "comment"],
    [wrap('<path d="M0 0h1v1z" data-x="javascript:alert(1)"/>'), "javascript"],
    ["<div>not an svg</div>", "div"],
  ];
  for (const [raw, what] of bad) {
    assert.notEqual(unsafeReason(raw), null, `should refuse: ${what}`);
    assert.throws(() => parseLogo(raw), /refused/, what);
  }
});

test("a simple logo is accepted and parsed", () => {
  const p = parseLogo('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><title>x</title><path fill-rule="evenodd" d="M0 0h5v5z"/><path d="M5 5h5v5z"/></svg>');
  assert.equal(p.viewBox, "0 0 10 10");
  assert.equal(p.fillRule, undefined);
  assert.deepEqual(p.paths, [{ d: "M0 0h5v5z", fillRule: "evenodd", clipRule: undefined }, { d: "M5 5h5v5z", fillRule: undefined, clipRule: undefined }]);
});
