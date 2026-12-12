// Browser-only mock of the Claude Code chat backend (chat_start, chat_send, chat_interrupt, chat_permission,
// chat_close, chat_sessions, chat_history). It streams believable ChatEvents with real pacing: thinking, markdown,
// a code block, tool calls with results, a permission request that waits for an answer, and the turn cost.
// Scenarios from `?mock=`: `empty` (no sessions), `error` (every chat call fails), `stream-perf` (a restored chat
// streams 20000 tokens at about 150 per second, then sets window.__longhaulStreamDone), anything else is the
// default rich data: the made up Tideline habit tracker workspace. Registration is deferred to a microtask
// (see shell.ts for why).
import { MockChannel, registerMock } from "../index";
import type { ChatEvent, ChatInfo, ChatStartOpts, ChatUsage, ForkOpts, ForkResult, PermissionDecision, RewindResult, SessionInfo } from "../gen";
import type { JsonValue } from "../gen/serde_json/JsonValue";
import { MOCK_MOBILE, MOCK_REPO, MOCK_WEB } from "./shell";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";
/** The demo project (Tideline). Follows the shell's demo entry so the chats stay under it. */
const CWD = MOCK_REPO;
const MOBILE = MOCK_MOBILE;
const WEB = MOCK_WEB;
const MODELS: Record<string, string> = { opus: "claude-opus-5", sonnet: "claude-sonnet-5-5", haiku: "claude-haiku-5-5", fable: "claude-fable-5" };

const fail = (what: string): never => {
  throw new Error(what);
};
const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const usage = (input: number, output: number, read = 0, create = 0): ChatUsage => ({
  input_tokens: input, output_tokens: output, cache_read_tokens: read, cache_creation_tokens: create,
});
let uid = 0;
const id = (p: string) => `${p}_${Date.now().toString(36)}${(++uid).toString(36)}`;

// ------------------------------------------------------------------------------------------------ sessions and history
// Made up data only: no real users, people, prices or contact details.

const H = 3600e3;
const now = Date.now();
const S = (n: number, cwd: string, title: string, preview: string, hoursAgo: number, messages: number): SessionInfo => ({
  session_id: `5b1e2c4a-0d1f-4e55-9a1c-${n.toString(16).padStart(12, "0")}`, cwd, title, preview, updated_ms: now - hoursAgo * H, messages, created_ms: now - hoursAgo * H - ((n * 37) % 90) * H,
});
const sessions: SessionInfo[] = [
  S(1, CWD, "Why does the streak reset at midnight UTC?", "Days were cut in UTC, not in the user's zone. count.ts now counts with localDay().", 0.4, 14),
  S(2, CWD, "The reminder is sent twice on the first day", "Signup queued one send and the daily run queued another. A dedupe key of habit id plus local date stops the second.", 3.2, 22),
  S(3, CWD, "Add tests for the reminder window", "Twelve made up cases around 22:00 and 07:00 local, for Sam in Lisbon and Jo in Tokyo.", 27, 9),
  S(4, CWD, "Plan the night run for reminders", "Four tasks: one send a day, the reminder window, the first day, plain reminder text. Each gets a check that fails today.", 30, 31),
  S(5, CWD, "Rename Habit to Routine everywhere", "Types, routes and screen text renamed; the API keeps /habits as an alias for one release.", 3 * 24, 11),
  S(6, CWD, "Review the check-ins table change", "Added not null on zone and an index for the streak query.", 5 * 24, 6),
  S(7, CWD, "Explain the streak rules to a new teammate", "One short paragraph each: local day, rest day, reset, change of time zone.", 12 * 24, 18),
  S(8, CWD, "Speed up the API tests", "One in-memory database per file instead of per test: 41 s down to 12 s.", 20 * 24, 5),
];

const other: Record<string, SessionInfo[]> = {
  [MOBILE.toLowerCase()]: [
    S(21, MOBILE, "Today screen shows the streak badge", "Each habit row shows its streak as a number with the word days, never by color alone.", 1.5, 8),
    S(22, MOBILE, "Empty state for a user with no habits yet", "Explains what a habit is and offers one action: add the first habit.", 50, 16),
    S(23, MOBILE, "Check in from the lock screen widget", "One tap checks in; the widget shows today's count and an undo for five seconds.", 4 * 24, 12),
    S(24, MOBILE, "Why does the habit editor lose unsaved changes?", "Switching tabs remounted the editor. The draft now lives in the screen state.", 9 * 24, 7),
    S(25, MOBILE, "Dark mode for the weekly chart", "Bars read the theme tokens; contrast checked at 4.5 to 1.", 15 * 24, 9),
  ],
  [WEB.toLowerCase()]: [
    S(31, WEB, "Rewrite the hero in plain words", "One sentence on what Tideline does, one on what it never does.", 6, 12),
    S(32, WEB, "Add a how it works section", "Three steps on the page: pick a habit, check in once a day, see your week.", 2 * 24, 10),
    S(33, WEB, "Pricing page placeholder without numbers", "Says Tideline is free during the beta and asks people to join the list.", 4 * 24, 5),
    S(34, WEB, "The hero image is too heavy on phones", "Served AVIF at three widths; the page loads 380 KB lighter.", 8 * 24, 6),
    S(35, WEB, "Signup form posts to a test inbox only", "Local and preview builds post to a mock endpoint, never a real inbox.", 14 * 24, 8),
  ],
};
/** `?mock=many`: 500 made up chats in the first project, to measure the sidebar list. */
let many: SessionInfo[] | null = null;
function manySessions(): SessionInfo[] {
  const topics = ["Fix the flaky", "Plan the", "Review the", "Explain the", "Speed up the", "Add tests for the", "Rename the", "Clean up the"];
  const things = ["streak counter", "reminder scheduler", "weekly summary", "check-in route", "habit editor", "streak badge", "rest day rule", "time zone helper"];
  many ??= [...sessions, ...Array.from({ length: 500 - sessions.length }, (_, i) => S(1000 + i, CWD, `${topics[i % 8]} ${things[(i * 3) % 8]} ${i + 1}`, "Made up chat for the long list test.", 1 + i * 2.7, 3 + (i % 20)))];
  return many;
}
const allSessions = () => [...sessions, ...Object.values(other).flat()];
function sessionsFor(cwd: unknown): SessionInfo[] {
  const key = String(cwd ?? "").replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  if (key === CWD.toLowerCase() || !key) return scenario === "stream-perf" ? sessions.slice(0, 1) : scenario === "many" ? manySessions() : sessions;
  return scenario === "stream-perf" ? [] : other[key] ?? [];
}

