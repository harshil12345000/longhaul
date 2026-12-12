import { test } from "node:test";
import assert from "node:assert/strict";
import {
  NO_FILTERS, ago, autoApprovable, confidenceWords, filterIds, isFiltered, learnedHeadline, matchesQuery, neighbourhood,
  neighbours, rank, useSummary, users, factToItem, givenSummary, graphFromFacts, kindOf, provenance, titleOf,
} from "./memory.logic.ts";
import type { Filters, MemoryItem, MemoryLink } from "./memory.logic.ts";

const NOW = Date.parse("2026-12-11T12:00:00Z");
const item = (id: string, over: Partial<MemoryItem> = {}): MemoryItem => ({
  id, type: "fact", title: id, text: `text of ${id}`, origin: { kind: "chat", label: "Fix checkout" },
  at: "2026-12-10T12:00:00Z", confidence: 0.9, uses: 1, usedBy: [], pinned: false, ...over,
});

// ---------------------------------------------------------------- filters and words

test("search needs every word somewhere in the item", () => {
  const it = item("a", { title: "Checkout API", text: "returns snake_case keys", tags: ["api"], file: "src/api/checkout.ts" });
  assert.ok(matchesQuery(it, "checkout snake"));
  assert.ok(matchesQuery(it, "CHECKOUT.ts"));
  assert.ok(!matchesQuery(it, "checkout camel"));
  assert.ok(matchesQuery(it, "   "));
});

test("filters by type, source, recency, user and staleness", () => {
  const items = [
    item("a", { type: "decision", origin: { kind: "you", label: "you" } }),
    item("b", { at: "2026-11-01T00:00:00Z", usedBy: [{ kind: "chat", id: "c1", title: "Cart", times: 2, at: "2026-12-01T00:00:00Z" }] }),
    item("c", { stale: { reason: "changed", at: "2026-12-11T00:00:00Z" } }),
  ];
  const f = (p: Partial<Filters>) => [...filterIds(items, { ...NO_FILTERS, ...p }, NOW)].sort();
  assert.deepEqual(f({}), ["a", "b", "c"]);
  assert.deepEqual(f({ types: new Set(["decision"]) }), ["a"]);
  assert.deepEqual(f({ source: "you" }), ["a"]);
  assert.deepEqual(f({ recent: "week" }), ["a", "c"]);
  assert.deepEqual(f({ usedBy: "c1" }), ["b"]);
  assert.deepEqual(f({ staleOnly: true }), ["c"]);
  assert.ok(!isFiltered(NO_FILTERS));
  assert.ok(isFiltered({ ...NO_FILTERS, staleOnly: true }));
});

test("rank puts pinned, then out of date, then most used first", () => {
  const r = rank([item("a", { uses: 50 }), item("b", { pinned: true }), item("c", { stale: { reason: "x", at: "" } }), item("d", { uses: 9 })]);
  assert.deepEqual(r.map((i) => i.id), ["b", "c", "a", "d"]);
});

test("neighbours read the relation from the selected side", () => {
  const items = [item("a"), item("b"), item("c")];
  const links: MemoryLink[] = [{ from: "a", to: "b", kind: "depends" }, { from: "c", to: "a", kind: "replaces" }, { from: "a", to: "zz", kind: "relates" }];
  const n = neighbours("a", items, links);
  assert.deepEqual(n.map((x) => [x.item.id, x.words]), [["b", "Depends on"], ["c", "Replaced by"]]);
  assert.deepEqual([...neighbourhood("a", links)].sort(), ["a", "b", "c", "zz"]);
});

test("users sums uses across items", () => {
  const u = (id: string, times: number) => ({ kind: "chat" as const, id, title: id, times, at: "" });
  const list = users([item("a", { usedBy: [u("x", 2), u("y", 1)] }), item("b", { usedBy: [u("y", 5)] })]);
  assert.deepEqual(list.map((x) => [x.id, x.times]), [["y", 6], ["x", 2]]);
});

test("plain words", () => {
  assert.equal(ago("2026-12-11T11:59:30Z", NOW), "just now");
  assert.equal(ago("2026-12-11T11:00:00Z", NOW), "1 h ago");
  assert.equal(ago("2026-12-10T10:00:00Z", NOW), "yesterday");
  assert.equal(ago("2026-12-05T12:00:00Z", NOW), "6 days ago");
  assert.equal(confidenceWords(0.92), "High, 92%");
  assert.equal(confidenceWords(0.4), "Low, 40%");
  assert.equal(learnedHeadline(1), "1 new thing learned");
  assert.equal(learnedHeadline(5), "5 new things learned");
  assert.equal(useSummary(item("a")), "Not used by an agent yet");
  assert.equal(
    useSummary(item("a", { uses: 7, usedBy: [{ kind: "chat", id: "1", title: "", times: 3, at: "" }, { kind: "job", id: "2", title: "", times: 4, at: "" }] })),
    "Used 7 times in 1 chat and 1 job",
  );
});

