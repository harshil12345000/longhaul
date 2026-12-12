import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addSample, contextParts, contextWindowFor, modelFamily, contextSegments, folderName, leftPct, projectUsage, resetShort, setupHeadline, setupTiles, showCompact,
  sparkPoints, startupTokens, timeLeftFrac, usageGauge, usageState, windowShort,
} from "./vitals.logic.ts";
import { initialChat, reduce } from "../chat.logic.ts";

const H = 3600;

test("usage is always said as left, the same number as the ring", () => {
  assert.equal(leftPct(0.62), "38% left");
  assert.equal(leftPct(0), "100% left");
  assert.equal(leftPct(1.2), "0% left");
  assert.equal(leftPct(null), "no reading");
  const g = usageGauge({ window: "five_hour", utilization: 0.62, resets_at: 10 * H, source: "observed" }, 9 * H);
  assert.equal(g.words, "38% left");
  assert.ok(Math.abs((g.left ?? 0) - 0.38) < 1e-9);
  assert.equal(g.label, "5 hour");
  assert.equal(windowShort("seven_day"), "7 day");
});

test("state colours: danger under 10% left, watch under 30% or when the pace runs out", () => {
  assert.equal(usageState(0.05), "danger");
  assert.equal(usageState(0.2), "watch");
  assert.equal(usageState(0.6), "calm");
  assert.equal(usageState(0.6, 0), "watch");
  assert.equal(usageState(0.6, 0.2), "calm");
  assert.equal(usageState(null), "calm");
});

test("projected end from the average since the window started", () => {
  // 5 hour window resets at 5h; now is 1h in; 40% used: 0.4 per hour, 4 more hours would use 1.6 more.
  const p = projectUsage("five_hour", 0.4, 5 * H, 1 * H);
  assert.equal(p.projectedLeft, 0);
  assert.equal(p.runsOutAt, 1 * H + Math.round(0.6 / (0.4 / H)));
  // 4h in, 40% used: 0.1 per hour, one hour to go, 50% left at the reset.
  const q = projectUsage("five_hour", 0.4, 5 * H, 4 * H);
  assert.ok(Math.abs((q.projectedLeft ?? 0) - 0.5) < 1e-9);
  assert.equal(q.runsOutAt, null);
});

test("projected end uses the slope of samples in the window when there are two or more", () => {
  const hist = [{ at: 3 * H, utilization: 0.1 }, { at: 4 * H, utilization: 0.4 }, { at: -9 * H, utilization: 0.9 }];
  const p = projectUsage("five_hour", 0.4, 5 * H, 4 * H, hist);
  assert.ok(Math.abs((p.rate ?? 0) - 0.3 / H) < 1e-12);
  assert.ok(Math.abs((p.projectedLeft ?? 0) - 0.3) < 1e-9);
  assert.equal(p.runsOutAt, null);
});

test("no projection without a reading, a reset time or a known window", () => {
  assert.deepEqual(projectUsage("five_hour", null, 5 * H, H), { rate: null, projectedLeft: null, runsOutAt: null });
  assert.deepEqual(projectUsage("five_hour", 0.3, null, H), { rate: null, projectedLeft: null, runsOutAt: null });
  assert.deepEqual(projectUsage("monthly", 0.3, 5 * H, H), { rate: null, projectedLeft: null, runsOutAt: null });
});

test("gauge state follows the projection", () => {
  const g = usageGauge({ window: "five_hour", utilization: 0.4, resets_at: 5 * H, source: "estimated" }, 1 * H);
  assert.equal(g.state, "watch");
  assert.equal(g.estimated, true);
  assert.equal(g.timeLeft, 0.8);
});

test("now tick is the share of the window's time still to go", () => {
  assert.equal(timeLeftFrac("five_hour", 5 * H, 4 * H), 0.2);
  assert.equal(timeLeftFrac("five_hour", null, 0), null);
});

test("reset time as short text", () => {
  const now = Math.floor(new Date(2026, 11, 11, 15, 0).getTime() / 1000);
  assert.equal(resetShort(now + 30 * 60, now), "resets in 30m");
  assert.equal(resetShort(now + 3 * H + 59 * 60, now), "resets 18:59");
  assert.equal(resetShort(now - 5, now), "resetting");
  assert.equal(resetShort(null, now), "");
  assert.match(resetShort(now + 3 * 86400, now), /^resets (Sun|Mon|Tue|Wed|Thu|Fri|Sat) 15:00$/);
});

