import { test } from "node:test";
import assert from "node:assert/strict";
import type { ChatEvent } from "../../lib/ipc/gen";
import {
  initialChat, reduce, reduceAll, userSent, decidePermission, interruptRequested, chatFailed, statusLine,
  splitBlocks, groupSessions, lineDiff, editStats, summarizeTool, mentionAt, rankPaths, slashMatches, parseSlash,
  fmtTokens, fmtCost, fmtDuration, modelLabel, titleFrom, parsePartialJson,
  contextLevel, heatSegments, contextBreakdown, usageForecast, pickNudge, effortLevel, effortSupport, clampEffort, moveItem, sessionResources, isDevServer,
  type AssistantItem, type ChatState, type PermissionItem, type TurnItem, type ToolCall,
} from "./chat.logic.ts";

const usage = (input = 10, output = 5, read = 0, create = 0) => ({ input_tokens: input, output_tokens: output, cache_read_tokens: read, cache_creation_tokens: create });
const T = 1_000;

function assistant(s: ChatState, i = -1): AssistantItem {
  const it = s.items.at(i);
  assert.ok(it && it.kind === "assistant", `item ${i} is ${it?.kind}`);
  return it as AssistantItem;
}
function toolOf(s: ChatState, id: string): ToolCall {
  for (const it of s.items) if (it.kind === "assistant") for (const p of it.parts) if (p.kind === "tool" && p.tool.id === id) return p.tool;
  assert.fail(`no tool ${id}`);
}
const turn = (over: Partial<Extract<ChatEvent, { type: "turn_result" }>> = {}): ChatEvent => ({
  type: "turn_result", ok: true, text: "", cost_usd: 0.01, duration_ms: 1200, turns: 1, usage: usage(100, 20, 50, 0), stop_reason: "end_turn", error: null, ...over,
});

test("text deltas build one streaming message", () => {
  let s = userSent(initialChat(), "hi", 0, T);
  s = reduceAll(s, [
    { type: "message_start", message_id: "m1" },
    { type: "text_delta", message_id: "m1", text: "Hel" },
    { type: "text_delta", message_id: "m1", text: "lo" },
  ], T);
  const a = assistant(s);
  assert.equal(a.streaming, true);
  assert.deepEqual(a.parts, [{ kind: "text", text: "Hello" }]);
  assert.equal(s.items.length, 2);
  assert.equal(statusLine(s, T), "Writing");
});

test("reducer never mutates its input", () => {
  const s0 = reduce(userSent(initialChat(), "x", 0, T), { type: "text_delta", message_id: "m1", text: "a" }, T);
  const before = JSON.stringify(s0);
  const s1 = reduce(s0, { type: "text_delta", message_id: "m1", text: "b" }, T);
  assert.equal(JSON.stringify(s0), before);
  assert.notEqual(s1.items, s0.items);
  assert.equal(s1.items[0], s0.items[0], "unchanged items keep their identity");
});

test("tool use start, input deltas, done", () => {
  let s = userSent(initialChat(), "read it", 0, T);
  s = reduceAll(s, [
    { type: "message_start", message_id: "m1" },
    { type: "tool_use_start", message_id: "m1", tool_id: "t1", name: "Read" },
    { type: "tool_input_delta", tool_id: "t1", partial_json: '{"file_path":"C:/dev/demo-shop/src/li' },
  ], T);
  assert.equal((toolOf(s, "t1").input as { file_path: string }).file_path, "C:/dev/demo-shop/src/li", "partial JSON is readable while streaming");
  s = { ...s, cwd: "C:/dev/demo-shop" };
  assert.equal(statusLine(s, T), "Reading src/li");
  s = reduceAll(s, [
    { type: "tool_input_delta", tool_id: "t1", partial_json: 'b/cart.ts"}' },
    { type: "tool_use_done", tool_id: "t1", name: "Read", input: { file_path: "C:/dev/demo-shop/src/lib/cart.ts" } },
  ], T);
  const t = toolOf(s, "t1");
  assert.equal(t.done, true);
  assert.equal(t.result, null);
  assert.equal(t.endedAt, null, "a tool runs until its result arrives");
  assert.equal(statusLine(s, T), "Reading src/lib/cart.ts");
});

