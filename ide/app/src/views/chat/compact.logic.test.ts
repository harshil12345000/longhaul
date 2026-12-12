// /compact in the transcript: one calm "Compacted session" row, the summary behind an expander and
// never as your message, the context numbers drop, and /compact itself stays a short command.
import { test } from "node:test";
import assert from "node:assert/strict";
import type { ChatEvent } from "../../lib/ipc/gen";
import { initialChat, reduce, reduceAll, userSent, heatSegments, compactRow, isCommandText, type ChatState, type CompactItem } from "./chat.logic.ts";

const T = 1_000;
const usage = (input = 10, output = 5, read = 0, create = 0) => ({ input_tokens: input, output_tokens: output, cache_read_tokens: read, cache_creation_tokens: create });
const SUMMARY = "This session is being continued from a previous conversation that ran out of context.\n\nThe gate now holds unsourced facts.";
const echo = (text: string): ChatEvent => ({ type: "user_message", message_id: "u", text });
const turnResult: Extract<ChatEvent, { type: "turn_result" }> = { type: "turn_result", ok: true, text: "", cost_usd: 0.01, duration_ms: 15_000, turns: 0, usage: usage(0, 0), stop_reason: null, error: null };

/** A chat whose first model call saw 15k (the startup) and whose last call saw `ctx`. */
function chatWithContext(ctx: number): ChatState {
  let s = userSent(initialChat(), "Fix the gate", 0, T);
  s = reduceAll(s, [
    { type: "message_start", message_id: "m0" },
    { type: "message_done", message_id: "m0", text: "Looking.", model: "claude-haiku-5-5", usage: usage(5, 10, 15_000, 0) },
    { type: "message_start", message_id: "m1" },
    { type: "message_done", message_id: "m1", text: "Fixed.", model: "claude-haiku-5-5", usage: usage(5, 10, ctx, 0) },
    { ...turnResult, turns: 1 },
  ], T);
  return s;
}
const compacts = (s: ChatState) => s.items.filter((x): x is CompactItem => x.kind === "compact");

test("a manual /compact is one compact row with the summary attached, and no duplicate message", () => {
  let s = chatWithContext(84_000);
  assert.equal(s.contextTokens, 84_005);
  s = userSent(s, "/compact", 0, T);
  s = reduceAll(s, [
    echo("/compact"),
    { type: "compacted", trigger: "manual", pre_tokens: 84_210, post_tokens: 12_000 },
    { type: "compact_summary", text: SUMMARY },
    turnResult,
  ], T);
  const users = s.items.filter((x) => x.kind === "user");
  assert.deepEqual(users.map((u) => u.kind === "user" && u.text), ["Fix the gate", "/compact"], "the echo is not a second bubble and the summary is not yours");
  const c = compacts(s);
  assert.equal(c.length, 1);
  assert.equal(c[0].summary, SUMMARY);
  assert.equal(c[0].trigger, "manual");
  assert.equal(s.contextTokens, 12_000, "the ring drops to what is left after the compaction");
  assert.equal(s.running, false);
});

test("without a post count the context drops to the startup plus the summary estimate", () => {
  let s = chatWithContext(84_000);
  const startup = s.startupAt?.ctx ?? 0;
  assert.equal(startup, 15_005);
  s = reduceAll(s, [
    { type: "compacted", trigger: "manual", pre_tokens: 84_210, post_tokens: null },
    { type: "compact_summary", text: SUMMARY },
  ], T);
  assert.ok(s.contextTokens < 84_000, `it dropped: ${s.contextTokens}`);
  assert.equal(s.contextTokens, startup + Math.ceil(SUMMARY.length / 4));
  // The next real reading from the model wins.
  s = reduce(s, { type: "message_done", message_id: "m9", text: "ok", model: "claude-haiku-5-5", usage: usage(5, 1, 9_000, 0) }, T);
  assert.equal(s.contextTokens, 9_005);
});

test("a summary without a boundary still becomes a compact row, never a user bubble", () => {
  const s = reduce(initialChat(), { type: "compact_summary", text: SUMMARY }, T);
  assert.equal(s.items.length, 1);
  assert.equal(s.items[0].kind, "compact");
});

test("command output is a quiet note, not your message", () => {
  const s = reduce(initialChat(), { type: "command_output", text: "Set model to `claude-sonnet-5`" }, T);
  assert.equal(s.items.length, 1);
  assert.deepEqual(s.items[0].kind === "notice" && [s.items[0].tone, s.items[0].text], ["info", "Set model to `claude-sonnet-5`"]);
});

test("the row model: title, token numbers, automatic wording", () => {
  const item = (trigger: string, pre: number | null, post: number | null, summary: string | null = null): CompactItem =>
    ({ kind: "compact", key: "k1", trigger, preTokens: pre, postTokens: post, summary });
  assert.deepEqual(compactRow(item("manual", 84_210, 12_000)), { title: "Compacted session", tokens: "84k → 12k tokens", hasSummary: false });
  assert.deepEqual(compactRow(item("auto", 972_969, 20_414, SUMMARY)), { title: "Compacted session (automatic)", tokens: "973k → 20k tokens", hasSummary: true });
  assert.deepEqual(compactRow(item("manual", 84_210, null)), { title: "Compacted session", tokens: "from 84k tokens", hasSummary: false });
  assert.deepEqual(compactRow(item("manual", null, null)), { title: "Compacted session", tokens: "", hasSummary: false });
});

test("the compact row counts its summary in the heat strip, labelled as a compaction", () => {
  const s = reduceAll(initialChat(), [{ type: "compacted", trigger: "auto", pre_tokens: 1, post_tokens: 2 }, { type: "compact_summary", text: SUMMARY }], T);
  const seg = heatSegments(s.items)[0];
  assert.equal(seg.label, "Compaction");
  assert.equal(seg.tokens, Math.ceil(SUMMARY.length / 4));
});

test("short built in commands read as commands", () => {
  assert.equal(isCommandText("/compact"), true);
  assert.equal(isCommandText("/model claude-sonnet-5"), true);
  assert.equal(isCommandText("/compact keep the plan"), true);
  assert.equal(isCommandText("please /compact"), false);
  assert.equal(isCommandText("/compact\nand then more"), false);
  assert.equal(isCommandText("/usr/bin/env is where it lives"), false);
});
