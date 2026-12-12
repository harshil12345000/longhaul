// Derived values for the expanded session card. Pure and erasable TypeScript,
// tested by vitals.logic.test.ts. Usage is always said as what is LEFT, the same number as the vitals ring and the
// status bar.

export type UsageState = "calm" | "watch" | "danger";

/** Window lengths in seconds, by the provider's window name. */
export const WINDOW_SECONDS: Record<string, number> = { five_hour: 5 * 3600, seven_day: 7 * 86400, seven_day_opus: 7 * 86400 };

const clamp01 = (n: number) => Math.max(0, Math.min(1, n));

/** "five_hour" becomes "5 hour", "seven_day_opus" becomes "7 day Opus". */
export function windowShort(w: string): string {
  const map: Record<string, string> = { five_hour: "5 hour", seven_day: "7 day", seven_day_opus: "7 day Opus" };
  return map[w] ?? w.replace(/_/g, " ");
}

/** "38% left", the one usage wording. `utilization` is the used share, 0..1. */
export function leftPct(utilization: number | null | undefined): string {
  if (utilization === null || utilization === undefined) return "no reading";
  return `${Math.round(clamp01(1 - utilization) * 100)}% left`;
}

/**
 * Calm, watch or danger from what is left now and what is projected to be left at the reset. Same thresholds as the
 * vitals ring: danger under 10% left, watch under 30% left or when the pace runs out before the reset.
 */
export function usageState(left: number | null, projectedLeft: number | null = null): UsageState {
  if (left === null) return "calm";
  if (left < 0.1) return "danger";
  if (left < 0.3 || (projectedLeft !== null && projectedLeft <= 0)) return "watch";
  return "calm";
}

export interface UsagePoint { at: number; utilization: number }

export interface Projection {
  /** Used share per second at the current pace, or null when it cannot be told. */
  rate: number | null;
  /** Share left when the window resets at this pace, 0..1, or null. */
  projectedLeft: number | null;
  /** Epoch seconds when the pace runs out before the reset, else null. */
  runsOutAt: number | null;
}

/**
 * The pace of use. With two or more samples inside the current window it is the slope between the first and the
 * last of them; otherwise the average since the window started (the used share over the time elapsed).
 */
export function projectUsage(
  window: string, utilization: number | null, resetsAt: number | null, nowSec: number, history: UsagePoint[] = [],
): Projection {
  const none: Projection = { rate: null, projectedLeft: null, runsOutAt: null };
  const len = WINDOW_SECONDS[window];
  if (utilization === null || resetsAt === null || !len) return none;
  const remaining = resetsAt - nowSec;
  if (remaining <= 0) return none;
  const start = resetsAt - len;
  const inWin = history.filter((p) => p.at >= start && p.at <= nowSec).sort((a, b) => a.at - b.at);
  let rate: number;
  if (inWin.length >= 2 && inWin[inWin.length - 1].at > inWin[0].at) {
    const a = inWin[0];
    const b = inWin[inWin.length - 1];
    rate = Math.max(0, (b.utilization - a.utilization) / (b.at - a.at));
  } else {
    const elapsed = Math.max(60, nowSec - start);
    rate = utilization / elapsed;
  }
  const projectedUsed = utilization + rate * remaining;
  const runsOutAt = rate > 0 && projectedUsed > 1 && utilization < 1 ? Math.round(nowSec + (1 - utilization) / rate) : utilization >= 1 ? nowSec : null;
  return { rate, projectedLeft: clamp01(1 - projectedUsed), runsOutAt };
}

/** Share of the window's time still to go, 0..1: where the "now" tick sits on a gauge that fills with what is left. */
export function timeLeftFrac(window: string, resetsAt: number | null, nowSec: number): number | null {
  const len = WINDOW_SECONDS[window];
  if (resetsAt === null || !len) return null;
  return clamp01((resetsAt - nowSec) / len);
}

export interface UsageGauge {
  window: string;
  label: string;
  /** Share left now, 0..1, or null. */
  left: number | null;
  words: string;
  timeLeft: number | null;
  projectedLeft: number | null;
  runsOutAt: number | null;
  state: UsageState;
  estimated: boolean;
  resetsAt: number | null;
}

export function usageGauge(
  s: { window: string; utilization: number | null; resets_at: number | null; source: string },
  nowSec: number,
  history: UsagePoint[] = [],
): UsageGauge {
  const left = s.utilization === null ? null : clamp01(1 - s.utilization);
  const p = projectUsage(s.window, s.utilization, s.resets_at, nowSec, history);
  return {
    window: s.window,
    label: windowShort(s.window),
    left,
    words: leftPct(s.utilization),
    timeLeft: timeLeftFrac(s.window, s.resets_at, nowSec),
    projectedLeft: p.projectedLeft,
    runsOutAt: p.runsOutAt,
    state: usageState(left, p.projectedLeft),
    estimated: s.source === "estimated",
    resetsAt: s.resets_at,
  };
}