test("tool result attaches to its tool and ends it", () => {
  let s = userSent(initialChat(), "x", 0, T);
  s = reduceAll(s, [
    { type: "tool_use_start", message_id: "m1", tool_id: "t1", name: "Bash" },
    { type: "tool_use_done", tool_id: "t1", name: "Bash", input: { command: "pnpm test" } },
    { type: "message_done", message_id: "m1", text: "", model: "claude-sonnet-5-5", usage: usage(1200, 40, 3000, 0) },
  ], T);
  s = reduce(s, { type: "tool_result", tool_id: "t1", content: "2 passed", is_error: false }, T + 840);
  const t = toolOf(s, "t1");
  assert.equal(t.result, "2 passed");
  assert.equal(t.endedAt! - t.startedAt, 840);
  assert.equal(s.contextTokens, 4200, "context counts input plus cache");
  assert.equal(assistant(s).streaming, false);
});

test("a tool result for an unknown tool is ignored", () => {
  const s = userSent(initialChat(), "x", 0, T);
  assert.equal(reduce(s, { type: "tool_result", tool_id: "nope", content: "", is_error: false }, T), s);
});

test("message done reconciles the final text", () => {
  let s = userSent(initialChat(), "x", 0, T);
  s = reduceAll(s, [
    { type: "text_delta", message_id: "m1", text: "Hello" },
    { type: "message_done", message_id: "m1", text: "Hello there.", model: "m", usage: usage() },
  ], T);
  assert.deepEqual(assistant(s).parts, [{ kind: "text", text: "Hello there." }]);
  // A full message without deltas (saved transcripts) still renders.
  s = reduce(s, { type: "message_done", message_id: "m2", text: "Second.", model: "m", usage: usage() }, T);
  assert.deepEqual(assistant(s).parts, [{ kind: "text", text: "Second." }]);
  // Disagreeing text: the final text wins, tools stay.
  let d = userSent(initialChat(), "x", 0, T);
  d = reduceAll(d, [
    { type: "text_delta", message_id: "m1", text: "Helo" },
    { type: "tool_use_start", message_id: "m1", tool_id: "t", name: "Read" },
    { type: "message_done", message_id: "m1", text: "Hello", model: "m", usage: usage() },
  ], T);
  assert.deepEqual(assistant(d).parts.map((p) => p.kind), ["text", "tool"]);
  assert.equal((assistant(d).parts[0] as { text: string }).text, "Hello");
});

test("text, tool, text keep their order inside one message", () => {
  let s = userSent(initialChat(), "x", 0, T);
  s = reduceAll(s, [
    { type: "message_start", message_id: "m1" },
    { type: "thinking_delta", message_id: "m1", text: "plan" },
    { type: "text_delta", message_id: "m1", text: "First." },
    { type: "tool_use_start", message_id: "m1", tool_id: "t1", name: "Grep" },
    { type: "text_delta", message_id: "m1", text: "Then." },
  ], T + 5);
  const a = assistant(s);
  assert.deepEqual(a.parts.map((p) => p.kind), ["thinking", "text", "tool", "text"]);
  const th = a.parts[0];
  assert.ok(th.kind === "thinking" && th.endedAt === T + 5, "thinking ends when text starts");
});

test("permission request sets a pending state and a decision clears it", () => {
  let s = userSent(initialChat(), "run tests", 0, T);
  s = reduceAll(s, [
    { type: "tool_use_start", message_id: "m1", tool_id: "t1", name: "Bash" },
    { type: "permission_request", request_id: "r1", tool_id: "t1", tool_name: "Bash", input: { command: "pnpm test" }, suggestions: [] },
  ], T);
  const p = s.items.at(-1) as PermissionItem;
  assert.equal(p.kind, "permission");
  assert.equal(p.state, "pending");
  assert.equal(s.pending, 1);
  assert.equal(statusLine(s, T), "Waiting for your approval");
  const allowed = decidePermission(s, "r1", "allowed");
  assert.equal((allowed.items.at(-1) as PermissionItem).state, "allowed");
  assert.equal(allowed.pending, 0);
  assert.equal(decidePermission(allowed, "r1", "denied"), allowed, "a second answer does nothing");
  const denied = decidePermission(s, "r1", "denied");
  assert.equal(denied.turnDenials, 1);
  const done = reduce(denied, turn(), T);
  assert.equal((done.items.at(-1) as TurnItem).denials, 1);
});

