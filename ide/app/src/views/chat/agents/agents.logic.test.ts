import { test } from "node:test";
import assert from "node:assert/strict";
import type { Item, ToolCall } from "../chat.logic.ts";
import {
  agentsFromItems, breakdown, buildTeamMessage, chipLine, chipTone, displayName, elapsed, insertMention, mentionAt, mentionMatches,
  remember, sameStats, segments, sortAgents, splitUsage, statsOf, subagentStats, summaryLine, tokensWords, uniqueHandles,
  type AgentInfo, type AgentStats,
} from "./agents.logic.ts";

const tool = (id: string, input: Record<string, unknown>, o: Partial<ToolCall> = {}): ToolCall => ({
  id, name: "Task", inputJson: JSON.stringify(input), input, done: true, result: null, isError: false, startedAt: 1000, endedAt: null, ...o,
});
const msg = (...tools: ToolCall[]): Item => ({ kind: "assistant", key: `a${tools[0]?.id}`, messageId: "m", parts: tools.map((t) => ({ kind: "tool" as const, tool: t })), streaming: false, model: "x" });

const items: Item[] = [
  { kind: "user", key: "u1", text: "go", images: 0, echoed: true },
  msg(
    tool("t1", { subagent_type: "researcher", description: "Find the first send", prompt: "Look in src/reminders/" }, { result: "src/reminders/firstDay.ts schedules it.\nMore.", endedAt: 5000 }),
    { id: "r", name: "Read", inputJson: "{}", input: {}, done: true, result: "x", isError: false, startedAt: 1, endedAt: 2 },
    tool("t2", { subagent_type: "code-reviewer", description: "Review the scheduler", model: "opus" }),
  ),
  msg(tool("t3", { subagent_type: "researcher", description: "Second look" }, { result: "Quota ran out", isError: true, endedAt: 7000 })),
  msg({ ...tool("t4", { description: "Plain task" }), name: "Agent", result: "Done.\n<usage>total_tokens: 12345\ntool_uses: 3</usage>", endedAt: 9000 }),
];

test("agentsFromItems reads Task and Agent calls with their state", () => {
  const a = agentsFromItems(items);
  assert.equal(a.length, 4);
  assert.deepEqual(a.map((x) => x.state), ["done", "working", "failed", "done"]);
  assert.deepEqual(a.map((x) => x.name), ["Researcher", "Code reviewer", "Researcher", "Subagent"]);
  assert.deepEqual(a.map((x) => x.handle), ["researcher", "code-reviewer", "researcher-2", "subagent"]);
  assert.equal(a[0].now, "src/reminders/firstDay.ts schedules it.");
  assert.equal(a[1].now, "Review the scheduler");
  assert.equal(a[1].model, "opus");
  assert.equal(a[2].now, "Stopped: Quota ran out");
  assert.equal(a[3].tokens, 12345);
  assert.equal(a[3].result, "Done.");
});

test("subagentStats counts each state; none without subagents", () => {
  assert.deepEqual(subagentStats({ items }), { total: 4, working: 1, waiting: 0, done: 2, failed: 1 });
  assert.deepEqual(subagentStats({ items: [] }), { total: 0, working: 0, waiting: 0, done: 0, failed: 0 });
});

const S = (o: Partial<AgentStats>): AgentStats => ({ total: 0, working: 0, waiting: 0, done: 0, failed: 0, ...o });

test("chip and summary lines", () => {
  assert.equal(chipLine(S({ total: 10, done: 5, working: 3, waiting: 1, failed: 1 })), "10 agents · 5 done · 3 working");
  assert.equal(chipLine(S({ total: 10, done: 10 })), "10 agents · 10 done");
  assert.equal(chipLine(S({ total: 1, done: 0, working: 1 })), "1 agent · 0 done · 1 working");
  assert.equal(chipLine(S({ total: 3, done: 2, failed: 1 })), "3 agents · 2 done · 1 failed");
  assert.equal(summaryLine(S({ total: 10, done: 5, working: 3, waiting: 1, failed: 1 })), "10 agents · 3 working · 5 done · 1 waiting · 1 failed");
  assert.equal(summaryLine(S({ total: 2, done: 2 })), "2 agents · 2 done");
  assert.equal(breakdown(S({ total: 3, working: 1, done: 2 })), "3 subagents: 1 working, 2 done");
});

test("chip tone: live while working, attention for waiting or failed, idle when all done", () => {
  assert.equal(chipTone(S({})), "none");
  assert.equal(chipTone(S({ total: 2, working: 1, done: 1 })), "live");
  assert.equal(chipTone(S({ total: 2, failed: 1, done: 1 })), "attention");
  assert.equal(chipTone(S({ total: 2, done: 2 })), "idle");
});