/** Builds the events of a saved transcript, in the order the backend's normalizer replays them. */
class Script {
  events: ChatEvent[] = [];
  private tools = 0;
  user(text: string) {
    this.events.push({ type: "raw", json: JSON.stringify({ type: "user", text }) });
    // Demo only: the real history has no checkpoints (they exist only for messages sent in this app run).
    this.events.push({ type: "raw", json: JSON.stringify({ type: "checkpoint", turn_id: id("turn") }) });
  }
  msg(text: string, tools: Array<[string, JsonValue, string, boolean?]> = [], ctx = 18_000) {
    const mid = id("msg");
    for (const [name, input, result, isError] of tools) {
      const tid = `toolu_${++this.tools}`;
      this.events.push({ type: "tool_use_start", message_id: mid, tool_id: tid, name });
      this.events.push({ type: "tool_use_done", tool_id: tid, name, input });
      this.events.push({ type: "message_done", message_id: mid, text: "", model: MODELS.sonnet, usage: usage(6, 120, ctx, 900) });
      this.events.push({ type: "tool_result", tool_id: tid, content: result, is_error: !!isError });
    }
    if (text) this.events.push({ type: "message_done", message_id: tools.length ? id("msg") : mid, text, model: MODELS.sonnet, usage: usage(8, 260, ctx, 400) });
  }
}

const STREAK_TS = `import type { Checkin } from "../habits/habit";\n\nconst DAY_MS = 86_400_000;\n\n/** Days in a row with a check-in, ending today. */\nexport function currentStreak(checkins: Checkin[], zone: string, today = new Date()): number {\n  const days = new Set(checkins.map((c) => c.at.toISOString().slice(0, 10)));\n  let streak = 0;\n  for (let d = today.getTime(); days.has(new Date(d).toISOString().slice(0, 10)); d -= DAY_MS) streak++;\n  return streak;\n}\n`;
const STREAK_TEST = `import { expect, test } from "vitest";\nimport { currentStreak } from "../../src/streaks/count";\nimport { checkin } from "../fixtures/users";\n\ntest("three days in a row is a streak of three", () => {\n  expect(currentStreak([checkin("2026-03-26T09:00Z"), checkin("2026-03-27T09:00Z"), checkin("2026-03-28T09:00Z")], "UTC", new Date("2026-03-28T12:00Z"))).toBe(3);\n});\n\ntest("a missed day ends the streak", () => {\n  expect(currentStreak([checkin("2026-03-26T09:00Z"), checkin("2026-03-28T09:00Z")], "UTC", new Date("2026-03-28T12:00Z"))).toBe(1);\n});\n`;

