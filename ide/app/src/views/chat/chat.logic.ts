// The chat reducer and the pure helpers of the chat view. Erasable TypeScript only (no enums, no parameter
// properties) so `node --experimental-strip-types --test chat.logic.test.ts` runs it without a build.
//
// The reducer folds normalized stream-json events (ChatEvent, see ipc/gen/ChatEvent.ts and the mapping in
// src-tauri/src/chat/normalize.rs) into a transcript of items. It never mutates its input: every changed item
// is a new object, so the virtualized list re-renders only the rows whose object changed.

import type { ChatEvent, ChatUsage, SessionInfo, StartupSetup } from "../../lib/ipc/gen";

// ------------------------------------------------------------------------------------------------ types

export interface ToolCall {
  id: string;
  name: string;
  /** The input JSON as streamed so far. */
  inputJson: string;
  /** Parsed input: the final value once done, a best effort parse of the partial JSON before that. */
  input: unknown;
  done: boolean;
  result: string | null;
  isError: boolean;
  startedAt: number;
  endedAt: number | null;
}

export type Part =
  | { kind: "text"; text: string }
  | { kind: "thinking"; text: string; startedAt: number; endedAt: number | null }
  | { kind: "tool"; tool: ToolCall };

export interface UserItem { kind: "user"; key: string; text: string; images: number; echoed: boolean }
export interface AssistantItem { kind: "assistant"; key: string; messageId: string; parts: Part[]; streaming: boolean; model: string }
export type PermissionState = "pending" | "allowed" | "always" | "denied" | "expired";
export interface PermissionItem {
  kind: "permission";
  key: string;
  requestId: string;
  toolId: string | null;
  toolName: string;
  input: unknown;
  state: PermissionState;
}
export interface TurnItem {
  kind: "turn";
  key: string;
  ok: boolean;
  costUsd: number | null;
  durationMs: number;
  usage: ChatUsage;
  error: string | null;
  interrupted: boolean;
  denials: number;
  model: string;
  /** Permission mode the turn ran in ("plan" turns offer "Run this overnight"). */
  mode: string;
}
export interface NoticeItem { kind: "notice"; key: string; tone: "info" | "warn" | "danger"; text: string }
/** Claude Code compacted the conversation: one calm row; the summary Claude wrote sits behind an expander. */
export interface CompactItem {
  kind: "compact";
  key: string;
  /** "manual" (/compact) or "auto". */
  trigger: string;
  preTokens: number | null;
  postTokens: number | null;
  summary: string | null;
}
export type Item = UserItem | AssistantItem | PermissionItem | TurnItem | NoticeItem | CompactItem;

export interface RetryInfo { attempt: number; max: number; delayMs: number; error: string; at: number }
export interface RateInfo { status: string; window: string | null; utilization: number | null; resetsAt: number | null }

export interface ChatState {
  items: Item[];
  /** Counter for item keys. */
  seq: number;
  sessionId: string | null;
  model: string;
  cwd: string;
  version: string | null;
  permissionMode: string | null;
  /** A turn is in flight (from send until turn_result). */
  running: boolean;
  /** Last coarse status from the backend: thinking, tool, requesting, idle... */
  status: string;
  turnStartedAt: number | null;
  /** tool id to the key of the assistant item that holds it. */
  toolAt: Record<string, string>;
  /** Permission requests waiting for an answer. */
  pending: number;
  totals: { costUsd: number; inputTokens: number; outputTokens: number; turns: number };
  /** Tokens the model saw on its last call (input plus cache), the best measure of context use. */
  contextTokens: number;
  /** A banner level problem: the process exited, start failed. Cleared by `started`. */
  error: string | null;
  exited: boolean;
  retry: RetryInfo | null;
  rate: RateInfo | null;
  interrupting: boolean;
  /** Permission requests denied in the current turn. */
  turnDenials: number;
  /** Permission mode of the turn in flight. */
  turnMode: string;
  /** The first model call of this process: its context and the index of its reply, so the startup cost (what the
   *  owner's Claude setup loads before any message) can be told apart from the conversation. */
  startupAt: { ctx: number; before: number; stale?: boolean } | null;
  /** What the setup loaded, counted from `started`. */
  setup: StartupSetup | null;
  /** The context window the CLI last reported, with the model it ran. */
  windowSeen: { model: string; window: number } | null;
}

export function initialChat(): ChatState {
  return {
    items: [], seq: 0, sessionId: null, model: "", cwd: "", version: null, permissionMode: null,
    running: false, status: "idle", turnStartedAt: null, toolAt: {}, pending: 0,
    totals: { costUsd: 0, inputTokens: 0, outputTokens: 0, turns: 0 }, contextTokens: 0,
    error: null, exited: false, retry: null, rate: null, interrupting: false, turnDenials: 0, turnMode: "default",
    startupAt: null, setup: null, windowSeen: null,
  };
}

// ------------------------------------------------------------------------------------------------ item helpers

function nextKey(s: ChatState): [string, number] {
  return [`k${s.seq + 1}`, s.seq + 1];
}

function indexOfKey(items: Item[], key: string): number {
  for (let i = items.length - 1; i >= 0; i--) if (items[i].key === key) return i;
  return -1;
}

function withItem(items: Item[], index: number, item: Item): Item[] {
  const next = items.slice();
  next[index] = item;
  return next;
}

function findAssistant(items: Item[], messageId: string): number {
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i];
    if (it.kind === "assistant" && it.messageId === messageId) return i;
    // Messages of earlier turns never receive deltas again: stop at the last user message (or compaction).
    if (it.kind === "user" || it.kind === "compact") break;
  }
  return -1;
}

/** Index of the assistant item for `messageId`, creating it at the end when missing. */
function ensureAssistant(s: ChatState, messageId: string): [ChatState, number] {
  let i = findAssistant(s.items, messageId);
  if (i < 0 && !messageId) {
    // The normalizer names no message (no message_start seen): use the last open assistant item.
    const last = s.items[s.items.length - 1];
    if (last && last.kind === "assistant") i = s.items.length - 1;
  }
  if (i >= 0) return [s, i];
  const [key, seq] = nextKey(s);
  const item: AssistantItem = { kind: "assistant", key, messageId, parts: [], streaming: true, model: s.model };
  return [{ ...s, seq, items: [...s.items, item] }, s.items.length];
}

function closeThinking(parts: Part[], now: number): Part[] {
  const last = parts[parts.length - 1];
  if (last && last.kind === "thinking" && last.endedAt === null) {
    const next = parts.slice();
    next[next.length - 1] = { ...last, endedAt: now };
    return next;
  }
  return parts;
}

function textOf(parts: Part[]): string {
  let t = "";
  for (const p of parts) if (p.kind === "text") t += p.text;
  return t;
}