test("sortAgents puts working first, done last; segments add to 100", () => {
  const a = agentsFromItems(items);
  assert.deepEqual(sortAgents(a).map((x) => x.state), ["working", "failed", "done", "done"]);
  const seg = segments(statsOf(a));
  assert.equal(Math.round(seg.reduce((n, s) => n + s.pct, 0)), 100);
  assert.deepEqual(segments(S({})), []);
});

test("helpers: names, usage, elapsed, tokens, unique handles", () => {
  assert.equal(displayName("code-reviewer"), "Code reviewer");
  assert.equal(displayName(""), "Subagent");
  assert.deepEqual(splitUsage(null), { body: null, tokens: null });
  assert.equal(elapsed(38_000), "38s");
  assert.equal(elapsed(252_000), "4m 12s");
  assert.equal(elapsed(3_900_000), "1h 05m");
  assert.equal(tokensWords(12_400), "12.4k tokens");
  assert.equal(tokensWords(980), "980 tokens");
  assert.equal(tokensWords(null), "");
  assert.deepEqual(uniqueHandles([{ handle: "a" }, { handle: "a" }, { handle: "a" }]).map((x) => x.handle), ["a", "a-2", "a-3"]);
});

// ------------------------------------------------------------------------------------------------ team message prefix

const team = [{ name: "Planner", handle: "planner" }, { name: "Builder", handle: "builder" }, { name: "Code reviewer", handle: "code-reviewer" }];

test("prefix: no tags goes to all subagents", () => {
  assert.deepEqual(buildTeamMessage("  keep the old API  ", team), { ok: true, text: "[Message to all subagents] keep the old API", to: [] });
});

test("prefix: one tag names only that agent and takes the tag out", () => {
  const r = buildTeamMessage("@builder use the wrapper", team);
  assert.deepEqual(r, { ok: true, text: "[Message to Builder] use the wrapper", to: ["Builder"] });
  assert.ok(r.ok && !r.text.includes("all"));
});

test("prefix: many tags, in the order typed, joining words dropped", () => {
  assert.deepEqual(buildTeamMessage("@planner, @builder please split the task", team).ok && buildTeamMessage("@planner, @builder please split the task", team), { ok: true, text: "[Message to Planner, Builder] please split the task", to: ["Planner", "Builder"] });
  const mid = buildTeamMessage("ask @code-reviewer and @planner before merging", team);
  assert.ok(mid.ok);
  assert.equal(mid.ok && mid.text, "[Message to Code reviewer, Planner] ask and before merging");
});

test("prefix: a duplicate tag is listed once", () => {
  const r = buildTeamMessage("@Builder stop. @builder really stop", team);
  assert.equal(r.ok && r.text, "[Message to Builder] stop. really stop");
});

test("prefix: an unknown tag stays as text and the message goes to all", () => {
  const r = buildTeamMessage("@nobody look at this, me@mail is not a tag", team);
  assert.equal(r.ok && r.text, "[Message to all subagents] @nobody look at this, me@mail is not a tag");
});

test("prefix: empty text is refused, also when only tags were typed", () => {
  assert.deepEqual(buildTeamMessage("   ", team), { ok: false, reason: "Write a message first." });
  assert.deepEqual(buildTeamMessage("@planner @builder", team), { ok: false, reason: "Write what to tell them after the names." });
});

test("mention popup: query at the caret, matches, insert", () => {
  assert.deepEqual(mentionAt("hi @bu", 6), { start: 3, query: "bu" });
  assert.deepEqual(mentionAt("@", 1), { start: 0, query: "" });
  assert.equal(mentionAt("me@mail", 7), null);
  assert.equal(mentionAt("hi there", 8), null);
  assert.deepEqual(mentionMatches("re", team).map((a) => a.handle), ["code-reviewer"]);
  assert.deepEqual(mentionMatches("", team).length, 3);
  assert.deepEqual(mentionMatches("b", team).map((a) => a.handle), ["builder"]);
  assert.deepEqual(insertMention("hi @bu now", { start: 3, query: "bu" }, "builder"), { text: "hi @builder now", caret: 12 });
});

test("remember keeps counts per session, drops empty ones and the oldest past the limit", () => {
  let all = remember({}, "s1", S({ total: 2, done: 2 }), 1);
  all = remember(all, "s2", S({ total: 1, working: 1 }), 2);
  assert.equal(Object.keys(all).length, 2);
  all = remember(all, "s1", S({}), 3);
  assert.deepEqual(Object.keys(all), ["s2"]);
  all = remember(all, "s3", S({ total: 1, done: 1 }), 4, 1);
  assert.deepEqual(Object.keys(all), ["s3"]);
  assert.ok(sameStats(S({ total: 1 }), S({ total: 1 })));
  assert.ok(!sameStats(undefined, S({ total: 1 })));
});

void ({} as AgentInfo);
