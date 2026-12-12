// Subagents of a chat, made visible: who they are, what each is doing, counts for the sidebar and the Team tab,
// and the prefix a message to the team gets. Erasable TypeScript only, so
// `node --experimental-strip-types --test agents.logic.test.ts` runs it without a build.
import type { Item, ToolCall } from "../chat.logic.ts";

export type AgentState = "working" | "waiting" | "done" | "failed";

export interface AgentNote { from: string; text: string; at: number }

/** One subagent as the panel shows it. */
export interface AgentInfo {
  /** The tool call id (or a demo id). */
  id: string;
  /** Display name, "Code reviewer". */
  name: string;
  /** What @mentions match, without spaces: "code-reviewer". Unique within a chat. */
  handle: string;
  /** The task it was given, one line: "Review the scheduler change". */
  role: string;
  model: string | null;
  state: AgentState;
  /** One line of what it is doing now, or what it found. */
  now: string;
  startedAt: number;
  endedAt: number | null;
  tokens: number | null;
  costUsd: number | null;
  /** Name of the agent (or "you") it waits on, when waiting. */
  waitingOn: string | null;
  prompt: string;
  /** The result text it returned, trailers removed. */
  result: string | null;
  /** Latest messages, oldest first. */
  notes: AgentNote[];
}

export interface AgentStats { total: number; working: number; waiting: number; done: number; failed: number }

export const EMPTY_STATS: AgentStats = { total: 0, working: 0, waiting: 0, done: 0, failed: 0 };

const str = (o: unknown, k: string): string => {
  const v = o && typeof o === "object" ? (o as Record<string, unknown>)[k] : undefined;
  return typeof v === "string" ? v.trim() : "";
};

/** "code-reviewer" to "Code reviewer". */
export function displayName(type: string): string {
  const words = type.replace(/[_-]+/g, " ").replace(/\s+/g, " ").trim();
  if (!words) return "Subagent";
  return words[0].toUpperCase() + words.slice(1).toLowerCase();
}

/** "Code reviewer" to "code-reviewer". */
export function handleOf(name: string): string {
  return name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") || "agent";
}

/** Usage numbers some Claude Code versions append to a subagent's result, and the result without them. */
export function splitUsage(text: string | null): { body: string | null; tokens: number | null } {
  if (text == null) return { body: null, tokens: null };
  const m = /total_tokens:\s*(\d+)/i.exec(text);
  const body = text.replace(/<usage>[\s\S]*?<\/usage>/gi, "").replace(/^\s*agentId:.*$/gim, "").trim();
  return { body, tokens: m ? Number(m[1]) : null };
}

