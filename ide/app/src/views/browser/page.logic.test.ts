// The pure helpers of the page script (src-tauri/src/browser/page.js), the one file Rust injects into pages
// and the demo build runs against its frame. Loaded here in a plain VM context: no DOM needed.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

const src = readFileSync(new URL("../../../src-tauri/src/browser/page.js", import.meta.url), "utf8");
const lh = runInNewContext(`${src}\n({ lhCleanSnippet, lhBuildSelector, lhLabel, lhStableId, lhStableClass })`, { window: {} }) as {
  lhCleanSnippet(html: string, max?: number): string;
  lhBuildSelector(chain: unknown[], isUnique: (s: string) => boolean): string;
  lhLabel(n: unknown, w: number, h: number): string;
  lhStableId(id: string): boolean;
  lhStableClass(c: string): boolean;
};

const node = (tag: string, extra: Record<string, unknown> = {}) => ({ tag, id: "", testid: "", classes: [], nth: 1, count: 1, ...extra });

test("cleanSnippet strips scripts, inline handlers and javascript: links", () => {
  const html = `<div onclick="steal()" class="a"><script>alert(1)</script><a href="javascript:evil()" onmouseover='x()'>Go</a><img src=x onerror=boom><style>.a{}</style></div>`;
  const out = lh.lhCleanSnippet(html, 1500);
  assert.equal(out, `<div class="a"><a href="#">Go</a><img src=x></div>`);
  assert.ok(!/script|onclick|onerror|onmouseover|javascript:/i.test(out));
});

test("cleanSnippet bounds the length and shortens big data addresses", () => {
  const out = lh.lhCleanSnippet(`<p>${"word ".repeat(1000)}</p>`, 1500);
  assert.equal(out.length, 1500);
  assert.ok(out.endsWith("…"));
  const img = lh.lhCleanSnippet(`<img src="data:image/png;base64,${"A".repeat(500)}">`);
  assert.equal(img, `<img src="data:…">`);
  assert.equal(lh.lhCleanSnippet("  a \n\n  b  "), "a b");
});

test("buildSelector prefers data-testid, then a stable id", () => {
  const all = () => true;
  assert.equal(lh.lhBuildSelector([node("button", { testid: "start", id: "go", classes: ["primary"] })], all), `[data-testid="start"]`);
  assert.equal(lh.lhBuildSelector([node("button", { id: "go", classes: ["primary"] })], all), "#go");
  assert.equal(lh.lhBuildSelector([node("button", { id: "react-123456", classes: ["primary"] })], all), "button.primary", "framework ids are skipped");
});

test("buildSelector walks up to a short path anchored on the nearest testid", () => {
  const chain = [
    node("button", { classes: ["primary"], nth: 2, count: 3 }),
    node("div", { classes: ["card"] }),
    node("section", { testid: "plans" }),
    node("body"),
  ];
  const unique = new Set([`[data-testid="plans"] div.card > button.primary:nth-of-type(2)`]);
  assert.equal(lh.lhBuildSelector(chain, (s) => unique.has(s)), `[data-testid="plans"] div.card > button.primary:nth-of-type(2)`);
  const none = lh.lhBuildSelector(chain, () => false);
  assert.ok(none.endsWith("button.primary:nth-of-type(2)"), none);
});

test("generated class names and ids are not used", () => {
  assert.equal(lh.lhStableClass("primary"), true);
  assert.equal(lh.lhStableClass("css-1x2y3z"), false);
  assert.equal(lh.lhStableClass("svelte-abc123"), false);
  assert.equal(lh.lhStableClass("sc-AxjAm9"), false);
  assert.equal(lh.lhStableId(":r1:"), false);
  assert.equal(lh.lhStableId("pricing"), true);
  assert.equal(lh.lhBuildSelector([node("div", { classes: ["css-1x2y3z", "hero"] })], () => true), "div.hero");
});

test("label shows tag, classes and size", () => {
  assert.equal(lh.lhLabel(node("button", { classes: ["primary", "big"] }), 120.4, 32), "button.primary.big · 120×32");
});
