import { test } from "node:test";
import assert from "node:assert/strict";
import { LEGEND, TRIM_MIN_TOKENS, canTrim, mainTool, markCard, markSize, markTitle } from "./heat.logic.ts";
import type { Item } from "./chat.logic.ts";

const tool = (name: string, result: string) => ({ kind: "tool" as const, tool: { id: name, name, inputJson: "{}", input: {}, done: true, result, isError: false, startedAt: 0, endedAt: 1 } });
const reply = (parts: unknown[]): Item => ({ kind: "assistant", key: "a1", messageId: "m", parts, streaming: false, model: "x" }) as Item;

test("the legend is one short line", () => {
  assert.equal(LEGEND, "Each mark is a message. Brighter = more of your context window.");
});

test("a mark names the heaviest tool in plain words", () => {
  const it = reply([tool("Grep", "a".repeat(40)), tool("Bash", "b".repeat(9000))]);
  assert.deepEqual(mainTool(it), { name: "Bash", count: 2 });
  assert.equal(markTitle({ kind: "tool output", label: "Tool output" }, mainTool(it)), "Tool output from Bash (2 tools)");
  assert.equal(markTitle({ kind: "file", label: "File contents" }, { name: "Read", count: 1 }), "File contents from Read");
  assert.equal(markTitle({ kind: "you", label: "Your message" }, null), "Your message");
  assert.equal(mainTool({ kind: "user", key: "u", text: "hi", images: 0, echoed: true }), null);
});

test("the size says tokens and the share of the window", () => {
  assert.equal(markSize(2700, 200_000), "2.7k tokens, 1.4% of your context window");
  assert.equal(markSize(120, 200_000), "120 tokens, under 0.1% of your context window");
  assert.equal(markSize(40_000, 200_000), "40k tokens, 20% of your context window");
  assert.equal(markSize(0, 200_000), "No tokens");
});

test("Trim is offered only for tool or file output of about 2k tokens or more, not twice", () => {
  assert.equal(TRIM_MIN_TOKENS, 2000);
  assert.equal(canTrim({ kind: "tool output", tokens: 2700 }, false), true);
  assert.equal(canTrim({ kind: "file", tokens: 2000 }, false), true);
  assert.equal(canTrim({ kind: "tool output", tokens: 1999 }, false), false);
  assert.equal(canTrim({ kind: "reply", tokens: 9000 }, false), false);
  assert.equal(canTrim({ kind: "you", tokens: 9000 }, false), false);
  assert.equal(canTrim({ kind: "tool output", tokens: 9000 }, true), false);
});

test("the card says honestly what Trim does and offers Compact only past half full", () => {
  const seg = { kind: "tool output" as const, label: "Tool output", tokens: 2700 };
  const c = markCard(seg, { tool: { name: "Bash", count: 1 }, windowTokens: 200_000, trimmed: false, contextFrac: 0.2 });
  assert.equal(c.title, "Tool output from Bash");
  assert.equal(c.size, "2.7k tokens, 1.4% of your context window");
  assert.equal(c.trim, true);
  assert.equal(c.compact, false);
  assert.match(c.explain, /folds this output here/);
  assert.match(c.explain, /Claude keeps the full output until you compact/);
  assert.doesNotMatch(c.explain, /free/, "folding does not free tokens, so it must not say so");

  const folded = markCard(seg, { tool: null, windowTokens: 200_000, trimmed: true, contextFrac: 0.6 });
  assert.equal(folded.trim, false);
  assert.equal(folded.untrim, true);
  assert.equal(folded.compact, true);
  assert.match(folded.explain, /Compact summarizes the whole chat to free space/);

  const small = markCard({ kind: "tool output", label: "Tool output", tokens: 300 }, { tool: null, windowTokens: 200_000, trimmed: false, contextFrac: 0 });
  assert.equal(small.trim, false);
  assert.equal(small.explain, "Small enough to leave as it is.");
  const mine = markCard({ kind: "you", label: "Your message", tokens: 30 }, { tool: null, windowTokens: 200_000, trimmed: false, contextFrac: 0 });
  assert.equal(mine.explain, "");
});