/** "resets 18:59" today, "resets Sat 18:59" further out, "resets in 42m" inside the hour. */
export function resetShort(resetsAt: number | null, nowSec: number): string {
  if (resetsAt === null) return "";
  const d = resetsAt - nowSec;
  if (d <= 0) return "resetting";
  if (d < 3600) return `resets in ${Math.ceil(d / 60)}m`;
  const t = new Date(resetsAt * 1000);
  const hhmm = `${String(t.getHours()).padStart(2, "0")}:${String(t.getMinutes()).padStart(2, "0")}`;
  return d < 86400 ? `resets ${hhmm}` : `resets ${["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][t.getDay()]} ${hhmm}`;
}

/**
 * Sparkline of what was left over the window, as SVG polyline points in a w by h box (x is time from the window
 * start to the reset, y is the share left, top is 100%). Empty when fewer than two samples are in the window.
 */
export function sparkPoints(history: UsagePoint[], window: string, resetsAt: number | null, w: number, h: number): string {
  const len = WINDOW_SECONDS[window];
  if (resetsAt === null || !len) return "";
  const start = resetsAt - len;
  const pts = history.filter((p) => p.at >= start && p.at <= resetsAt).sort((a, b) => a.at - b.at);
  if (pts.length < 2) return "";
  const r = (n: number) => Math.round(n * 10) / 10;
  return pts.map((p) => `${r(((p.at - start) / len) * w)},${r(clamp01(p.utilization) * h)}`).join(" ");
}

export type ContextKey = "system" | "messages" | "tools" | "files";

export interface ContextSegment {
  key: ContextKey;
  label: string;
  tokens: number;
  /** Width on the bar, 0..1 of the context limit. */
  frac: number;
}

const CTX_KEYS: Array<{ key: ContextKey; label: string; match: RegExp }> = [
  { key: "system", label: "System", match: /^system/i },
  { key: "messages", label: "Messages", match: /^messages/i },
  { key: "tools", label: "Tools", match: /^tool/i },
  { key: "files", label: "Files", match: /^files/i },
];

/**
 * The stacked context bar: one segment per category that uses tokens, in a fixed order. The segments add up to at
 * most the context used and never pass the limit.
 */
export function contextSegments(breakdown: Array<{ label: string; tokens: number }>, limit: number): ContextSegment[] {
  const out: ContextSegment[] = [];
  let room = 1;
  for (const k of CTX_KEYS) {
    const tokens = breakdown.filter((b) => k.match.test(b.label)).reduce((n, b) => n + Math.max(0, b.tokens), 0);
    if (tokens <= 0) continue;
    const frac = Math.min(room, limit > 0 ? tokens / limit : 0);
    room -= frac;
    out.push({ key: k.key, label: k.label, tokens, frac });
  }
  return out;
}

/** Transcript estimates by kind, as `heatSegments` in chat.logic.ts gives them ("file", "tool output", the rest). */
export interface SegmentLike { kind: string; tokens: number }

function split(segs: SegmentLike[]): { messages: number; tools: number; files: number } {
  let messages = 0, tools = 0, files = 0;
  for (const s of segs) {
    if (s.kind === "file") files += s.tokens;
    else if (s.kind === "tool output") tools += s.tokens;
    else messages += s.tokens;
  }
  return { messages, tools, files };
}

/**
 * The startup cost: what the first model call of this process saw, minus the estimate of the conversation that
 * came before it (nothing in a fresh chat, the history in a resumed one). Null until the first call.
 */
export function startupTokens(startupAt: { ctx: number; before: number } | null, segs: SegmentLike[]): number | null {
  if (!startupAt || startupAt.ctx <= 0) return null;
  const before = segs.slice(0, startupAt.before).reduce((n, s) => n + Math.max(0, s.tokens), 0);
  return Math.max(0, startupAt.ctx - before);
}

/**
 * Where the context goes. "System and setup" is the measured startup cost (Claude Code's own prompt and tools
 * plus your MCP servers, skills, plugins and CLAUDE.md files); the rest of the measured context is split by
 * the transcript estimates, scaled down when they overshoot, with what they do not explain counted as Messages.
 * Without a startup reading the old rule holds: setup is what the transcript does not explain.
 */