test("turn result totals cost and tokens, ends the turn, expires open permissions", () => {
  let s = userSent(initialChat(), "a", 0, T);
  s = reduceAll(s, [
    { type: "started", session_id: "s1", model: "claude-sonnet-5-5", cwd: "C:/w", tools: [], version: "2", permission_mode: "default" },
    { type: "text_delta", message_id: "m1", text: "ok" },
    { type: "permission_request", request_id: "r1", tool_id: null, tool_name: "Bash", input: {}, suggestions: [] },
    turn({ cost_usd: 0.02 }),
  ], T);
  assert.equal(s.running, false);
  assert.equal(s.pending, 0);
  assert.equal(assistant(s, -3).streaming, false);
  assert.equal((s.items.at(-2) as PermissionItem).state, "expired");
  const t = s.items.at(-1) as TurnItem;
  assert.equal(t.kind, "turn");
  assert.equal(t.model, "claude-sonnet-5-5");
  s = reduceAll(userSent(s, "b", 0, T), [{ type: "text_delta", message_id: "m2", text: "ok" }, turn({ cost_usd: 0.03 })], T);
  assert.equal(s.totals.turns, 2);
  assert.ok(Math.abs(s.totals.costUsd - 0.05) < 1e-9);
  assert.equal(s.totals.outputTokens, 40);
  assert.equal(s.totals.inputTokens, 300);
  assert.equal(statusLine(s, T), null);
});

test("a failed turn keeps its error", () => {
  const s = reduce(userSent(initialChat(), "a", 0, T), turn({ ok: false, error: "Credit balance is too low" }), T);
  assert.equal((s.items.at(-1) as TurnItem).error, "Credit balance is too low");
});

test("interrupt marks the turn as stopped, not failed", () => {
  let s = userSent(initialChat(), "a", 0, T);
  s = reduceAll(s, [{ type: "text_delta", message_id: "m1", text: "partial" }, { type: "tool_use_start", message_id: "m1", tool_id: "t1", name: "Bash" }], T);
  s = interruptRequested(s);
  assert.equal(statusLine(s, T), "Stopping");
  s = reduce(s, turn({ ok: false, error: "error during execution" }), T + 10);
  const t = s.items.at(-1) as TurnItem;
  assert.equal(t.interrupted, true);
  assert.equal(t.error, null);
  assert.equal(toolOf(s, "t1").endedAt, T + 10);
  assert.equal(s.interrupting, false);
  assert.equal(interruptRequested(s), s, "nothing to stop when idle");
});

test("multiple messages per turn each get their own item", () => {
  let s = userSent(initialChat(), "a", 0, T);
  s = reduceAll(s, [
    { type: "message_start", message_id: "m1" },
    { type: "tool_use_start", message_id: "m1", tool_id: "t1", name: "Read" },
    { type: "message_done", message_id: "m1", text: "", model: "x", usage: usage() },
    { type: "tool_result", tool_id: "t1", content: "file", is_error: false },
    { type: "message_start", message_id: "m2" },
    { type: "text_delta", message_id: "m2", text: "Done." },
    { type: "message_done", message_id: "m2", text: "Done.", model: "x", usage: usage() },
    turn(),
  ], T);
  assert.deepEqual(s.items.map((i) => i.kind), ["user", "assistant", "assistant", "turn"]);
  assert.equal(toolOf(s, "t1").result, "file");
});