/** Best effort parse of a streamed JSON object that is not finished yet. */
export function parsePartialJson(src: string): unknown {
  if (!src.trim()) return {};
  if (src.length > 8192) return undefined;
  for (const tail of ["", '"}', "}", '"]}', "]}", '""}', ':""}']) {
    try {
      return JSON.parse(src + tail);
    } catch {
      /* try the next closing */
    }
  }
  return undefined;
}

function updateTool(s: ChatState, toolId: string, fn: (t: ToolCall) => ToolCall): ChatState | null {
  const key = s.toolAt[toolId];
  if (!key) return null;
  const i = indexOfKey(s.items, key);
  if (i < 0) return null;
  const it = s.items[i] as AssistantItem;
  const pi = it.parts.findIndex((p) => p.kind === "tool" && p.tool.id === toolId);
  if (pi < 0) return null;
  const parts = it.parts.slice();
  parts[pi] = { kind: "tool", tool: fn((it.parts[pi] as { kind: "tool"; tool: ToolCall }).tool) };
  return { ...s, items: withItem(s.items, i, { ...it, parts }) };
}

function addTool(s: ChatState, messageId: string, id: string, name: string, now: number): ChatState {
  if (s.toolAt[id]) return s;
  const [s1, i] = ensureAssistant(s, messageId);
  const it = s1.items[i] as AssistantItem;
  const tool: ToolCall = { id, name, inputJson: "", input: {}, done: false, result: null, isError: false, startedAt: now, endedAt: null };
  const parts = [...closeThinking(it.parts, now), { kind: "tool" as const, tool }];
  return { ...s1, items: withItem(s1.items, i, { ...it, parts, streaming: true }), toolAt: { ...s1.toolAt, [id]: it.key } };
}

/** Puts the message's final text in place. Text that arrived as deltas stays where it streamed. */
function reconcileText(parts: Part[], text: string): Part[] {
  const have = textOf(parts);
  if (have === text || !text) return parts;
  if (text.startsWith(have)) {
    const rest = text.slice(have.length);
    const last = parts[parts.length - 1];
    if (last && last.kind === "text") return [...parts.slice(0, -1), { kind: "text", text: last.text + rest }];
    return [...parts, { kind: "text", text: rest }];
  }
  // The deltas and the final text disagree: trust the final text, keep the tools in place.
  const out: Part[] = [];
  let placed = false;
  for (const p of parts) {
    if (p.kind === "text") {
      if (!placed) out.push({ kind: "text", text });
      placed = true;
    } else out.push(p);
  }
  if (!placed) out.push({ kind: "text", text });
  return out;
}

// ------------------------------------------------------------------------------------------------ the reducer

export function reduce(s: ChatState, e: ChatEvent, now: number): ChatState {
  switch (e.type) {
    case "started":
      return {
        ...s, sessionId: e.session_id || s.sessionId, model: e.model || s.model, cwd: e.cwd || s.cwd,
        version: e.version, permissionMode: e.permission_mode, exited: false, error: null,
        // A (re)started process measures its startup again on its first call; the old reading shows until then.
        setup: e.setup ?? null, startupAt: s.startupAt ? { ...s.startupAt, stale: true } : null,
      };
    case "message_start": {
      const [s1] = ensureAssistant(s, e.message_id);
      return s1;
    }
    case "text_delta": {
      if (!e.text) return s;
      const [s1, i] = ensureAssistant(s, e.message_id);
      const it = s1.items[i] as AssistantItem;
      let parts = closeThinking(it.parts, now);
      const last = parts[parts.length - 1];
      if (last && last.kind === "text") parts = [...parts.slice(0, -1), { kind: "text", text: last.text + e.text }];
      else parts = [...parts, { kind: "text", text: e.text }];
      return { ...s1, retry: null, items: withItem(s1.items, i, { ...it, parts, streaming: true }) };
    }
    case "thinking_delta": {
      const [s1, i] = ensureAssistant(s, e.message_id);
      const it = s1.items[i] as AssistantItem;
      const last = it.parts[it.parts.length - 1];
      const parts =
        last && last.kind === "thinking" && last.endedAt === null
          ? [...it.parts.slice(0, -1), { ...last, text: last.text + e.text }]
          : [...it.parts, { kind: "thinking" as const, text: e.text, startedAt: now, endedAt: null }];
      return { ...s1, retry: null, items: withItem(s1.items, i, { ...it, parts, streaming: true }) };
    }
    case "tool_use_start":
      return addTool(s, e.message_id, e.tool_id, e.name, now);
    case "tool_input_delta":
      return (
        updateTool(s, e.tool_id, (t) => {
          const inputJson = t.inputJson + e.partial_json;
          const parsed = parsePartialJson(inputJson);
          return { ...t, inputJson, input: parsed === undefined ? t.input : parsed };
        }) ?? s
      );
    case "tool_use_done": {
      const s1 = s.toolAt[e.tool_id] ? s : addTool(s, "", e.tool_id, e.name, now);
      return updateTool(s1, e.tool_id, (t) => ({ ...t, name: e.name || t.name, input: e.input, done: true })) ?? s1;
    }
    case "tool_result":
      return (
        updateTool(s, e.tool_id, (t) => ({ ...t, done: true, result: e.content, isError: e.is_error, endedAt: now })) ?? s
      );
    case "message_done": {
      const [s1, i] = ensureAssistant(s, e.message_id);
      const it = s1.items[i] as AssistantItem;
      const parts = reconcileText(closeThinking(it.parts, now), e.text);
      const u = e.usage;
      const ctx = u.input_tokens + u.cache_read_tokens + u.cache_creation_tokens;
      return {
        ...s1,
        model: e.model || s1.model,
        contextTokens: ctx > 0 ? ctx : s1.contextTokens,
        startupAt: s1.startupAt && !s1.startupAt.stale ? s1.startupAt : ctx > 0 ? { ctx, before: i } : s1.startupAt,
        items: withItem(s1.items, i, { ...it, parts, streaming: false, model: e.model || it.model }),
      };
    }
    case "permission_request": {
      const [key, seq] = nextKey(s);
      const item: PermissionItem = {
        kind: "permission", key, requestId: e.request_id, toolId: e.tool_id, toolName: e.tool_name, input: e.input, state: "pending",
      };
      return { ...s, seq, items: [...s.items, item], pending: s.pending + 1, status: "waiting" };
    }
    case "turn_result":
      return finishTurn(s, e, now);
    case "rate_limit":
      return { ...s, rate: { status: e.status, window: e.window, utilization: e.utilization, resetsAt: e.resets_at } };
    case "api_retry":
      return { ...s, retry: { attempt: e.attempt, max: e.max_retries, delayMs: e.delay_ms, error: e.error, at: now } };
    case "status":
      return { ...s, status: e.state };
    case "error": {
      const [key, seq] = nextKey(s);
      return { ...s, seq, items: [...s.items, { kind: "notice", key, tone: "danger", text: e.message }] };
    }
    case "exited": {
      const failed = e.code !== 0 && !s.interrupting;
      const ended = s.running ? stopStreaming(s, now) : s;
      return {
        ...ended,
        running: false, exited: true, interrupting: false, pending: 0, status: "idle", turnStartedAt: null,
        error: failed ? `Claude Code stopped unexpectedly${e.code === null ? "" : ` (exit code ${e.code})`}.` : s.error,
      };
    }
    case "raw":
      return rawEvent(s, e.json);
    case "compacted":
      return compacted(s, e.trigger, e.pre_tokens, e.post_tokens);
    case "compact_summary":
      return compactSummary(s, e.text);
    case "command_output": {
      const [key, seq] = nextKey(s);
      return { ...s, seq, items: [...s.items, { kind: "notice", key, tone: "info", text: e.text }] };
    }
  }
  // Newer backends send the person's own message as `user_message` (bindings regenerate later).
  const any = e as { type: string; text?: unknown };
  if (any.type === "user_message" && typeof any.text === "string") return rawEvent(s, JSON.stringify({ type: "user", text: any.text }));
  return s;
}