function firstLine(text: string, max = 140): string {
  const line = text.split("\n").map((l) => l.trim()).find((l) => l.length > 0) ?? "";
  const plain = line.replace(/[*`_#>]+/g, "").trim();
  return plain.length > max ? plain.slice(0, max - 1).trimEnd() + "…" : plain;
}

function isAgentTool(t: ToolCall): boolean {
  return t.name === "Task" || t.name === "Agent";
}

/** Makes handles unique: a second "researcher" becomes "researcher-2". */
export function uniqueHandles<T extends { handle: string }>(list: T[]): T[] {
  const seen = new Map<string, number>();
  return list.map((a) => {
    const n = (seen.get(a.handle) ?? 0) + 1;
    seen.set(a.handle, n);
    return n === 1 ? a : { ...a, handle: `${a.handle}-${n}` };
  });
}

/** The subagents a chat started: every Task or Agent tool call of its transcript, in order. */
export function agentsFromItems(items: readonly Item[]): AgentInfo[] {
  const out: AgentInfo[] = [];
  for (const it of items) {
    if (it.kind !== "assistant") continue;
    for (const p of it.parts) {
      if (p.kind !== "tool" || !isAgentTool(p.tool)) continue;
      const t = p.tool;
      const type = str(t.input, "subagent_type");
      const role = str(t.input, "description") || "A task";
      const name = displayName(type || "subagent");
      const { body, tokens } = splitUsage(t.result);
      const state: AgentState = t.endedAt === null && !t.isError ? "working" : t.isError ? "failed" : "done";
      const now = state === "working" ? role : state === "failed" ? `Stopped: ${firstLine(body ?? "") || "no reason given"}` : firstLine(body ?? "") || "Finished";
      const notes: AgentNote[] = [{ from: "Claude", text: firstLine(str(t.input, "prompt") || role, 400), at: t.startedAt }];
      if (state !== "working" && body) notes.push({ from: name, text: firstLine(body, 400), at: t.endedAt ?? t.startedAt });
      out.push({
        id: t.id, name, handle: handleOf(type || name), role, model: str(t.input, "model") || null, state, now,
        startedAt: t.startedAt, endedAt: t.endedAt, tokens, costUsd: null, waitingOn: null,
        prompt: str(t.input, "prompt"), result: state === "working" ? null : body, notes,
      });
    }
  }
  return uniqueHandles(out);
}

export function statsOf(list: readonly AgentInfo[]): AgentStats {
  const s = { ...EMPTY_STATS, total: list.length };
  for (const a of list) s[a.state] += 1;
  return s;
}

/** Counts for one chat, from its reducer state. */
export function subagentStats(state: { items: readonly Item[] }): AgentStats {
  return statsOf(agentsFromItems(state.items));
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** The sidebar chip: "10 agents · 5 done", plus "· 3 working" while any runs, or "· 1 failed" once none does. */
export function chipLine(s: AgentStats): string {
  const parts = [plural(s.total, "agent", "agents"), `${s.done} done`];
  if (s.working) parts.push(`${s.working} working`);
  else if (s.failed) parts.push(`${s.failed} failed`);
  return parts.join(" · ");
}

/** The Team header: "10 agents · 3 working · 5 done · 1 waiting · 1 failed", zero counts left out. */
export function summaryLine(s: AgentStats): string {
  const parts = [plural(s.total, "agent", "agents")];
  if (s.working) parts.push(`${s.working} working`);
  if (s.done) parts.push(`${s.done} done`);
  if (s.waiting) parts.push(`${s.waiting} waiting`);
  if (s.failed) parts.push(`${s.failed} failed`);
  return parts.join(" · ");
}

/** The chip's tooltip: one line per state that has any. */
export function breakdown(s: AgentStats): string {
  const rows: string[] = [];
  if (s.working) rows.push(`${s.working} working`);
  if (s.waiting) rows.push(`${s.waiting} waiting`);
  if (s.done) rows.push(`${s.done} done`);
  if (s.failed) rows.push(`${s.failed} failed`);
  return `${plural(s.total, "subagent", "subagents")}: ${rows.join(", ") || "none yet"}`;
}

/** "live" while any works, "idle" when every one finished, "none" without subagents. */
export function chipTone(s: AgentStats): "live" | "attention" | "idle" | "none" {
  if (!s.total) return "none";
  if (s.working) return "live";
  if (s.waiting || s.failed) return "attention";
  return "idle";
}

const ORDER: Record<AgentState, number> = { working: 0, waiting: 1, failed: 2, done: 3 };

/** Working first, then waiting, failed, done; newest first inside a group. */
export function sortAgents(list: readonly AgentInfo[]): AgentInfo[] {
  return [...list].sort((a, b) => ORDER[a.state] - ORDER[b.state] || b.startedAt - a.startedAt);
}

/** Widths of the segmented bar, in percent, in the order working, waiting, failed, done. */
export function segments(s: AgentStats): Array<{ state: AgentState; pct: number; n: number }> {
  if (!s.total) return [];
  return (["done", "working", "waiting", "failed"] as AgentState[])
    .filter((k) => s[k] > 0)
    .map((k) => ({ state: k, n: s[k], pct: (s[k] / s.total) * 100 }));
}

/** "4m 12s", "1h 05m", "38s". */
export function elapsed(ms: number): string {
  const sec = Math.max(0, Math.round(ms / 1000));
  if (sec < 60) return `${sec}s`;
  const m = Math.floor(sec / 60);
  if (m < 60) return `${m}m ${String(sec % 60).padStart(2, "0")}s`;
  return `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
}

/** "12.4k tokens", "980 tokens". */
export function tokensWords(n: number | null): string {
  if (n == null) return "";
  return n >= 1000 ? `${(n / 1000).toFixed(n >= 100_000 ? 0 : 1)}k tokens` : `${n} tokens`;
}

// ------------------------------------------------------------------------------------------------ team message

export type TeamMessage = { ok: true; text: string; to: string[] } | { ok: false; reason: string };

const MENTION = /(^|\s)@([a-z0-9][a-z0-9-]*)/gi;

/**
 * The message the Team box sends through the chat: "[Message to all subagents] text", or with @tags of real
 * subagents "[Message to Planner, Builder] text" (only the tagged ones, the tags taken out of the text).
 * An @word that names no subagent stays in the text as typed.
 */
export function buildTeamMessage(text: string, agents: ReadonlyArray<Pick<AgentInfo, "name" | "handle">>): TeamMessage {
  const byHandle = new Map(agents.map((a) => [a.handle.toLowerCase(), a.name]));
  const to: string[] = [];
  const body = text.replace(MENTION, (all, lead: string, h: string) => {
    const name = byHandle.get(h.toLowerCase());
    if (!name) return all;
    if (!to.includes(name)) to.push(name);
    return lead;
  }).replace(/[ \t]{2,}/g, " ").replace(/^\s+|\s+$/g, "").replace(/^(?:(?:[,;:&]|and\b)\s*)+/i, "");
  if (!body) return { ok: false, reason: to.length ? "Write what to tell them after the names." : "Write a message first." };
  return { ok: true, text: `[Message to ${to.length ? to.join(", ") : "all subagents"}] ${body}`, to };
}

/** The @word being typed at the caret, if any: where it starts and what is typed after the @. */
export function mentionAt(text: string, caret: number): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const m = /(^|\s)@([a-z0-9-]*)$/i.exec(before);
  if (!m) return null;
  return { start: before.length - m[2].length - 1, query: m[2] };
}

/** Subagents whose handle or name starts with (then contains) the query; at most `max`. */
export function mentionMatches<T extends Pick<AgentInfo, "name" | "handle">>(query: string, agents: readonly T[], max = 6): T[] {
  const q = query.toLowerCase();
  const starts = agents.filter((a) => a.handle.startsWith(q) || a.name.toLowerCase().startsWith(q));
  const has = agents.filter((a) => !starts.includes(a) && (a.handle.includes(q) || a.name.toLowerCase().includes(q)));
  return [...starts, ...has].slice(0, max);
}

/** Puts "@handle " in place of the @word being typed. */
export function insertMention(text: string, at: { start: number; query: string }, handle: string): { text: string; caret: number } {
  const end = at.start + 1 + at.query.length;
  const next = `${text.slice(0, at.start)}@${handle} ${text.slice(end).replace(/^ /, "")}`;
  return { text: next, caret: at.start + handle.length + 2 };
}

// ------------------------------------------------------------------------------------------------ remembered counts

export const STATS_KEY = "longhaul.agents.stats";

/** Keeps the last known counts of a chat, so a chat that is not loaded still shows them. Returns the new map. */
export function remember(all: Record<string, AgentStats & { at: number }>, sessionId: string, s: AgentStats, at: number, keep = 200): Record<string, AgentStats & { at: number }> {
  const next = { ...all };
  if (!s.total) delete next[sessionId];
  else next[sessionId] = { ...s, at };
  const ids = Object.keys(next);
  if (ids.length > keep) for (const id of ids.sort((a, b) => next[a].at - next[b].at).slice(0, ids.length - keep)) delete next[id];
  return next;
}

/** True when the counts differ (so the store writes only on a change). */
export function sameStats(a: AgentStats | undefined, b: AgentStats): boolean {
  return !!a && a.total === b.total && a.working === b.working && a.waiting === b.waiting && a.done === b.done && a.failed === b.failed;
}