test("resume replay rebuilds the transcript from saved events", () => {
  const history: ChatEvent[] = [
    { type: "raw", json: JSON.stringify({ type: "user", text: "Why is the cart badge wrong?" }) },
    { type: "tool_use_start", message_id: "a1", tool_id: "t1", name: "Read" },
    { type: "tool_use_done", tool_id: "t1", name: "Read", input: { file_path: "src/lib/cart.ts" } },
    { type: "message_done", message_id: "a1", text: "", model: "claude-opus-5", usage: usage() },
    { type: "tool_result", tool_id: "t1", content: "export function count() {}", is_error: false },
    { type: "message_done", message_id: "a2", text: "It counts lines, not items.", model: "claude-opus-5", usage: usage(9000) },
    { type: "raw", json: JSON.stringify({ type: "user", text: "Fix it" }) },
    { type: "message_done", message_id: "a3", text: "Fixed.", model: "claude-opus-5", usage: usage() },
    { type: "raw", json: '{"type":"something_else"}' },
    { type: "raw", json: "not json" },
  ];
  const s = reduceAll(initialChat(), history, T);
  assert.deepEqual(s.items.map((i) => i.kind), ["user", "assistant", "assistant", "user", "assistant"]);
  assert.ok(s.items.every((i) => i.kind !== "assistant" || !i.streaming), "nothing streams after a replay");
  assert.equal(toolOf(s, "t1").result, "export function count() {}");
  assert.equal(s.running, false);
  assert.equal(s.model, "claude-opus-5");
});

test("an echoed user message is not shown twice", () => {
  let s = userSent(initialChat(), "Fix the badge", 0, T);
  s = reduce(s, { type: "raw", json: JSON.stringify({ type: "user", text: "Fix the badge" }) }, T);
  assert.equal(s.items.length, 1);
  s = reduce(s, { type: "raw", json: JSON.stringify({ type: "user", text: "Fix the badge" }) }, T);
  assert.equal(s.items.length, 2, "a second identical message is real");
});

test("exit and failures set the banner error", () => {
  let s = reduce(userSent(initialChat(), "a", 0, T), { type: "exited", code: 3 }, T);
  assert.equal(s.running, false);
  assert.match(s.error ?? "", /exit code 3/);
  s = reduce(s, { type: "started", session_id: "s", model: "m", cwd: "", tools: [], version: null, permission_mode: null }, T);
  assert.equal(s.error, null);
  s = chatFailed(userSent(s, "b", 0, T), "Could not start Claude Code.", T);
  assert.equal(s.error, "Could not start Claude Code.");
  assert.equal(s.running, false);
});

test("api retry shows in the status line", () => {
  const s = reduce(userSent(initialChat(), "a", 0, T), { type: "api_retry", attempt: 2, max_retries: 10, delay_ms: 4000, error: "overloaded" }, T);
  assert.equal(statusLine(s, T + 1000), "Claude is busy, retrying in 3 s (attempt 2 of 10)");
});

test("splitBlocks settles paragraphs at blank lines and code at the closing fence", () => {
  const text = "# Title\n\nPara one\nstill one\n\n```ts\nconst a = 1;\n\nconst b = 2;\n```\nAfter code\n\nopen tail";
  const r = splitBlocks(text);
  assert.deepEqual(r.blocks, ["# Title\n\n", "Para one\nstill one\n\n", "```ts\nconst a = 1;\n\nconst b = 2;\n```\n", "After code\n\n"]);
  assert.equal(text.slice(r.end), "open tail");
});

test("splitBlocks keeps an open fence in the tail and resumes from end", () => {
  const a = "Intro\n\n```js\nlet x = 1;\n\nlet y";
  const r1 = splitBlocks(a);
  assert.deepEqual(r1.blocks, ["Intro\n\n"]);
  assert.equal(a.slice(r1.end), "```js\nlet x = 1;\n\nlet y");
  const b = a + " = 2;\n```\n\nDone";
  const r2 = splitBlocks(b, r1.end);
  assert.deepEqual(r2.blocks, ["```js\nlet x = 1;\n\nlet y = 2;\n```\n"]);
  assert.equal(b.slice(r2.end), "Done");
  // A longer closing fence closes, a different marker does not.
  assert.equal(splitBlocks("~~~\na\n```\nb\n~~~~\n").blocks.length, 1);
});

test("splitBlocks never settles an unfinished line", () => {
  assert.deepEqual(splitBlocks("just text").blocks, []);
  assert.equal(splitBlocks("just text").end, 0);
});