function richHistory(): ChatEvent[] {
  const s = new Script();
  s.user("Jo checked in at 08:30 in Tokyo every day this week, but her streak went back to 1 this morning. Sam in Lisbon says his resets around 1 at night. Can you find out why the streak resets at midnight UTC?");
  s.msg("", [
    ["Read", { file_path: `${CWD}/AGENTS.md` }, "# AGENTS.md\n\n- Streaks are counted in the user's local day.\n- Dates are stored in UTC; the user's zone comes from their settings, never from the server.\n- Reminders never send between 22:00 and 07:00 local.\n- Run npm run check before saying done.\n"],
    ["Grep", { pattern: "currentStreak\\(", glob: "src/**/*.ts" }, "src/streaks/count.ts:6:export function currentStreak(checkins: Checkin[], zone: string, today = new Date()): number {\nsrc/api/checkins.ts:24:  const streak = currentStreak(await store.checkins(habit.id), user.zone);\nweb/pages/today.tsx:41:  const streak = currentStreak(habit.checkins, user.zone);"],
    ["Read", { file_path: `${CWD}/src/streaks/count.ts` }, STREAK_TS],
    ["Task", { subagent_type: "researcher", description: "Find how days are cut", prompt: "In src/, find every place a timestamp becomes a calendar day, and say which zone it uses. Cite files." }, "src/streaks/count.ts cuts days with toISOString().slice(0, 10), which is always UTC. src/streaks/localDay.ts already turns a timestamp into the user's local date, but only the weekly summary uses it."],
  ], 14_200);
  s.msg(
    "Found it. `currentStreak()` in `src/streaks/count.ts` takes the user's `zone` but never uses it: it cuts every check-in into a day with `toISOString().slice(0, 10)`, which is a **UTC** date. For Jo in Tokyo, a check-in at 08:30 is still the day before in UTC, so two mornings can land on one UTC day and the next day looks missed.\n\n`src/streaks/localDay.ts` already turns a timestamp into the user's local date, so the fix is to count with it:\n\n```ts\nconst days = new Set(checkins.map((c) => localDay(c.at, zone)));\nlet streak = 0;\nfor (let d = localDay(today, zone); days.has(d); d = previousDay(d)) streak++;\n```\n\nWant me to fix it and add a test?",
    [], 16_800,
  );
  s.user("Yes, fix it. Keep the change small.");
  s.msg("", [
    ["Edit", { file_path: `${CWD}/src/streaks/count.ts`, old_string: "  const days = new Set(checkins.map((c) => c.at.toISOString().slice(0, 10)));\n  let streak = 0;\n  for (let d = today.getTime(); days.has(new Date(d).toISOString().slice(0, 10)); d -= DAY_MS) streak++;", new_string: "  // Streaks are counted in the user's local day, never in UTC.\n  const days = new Set(checkins.map((c) => localDay(c.at, zone)));\n  let streak = 0;\n  for (let d = localDay(today, zone); days.has(d); d = previousDay(d)) streak++;" }, "The file src/streaks/count.ts has been updated."],
    ["Edit", { file_path: `${CWD}/tests/streaks/count.test.ts`, old_string: "test(\"a missed day ends the streak\"", new_string: "test(\"morning check-ins in Tokyo count for their own local day\", () => {\n  expect(currentStreak([checkin(\"2026-03-26T23:30Z\"), checkin(\"2026-03-27T23:30Z\"), checkin(\"2026-03-28T23:30Z\")], \"Asia/Tokyo\", new Date(\"2026-03-29T01:00Z\"))).toBe(3);\n});\n\ntest(\"a missed day ends the streak\"" }, "The file tests/streaks/count.test.ts has been updated."],
    ["Skill", { skill: "verify" }, "Loaded the verify skill: run the real checks before saying done."],
    ["Bash", { command: "npm test -- tests/streaks", description: "Run the streak tests" }, " ✓ tests/streaks/count.test.ts (3 tests) 6ms\n ✓ tests/streaks/local-day.test.ts (8 tests) 5ms\n\n Test Files  2 passed (2)\n      Tests  11 passed (11)\n   Duration  598ms"],
    ["Task", { subagent_type: "code-reviewer", description: "Review the streak change", prompt: "Review the diff in src/streaks for bugs and missing tests. Do not edit." }, "No bugs found. One gap: no test covers a check-in at 23:30 local, just before midnight in a zone west of UTC. Worth adding."],
  ], 21_400);
  s.msg(
    "Fixed, and the streak tests pass.\n\n| File | Change |\n|---|---|\n| `src/streaks/count.ts` | counts check-ins in the user's local day with `localDay()` |\n| `tests/streaks/count.test.ts` | new case: morning check-ins in Tokyo keep a streak of three |\n\nThe old tests all used UTC, so they passed before the fix too. I can add a case for a check-in just before local midnight if you want that pinned down as well.",
    [], 23_900,
  );
  return s.events;
}

/** Demo only: made up summary text in the shape Claude Code writes at a compaction. */
const COMPACT_SUMMARY = "This session is being continued from a previous conversation that ran out of context. The summary below covers the earlier portion of the conversation.\n\nSummary:\n1. The user asked to plan the night run for reminders.\n2. Four tasks were agreed: one send per habit per local day, the 22:00 to 07:00 reminder window, the first day, plain reminder text. Each gets a check that fails today.\n3. Open work: write the failing test for the first day's reminder.";

function shortHistory(info: SessionInfo): ChatEvent[] {
  const s = new Script();
  s.user(info.title);
  s.msg("", [["Read", { file_path: `${info.cwd}/README.md` }, "Run the checks with npm run check. Everything runs locally with made up users.\n"]], 9_000);
  s.msg(info.preview + "\n\nNothing else needed changing. The checks are green.", [], 11_000);
  if (info.messages > 30) {
    // The longest demo chat was compacted on its own once (one calm row, the summary behind an expander).
    s.events.push({ type: "compacted", trigger: "auto", pre_tokens: 167_400, post_tokens: 18_900 });
    s.events.push({ type: "compact_summary", text: COMPACT_SUMMARY });
  }
  if (info.messages > 20) {
    // A longer chat has a follow up, so rewind and fork have more than one message to go back to.
    s.user("Add a test that fails without the fix.");
    s.msg("", [["Edit", { file_path: `${info.cwd}/tests/reminders/dedupe.test.ts`, old_string: "describe(\"dedupe\", () => {", new_string: "describe(\"dedupe\", () => {\n  test(\"signup and the daily run send one reminder on the first day\", async () => {\n    expect(await queuedReminders(habit, \"2026-03-28\")).toHaveLength(1);\n  });" }, "The file tests/reminders/dedupe.test.ts has been updated."]], 12_500);
    s.msg("Added the test. It fails on the old code and passes with the fix.", [], 13_000);
  }
  return s.events;
}

// ------------------------------------------------------------------------------------------------ live chats

