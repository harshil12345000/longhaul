import { test } from "node:test";
import assert from "node:assert/strict";
import { fuzzy, rank } from "./palette.logic.ts";

const items = [
  { id: "go.chat", title: "Go to Chat", section: "Views" },
  { id: "go.runs", title: "Go to Runs", section: "Views" },
  { id: "theme", title: "Switch to light theme", section: "Actions", keywords: ["appearance", "dark"] },
  { id: "dock", title: "Toggle dock", section: "Actions", keywords: ["terminal", "panel"] },
  { id: "run.new", title: "Start a new run", section: "Run" },
];

test("fuzzy matches a subsequence and reports ranges", () => {
  const m = fuzzy("tgd", "Toggle dock");
  assert.ok(m);
  assert.deepEqual(m.ranges, [[0, 1], [2, 3], [7, 8]]);
  assert.equal(fuzzy("xyz", "Toggle dock"), null);
});

test("contiguous and word start matches score higher", () => {
  const a = fuzzy("dock", "Toggle dock")!;
  const b = fuzzy("dock", "Download cookies")!;
  assert.ok(a.score > b.score, `${a.score} > ${b.score}`);
});

test("empty query shows recent first then sections in order", () => {
  const groups = rank(items, "", ["dock", "missing"]);
  assert.deepEqual(groups.map((g) => g.section), ["Recent", "Views", "Actions", "Run"]);
  assert.deepEqual(groups[0].items.map((i) => i.item.id), ["dock"]);
  assert.equal(groups[2].items.some((i) => i.item.id === "dock"), false, "recent items are not repeated");
});

test("query ranks best match first and matches keywords", () => {
  const g = rank(items, "run", []);
  assert.equal(g[0].items[0].item.id, "go.runs");
  const k = rank(items, "terminal", []);
  assert.equal(k.length, 1);
  assert.equal(k[0].items[0].item.id, "dock");
  assert.deepEqual(k[0].items[0].ranges, []);
  assert.deepEqual(rank(items, "zzzz", []), []);
});

test("a keyword prefix beats a scattered title match", () => {
  const list = [
    { id: "gallery", title: "Go to Design gallery", section: "Go to" },
    { id: "side", title: "Hide sidebar", section: "Layout", keywords: ["toggle", "panel"] },
  ];
  const g = rank(list, "tog", []);
  assert.equal(g[0].items[0].item.id, "side");
});