test("sessions group by day and filter by search", () => {
  const now = new Date(2026, 11, 11, 15, 0).getTime();
  const mk = (id: string, ms: number, title: string) => ({ session_id: id, cwd: "c", title, preview: "", updated_ms: ms, messages: 3 });
  const list = [
    mk("a", now - 3600e3, "Cart badge"), mk("b", now - 26 * 3600e3, "Pricing table"),
    mk("c", now - 4 * 86400e3, "Receipt email"), mk("d", now - 40 * 86400e3, "Old thing"), mk("e", now - 600e3, "Newest"),
  ];
  const g = groupSessions(list, now);
  assert.deepEqual(g.map((x) => x.label), ["Today", "Yesterday", "Previous 7 days", "Older"]);
  assert.deepEqual(g[0].items.map((x) => x.session_id), ["e", "a"]);
  assert.deepEqual(groupSessions(list, now, "PRICING").map((x) => x.items.map((i) => i.session_id)), [["b"]]);
  assert.deepEqual(groupSessions([], now), []);
});

test("lineDiff and edit stats", () => {
  const rows = lineDiff("a\nb\nc", "a\nB\nc\nd");
  assert.deepEqual(rows.map((r) => r.kind + r.text), ["ctxa", "delb", "addB", "ctxc", "addd"]);
  assert.deepEqual(editStats({ old_string: "x\ny", new_string: "x\nz\nw" }), { add: 2, del: 1 });
  assert.deepEqual(editStats({ edits: [{ old_string: "a", new_string: "b" }, { old_string: "", new_string: "c" }] }), { add: 2, del: 1 });
});

test("tool summaries say what each tool did in plain words", () => {
  const cwd = "C:\\dev\\demo-shop";
  assert.deepEqual(summarizeTool({ name: "Read", input: { file_path: "C:\\dev\\demo-shop\\src\\lib\\cart.ts", offset: 40, limit: 81 }, result: null }, cwd),
    { kind: "read", verb: "Read", target: "src/lib/cart.ts", detail: "lines 40 to 120" });
  assert.equal(summarizeTool({ name: "Edit", input: { file_path: "a.ts", old_string: "x", new_string: "y\nz" }, result: null }, cwd).detail, "+2 -1");
  assert.equal(summarizeTool({ name: "Bash", input: { command: "pnpm test\n--watch" }, result: null }, cwd).target, "pnpm test");
  assert.equal(summarizeTool({ name: "Grep", input: { pattern: "count(", glob: "*.ts" }, result: "a.ts:1\nb.ts:2\n" }, cwd).detail, "in *.ts, 2 matches");
  assert.equal(summarizeTool({ name: "Glob", input: { pattern: "**/*.svelte" }, result: "a\n" }, cwd).detail, "1 file");
  assert.equal(summarizeTool({ name: "Task", input: { description: "Check the tests", subagent_type: "Explore" }, result: null }, cwd).verb, "Subagent");
  assert.equal(summarizeTool({ name: "mcp__x__y", input: { q: "hello\nworld" }, result: null }, cwd).target, "hello");
});

test("composer helpers: slash menu, slash parse, mentions, path ranking", () => {
  assert.deepEqual(slashMatches("/mo")?.map((c) => c.name), ["model"]);
  assert.equal(slashMatches("/")?.length, 10);
  assert.deepEqual(slashMatches("/s")?.map((c) => c.name), ["stop", "steer", "skills"]);
  assert.equal(slashMatches("hello /mo"), null);
  assert.equal(slashMatches("/model opus"), null);
  assert.deepEqual(parseSlash("/model opus"), { name: "model", arg: "opus" });
  assert.equal(parseSlash("/unknown"), null);
  assert.deepEqual(mentionAt("look at @src/ca", 15), { start: 8, query: "src/ca" });
  assert.equal(mentionAt("mail me@x", 9), null);
  assert.deepEqual(rankPaths(["src/lib/cart.ts", "tests/cart.test.ts", "src/lib/email/receipt.ts", "README.md"], "cart"), ["src/lib/cart.ts", "tests/cart.test.ts"]);
  assert.deepEqual(rankPaths(["src/lib/email/receipt.ts"], "slrec"), ["src/lib/email/receipt.ts"]);
});