test("sparkline needs two samples in the window and maps left to height", () => {
  assert.equal(sparkPoints([{ at: H, utilization: 0.2 }], "five_hour", 5 * H, 100, 10), "");
  assert.equal(sparkPoints([{ at: 0, utilization: 0 }, { at: 5 * H, utilization: 0.5 }], "five_hour", 5 * H, 100, 10), "0,0 100,5");
});

test("context segments: only non zero categories, in order, never past the limit", () => {
  const b = [
    { label: "System and setup", tokens: 12_000 },
    { label: "Messages", tokens: 0 },
    { label: "Tool output", tokens: 8_000 },
    { label: "Files", tokens: 4_000 },
  ];
  const s = contextSegments(b, 200_000);
  assert.deepEqual(s.map((x) => x.key), ["system", "tools", "files"]);
  assert.equal(s[0].frac, 0.06);
  assert.deepEqual(contextSegments(b.map((x) => ({ ...x, tokens: 0 })), 200_000), []);
  const over = contextSegments([{ label: "System and setup", tokens: 150_000 }, { label: "Files", tokens: 100_000 }], 200_000);
  assert.ok(over.reduce((n, x) => n + x.frac, 0) <= 1 + 1e-9);
});

test("startup cost: the first call's context minus the conversation before it", () => {
  assert.equal(startupTokens(null, []), null, "no reading before the first call");
  assert.equal(startupTokens({ ctx: 98_576, before: 1 }, [{ kind: "reply", tokens: 4 }, { kind: "reply", tokens: 50 }]), 98_572, "fresh chat: only the first message before it");
  assert.equal(startupTokens({ ctx: 50_000, before: 2 }, [{ kind: "reply", tokens: 6_000 }, { kind: "file", tokens: 5_000 }]), 39_000, "resumed chat: the history is not setup");
  assert.equal(startupTokens({ ctx: 100, before: 1 }, [{ kind: "reply", tokens: 500 }]), 0, "never below zero");
});

test("the chat state keeps the first call's context and the setup counts of each started process", () => {
  const u = (ctx: number) => ({ input_tokens: 2, output_tokens: 5, cache_read_tokens: 0, cache_creation_tokens: ctx - 2 });
  const setup = { tools: 1407, mcp_tools: 1373, mcp_servers: 61, mcp_connected: 18, skills: 191, plugins: 16, agents: 18, slash_commands: 256 };
  let s = reduce(initialChat(), { type: "started", session_id: "s", model: "m", cwd: "c", tools: [], version: null, permission_mode: null, setup }, 0);
  assert.deepEqual(s.setup, setup);
  s = reduce(s, { type: "message_done", message_id: "m1", text: "Hi", model: "m", usage: u(98_576) }, 1);
  assert.deepEqual(s.startupAt, { ctx: 98_576, before: 0 });
  s = reduce(s, { type: "message_done", message_id: "m2", text: "Again", model: "m", usage: u(99_000) }, 2);
  assert.equal(s.startupAt?.ctx, 98_576, "later calls do not move it");
  s = reduce(s, { type: "started", session_id: "s", model: "m", cwd: "c", tools: [], version: null, permission_mode: null }, 3);
  assert.equal(s.setup, null, "an init without counts clears them");
  assert.equal(s.startupAt?.stale, true, "a restarted process keeps showing the old reading until it measures again");
  s = reduce(s, { type: "message_done", message_id: "m3", text: "Slim now", model: "m", usage: u(40_000) }, 4);
  assert.deepEqual(s.startupAt, { ctx: 40_000, before: 2 });
  s = reduce(s, { type: "turn_result", ok: true, text: "", cost_usd: null, duration_ms: 1, turns: 1, usage: u(40_000), stop_reason: null, error: null, context_window: 1_000_000 }, 5);
  assert.deepEqual(s.windowSeen, { model: "m", window: 1_000_000 }, "the CLI's reported window is kept with its model");
});