function rawEvent(s: ChatState, json: string): ChatState {
  let v: unknown;
  try {
    v = JSON.parse(json);
  } catch {
    return s;
  }
  if (!v || typeof v !== "object") return s;
  const o = v as { type?: unknown; text?: unknown };
  if (o.type !== "user" || typeof o.text !== "string") return s;
  // The CLI may echo the message the person just sent: mark it instead of showing it twice.
  for (let i = s.items.length - 1; i >= 0; i--) {
    const it = s.items[i];
    if (it.kind === "user") {
      if (!it.echoed && it.text.trim() === o.text.trim()) return { ...s, items: withItem(s.items, i, { ...it, echoed: true }) };
      break;
    }
  }
  const [key, seq] = nextKey(s);
  return { ...s, seq, items: [...s.items, { kind: "user", key, text: o.text, images: 0, echoed: true }] };
}

/** What the context holds right after a compaction when the CLI gave no count: the startup reading (setup and
 *  first prompt) of this process, if fresh. The summary is added when it arrives; the next model call corrects it. */
function afterCompactBase(s: ChatState): number {
  return s.startupAt && !s.startupAt.stale ? s.startupAt.ctx : 0;
}

function compacted(s: ChatState, trigger: string, pre: number | null, post: number | null): ChatState {
  const [key, seq] = nextKey(s);
  const item: CompactItem = { kind: "compact", key, trigger: trigger || "manual", preTokens: pre, postTokens: post, summary: null };
  return { ...s, seq, items: [...s.items, item], contextTokens: post ?? afterCompactBase(s) };
}

/** The summary joins the compaction row it belongs to (the newest one without a summary since the last message). */
function compactSummary(s: ChatState, text: string): ChatState {
  for (let i = s.items.length - 1; i >= 0; i--) {
    const it = s.items[i];
    if (it.kind === "compact") {
      if (it.summary !== null) break;
      const ctx = it.postTokens === null ? s.contextTokens + estTokens(text) : s.contextTokens;
      return { ...s, contextTokens: ctx, items: withItem(s.items, i, { ...it, summary: text }) };
    }
    if (it.kind === "assistant") break;
  }
  // A summary with no boundary seen (an older CLI): still a compaction row, never the person's message.
  const s1 = compacted(s, "manual", null, null);
  return compactSummary(s1, text);
}

/** What the compaction row says. */
export function compactRow(it: CompactItem): { title: string; tokens: string; hasSummary: boolean } {
  const title = it.trigger === "auto" ? "Compacted session (automatic)" : "Compacted session";
  const tokens =
    it.preTokens !== null && it.postTokens !== null ? `${fmtTokens(it.preTokens)} → ${fmtTokens(it.postTokens)} tokens`
    : it.preTokens !== null ? `from ${fmtTokens(it.preTokens)} tokens`
    : "";
  return { title, tokens, hasSummary: !!it.summary };
}

/** A short built in command on one line (`/compact`, `/model sonnet`): shown as a command chip, not a bubble. */
export function isCommandText(text: string): boolean {
  return text.length <= 160 && /^\/[A-Za-z][\w:-]*(?:[ \t][^\n]*)?$/.test(text.trim());
}

/** Ends streaming on every item of the current turn: open tools end, pending permissions expire. */
function stopStreaming(s: ChatState, now: number): ChatState {
  let changed = false;
  const items = s.items.map((it) => {
    if (it.kind === "assistant" && (it.streaming || it.parts.some((p) => (p.kind === "tool" && p.tool.endedAt === null) || (p.kind === "thinking" && p.endedAt === null)))) {
      changed = true;
      const parts = it.parts.map((p): Part => {
        if (p.kind === "tool" && p.tool.endedAt === null) return { kind: "tool", tool: { ...p.tool, done: true, endedAt: now } };
        if (p.kind === "thinking" && p.endedAt === null) return { ...p, endedAt: now };
        return p;
      });
      return { ...it, parts, streaming: false };
    }
    if (it.kind === "permission" && it.state === "pending") {
      changed = true;
      return { ...it, state: "expired" as const };
    }
    return it;
  });
  return changed ? { ...s, items } : s;
}

function finishTurn(s: ChatState, e: Extract<ChatEvent, { type: "turn_result" }>, now: number): ChatState {
  const s1 = stopStreaming(s, now);
  const [key, seq] = nextKey(s1);
  const interrupted = s.interrupting || (!e.ok && /interrupt|aborted|cancel/i.test(e.error ?? ""));
  const turn: TurnItem = {
    kind: "turn", key, ok: e.ok, costUsd: e.cost_usd, durationMs: e.duration_ms, usage: e.usage,
    error: e.ok || interrupted ? null : e.error ?? "The turn ended with an error.", interrupted, denials: s.turnDenials, model: s.model, mode: s.turnMode,
  };
  return {
    ...s1, seq, items: [...s1.items, turn],
    running: false, status: "idle", turnStartedAt: null, pending: 0, retry: null, interrupting: false, turnDenials: 0,
    windowSeen: e.context_window ? { model: s.model, window: e.context_window } : s.windowSeen,
    totals: {
      costUsd: s.totals.costUsd + (e.cost_usd ?? 0),
      inputTokens: s.totals.inputTokens + e.usage.input_tokens + e.usage.cache_read_tokens + e.usage.cache_creation_tokens,
      outputTokens: s.totals.outputTokens + e.usage.output_tokens,
      turns: s.totals.turns + 1,
    },
  };
}