test("formatting", () => {
  assert.equal(fmtTokens(812), "812");
  assert.equal(fmtTokens(8240), "8.2k");
  assert.equal(fmtTokens(124_000), "124k");
  assert.equal(fmtCost(0.031), "$0.03");
  assert.equal(fmtCost(0.004), "<$0.01");
  assert.equal(fmtDuration(840), "840 ms");
  assert.equal(fmtDuration(12_400), "12 s");
  assert.equal(fmtDuration(4_200), "4.2 s");
  assert.equal(fmtDuration(184_000), "3 min 4 s");
  assert.equal(modelLabel("claude-sonnet-5-5"), "Sonnet 5.5");
  assert.equal(modelLabel("opus"), "Opus");
  assert.equal(modelLabel("claude-haiku-4-5-20251001"), "Haiku 4.5");
  assert.equal(titleFrom("  Make the   pricing page faster please, it takes forever to load on mobile", 40), "Make the pricing page faster please, it…");
  assert.equal(titleFrom("Make the pricing page faster please, it takes forever to load on mobile"), "Make the pricing page faster please, it takes forever to load on mobile");
  assert.deepEqual(parsePartialJson('{"a":"b'), { a: "b" });
});

test("markdown is rendered safely", async () => {
  const { renderMarkdown } = await import("./markdown.ts");
  const html = renderMarkdown('Hi <script>alert(1)</script> [a](javascript:alert(1)) [b](https://x.dev) ![i](https://t.dev/p.png)\n\n```ts\nconst a = "<b>";\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n');
  assert.ok(!html.includes("<script>"));
  assert.ok(html.includes("&lt;script&gt;"));
  assert.ok(!html.includes("javascript:"));
  assert.ok(html.includes('href="https://x.dev"'));
  assert.ok(!html.includes("<img"));
  assert.ok(html.includes('<span class="md-lang">ts</span>'));
  assert.ok(html.includes("&quot;&lt;b&gt;&quot;"));
  assert.ok(html.includes('<div class="md-table" tabindex="0"><table>'));
});

test("user_message events show the person's message once", () => {
  let s = userSent(initialChat(), "Fix it", 0, T);
  s = reduce(s, { type: "user_message", text: "Fix it" } as unknown as ChatEvent, T);
  assert.equal(s.items.length, 1);
  s = reduce(initialChat(), { type: "user_message", text: "From the transcript" } as unknown as ChatEvent, T);
  assert.equal(s.items[0].kind, "user");
});

test("vitals: context level, heat, breakdown", () => {
  assert.equal(contextLevel(0.5), "ok");
  assert.equal(contextLevel(0.7), "warn");
  assert.equal(contextLevel(0.95), "danger");
  let s = userSent(initialChat(), "x".repeat(40), 0, T);
  s = reduceAll(s, [
    { type: "tool_use_start", message_id: "m", tool_id: "r", name: "Read" },
    { type: "tool_use_done", tool_id: "r", name: "Read", input: { file_path: "a.ts" } },
    { type: "tool_result", tool_id: "r", content: "y".repeat(4000), is_error: false },
    { type: "text_delta", message_id: "m", text: "ok" },
  ], T);
  const h = heatSegments(s.items);
  assert.deepEqual(h.map((x) => x.kind), ["you", "file"]);
  assert.ok(h[1].tokens >= 1000);
  const b = contextBreakdown(s.items, 20_000);
  assert.equal(b.reduce((n, x) => n + x.tokens, 0), 20_000);
  assert.equal(b.find((x) => x.label === "Files")!.tokens, h[1].tokens, "a file read counts as files");
});

test("usage forecast in plain words", () => {
  const now = 1_000_000;
  // Half of a 5 hour window gone, 80 percent used: the limit comes before the reset.
  assert.match(usageForecast("five_hour", 0.8, now + 2.5 * 3600, now), /^At this pace you reach the limit in about 3[78] min\.$/);
  assert.equal(usageForecast("seven_day", 0.1, now + 6 * 86400, now), "At this pace you stay under the limit until it resets.");
  assert.equal(usageForecast("five_hour", null, null, now), "No reading yet for this window.");
});

test("one nudge at a time, dismissed ones stay away", () => {
  const base = { contextFrac: 0.85, usageLeft: 0.1, provider: "claude", queued: 0, pending: 0, dismissed: new Set<string>() };
  assert.equal(pickNudge(base)?.id, "compact");
  assert.equal(pickNudge({ ...base, dismissed: new Set(["compact"]) })?.id, "switch-claude");
  assert.equal(pickNudge({ ...base, queued: 1, pending: 1 })?.id, "queued-waiting");
  assert.equal(pickNudge({ ...base, contextFrac: 0.2, usageLeft: 0.9 }), null);
});