test("context parts: setup is the measured startup, the rest split by the transcript", () => {
  const segs = [{ kind: "reply", tokens: 2_000 }, { kind: "tool output", tokens: 3_000 }, { kind: "file", tokens: 5_000 }];
  const p = contextParts(segs, 120_000, 98_000);
  assert.deepEqual(p.map((x) => x.tokens), [98_000, 14_000, 3_000, 5_000], "unexplained tokens count as messages");
  assert.equal(p.reduce((n, x) => n + x.tokens, 0), 120_000, "adds up to the measured context");
  const tight = contextParts(segs, 100_000, 98_000);
  assert.equal(tight[0].tokens, 98_000);
  assert.ok(tight.reduce((n, x) => n + x.tokens, 0) <= 100_000, "estimates are scaled down when they overshoot");
  assert.deepEqual(contextParts([], 0, null).map((x) => x.tokens), [0, 0, 0, 0], "nothing measured yet");
  assert.deepEqual(contextParts(segs, 30_000, null).map((x) => x.tokens), [20_000, 2_000, 3_000, 5_000], "without a startup reading: the remainder");
  assert.deepEqual(contextSegments(contextParts(segs, 120_000, 98_000), 200_000).map((x) => x.key), ["system", "messages", "tools", "files"]);
});

test("setup tiles show only what loads, with counts from the init event", () => {
  const tiles = setupTiles({ tools: 1407, mcp_tools: 1373, mcp_servers: 61, mcp_connected: 18, skills: 191, plugins: 16, agents: 0, slash_commands: 256 });
  assert.deepEqual(tiles.map((t) => [t.key, t.count]), [["mcp", 1373], ["skills", 191], ["plugins", 16]]);
  assert.match(tiles[0].hint, /61 MCP servers \(18 connected\)/);
  assert.deepEqual(setupTiles(null), []);
  assert.equal(setupHeadline(98_576, (n) => `${(n / 1000).toFixed(1)}k`), "98.6k tokens before your first message");
  assert.equal(setupHeadline(null, String), null);
});

test("the context window follows the picked model at once, the CLI's report wins for the model it ran", () => {
  const seen = { model: "claude-haiku-5-5", window: 1_000_000 };
  assert.equal(contextWindowFor("haiku", "claude-haiku-5-5", seen), 1_000_000);
  assert.equal(contextWindowFor("sonnet", "claude-haiku-5-5", seen), 200_000, "picking another model changes the total before the next turn");
  assert.equal(contextWindowFor("sonnet[1m]", "claude-haiku-5-5", seen), 1_000_000, "the long context variant");
  assert.equal(contextWindowFor("opus", "", null, { opus: 1_000_000 }), 1_000_000, "a window the CLI reported for that model earlier");
  assert.equal(contextWindowFor("", "claude-sonnet-5-5", { model: "claude-sonnet-5-5", window: 500_000 }), 500_000, "no pick: the running model");
  assert.equal(contextWindowFor("haiku", "", null), 1_000_000, "measured table: Haiku 5.5 reports 1M");
  assert.equal(modelFamily("claude-opus-5-5[1m]"), "opus");
  // The same 150k of context is a different share of a different window.
  const used = 150_000;
  const before = contextWindowFor("haiku", "claude-haiku-5-5", seen);
  const after = contextWindowFor("sonnet", "claude-haiku-5-5", seen);
  assert.equal(Math.round((used / before) * 100), 15);
  assert.equal(Math.round((used / after) * 100), 75);
  assert.notDeepEqual(contextSegments([{ label: "Messages", tokens: used }], before), contextSegments([{ label: "Messages", tokens: used }], after));
});

test("compact shows only past half the context", () => {
  assert.equal(showCompact(100_000, 200_000), false);
  assert.equal(showCompact(100_001, 200_000), true);
  assert.equal(showCompact(5, 0), false);
});

test("folder name and sample history", () => {
  assert.equal(folderName("C:\\dev\\tideline\\"), "tideline");
  assert.equal(folderName("/home/a/demo-shop"), "demo-shop");
  let h = addSample([], { at: 10, utilization: 0.1 });
  h = addSample(h, { at: 10, utilization: 0.1 });
  h = addSample(h, { at: 5, utilization: 0.05 });
  h = addSample(h, { at: 20, utilization: null });
  assert.deepEqual(h.map((p) => p.at), [5, 10]);
  assert.equal(addSample(h, { at: 30, utilization: 0.2 }, 2).length, 2);
});
