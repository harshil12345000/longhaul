import { test } from "node:test";
import assert from "node:assert/strict";
import { statusUsage } from "./statusUsage.logic.ts";

const u = (utilization: number | null, estimated = false) => ({ provider: "claude", utilization, words: "", estimated, resetsAt: null });

test("usage left reads N% left with the reset time in the tooltip", () => {
  const o = statusUsage({ usage: u(0.38), provider: "claude", account: null, reset: "resets at 14:32", health: "ready" })!;
  assert.equal(o.label, "Claude");
  assert.equal(o.words, "62% left");
  assert.equal(o.left, 0.62);
  assert.equal(o.low, false);
  assert.equal(o.tooltip, "Claude: 62% of your usage window left, resets at 14:32. Observed.");
});

test("estimates are marked, low usage is flagged, and the active account names itself", () => {
  const o = statusUsage({ usage: u(0.9, true), provider: "claude", account: "Claude · work", reset: "", health: "ready" })!;
  assert.equal(o.words, "~10% left");
  assert.equal(o.label, "Claude · work");
  assert.equal(o.low, true);
  assert.match(o.tooltip, /^Claude · work: 10% of your usage window left\. Estimated\.$/);
});

test("no reading says so honestly instead of hiding the item", () => {
  const o = statusUsage({ usage: null, provider: "claude", account: null, reset: "", health: "ready" })!;
  assert.equal(o.words, "no reading yet");
  assert.equal(o.left, null);
  assert.match(o.tooltip, /after Claude reports it/);
  assert.equal(statusUsage({ usage: null, provider: null, account: null, reset: "", health: "ready" }), null);
});

test("paused, missing and signed out providers use plain words", () => {
  assert.match(statusUsage({ usage: u(1), provider: "claude", account: null, reset: "resets in 9 min", health: "paused" })!.tooltip, /0% of your usage window left, waiting for usage to reset/);
  assert.equal(statusUsage({ usage: null, provider: "codex", account: null, reset: "", health: "needs_login" })!.words, "not signed in");
  assert.equal(statusUsage({ usage: null, provider: "codex", account: null, reset: "", health: "missing" })!.words, "not found");
});