test("effort levels are the CLI's own, per model", async () => {
  const m2 = await import("../../lib/ui/models.ts");
  // The five values `claude --help` lists for --effort, with the CLI slider's names.
  assert.deepEqual(m2.EFFORT_LEVELS.map((l) => l.value), ["low", "medium", "high", "xhigh", "max"]);
  assert.deepEqual(m2.EFFORT_LEVELS.map((l) => l.label), ["Low", "Medium", "High", "Extra high", "Max"]);
  assert.equal(effortLevel("xhigh").label, "Extra high");
  assert.equal(effortLevel("nonsense").value, "medium");
  // Current models (the aliases, 5.x, Fable, Opus 4.7+) offer all five; Opus and Sonnet 4.6 have no xhigh.
  for (const m of ["opus", "sonnet", "haiku", "fable", "claude-sonnet-5-5", "claude-opus-4-7", "claude-fable-5"]) {
    assert.equal(effortSupport(m).levels.length, 5, m);
    assert.equal(effortSupport(m).note, null, m);
  }
  const o46 = effortSupport("claude-opus-4-6");
  assert.deepEqual(o46.levels.map((l) => l.value), ["low", "medium", "high", "max"]);
  assert.match(o46.note ?? "", /Extra high is not offered on Opus 4\.6/);
  // Models not in the docs' table have no effort: nothing is passed and the picker says why.
  assert.deepEqual(effortSupport("claude-haiku-4-5-20251001").levels, []);
  assert.match(effortSupport("claude-haiku-4-5-20251001").note ?? "", /Haiku 4\.5 has no effort setting/);
  assert.deepEqual(effortSupport("gpt-5-codex", "codex").levels, []);
  // Like the CLI: an unsupported level runs at the highest offered level at or below it.
  assert.equal(clampEffort("claude-opus-4-6", "xhigh"), "high");
  assert.equal(clampEffort("opus", "xhigh"), "xhigh");
  assert.equal(clampEffort("claude-haiku-4-5", "high"), null);
  assert.equal(m2.pillText("opus", "high", false), "Opus · High");
  assert.equal(m2.pillText("opus", "xhigh", false), "Opus · Extra high");
  assert.equal(m2.pillText("opus", "medium", true), "Auto · Medium");
});

test("queue moves, session resources, dev servers", () => {
  assert.deepEqual(moveItem(["a", "b", "c"], 2, 0), ["c", "a", "b"]);
  assert.deepEqual(moveItem(["a", "b"], 5, 0), ["a", "b"]);
  let s = userSent(initialChat(), "x", 0, T);
  s = reduceAll(s, [
    { type: "tool_use_start", message_id: "m", tool_id: "a", name: "Skill" },
    { type: "tool_use_done", tool_id: "a", name: "Skill", input: { skill: "verify" } },
    { type: "tool_use_start", message_id: "m", tool_id: "b", name: "Task" },
    { type: "tool_use_done", tool_id: "b", name: "Task", input: { description: "d", subagent_type: "Explore" } },
    { type: "tool_use_start", message_id: "m", tool_id: "c", name: "Read" },
    { type: "tool_use_done", tool_id: "c", name: "Read", input: { file_path: "C:\\dev\\shop\\CLAUDE.md" } },
  ], T);
  assert.deepEqual(sessionResources(s.items), { skills: ["verify"], agents: ["Explore"], memory: ["shop/CLAUDE.md"] });
  assert.ok(isDevServer("pnpm dev --port 5173"));
  assert.ok(isDevServer("npm run dev"));
  assert.ok(!isDevServer("pnpm test"));
});