export function contextParts(segs: SegmentLike[], contextTokens: number, startup: number | null): Array<{ label: string; tokens: number }> {
  const est = split(segs);
  const sum = est.messages + est.tools + est.files;
  const total = Math.max(0, contextTokens);
  const system = startup === null ? Math.max(0, total - sum) : Math.min(startup, total);
  const rest = total - system;
  const k = sum > rest && sum > 0 ? rest / sum : 1;
  const tools = Math.round(est.tools * k);
  const files = Math.round(est.files * k);
  const messages = Math.max(0, rest - tools - files);
  return [
    { label: "System and setup", tokens: system },
    { label: "Messages", tokens: startup === null ? Math.round(est.messages * k) : messages },
    { label: "Tool output", tokens: tools },
    { label: "Files", tokens: files },
  ];
}

export interface SetupCounts { tools: number; mcp_tools: number; mcp_servers: number; mcp_connected: number; skills: number; plugins: number; agents: number; slash_commands: number }

export interface SetupTile { key: "mcp" | "skills" | "plugins" | "agents"; label: string; count: number; hint: string }

/** The tiles of "Your setup": only what loads, biggest first by kind. */
export function setupTiles(s: SetupCounts | null): SetupTile[] {
  if (!s) return [];
  const tiles: SetupTile[] = [
    { key: "mcp", label: s.mcp_tools === 1 ? "MCP tool" : "MCP tools", count: s.mcp_tools, hint: `${s.mcp_tools} tools from ${s.mcp_servers} MCP ${s.mcp_servers === 1 ? "server" : "servers"} (${s.mcp_connected} connected)` },
    { key: "skills", label: s.skills === 1 ? "skill" : "skills", count: s.skills, hint: "Skills Claude can load, each listed by name and description" },
    { key: "plugins", label: s.plugins === 1 ? "plugin" : "plugins", count: s.plugins, hint: "Plugins add skills, commands, agents and hooks" },
    { key: "agents", label: s.agents === 1 ? "agent" : "agents", count: s.agents, hint: "Subagents Claude can hand work to" },
  ];
  return tiles.filter((t) => t.count > 0);
}

/** "98.6k tokens before your first message", or null without a reading. */
export function setupHeadline(startup: number | null, fmt: (n: number) => string): string | null {
  if (startup === null) return null;
  return `${fmt(startup)} tokens before your first message`;
}

/** "opus", "sonnet", "haiku" or "fable" from an alias or a full model name, else null. */
export function modelFamily(model: string): string | null {
  const m = model.toLowerCase().match(/(opus|sonnet|haiku|fable)/);
  return m ? m[1] : null;
}

/** Context windows by model family that were measured, not assumed. Haiku: the CLI's own `result` event reported
 *  `modelUsage["claude-haiku-5-5"].contextWindow = 1000000` (Claude Code 2.1.334, 11 Dec 2026). The other
 *  families are learned from the same report the first time a chat runs them. */
export const MEASURED_WINDOW: Record<string, number> = { haiku: 1_000_000 };
/** Until the CLI reports otherwise. */
export const DEFAULT_WINDOW = 200_000;

/**
 * The context window to show for the model picked in the chat (it updates the moment the picker changes):
 * a `[1m]` variant is 1M; the CLI's last report wins when it was for the same model family; then a window learned
 * from an earlier report of that family (`learned`); then the measured table; then 200k. With no pick, the running model.
 */
export function contextWindowFor(
  picked: string, running: string, seen: { model: string; window: number } | null, learned: Record<string, number> = {},
): number {
  const model = picked.trim() || running.trim();
  if (/\[1m\]|-1m\b/i.test(model)) return 1_000_000;
  const fam = modelFamily(model);
  if (seen && seen.window > 0 && (fam === null ? true : modelFamily(seen.model) === fam)) return seen.window;
  if (fam && learned[fam] > 0) return learned[fam];
  if (fam && MEASURED_WINDOW[fam]) return MEASURED_WINDOW[fam];
  return DEFAULT_WINDOW;
}

/** The Compact button shows only past half the context. */
export function showCompact(contextTokens: number, limit: number): boolean {
  return limit > 0 && contextTokens / limit > 0.5;
}

/** Last folder of a path: "C:/dev/tideline" becomes "tideline". */
export function folderName(path: string): string {
  const parts = path.replace(/\\/g, "/").replace(/\/+$/, "").split("/");
  return parts[parts.length - 1] || path;
}

/** Keeps the last `max` samples per window, newest last, skipping repeats of the same reading time. */
export function addSample(history: UsagePoint[], s: { at: number; utilization: number | null }, max = 48): UsagePoint[] {
  if (s.utilization === null) return history;
  if (history.some((p) => p.at === s.at)) return history;
  const next = [...history, { at: s.at, utilization: s.utilization }].sort((a, b) => a.at - b.at);
  return next.length > max ? next.slice(next.length - max) : next;
}