test("only facts with a checkable source can be auto approved", () => {
  assert.ok(autoApprovable(item("a", { origin: { kind: "file", label: "docs/api.md" } })));
  assert.ok(autoApprovable(item("a", { file: "src/cart.ts" })));
  assert.ok(!autoApprovable(item("a")));
  assert.ok(!autoApprovable(item("a", { type: "decision", file: "x" })));
});

test("memoryUsedIn lists what one chat used, most used first, and usedInLine sums it up", async () => {
  const { memoryUsedIn, usedInLine } = await import("./memory.logic.ts");
  const u = (id: string, times: number) => ({ kind: "chat" as const, id, title: `Chat ${id}`, times, at: "" });
  const items = [item("a", { usedBy: [u("c1", 1)] }), item("b", { usedBy: [u("c1", 5), u("c2", 1)] }), item("c")];
  assert.deepEqual(memoryUsedIn(items, "c1").map((i) => i.id), ["b", "a"]);
  assert.deepEqual(memoryUsedIn(items, "zz"), []);
  assert.equal(usedInLine(items[1]), "Used in Chat c1 and 1 more");
  assert.equal(usedInLine(items[0]), "Used in Chat c1");
  assert.equal(usedInLine(items[2]), "");
});

const fact = (id: string, over: Record<string, unknown> = {}) => ({
  id, text: "We use pnpm for every install. Never npm.", kind: "decision" as const, source: { type: "you" as const },
  created: NOW, confirmed: true, last_used: null, uses: 0, stale: false, read_only: false, ...over,
}) as Parameters<typeof factToItem>[0];

test("backend facts: confirmed ones are memory, unconfirmed ones wait for your OK", () => {
  const g = graphFromFacts("p", [fact("1"), fact("2", { confirmed: false, source: { type: "chat", chat_id: "0123456789abcdef" } })]);
  assert.deepEqual(g.items.map((i) => i.id), ["1"]);
  assert.deepEqual(g.pending.map((i) => i.id), ["2"]);
  assert.equal(g.autoApprove, false, "nothing is ever confirmed on its own");
  assert.equal(g.pending[0].origin.label, "Chat 01234567");
  assert.equal(g.items[0].title, "We use pnpm for every install");
  assert.equal(g.items[0].type, "decision");
});

test("provenance chips name the file with its hash, the chat, or you", () => {
  assert.equal(provenance({ source: { type: "file", path: "src/cart.ts", hash: "3f9a1c2deadbeef" } }).label, "src/cart.ts · 3f9a1c2");
  assert.equal(provenance({ source: { type: "you" } }).label, "You");
  const src = factToItem(fact("file:CLAUDE.md", { read_only: true, stale: true, text: "Headings: Rules", source: { type: "file", path: "CLAUDE.md", hash: "abc" } }));
  assert.equal(src.type, "source");
  assert.equal(src.title, "CLAUDE.md");
  assert.ok(src.readOnly);
  assert.match(src.stale!.reason, /CLAUDE\.md changed/);
  const global = factToItem(fact("file:~", { read_only: true, source: { type: "file", path: "~/.claude/CLAUDE.md", hash: "x" } }));
  assert.equal(global.file, undefined, "the global file is not opened in Files");
});

test("titles and kinds", () => {
  assert.equal(titleOf("Short. Then more."), "Short");
  assert.ok(titleOf("x".repeat(80)).length <= 56);
  assert.equal(kindOf("warning"), "warning");
  assert.equal(kindOf("summary"), "fact");
  assert.equal(givenSummary(item("a", { uses: 3 })), "Given to 3 chats as project memory");
  assert.equal(givenSummary(item("a", { uses: 0 })), "Not used by an agent yet");
});

// ---------------------------------------------------------------- the rail rule and the waiting strip

import { memoryUseful, waitingSplit, waitingTitle } from "./memory.logic.ts";

test("Memory is in the rail only when it holds a fact or something waits for your OK", () => {
  assert.equal(memoryUseful({ items: 0, pending: 0 }), false);
  assert.equal(memoryUseful({ items: 1, pending: 0 }), true);
  assert.equal(memoryUseful({ items: 0, pending: 3 }), true);
  assert.equal(memoryUseful({ items: 4, pending: 0, unavailable: true }), false, "a build without memory hides it");
  assert.equal(memoryUseful({ items: 4, pending: 0, error: true }), false);
  assert.equal(memoryUseful({ items: 0, pending: 0 }, true), true, "it does not vanish while you are on the page");
});

test("the waiting strip says how many and shows two inline", () => {
  assert.equal(waitingTitle(3), "Waiting for your OK (3)");
  assert.deepEqual(waitingSplit([1, 2, 3, 4, 5]), { inline: [1, 2], more: 3 });
  assert.deepEqual(waitingSplit([1]), { inline: [1], more: 0 });
});