interface MockChat {
  ch: MockChannel<ChatEvent>;
  sessionId: string;
  model: string;
  /** Bumped on interrupt and close: a running script stops at its next step. */
  gen: number;
  running: boolean;
  waiting: { requestId: string; resolve: (d: PermissionDecision) => void } | null;
  mode: string;
}
const chats = new Map<string, MockChat>();

class Cancelled extends Error {}

function stepper(c: MockChat) {
  const gen = c.gen;
  const alive = () => {
    if (c.gen !== gen) throw new Cancelled();
  };
  const emit = (e: ChatEvent) => {
    alive();
    c.ch.send(e);
  };
  const wait = async (ms: number) => {
    await sleep(ms);
    alive();
  };
  /** Streams text as word-sized tokens at about `tps` tokens per second, one send per 16 ms tick. */
  const stream = async (mid: string, text: string, tps: number, kind: "text_delta" | "thinking_delta" = "text_delta") => {
    const tokens = text.match(/\S+\s*|\s+/g) ?? [];
    let i = 0;
    let budget = 0;
    let last = performance.now();
    while (i < tokens.length) {
      await wait(16);
      const t = performance.now();
      budget += ((t - last) / 1000) * tps;
      last = t;
      const n = Math.max(1, Math.floor(budget));
      budget -= n;
      emit({ type: kind, message_id: mid, text: tokens.slice(i, i + n).join("") });
      i += n;
    }
    return tokens.length;
  };
  const tool = async (mid: string, name: string, input: JsonValue, tps = 400) => {
    const tid = id("toolu");
    emit({ type: "tool_use_start", message_id: mid, tool_id: tid, name });
    const json = JSON.stringify(input);
    for (let k = 0; k < json.length; k += 18) {
      emit({ type: "tool_input_delta", tool_id: tid, partial_json: json.slice(k, k + 18) });
      await wait(Math.round(18_000 / tps / 6));
    }
    emit({ type: "tool_use_done", tool_id: tid, name, input });
    return tid;
  };
  return { emit, wait, stream, tool };
}

async function richTurn(c: MockChat, text: string) {
  const { emit, wait, stream, tool } = stepper(c);
  const t0 = performance.now();
  emit({ type: "status", state: "requesting" });
  await wait(450);
  const m1 = id("msg");
  emit({ type: "message_start", message_id: m1 });
  emit({ type: "status", state: "thinking" });
  await stream(m1, `The person asked: "${text.slice(0, 80)}". The streak fix is in, but no test covers a check-in just before local midnight in a zone west of UTC. I should look at the existing streak tests before I add anything, then run only the streak suite so the turn stays short.`, 90, "thinking_delta");
  await wait(200);
  await stream(m1, "I'll check the existing streak tests first.", 60);
  const g = await tool(m1, "Grep", { pattern: "test\\(", path: "tests/streaks" });
  await wait(380);
  emit({ type: "tool_result", tool_id: g, content: "tests/streaks/count.test.ts:5:test(\"three days in a row is a streak of three\", () => {\ntests/streaks/count.test.ts:9:test(\"morning check-ins in Tokyo count for their own local day\", () => {\ntests/streaks/count.test.ts:13:test(\"a missed day ends the streak\", () => {", is_error: false });
  const r = await tool(m1, "Read", { file_path: `${CWD}/tests/streaks/count.test.ts` });
  await wait(260);
  emit({ type: "tool_result", tool_id: r, content: STREAK_TEST, is_error: false });
  emit({ type: "message_done", message_id: m1, text: "I'll check the existing streak tests first.", model: c.model, usage: usage(4, 210, 24_100, 1_300) });

  const m2 = id("msg");
  emit({ type: "message_start", message_id: m2 });
  const t2 = "Every case checks in during the day. I'll add a case where Sam checks in at 23:30 in Lisbon in summer, which is already the next day in UTC, so a late check-in can never land on the wrong day, then run the suite.";
  await stream(m2, t2, 70);
  const e = await tool(m2, "Edit", {
    file_path: `${CWD}/tests/streaks/count.test.ts`,
    old_string: "test(\"a missed day ends the streak\"",
    new_string: "test(\"a check-in at 23:30 local counts for that local day\", () => {\n  expect(currentStreak([checkin(\"2026-06-01T22:30Z\"), checkin(\"2026-06-02T22:30Z\")], \"Europe/Lisbon\", new Date(\"2026-06-02T22:45Z\"))).toBe(2);\n});\n\ntest(\"a missed day ends the streak\"",
  });
  await wait(300);
  emit({ type: "tool_result", tool_id: e, content: "The file tests/streaks/count.test.ts has been updated.", is_error: false });
  const b = await tool(m2, "Bash", { command: "npm test -- tests/streaks/count.test.ts", description: "Run the streak tests" });
  emit({ type: "message_done", message_id: m2, text: t2, model: c.model, usage: usage(5, 340, 26_800, 900) });
  const requestId = id("req");
  emit({ type: "permission_request", request_id: requestId, tool_id: b, tool_name: "Bash", input: { command: "npm test -- tests/streaks/count.test.ts", description: "Run the streak tests" }, suggestions: [{ type: "addRules", rules: [{ toolName: "Bash", ruleContent: "npm test:*" }], behavior: "allow", destination: "localSettings" }] });
  const decision = await new Promise<PermissionDecision>((resolve) => (c.waiting = { requestId, resolve }));
  c.waiting = null;
  const m3 = id("msg");
  let final: string;
  if (decision.allow) {
    await wait(900);
    emit({ type: "tool_result", tool_id: b, content: ` RUN  v3.2.4 ${CWD}\n\n ✓ tests/streaks/count.test.ts (4 tests) 7ms\n   ✓ three days in a row is a streak of three\n   ✓ morning check-ins in Tokyo count for their own local day\n   ✓ a check-in at 23:30 local counts for that local day\n   ✓ a missed day ends the streak\n\n Test Files  1 passed (1)\n      Tests  4 passed (4)\n   Start at  14:02:11\n   Duration  412ms`, is_error: false });
    emit({ type: "message_start", message_id: m3 });
    final = "All four streak tests pass. The new case checks in at 23:30 in Lisbon, which is already the next day in UTC, and the streak still counts it for the local day, so a late check-in never lands on the wrong day.\n\n- `tests/streaks/count.test.ts`: one new test, *a check-in at 23:30 local counts for that local day*\n- No source changes in this turn\n\nRun it yourself with:\n\n```sh\nnpm test -- tests/streaks/count.test.ts\n```\n";
  } else {
    await wait(200);
    emit({ type: "tool_result", tool_id: b, content: "Permission to use Bash was denied.", is_error: true });
    emit({ type: "message_start", message_id: m3 });
    final = "Understood, I did not run anything. The new test is in `tests/streaks/count.test.ts`; run `npm test` when you are ready.";
  }
  await stream(m3, final, 75);
  emit({ type: "message_done", message_id: m3, text: final, model: c.model, usage: usage(6, 380, 28_900, 700) });
  emit({ type: "turn_result", ok: true, text: final, cost_usd: 0.0412, duration_ms: Math.round(performance.now() - t0), turns: 3, usage: usage(15, 930, 79_800, 2_900), stop_reason: "end_turn", error: null });
  emit({ type: "status", state: "idle" });
}