export function reduceAll(s: ChatState, events: ChatEvent[], now: number): ChatState {
  let out = s;
  for (const e of events) out = reduce(out, e, now);
  return out;
}

// ------------------------------------------------------------------------------------------------ actions from the person

export function userSent(s: ChatState, text: string, images: number, now: number, mode = "default"): ChatState {
  const [key, seq] = nextKey(s);
  return {
    ...s, seq, turnMode: mode, items: [...s.items, { kind: "user", key, text, images, echoed: false }],
    running: true, status: "requesting", turnStartedAt: now, error: null, exited: false, retry: null, interrupting: false, turnDenials: 0,
  };
}

export type Decision = "allowed" | "always" | "denied";

export function decidePermission(s: ChatState, requestId: string, decision: Decision): ChatState {
  for (let i = s.items.length - 1; i >= 0; i--) {
    const it = s.items[i];
    if (it.kind === "permission" && it.requestId === requestId) {
      if (it.state !== "pending") return s;
      return {
        ...s, items: withItem(s.items, i, { ...it, state: decision }), pending: Math.max(0, s.pending - 1),
        status: s.pending - 1 > 0 ? "waiting" : "tool", turnDenials: s.turnDenials + (decision === "denied" ? 1 : 0),
      };
    }
  }
  return s;
}

export function interruptRequested(s: ChatState): ChatState {
  return s.running ? { ...s, interrupting: true } : s;
}

/** Start or send failed before the backend could answer. */
export function chatFailed(s: ChatState, message: string, now: number): ChatState {
  const s1 = s.running ? stopStreaming(s, now) : s;
  return { ...s1, running: false, status: "idle", turnStartedAt: null, pending: 0, interrupting: false, error: message };
}

// ------------------------------------------------------------------------------------------------ describing tools

export function relPath(p: string, cwd: string): string {
  const n = p.replace(/\\/g, "/");
  const c = cwd.replace(/\\/g, "/").replace(/\/+$/, "");
  if (c && n.toLowerCase().startsWith(c.toLowerCase() + "/")) return n.slice(c.length + 1);
  return n;
}

function str(v: unknown, k: string): string {
  if (v && typeof v === "object" && k in v) {
    const x = (v as Record<string, unknown>)[k];
    if (typeof x === "string") return x;
    if (typeof x === "number") return String(x);
  }
  return "";
}

function num(v: unknown, k: string): number | null {
  if (v && typeof v === "object" && k in v) {
    const x = (v as Record<string, unknown>)[k];
    if (typeof x === "number" && Number.isFinite(x)) return x;
  }
  return null;
}

const lineCount = (s: string) => (s ? s.replace(/\n$/, "").split("\n").length : 0);

export type ToolKind = "read" | "edit" | "write" | "bash" | "grep" | "glob" | "task" | "web" | "todo" | "generic";

export interface ToolSummary {
  kind: ToolKind;
  /** Short verb in the past or present, for example "Read" or "Run". */
  verb: string;
  /** The main subject: a path, a command, a pattern. Shown in mono. */
  target: string;
  /** A quiet extra, for example "lines 40 to 120" or "+3 -1". */
  detail: string;
}

export function toolKind(name: string): ToolKind {
  switch (name) {
    case "Read": case "NotebookRead": return "read";
    case "Edit": case "MultiEdit": case "NotebookEdit": return "edit";
    case "Write": return "write";
    case "Bash": case "PowerShell": case "BashOutput": return "bash";
    case "Grep": return "grep";
    case "Glob": case "LS": return "glob";
    case "Task": case "Agent": return "task";
    case "WebFetch": case "WebSearch": return "web";
    case "TodoWrite": return "todo";
  }
  return "generic";
}

export function summarizeTool(t: Pick<ToolCall, "name" | "input" | "result">, cwd: string): ToolSummary {
  const kind = toolKind(t.name);
  const i = t.input;
  const path = relPath(str(i, "file_path") || str(i, "notebook_path") || str(i, "path"), cwd);
  switch (kind) {
    case "read": {
      const off = num(i, "offset");
      const lim = num(i, "limit");
      let detail = "";
      if (off !== null && lim !== null) detail = `lines ${off} to ${off + lim - 1}`;
      else if (off !== null) detail = `from line ${off}`;
      else if (t.result !== null) detail = `${lineCount(t.result)} lines`;
      return { kind, verb: "Read", target: path, detail };
    }
    case "edit": {
      const d = editStats(i);
      return { kind, verb: "Edit", target: path, detail: d.add || d.del ? `+${d.add} -${d.del}` : "" };
    }
    case "write":
      return { kind, verb: "Write", target: path, detail: str(i, "content") ? `${lineCount(str(i, "content"))} lines` : "" };
    case "bash":
      return { kind, verb: "Run", target: (str(i, "command") || str(i, "bash_id")).split("\n")[0], detail: str(i, "description") };
    case "grep": {
      const where = str(i, "glob") || relPath(str(i, "path"), cwd);
      const hits = t.result !== null ? lineCount(t.result.trim()) : null;
      return { kind, verb: "Search", target: str(i, "pattern"), detail: [where && `in ${where}`, hits !== null && plural(hits, "match", "matches")].filter(Boolean).join(", ") };
    }
    case "glob": {
      const hits = t.result !== null ? lineCount(t.result.trim()) : null;
      return { kind, verb: "Find files", target: str(i, "pattern") || path, detail: hits !== null ? plural(hits, "file", "files") : "" };
    }
    case "task":
      return { kind, verb: "Subagent", target: str(i, "description") || "task", detail: str(i, "subagent_type") };
    case "web":
      return { kind, verb: t.name === "WebSearch" ? "Search the web" : "Fetch", target: str(i, "query") || str(i, "url"), detail: "" };
    case "todo": {
      const todos = i && typeof i === "object" && Array.isArray((i as { todos?: unknown }).todos) ? (i as { todos: unknown[] }).todos.length : 0;
      return { kind, verb: "Update the plan", target: "", detail: todos ? plural(todos, "step", "steps") : "" };
    }
  }
  if (t.name === "ExitPlanMode") return { kind, verb: "Proposed a plan", target: "", detail: plural(lineCount(str(i, "plan")), "step", "steps") };
  const first = i && typeof i === "object" ? Object.values(i as Record<string, unknown>).find((x) => typeof x === "string") : undefined;
  return { kind, verb: t.name || "Tool", target: typeof first === "string" ? first.split("\n")[0] : "", detail: "" };
}