test("right panel helpers: dev server url, changed files, agent commands", async () => {
  const m = await import("./chat.logic.ts");
  assert.equal(m.devServerUrl("pnpm dev --port 4000"), "http://localhost:4000");
  assert.equal(m.devServerUrl("npx next dev"), "http://localhost:3000");
  assert.equal(m.devServerUrl("pnpm dev"), "http://localhost:5173");
  let s = userSent(initialChat(), "x", 0, T);
  s = reduceAll(s, [
    { type: "tool_use_start", message_id: "m", tool_id: "a", name: "Edit" },
    { type: "tool_use_done", tool_id: "a", name: "Edit", input: { file_path: "C:/w/src/a.ts", old_string: "a", new_string: "b" } },
    { type: "tool_use_start", message_id: "m", tool_id: "b", name: "Write" },
    { type: "tool_use_done", tool_id: "b", name: "Write", input: { file_path: "C:/w/src/new.ts", content: "x" } },
    { type: "tool_use_start", message_id: "m", tool_id: "c", name: "Bash" },
    { type: "tool_use_done", tool_id: "c", name: "Bash", input: { command: "pnpm test" } },
  ], T);
  assert.deepEqual(m.changedFiles(s.items, "C:/w"), [{ path: "src/a.ts", status: "M" }, { path: "src/new.ts", status: "A" }]);
  assert.deepEqual(m.agentCommands(s.items), ["pnpm test"]);
});

test("slash entries, plan of a turn, rewind helpers", async () => {
  const m = await import("./chat.logic.ts");
  const lib = [
    { kind: "skill" as const, name: "verify", description: "Run the real checks", source: "~/.claude/skills" },
    { kind: "command" as const, name: "review-pr", description: "Review a PR", source: "plugin" },
    { kind: "agent" as const, name: "Explore", description: "Search", source: "built in" },
  ];
  assert.deepEqual(m.slashEntries("/co", lib)?.map((e) => e.name), ["compact", "context"]);
  assert.ok(m.slashEntries("/", lib)!.some((e) => e.name === "verify" && e.kind === "skill"));
  assert.ok(!m.slashEntries("/", lib)!.some((e) => e.name === "Explore"), "agents are @ mentions, not commands");
  assert.deepEqual(m.slashEntries("/rev", lib)?.map((e) => e.name), ["review-pr"]);
  assert.equal(m.slashEntries("hi /x", lib), null);
  let s = m.userSent(initialChat(), "Make checkout faster", 0, T, "plan");
  s = reduceAll(s, [
    { type: "tool_use_start", message_id: "m", tool_id: "p", name: "ExitPlanMode" },
    { type: "tool_use_done", tool_id: "p", name: "ExitPlanMode", input: { plan: "1. Cache prices\n2. Test" } },
    { type: "text_delta", message_id: "m", text: "Here is the plan." },
    turn(),
  ], T);
  const t = s.items.at(-1) as TurnItem;
  assert.equal(t.mode, "plan");
  assert.deepEqual(m.planOfTurn(s.items, t.key), { goal: "Make checkout faster", plan: "1. Cache prices\n2. Test" });
  s = reduceAll(m.userSent(s, "Do it", 0, T), [
    { type: "tool_use_start", message_id: "n", tool_id: "e", name: "Edit" },
    { type: "tool_use_done", tool_id: "e", name: "Edit", input: { file_path: "C:/w/a.ts", old_string: "a", new_string: "b" } },
  ], T);
  const second = s.items.filter((i) => i.kind === "user")[1];
  assert.deepEqual(m.filesAfter(s.items, second.key, "C:/w"), [{ path: "a.ts", status: "M" }]);
  assert.equal(m.userTurnIndex(s.items, second.key), 1);
});

test("library list from the Library page shape or a flat list", async () => {
  const m = await import("./chat.logic.ts");
  const lib = m.toLibraryItems({ skills: [{ name: "verify", description: "d", path: "p", enabled: true }, { name: "off", enabled: false }], agents: [{ name: "Explore", description: "" }], plugins: [] });
  assert.deepEqual(lib.map((x) => `${x.kind}:${x.name}`), ["skill:verify", "agent:Explore"]);
  assert.deepEqual(m.toLibraryItems(null), []);
  assert.equal(m.toLibraryItems([{ kind: "skill", name: "a", description: "", source: "" }]).length, 1);
});

test("ExitPlanMode reads as a plan", () => {
  const s = summarizeTool({ name: "ExitPlanMode", input: { plan: "1. a\n2. b" }, result: null }, "");
  assert.equal(s.verb, "Proposed a plan");
  assert.equal(s.detail, "2 steps");
});