// ------------------------------------------------------------------------------------------------ web output
// A turn that builds a page: writes an HTML file, starts a dev server (its ready line carries the local address)
// and saves two screenshots, which the reply names. The chat shows the screenshots inline and opens the page in
// the Preview tab. `chat_image` answers with drawn sample pictures of the made up Tideline site.

/** A made up screenshot of the Tideline site, drawn as SVG (no real page, no real data). */
function sampleShot(w: number, h: number, mobile: boolean): string {
  const pad = mobile ? 18 : 48;
  const col = mobile ? w - pad * 2 : 520;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">
<rect width="${w}" height="${h}" fill="#eef5f3"/>
<rect width="${w}" height="${mobile ? 52 : 64}" fill="#123331"/>
<circle cx="${pad + 10}" cy="${mobile ? 26 : 32}" r="9" fill="#3aa597"/>
<rect x="${pad + 28}" y="${mobile ? 21 : 26}" width="70" height="11" rx="3" fill="#dcefeb"/>
${mobile ? "" : `<rect x="${w - pad - 300}" y="27" width="56" height="9" rx="3" fill="#7f9894"/><rect x="${w - pad - 220}" y="27" width="56" height="9" rx="3" fill="#7f9894"/><rect x="${w - pad - 120}" y="20" width="120" height="24" rx="12" fill="#3aa597"/>`}
<rect x="${pad}" y="${mobile ? 92 : 132}" width="${col}" height="${mobile ? 26 : 40}" rx="5" fill="#1d3b38"/>
<rect x="${pad}" y="${mobile ? 128 : 184}" width="${col * 0.8}" height="${mobile ? 26 : 40}" rx="5" fill="#1d3b38"/>
<rect x="${pad}" y="${mobile ? 172 : 250}" width="${col * 0.9}" height="10" rx="3" fill="#7f9894"/>
<rect x="${pad}" y="${mobile ? 190 : 270}" width="${col * 0.7}" height="10" rx="3" fill="#7f9894"/>
<rect x="${pad}" y="${mobile ? 222 : 312}" width="${mobile ? col : 168}" height="${mobile ? 40 : 44}" rx="${mobile ? 20 : 22}" fill="#3aa597"/>
${mobile ? `<rect x="${pad}" y="300" width="${col}" height="170" rx="10" fill="#d3e8e3"/>` : `<rect x="${w - pad - 420}" y="120" width="420" height="300" rx="14" fill="#d3e8e3"/><circle cx="${w - pad - 210}" cy="270" r="64" fill="none" stroke="#3aa597" stroke-width="10"/>`}
${[0, 1, 2].map((i) => mobile ? `<rect x="${pad}" y="${500 + i * 86}" width="${col}" height="70" rx="10" fill="#ffffff"/>` : `<rect x="${pad + i * ((w - pad * 2 + 24) / 3)}" y="470" width="${(w - pad * 2 - 48) / 3}" height="140" rx="12" fill="#ffffff"/>`).join("")}
</svg>`;
  return `data:image/svg+xml;base64,${btoa(svg)}`;
}

async function siteTurn(c: MockChat, text: string) {
  const { emit, wait, stream, tool } = stepper(c);
  const t0 = performance.now();
  emit({ type: "status", state: "requesting" });
  await wait(700);
  const m1 = id("msg");
  emit({ type: "message_start", message_id: m1 });
  emit({ type: "status", state: "thinking" });
  await stream(m1, `The person wants: "${text.slice(0, 80)}". The site folder already has a Vite setup. I will write the page as one HTML file with the hero copy from the brief, start the dev server so the page can be seen, then take a desktop and a phone screenshot with the existing shot script so the change can be checked without opening a browser. Keep the hero to one sentence on what Tideline does and one on what it never does.`, 60, "thinking_delta");
  await wait(300);
  await stream(m1, "I'll write the page, start the dev server and take two screenshots.", 60);
  const w = await tool(m1, "Write", { file_path: `${WEB}/landing/index.html`, content: "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\"><title>Tideline</title></head>\n<body>\n  <h1>Small habits, kept gently, one day at a time</h1>\n</body>\n</html>\n" });
  await wait(600);
  emit({ type: "tool_result", tool_id: w, content: `File created successfully at: ${WEB}/landing/index.html`, is_error: false });
  const d = await tool(m1, "Bash", { command: "npm run dev -- --port 5173", description: "Start the dev server", run_in_background: true });
  await wait(1400);
  emit({ type: "tool_result", tool_id: d, content: "> tideline-web@0.4.0 dev\n> vite --port 5173\n\n  VITE v6.2.0  ready in 412 ms\n\n  ➜  Local:   http://localhost:5173/\n  ➜  Network: use --host to expose", is_error: false });
  const s1 = await tool(m1, "Bash", { command: "node scripts/shot.mjs http://localhost:5173 --out screenshots", description: "Take a desktop and a phone screenshot" });
  await wait(1800);
  emit({ type: "tool_result", tool_id: s1, content: "Saved screenshots/home-desktop.png (1280x720)\nSaved screenshots/home-phone.png (390x844)", is_error: false });
  emit({ type: "message_done", message_id: m1, text: "I'll write the page, start the dev server and take two screenshots.", model: c.model, usage: usage(5, 420, 22_400, 1_100) });
  const m2 = id("msg");
  emit({ type: "message_start", message_id: m2 });
  const say = "The landing page is up at http://localhost:5173 and open in the panel on the right.\n\n![The landing page on a desktop](screenshots/home-desktop.png)\n\nOn a phone the call to action stays above the fold: `screenshots/home-phone.png`.\n\n- `landing/index.html`: the hero, three steps and the contact button\n- No prices and no real contact details, as the brief asks";
  await stream(m2, say, 80);
  emit({ type: "message_done", message_id: m2, text: say, model: c.model, usage: usage(6, 360, 24_900, 600) });
  emit({ type: "turn_result", ok: true, text: say, cost_usd: 0.0287, duration_ms: Math.round(performance.now() - t0), turns: 2, usage: usage(11, 780, 47_300, 1_700), stop_reason: "end_turn", error: null });
  emit({ type: "status", state: "idle" });
}

/** Plan mode: reads, then proposes a plan with ExitPlanMode and changes nothing. */
async function planTurn(c: MockChat, text: string) {
  const { emit, wait, stream, tool } = stepper(c);
  const t0 = performance.now();
  emit({ type: "status", state: "requesting" });
  await wait(400);
  const m1 = id("msg");
  emit({ type: "message_start", message_id: m1 });
  await stream(m1, `Planning only, nothing changes yet. The request: "${text.slice(0, 60)}".`, 90, "thinking_delta");
  const r = await tool(m1, "Read", { file_path: `${CWD}/src/reminders/scheduler.ts` });
  await wait(250);
  emit({ type: "tool_result", tool_id: r, content: "export async function scheduleReminder(habit: Habit, user: User, now: Date): Promise<void> {\n  const at = nextReminder(habit, user, now);\n  if (at) await queue.add({ habitId: habit.id, at });\n}\n", is_error: false });
  const plan = "1. Add a failing test: signup and the daily run both queue a reminder on the first day\n2. Give each reminder a dedupe key of habit id plus local date and skip a key that is already queued\n3. Keep the 22:00 to 07:00 local window: a reminder due inside it moves to 07:00\n4. Run npm test -- tests/reminders";
  const p = await tool(m1, "ExitPlanMode", { plan });
  emit({ type: "tool_result", tool_id: p, content: "Plan shown to the user.", is_error: false });
  const say = "Here is the plan. Nothing has changed yet.\n\n" + plan + "\n\nSwitch to Ask first or Auto when you want me to do it, or run it overnight.";
  await stream(m1, say, 80);
  emit({ type: "message_done", message_id: m1, text: say, model: c.model, usage: usage(4, 300, 21_000, 600) });
  emit({ type: "turn_result", ok: true, text: say, cost_usd: 0.0118, duration_ms: Math.round(performance.now() - t0), turns: 1, usage: usage(4, 300, 21_000, 600), stop_reason: "end_turn", error: null });
  emit({ type: "status", state: "idle" });
}

/** /compact and /context pass through to the CLI; the mock answers like it would. */
async function cliTurn(c: MockChat, text: string) {
  const { emit, wait, stream } = stepper(c);
  await wait(300);
  if (text.startsWith("/compact")) {
    // What the backend's normalizer gives for a real /compact: the echo, the boundary, the summary, the result.
    emit({ type: "user_message", message_id: id("u"), text: "/compact" });
    await wait(900);
    emit({ type: "compacted", trigger: "manual", pre_tokens: 84_210, post_tokens: 6_300 });
    emit({ type: "compact_summary", text: COMPACT_SUMMARY });
    emit({ type: "turn_result", ok: true, text: "", cost_usd: 0.012, duration_ms: 1200, turns: 0, usage: usage(0, 0), stop_reason: null, error: null });
    return;
  }
  const m = id("msg");
  emit({ type: "message_start", message_id: m });
  const say = "Context: system 9k, tools 4k, messages 6k, files 5k.";
  await stream(m, say, 120);
  emit({ type: "message_done", message_id: m, text: say, model: c.model, usage: usage(4, 40, 8_000, 0) });
  emit({ type: "turn_result", ok: true, text: say, cost_usd: 0.002, duration_ms: 900, turns: 1, usage: usage(4, 40, 8_000, 0), stop_reason: "end_turn", error: null });
}

// ------------------------------------------------------------------------------------------------ the perf stream

const WORDS = "the streak counter reads each check-in local day zone habit weekly summary reminder queue scheduler history api route step renders rows once per frame so the list stays smooth while tokens arrive and the scroll stays pinned to the bottom only when you are already there".split(" ");

function perfReply(turn: number, approxTokens: number): string {
  let seed = turn * 7919 + 13;
  const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  const sentence = () => {
    const n = 8 + Math.floor(rnd() * 12);
    const w = Array.from({ length: n }, () => WORDS[Math.floor(rnd() * WORDS.length)]);
    w[0] = w[0][0].toUpperCase() + w[0].slice(1);
    return w.join(" ") + ".";
  };
  const out: string[] = [`## Step ${turn + 1}`];
  let tokens = 3;
  let k = 0;
  while (tokens < approxTokens) {
    k++;
    let block: string;
    if (k % 5 === 0) block = "```ts\n" + Array.from({ length: 6 }, (_, i) => `const streak${i} = habits.filter((h) => h.streak > ${i}).length;`).join("\n") + "\n```";
    else if (k % 4 === 0) block = Array.from({ length: 4 }, () => `- ${sentence()}`).join("\n");
    else block = Array.from({ length: 3 }, sentence).join(" ");
    out.push(block);
    tokens += (block.match(/\S+\s*/g) ?? []).length;
  }
  return out.join("\n\n") + "\n";
}