/** The status line words while a tool runs: "Reading src/a.rs". */
export function activeToolWords(t: Pick<ToolCall, "name" | "input" | "result">, cwd: string): string {
  const s = summarizeTool(t, cwd);
  const verbs: Record<ToolKind, string> = {
    read: "Reading", edit: "Editing", write: "Writing", bash: "Running", grep: "Searching for", glob: "Finding",
    task: "Asking a subagent:", web: t.name === "WebSearch" ? "Searching the web for" : "Fetching", todo: "Updating the plan", generic: `Using ${t.name}`,
  };
  return [verbs[s.kind], s.kind === "generic" ? "" : s.target].filter(Boolean).join(" ");
}

function plural(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

function editPairs(input: unknown): Array<[string, string]> {
  if (!input || typeof input !== "object") return [];
  const o = input as Record<string, unknown>;
  if (Array.isArray(o.edits)) return o.edits.map((x) => [str(x, "old_string"), str(x, "new_string")] as [string, string]);
  if ("old_string" in o || "new_string" in o) return [[str(o, "old_string"), str(o, "new_string")]];
  if ("new_source" in o) return [["", str(o, "new_source")]];
  return [];
}

export function editStats(input: unknown): { add: number; del: number } {
  let add = 0;
  let del = 0;
  for (const [a, b] of editPairs(input)) {
    for (const r of lineDiff(a, b)) {
      if (r.kind === "add") add++;
      else if (r.kind === "del") del++;
    }
  }
  return { add, del };
}

export interface DiffRow { kind: "ctx" | "add" | "del"; text: string }

/** A small line diff (LCS) for the mini diff in Edit cards. Large inputs fall back to remove then add. */
export function lineDiff(before: string, after: string): DiffRow[] {
  const a = before ? before.replace(/\n$/, "").split("\n") : [];
  const b = after ? after.replace(/\n$/, "").split("\n") : [];
  if (a.length * b.length > 160_000) return [...a.map((text) => ({ kind: "del" as const, text })), ...b.map((text) => ({ kind: "add" as const, text }))];
  const n = a.length;
  const m = b.length;
  const dp: number[][] = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
  const out: DiffRow[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (a[i] === b[j]) {
      out.push({ kind: "ctx", text: a[i] });
      i++;
      j++;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) out.push({ kind: "del", text: a[i++] });
    else out.push({ kind: "add", text: b[j++] });
  }
  while (i < n) out.push({ kind: "del", text: a[i++] });
  while (j < m) out.push({ kind: "add", text: b[j++] });
  return out;
}

export function editDiff(input: unknown): DiffRow[] {
  const rows: DiffRow[] = [];
  for (const [a, b] of editPairs(input)) {
    if (rows.length) rows.push({ kind: "ctx", text: "…" });
    rows.push(...lineDiff(a, b));
  }
  return rows;
}

// ------------------------------------------------------------------------------------------------ the status line

export function lastRunningTool(s: ChatState): ToolCall | null {
  for (let i = s.items.length - 1; i >= 0; i--) {
    const it = s.items[i];
    if (it.kind === "user") return null;
    if (it.kind !== "assistant") continue;
    for (let k = it.parts.length - 1; k >= 0; k--) {
      const p = it.parts[k];
      if (p.kind === "tool" && p.tool.endedAt === null) return p.tool;
    }
  }
  return null;
}

/** One plain line about what is happening now, or null when nothing is. */
export function statusLine(s: ChatState, now: number): string | null {
  if (!s.running) return null;
  if (s.interrupting) return "Stopping";
  if (s.pending > 0) return "Waiting for your approval";
  if (s.retry) {
    const left = Math.max(0, Math.ceil((s.retry.at + s.retry.delayMs - now) / 1000));
    return `Claude is busy, retrying${left ? ` in ${left} s` : ""} (attempt ${s.retry.attempt} of ${s.retry.max})`;
  }
  const tool = lastRunningTool(s);
  if (tool) return activeToolWords(tool, s.cwd);
  const last = s.items[s.items.length - 1];
  if (last && last.kind === "assistant") {
    const p = last.parts[last.parts.length - 1];
    if (p && p.kind === "thinking" && p.endedAt === null) return "Thinking";
    if (p && p.kind === "text" && last.streaming) return "Writing";
  }
  if (s.status === "thinking") return "Thinking";
  return "Working";
}

// ------------------------------------------------------------------------------------------------ formatting

export function fmtTokens(n: number): string {
  if (n < 1000) return String(Math.round(n));
  if (n < 10_000) return `${(n / 1000).toFixed(1)}k`;
  if (n < 1_000_000) return `${Math.round(n / 1000)}k`;
  return `${(n / 1_000_000).toFixed(1)}M`;
}

export function fmtCost(usd: number): string {
  if (usd <= 0) return "$0.00";
  if (usd < 0.01) return "<$0.01";
  if (usd < 10) return `$${usd.toFixed(2)}`;
  return `$${usd.toFixed(1)}`;
}

export function fmtDuration(ms: number): string {
  if (ms < 1000) return `${Math.max(0, Math.round(ms))} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(ms < 10_000 ? 1 : 0)} s`;
  const m = Math.floor(ms / 60_000);
  const s = Math.round((ms % 60_000) / 1000);
  return s ? `${m} min ${s} s` : `${m} min`;
}

/** Context window size for a model id or alias. */
export function contextLimit(model: string): number {
  return /\[1m\]|-1m\b/i.test(model) ? 1_000_000 : 200_000;
}

/** Short model name for chips: "claude-sonnet-5-5" becomes "Sonnet 5.5". */
export function modelLabel(model: string): string {
  const m = model.replace(/\[1m\]/i, "").match(/(opus|sonnet|haiku|fable)(?:[-_ ](\d+)(?:[-_.](\d+))?)?/i);
  if (!m) return model || "Claude";
  const name = m[1][0].toUpperCase() + m[1].slice(1).toLowerCase();
  return m[2] ? `${name} ${m[2]}${m[3] && m[3].length < 3 ? `.${m[3]}` : ""}` : name;
}

// ------------------------------------------------------------------------------------------------ sessions

export interface SessionGroup { label: string; items: SessionInfo[] }

const DAY = 86_400_000;

function startOfDay(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** Groups sessions by day (newest first) and filters them by a search query on the title and preview. */
export function groupSessions(list: SessionInfo[], now: number, query = ""): SessionGroup[] {
  const q = query.trim().toLowerCase();
  const today = startOfDay(now);
  const groups: SessionGroup[] = [
    { label: "Today", items: [] }, { label: "Yesterday", items: [] }, { label: "Previous 7 days", items: [] }, { label: "Older", items: [] },
  ];
  const sorted = list.slice().sort((a, b) => b.updated_ms - a.updated_ms);
  for (const s of sorted) {
    if (q && !`${s.title}\n${s.preview}`.toLowerCase().includes(q)) continue;
    const g = s.updated_ms >= today ? 0 : s.updated_ms >= today - DAY ? 1 : s.updated_ms >= today - 7 * DAY ? 2 : 3;
    groups[g].items.push(s);
  }
  return groups.filter((g) => g.items.length > 0);
}

export function timeLabel(ms: number, now: number): string {
  const d = new Date(ms);
  if (ms >= startOfDay(now) - DAY) return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  if (ms >= startOfDay(now) - 7 * DAY) return d.toLocaleDateString("en-GB", { weekday: "short" });
  return d.toLocaleDateString("en-GB", { day: "numeric", month: "short" });
}

/** A tab title from the first user message. Long enough to use a wide sidebar; the CSS ellipsis cuts it where room ends. */
export function titleFrom(text: string, max = 72): string {
  const one = text.replace(/\s+/g, " ").trim();
  if (!one) return "New chat";
  if (one.length <= max) return one;
  const cut = one.slice(0, max);
  const sp = cut.lastIndexOf(" ");
  return (sp > max * 0.5 ? cut.slice(0, sp) : cut) + "…";
}

// ------------------------------------------------------------------------------------------------ composer helpers

export interface SlashCommand { name: string; hint: string; takesArg: boolean }

export const SLASH_COMMANDS: SlashCommand[] = [
  { name: "model", hint: "Choose the model", takesArg: true },
  { name: "effort", hint: "Choose how hard Claude thinks", takesArg: true },
  { name: "permission", hint: "Choose what Claude may do without asking", takesArg: true },
  { name: "clear", hint: "Start a new chat", takesArg: false },
  { name: "resume", hint: "Open a past session", takesArg: false },
  { name: "stop", hint: "Stop the current reply", takesArg: false },
  { name: "steer", hint: "Interrupt and say this now", takesArg: true },
  { name: "skills", hint: "Skills this chat can use", takesArg: false },
  { name: "memory", hint: "What the agents know about this project", takesArg: false },
  { name: "team", hint: "Show the agents working on this chat", takesArg: false },
];

/** The slash menu entries for the composer text, or null when the menu is closed. */
export function slashMatches(text: string): SlashCommand[] | null {
  const m = text.match(/^\/([a-z]*)$/i);
  if (!m) return null;
  const q = m[1].toLowerCase();
  return SLASH_COMMANDS.filter((c) => c.name.startsWith(q));
}

/** `/model opus` becomes { name: "model", arg: "opus" }. Unknown commands give null (sent as text). */
export function parseSlash(text: string): { name: string; arg: string } | null {
  const m = text.trim().match(/^\/([a-z]+)(?:\s+(.*))?$/i);
  if (!m) return null;
  const name = m[1].toLowerCase();
  if (!SLASH_COMMANDS.some((c) => c.name === name)) return null;
  return { name, arg: (m[2] ?? "").trim() };
}

/** The `@query` being typed at the caret, or null. */
export function mentionAt(text: string, caret: number): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const m = before.match(/(^|\s)@([^\s@]*)$/);
  if (!m) return null;
  return { start: caret - m[2].length - 1, query: m[2] };
}

/** Ranks file paths for an @ mention: basename prefix, then basename contains, then path contains, then in order letters. */
export function rankPaths(paths: string[], query: string, limit = 8): string[] {
  const q = query.toLowerCase();
  if (!q) return paths.slice(0, limit);
  const scored: Array<[number, string]> = [];
  for (const p of paths) {
    const lp = p.toLowerCase();
    const base = lp.slice(lp.lastIndexOf("/") + 1);
    let score = -1;
    if (base.startsWith(q)) score = 400 - base.length;
    else if (base.includes(q)) score = 300 - base.length;
    else if (lp.includes(q)) score = 200 - lp.length / 10;
    else {
      let k = 0;
      for (let i = 0; i < lp.length && k < q.length; i++) if (lp[i] === q[k]) k++;
      if (k === q.length) score = 100 - lp.length / 10;
    }
    if (score >= 0) scored.push([score, p]);
  }
  // Loose letter matches only help when nothing contains the query outright.
  const strong = scored.some((x) => x[0] >= 150);
  return scored.filter((x) => !strong || x[0] >= 150).sort((a, b) => b[0] - a[0]).slice(0, limit).map((x) => x[1]);
}

// ------------------------------------------------------------------------------------------------ streaming markdown blocks

const FENCE = /^ {0,3}(`{3,}|~{3,})/;

export interface BlockScan {
  /** Markdown source of each block that can no longer change. */
  blocks: string[];
  /** Offset where the open tail starts. Pass it back as `from` with the longer text. */
  end: number;
}

/**
 * Splits settled markdown blocks off the front of `text[from..]`. A block settles at a blank line outside a code
 * fence, or when its fence closes. The rest (the open tail) is re-parsed each frame; settled blocks never are.
 * `from` must be a value this function returned (always a block boundary outside a fence).
 */
export function splitBlocks(text: string, from = 0): BlockScan {
  const blocks: string[] = [];
  let start = from;
  let pos = from;
  let fence: string | null = null;
  let hasContent = false;
  while (pos < text.length) {
    const nl = text.indexOf("\n", pos);
    if (nl < 0) break; // an unfinished line is never settled
    const line = text.slice(pos, nl);
    const lineEnd = nl + 1;
    if (fence) {
      const close = line.match(FENCE);
      if (close && close[1][0] === fence[0] && close[1].length >= fence.length && !line.slice(line.indexOf(close[1]) + close[1].length).trim()) {
        fence = null;
        blocks.push(text.slice(start, lineEnd));
        start = lineEnd;
        hasContent = false;
      }
    } else {
      const open = line.match(FENCE);
      if (open) {
        if (hasContent) blocks.push(text.slice(start, pos));
        start = pos;
        fence = open[1];
        hasContent = true;
      } else if (!line.trim()) {
        if (hasContent) blocks.push(text.slice(start, lineEnd));
        start = lineEnd;
        hasContent = false;
      } else hasContent = true;
    }
    pos = lineEnd;
  }
  return { blocks, end: start };
}

// ------------------------------------------------------------------------------------------------ v2: session vitals

/** Ring tone for context use: amber past 70 percent, red past 90 percent. */
export function contextLevel(frac: number): "ok" | "warn" | "danger" {
  return frac >= 0.9 ? "danger" : frac >= 0.7 ? "warn" : "ok";
}

/** Rough token count of a text (about four characters per token). */
export const estTokens = (s: string) => Math.ceil(s.length / 4);

export type HeatKind = "you" | "reply" | "tool output" | "file" | "other";
export interface HeatSegment { key: string; tokens: number; kind: HeatKind; label: string }

const FILE_TOOLS = new Set(["Read", "NotebookRead"]);

/** One segment per transcript row, weighted by the tokens it puts into the context. */
export function heatSegments(items: Item[]): HeatSegment[] {
  return items.map((it) => {
    if (it.kind === "user") return { key: it.key, tokens: estTokens(it.text), kind: "you", label: "Your message" };
    if (it.kind === "assistant") {
      let text = 0;
      let tool = 0;
      let file = 0;
      for (const p of it.parts) {
        if (p.kind === "text" || p.kind === "thinking") text += estTokens(p.text);
        else {
          const n = estTokens(p.tool.result ?? "") + estTokens(p.tool.inputJson || JSON.stringify(p.tool.input ?? ""));
          if (FILE_TOOLS.has(p.tool.name)) file += n;
          else tool += n;
        }
      }
      const kind: HeatKind = file >= tool && file > text ? "file" : tool > text ? "tool output" : "reply";
      return { key: it.key, tokens: text + tool + file, kind, label: kind === "reply" ? "Reply" : kind === "file" ? "File contents" : "Tool output" };
    }
    if (it.kind === "compact") return { key: it.key, tokens: estTokens(it.summary ?? ""), kind: "other", label: "Compaction" };
    return { key: it.key, tokens: 0, kind: "other", label: it.kind === "turn" ? "Turn summary" : "Note" };
  });
}

/** Where the context goes: system and tools are the remainder the transcript does not explain. */
export function contextBreakdown(items: Item[], contextTokens: number): Array<{ label: string; tokens: number }> {
  let messages = 0;
  let tools = 0;
  let files = 0;
  for (const s of heatSegments(items)) {
    if (s.kind === "file") files += s.tokens;
    else if (s.kind === "tool output") tools += s.tokens;
    else messages += s.tokens;
  }
  const system = Math.max(0, contextTokens - messages - tools - files);
  return [
    { label: "System and setup", tokens: system },
    { label: "Messages", tokens: messages },
    { label: "Tool output", tokens: tools },
    { label: "Files", tokens: files },
  ];
}

const WINDOW_SECONDS: Record<string, number> = { five_hour: 5 * 3600, seven_day: 7 * 86400, seven_day_opus: 7 * 86400 };

function spanWords(s: number): string {
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min`;
  if (s < 86400 * 1.5) return `${Math.round(s / 3600)} h`;
  return `${Math.round(s / 86400)} days`;
}

/** A plain forecast for one usage window: "At this pace you reach the limit in about 2 days." */
export function usageForecast(window: string, utilization: number | null, resetsAt: number | null, nowSec: number): string {
  if (utilization === null || resetsAt === null) return "No reading yet for this window.";
  if (utilization >= 1) return "You are at the limit until it resets.";
  const len = WINDOW_SECONDS[window];
  const left = resetsAt - nowSec;
  if (!len || left <= 0) return "";
  const elapsed = Math.max(60, len - left);
  const rate = utilization / elapsed;
  if (rate <= 0) return "Nothing used yet in this window.";
  const toFull = (1 - utilization) / rate;
  return toFull >= left ? "At this pace you stay under the limit until it resets." : `At this pace you reach the limit in about ${spanWords(toFull)}.`;
}

export interface Nudge { id: string; text: string; action: string }

/** At most one nudge, the most useful first. `dismissed` holds ids the person closed. */
export function pickNudge(o: {
  contextFrac: number; usageLeft: number | null; provider: string; queued: number; pending: number; dismissed: Set<string>;
}): Nudge | null {
  const all: Nudge[] = [];
  if (o.queued > 0 && o.pending > 0) all.push({ id: "queued-waiting", text: "You queued a message and the agent is waiting on you", action: "Show me" });
  if (o.contextFrac >= 0.8) all.push({ id: "compact", text: `Context is ${Math.round(o.contextFrac * 100)}% full`, action: "Compact" });
  if (o.usageLeft !== null && o.usageLeft <= 0.15) {
    const other = o.provider === "codex" ? "Claude" : "Codex";
    all.push({ id: `switch-${o.provider}`, text: `Usage is low on ${o.provider === "codex" ? "Codex" : "Claude"}: switch this chat to ${other}?`, action: "Switch" });
  }
  return all.find((n) => !o.dismissed.has(n.id)) ?? null;
}

// ------------------------------------------------------------------------------------------------ v2: effort, queue, mentions

export { EFFORT_LEVELS, effortLevel, effortSupport, clampEffort, type EffortLevel } from "../../lib/ui/models.ts";

/** Moves one element of a list; returns a new list. */
export function moveItem<T>(list: readonly T[], from: number, to: number): T[] {
  const next = list.slice();
  if (from < 0 || from >= next.length) return next;
  const [x] = next.splice(from, 1);
  next.splice(Math.max(0, Math.min(to, next.length)), 0, x);
  return next;
}

/** Skills, agents and memory files this chat has touched, from its tool calls. */
export function sessionResources(items: Item[]): { skills: string[]; agents: string[]; memory: string[] } {
  const skills = new Set<string>();
  const agents = new Set<string>();
  const memory = new Set<string>();
  for (const it of items) {
    if (it.kind !== "assistant") continue;
    for (const p of it.parts) {
      if (p.kind !== "tool") continue;
      const i = p.tool.input as Record<string, unknown> | null;
      const s = (k: string) => (i && typeof i[k] === "string" ? (i[k] as string) : "");
      if (p.tool.name === "Skill" && (s("skill") || s("command") || s("name"))) skills.add(s("skill") || s("command") || s("name"));
      if ((p.tool.name === "Task" || p.tool.name === "Agent") && s("subagent_type")) agents.add(s("subagent_type"));
      const path = (s("file_path") || s("path")).replace(/\\/g, "/");
      if (/(^|\/)(CLAUDE|AGENTS)\.md$|\/\.claude\/memory\//i.test(path)) memory.add(path.split("/").slice(-2).join("/"));
    }
  }
  return { skills: [...skills], agents: [...agents], memory: [...memory] };
}

/** True when a Bash command starts a dev server (the right panel then offers the preview). */
export function isDevServer(command: string): boolean {
  return /\b(npm|pnpm|yarn|bun)\s+(run\s+)?(dev|start|serve|preview)\b|\bvite(\s|$)|\bnext\s+dev\b|\bpython\s+-m\s+http\.server\b|\bastro\s+dev\b/i.test(command);
}

/** A best guess at the address of a dev server from its command. */
export function devServerUrl(command: string): string {
  const port = command.match(/(?:--port|-p)[ =](\d{2,5})/)?.[1] ?? command.match(/\bPORT=(\d{2,5})/)?.[1];
  if (port) return `http://localhost:${port}`;
  if (/\bnext\b|\bnpm\s+(run\s+)?start\b/i.test(command)) return "http://localhost:3000";
  if (/http\.server/.test(command)) return "http://localhost:8000";
  if (/\bastro\b/.test(command)) return "http://localhost:4321";
  return "http://localhost:5173";
}

/** Files this chat changed (Edit, Write, MultiEdit), newest last, relative to the project folder. */
export function changedFiles(items: Item[], cwd: string): Array<{ path: string; status: string }> {
  const seen = new Map<string, string>();
  for (const it of items) {
    if (it.kind !== "assistant") continue;
    for (const p of it.parts) {
      if (p.kind !== "tool" || p.tool.isError) continue;
      const k = toolKind(p.tool.name);
      if (k !== "edit" && k !== "write") continue;
      const i = p.tool.input as Record<string, unknown> | null;
      const f = i && typeof i.file_path === "string" ? i.file_path : i && typeof i.notebook_path === "string" ? i.notebook_path : "";
      if (!f) continue;
      const rel = relPath(f, cwd);
      seen.delete(rel);
      seen.set(rel, k === "write" && !seen.has(rel) ? "A" : "M");
    }
  }
  return [...seen].map(([path, status]) => ({ path, status }));
}

/** Commands the agent ran in this chat, for "Run what the agent ran". */
export function agentCommands(items: Item[]): string[] {
  const out: string[] = [];
  for (const it of items) {
    if (it.kind !== "assistant") continue;
    for (const p of it.parts) {
      if (p.kind === "tool" && (p.tool.name === "Bash" || p.tool.name === "PowerShell")) {
        const c = (p.tool.input as { command?: unknown } | null)?.command;
        if (typeof c === "string" && c && !out.includes(c)) out.push(c);
      }
    }
  }
  return out;
}

// ------------------------------------------------------------------------------------------------ slash entries and rewind helpers

/** A skill, plugin command or agent installed for this project (from `library_list`). */
export interface LibraryItem { kind: "skill" | "command" | "agent"; name: string; description: string; source: string }

export interface SlashEntry { name: string; hint: string; kind: "longhaul" | "cli" | "skill" | "command"; takesArg: boolean }

/** CLI commands that pass straight through to Claude Code. */
export const CLI_COMMANDS: SlashEntry[] = [
  { name: "compact", hint: "Summarize the chat to free context", kind: "cli", takesArg: false },
  { name: "context", hint: "Show what fills the context", kind: "cli", takesArg: false },
];

/** Everything `/` can offer for the typed text: Longhaul commands, CLI commands, skills and plugin commands. */
export function slashEntries(text: string, library: LibraryItem[]): SlashEntry[] | null {
  const m = text.match(/^\/([\w:.-]*)$/);
  if (!m) return null;
  const q = m[1].toLowerCase();
  const all: SlashEntry[] = [
    ...SLASH_COMMANDS.map((c) => ({ name: c.name, hint: c.hint, kind: "longhaul" as const, takesArg: c.takesArg })),
    ...CLI_COMMANDS,
    ...library.filter((l) => l.kind !== "agent").map((l) => ({ name: l.name, hint: l.description, kind: l.kind === "skill" ? ("skill" as const) : ("command" as const), takesArg: false })),
  ];
  const seen = new Set<string>();
  const starts = all.filter((c) => c.name.toLowerCase().startsWith(q));
  const contains = all.filter((c) => !c.name.toLowerCase().startsWith(q) && c.name.toLowerCase().includes(q));
  return [...starts, ...contains].filter((c) => (seen.has(c.name) ? false : (seen.add(c.name), true)));
}

/** The plan of a turn: the ExitPlanMode plan if Claude wrote one, else the turn's last reply text. */
export function planOfTurn(items: Item[], turnKey: string): { goal: string; plan: string } {
  const end = items.findIndex((i) => i.key === turnKey);
  let start = end;
  while (start > 0 && items[start - 1].kind !== "user") start--;
  const user = items.slice(0, start).reverse().find((i) => i.kind === "user");
  const firstUser = items.find((i) => i.kind === "user");
  let plan = "";
  for (let k = end - 1; k >= start && !plan; k--) {
    const it = items[k];
    if (it.kind !== "assistant") continue;
    for (const p of it.parts) {
      if (p.kind === "tool" && p.tool.name === "ExitPlanMode") {
        const v = (p.tool.input as { plan?: unknown } | null)?.plan;
        if (typeof v === "string") plan = v;
      }
    }
    if (!plan) {
      const text = it.parts.filter((p) => p.kind === "text").map((p) => (p as { text: string }).text).join("");
      if (text.trim()) plan = text;
    }
  }
  const goal = firstUser ?? user;
  return { goal: goal && goal.kind === "user" ? goal.text : "", plan };
}

/** Files changed after a user message (what "Rewind files to here" would put back). */
export function filesAfter(items: Item[], userKey: string, cwd: string): Array<{ path: string; status: string }> {
  const i = items.findIndex((x) => x.key === userKey);
  return i < 0 ? [] : changedFiles(items.slice(i + 1), cwd);
}

/** Index of a user message among the user messages (the backend rewinds by turn). */
export function userTurnIndex(items: Item[], userKey: string): number {
  let n = 0;
  for (const it of items) {
    if (it.kind !== "user") continue;
    if (it.key === userKey) return n;
    n++;
  }
  return -1;
}

/** Normalizes `library_list` (the Library page's `{ skills, agents, ... }` or a flat list) for / and @. */
export function toLibraryItems(raw: unknown): LibraryItem[] {
  if (Array.isArray(raw)) return raw.filter((x): x is LibraryItem => !!x && typeof x === "object" && typeof (x as LibraryItem).name === "string");
  if (!raw || typeof raw !== "object") return [];
  const o = raw as Record<string, unknown>;
  // The Rust `library_list` answer: `{ items: [{ kind, name, description, path }] }` (the / menu was empty in the app).
  if (Array.isArray(o.items)) {
    return (o.items as Array<Record<string, unknown>>)
      .filter((x) => x && typeof x.name === "string" && (x.kind === "skill" || x.kind === "command" || x.kind === "agent"))
      .map((x) => ({ kind: x.kind as LibraryItem["kind"], name: String(x.name), description: typeof x.description === "string" ? x.description : "", source: typeof x.path === "string" ? x.path : "" }));
  }
  const pick = (k: string, kind: LibraryItem["kind"]): LibraryItem[] =>
    Array.isArray(o[k])
      ? (o[k] as Array<Record<string, unknown>>)
          .filter((x) => x && typeof x.name === "string" && x.enabled !== false)
          .map((x) => ({ kind, name: String(x.name), description: typeof x.description === "string" ? x.description : "", source: typeof x.path === "string" ? x.path : "" }))
      : [];
  return [...pick("skills", "skill"), ...pick("commands", "command"), ...pick("agents", "agent")];
}