async function perfStream(c: MockChat) {
  const { emit, wait, stream, tool } = stepper(c);
  const TOTAL = 20_000;
  const TURNS = 10;
  let sent = 0;
  for (let t = 0; t < TURNS; t++) {
    emit({ type: "raw", json: JSON.stringify({ type: "user", text: `Continue with step ${t + 1} of the streak code clean up.` }) });
    for (let m = 0; m < 2; m++) {
      const mid = id("msg");
      emit({ type: "message_start", message_id: mid });
      const text = perfReply(t * 2 + m, TOTAL / (TURNS * 2));
      sent += await stream(mid, text, 150);
      if (m === 0) {
        const tid = await tool(mid, "Read", { file_path: `${CWD}/src/streaks/count.ts` });
        emit({ type: "tool_result", tool_id: tid, content: STREAK_TS, is_error: false });
      }
      emit({ type: "message_done", message_id: mid, text, model: c.model, usage: usage(5, 1000, 30_000 + sent, 0) });
    }
    emit({ type: "turn_result", ok: true, text: "", cost_usd: 0.012, duration_ms: 13_000, turns: 2, usage: usage(10, 2000, 60_000, 0), stop_reason: "end_turn", error: null });
    await wait(120);
  }
  (window as unknown as { __longhaulStreamDone?: boolean }).__longhaulStreamDone = true;
}

// ------------------------------------------------------------------------------------------------ handlers

function getChat(chatId: unknown): MockChat {
  const c = chats.get(String(chatId));
  if (!c) throw new Error("This chat has closed. Start a new one.");
  return c;
}

function run(c: MockChat, task: Promise<void>) {
  c.running = true;
  task.catch((e) => {
    if (!(e instanceof Cancelled)) console.warn("chat mock:", e);
  }).finally(() => {
    c.running = false;
  });
}

function register() {
  registerMock("chat_sessions", (a) => (scenario === "error" ? fail("Could not read past sessions.") : scenario === "empty" ? [] : sessionsFor(a.cwd)));
  registerMock("chat_history", (a) => {
    if (scenario === "error") fail("Could not read this session.");
    if (scenario === "stream-perf") return [];
    const info = allSessions().find((s) => s.session_id === a.sessionId);
    if (!info) fail("That session no longer exists.");
    return info === sessions[0] ? richHistory() : shortHistory(info!);
  });
  registerMock("chat_start", (a): ChatInfo => {
    if (scenario === "error") fail("Could not start Claude Code. Check that it is installed and signed in.");
    const opts = a.opts as ChatStartOpts;
    const ch = a.onEvent as MockChannel<ChatEvent>;
    const chatId = id("chat");
    const sessionId = opts.resume_session ?? crypto.randomUUID();
    const model = MODELS[opts.model ?? "sonnet"] ?? opts.model ?? MODELS.sonnet;
    const c: MockChat = { ch, sessionId, model, gen: 0, running: false, waiting: null, mode: opts.permission_mode ?? "default" };
    chats.set(chatId, c);
    setTimeout(() => {
      if (!chats.has(chatId)) return;
      ch.send({ type: "started", session_id: sessionId, model, cwd: opts.cwd || CWD, tools: ["Bash", "Edit", "Glob", "Grep", "Read", "Task", "Write"], version: "2.1.37", permission_mode: opts.permission_mode ?? "default", setup: opts.lean ? { tools: 31, mcp_tools: 0, mcp_servers: 0, mcp_connected: 0, skills: 3, plugins: 0, agents: 2, slash_commands: 20 } : { tools: 52, mcp_tools: 21, mcp_servers: 3, mcp_connected: 3, skills: 12, plugins: 2, agents: 4, slash_commands: 41 } });
      if (scenario === "stream-perf") setTimeout(() => run(c, perfStream(c)), 300);
    }, 120);
    return { chat_id: chatId, session_id: opts.resume_session };
  });
  registerMock("chat_send", (a) => {
    if (scenario === "error") fail("Claude Code did not accept the message.");
    const c = getChat(a.chatId);
    if (c.running) return; // the real CLI queues; the view queues before it gets here
    const text = String(a.text ?? "");
    c.ch.send({ type: "raw", json: JSON.stringify({ type: "checkpoint", turn_id: id("turn") }) });
    if (/^\/(compact|context)\b/.test(text)) run(c, cliTurn(c, text));
    else run(c, c.mode === "plan" ? planTurn(c, text) : /\b(landing|website|web page|screenshot|preview)\b/i.test(text) ? siteTurn(c, text) : richTurn(c, text));
  });
  registerMock("chat_interrupt", (a) => {
    const c = getChat(a.chatId);
    if (!c.running) return;
    c.gen++;
    c.waiting?.resolve({ allow: false, message: null, always: false, updated_input: null });
    c.waiting = null;
    setTimeout(() => {
      c.ch.send({ type: "turn_result", ok: false, text: "", cost_usd: 0.006, duration_ms: 2100, turns: 1, usage: usage(4, 120, 20_000, 0), stop_reason: null, error: "error_during_execution" });
      c.ch.send({ type: "status", state: "idle" });
    }, 160);
  });
  registerMock("chat_permission", (a) => {
    const c = getChat(a.chatId);
    if (c.waiting && c.waiting.requestId === a.requestId) c.waiting.resolve(a.decision as PermissionDecision);
  });
  registerMock("chat_rewind_files", (a): RewindResult => {
    if (scenario === "error") fail("Could not rewind the files.");
    getChat(a.chatId);
    if (typeof a.turnId !== "string" || !a.turnId) fail("That checkpoint is no longer available.");
    return {
      files: [
        { path: "src/streaks/count.ts", change: "modified" },
        { path: "tests/streaks/count.test.ts", change: "modified" },
      ],
      restored: !!a.confirm,
    };
  });
  // Rewind conversation to here / Fork from here: a new chat on a new session (the original is untouched).
  registerMock("chat_fork", (a): ForkResult => {
    if (scenario === "error") fail("Could not fork this conversation.");
    const opts = a.opts as ForkOpts;
    const from = getChat(opts.chat_id);
    const ch = a.onEvent as MockChannel<ChatEvent>;
    const chatId = id("chat");
    const sessionId = crypto.randomUUID();
    const c: MockChat = { ch, sessionId, model: from.model, gen: 0, running: false, waiting: null, mode: from.mode };
    chats.set(chatId, c);
    setTimeout(() => {
      if (chats.has(chatId)) ch.send({ type: "started", session_id: sessionId, model: c.model, cwd: CWD, tools: ["Bash", "Edit", "Glob", "Grep", "Read", "Task", "Write"], version: "2.1.37", permission_mode: c.mode });
    }, 120);
    const title = allSessions().find((s) => s.session_id === from.sessionId)?.title ?? "Conversation";
    return { chat_id: chatId, session_id: sessionId, title: `${title} (fork)`, prompts: opts.keep_turn ? 2 : 1, files_restored: opts.rewind_turn ? 2 : 0 };
  });
  registerMock("chat_fork_undo", (a) => {
    const c = chats.get(String(a.chatId));
    if (!c) fail("Only a fork made just now can be undone.");
    c!.gen++;
    chats.delete(String(a.chatId));
    return true;
  });
  registerMock("chat_image", (a) => {
    if (scenario === "error") fail("Could not read that image.");
    const path = String(a.path ?? "").replace(/\\/g, "/");
    const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
    const known: Record<string, [number, number, boolean]> = { "home-desktop.png": [1280, 720, false], "home-phone.png": [390, 844, true] };
    const k = known[name];
    if (!k) fail("That image does not exist.");
    const data_url = sampleShot(k[0], k[1], k[2]);
    return { path, media_type: "image/svg+xml", bytes: Math.round(data_url.length * 0.75), data_url };
  });
  registerMock("chat_close", (a) => {
    const c = chats.get(String(a.chatId));
    if (!c) return;
    c.gen++;
    chats.delete(String(a.chatId));
  });
}

queueMicrotask(register);

// The folder picker: hand out a folder that is not in the project list yet, so "Add project" visibly adds one.
// Registered after shell.ts (a macrotask later) so it wins over the shell's fixed answer.
const PICKABLE = ["C:/dev/tideline-docs", "C:/dev/tideline-design", "D:/work/habit-bench", MOCK_MOBILE, MOCK_WEB, MOCK_REPO];
setTimeout(() => {
  registerMock("pick_folder", () => {
    if (scenario === "error") fail("The Longhaul backend did not answer.");
    let listed: string[] = [];
    try {
      // The project store's browser key (see state/storageKey.ts).
      const raw = localStorage.getItem("longhaul.browser.projects") ?? localStorage.getItem("longhaul.projects") ?? "{}";
      listed = (JSON.parse(raw).projects ?? []).map((p: { id: string }) => p.id);
    } catch {
      /* nothing listed */
    }
    return PICKABLE.find((p) => !listed.includes(p.toLowerCase())) ?? PICKABLE[PICKABLE.length - 1];
  });
}, 0);
