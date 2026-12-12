// Pure logic of the settings screen: search, undo patches, change summaries, formatting, validation, fix hints.
// Erasable TypeScript only (no enums, no parameter properties), tested by settings.logic.test.ts.

import type { Settings } from "../../lib/ipc/gen/Settings.ts";
import type { Keybinding } from "../../lib/ipc/gen/Keybinding.ts";
import { ENTRIES, GROUPS, entry, haystack } from "./catalog.ts";
import type { GroupId } from "./catalog.ts";
import { actionLabel } from "./keybindings.logic.ts";

// ---------------------------------------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------------------------------------

/** Words of a query. Empty for a blank query. */
export function queryWords(q: string): string[] {
  return q.toLowerCase().split(/\s+/).filter(Boolean);
}

/** True when every word of the query is found in the text. A blank query matches everything. */
export function matchesQuery(q: string, text: string): boolean {
  const words = queryWords(q);
  if (words.length === 0) return true;
  const hay = text.toLowerCase();
  return words.every((w) => hay.includes(w));
}

export interface SearchResult {
  /** Entry ids that match. */
  ids: Set<string>;
  /** Matches per group. */
  perGroup: Record<GroupId, number>;
  total: number;
}

export function search(q: string): SearchResult {
  const ids = new Set<string>();
  const perGroup = Object.fromEntries(GROUPS.map((g) => [g.id, 0])) as Record<GroupId, number>;
  for (const e of ENTRIES) {
    if (matchesQuery(q, haystack(e))) {
      ids.add(e.id);
      perGroup[e.group]++;
    }
  }
  return { ids, perGroup, total: ids.size };
}

// ---------------------------------------------------------------------------------------------------------
// Patches
// ---------------------------------------------------------------------------------------------------------

type Json = unknown;

function clone<T>(v: T): T {
  return v === undefined ? v : (JSON.parse(JSON.stringify(v)) as T);
}

function isObject(v: Json): v is Record<string, Json> {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

/** The patch that undoes `patch`: for every field it touches, the value before. Lists are replaced whole;
 *  keybindings are merged by action, so an action that had no entry is put back as unbound. */
export function inversePatch(before: Settings, patch: Json): Json {
  const walk = (b: Json, p: Json, atRoot: boolean): Json => {
    if (Array.isArray(p)) return clone(b);
    if (!isObject(p)) return clone(b);
    const out: Record<string, Json> = {};
    for (const [k, v] of Object.entries(p)) {
      if (atRoot && k === "keybindings" && Array.isArray(v)) {
        const old = (isObject(b) ? (b as Record<string, Json>).keybindings : []) as Keybinding[];
        out.keybindings = (v as Keybinding[]).map((x) => ({ action: x.action, keys: old.find((o) => o.action === x.action)?.keys ?? "" }));
      } else {
        out[k] = walk(isObject(b) ? (b as Record<string, Json>)[k] : undefined, v, false);
      }
    }
    return out;
  };
  return walk(before, patch, true);
}

export interface Leaf { path: string; value: Json }

/** True when applying the patch would change nothing: every field it sets already has that value. */
export function isNoop(before: Settings, patch: Json): boolean {
  const cur = before as unknown as Record<string, Json>;
  for (const l of leaves(patch)) {
    if (l.path === "keybindings" && Array.isArray(l.value)) {
      for (const k of l.value as Keybinding[]) {
        const old = (cur.keybindings as Keybinding[]).find((o) => o.action === k.action);
        if ((old?.keys ?? "") !== k.keys) return false;
      }
      continue;
    }
    let v: Json = cur;
    for (const part of l.path.split(".")) v = v !== null && typeof v === "object" ? (v as Record<string, Json>)[part] : undefined;
    if (JSON.stringify(v) !== JSON.stringify(l.value)) return false;
  }
  return true;
}

/** Every field a patch sets, as a dotted path. Lists count as one value. */
export function leaves(patch: Json, prefix = ""): Leaf[] {
  if (!isObject(patch)) return prefix ? [{ path: prefix, value: patch }] : [];
  return Object.entries(patch).flatMap(([k, v]) => leaves(v, prefix ? `${prefix}.${k}` : k));
}

const CAP = (s: string) => (s ? s.charAt(0).toUpperCase() + s.slice(1) : s);

const VALUE_WORDS: Record<string, (v: Json) => string> = {
  "appearance.theme": (v) => String(v) === "system" ? "match Windows" : String(v),
  "appearance.density": (v) => String(v),
  "appearance.ui_font_size": (v) => `${v} px`,
  "appearance.code_font_size": (v) => `${v} px`,
  "appearance.zoom": (v) => `${Math.round(Number(v) * 100)}%`,
  "appearance.accent_hue": (v) => `${v}°`,
  "terminal.font_size": (v) => `${v} px`,
  "editor.font_size": (v) => `${v} px`,
  "editor.tab_size": (v) => `${v} spaces`,
  "terminal.scrollback": (v) => `${Number(v).toLocaleString("en-US")} lines`,
  "runs.max_tokens": (v) => `${Number(v).toLocaleString("en-US")} tokens`,
  "runs.max_wall_minutes": (v) => formatMinutes(Number(v)),
  "storage.blob_gc_days": (v) => `${v} days`,
  "notifications.webhook_url": (v) => (String(v) === "" ? "off" : "on"),
  "providers.default_effort": (v) => (String(v) === "" ? "the model default" : String(v)),
  "providers.fallback_model": (v) => (String(v) === "" ? "none" : String(v)),
};

/** A short sentence for the undo toast, for example "Reduce motion turned on". */
export function summarize(patch: Json): string {
  const ls = leaves(patch).flatMap((l) => (l.path === "keybindings" && Array.isArray(l.value) ? (l.value as Keybinding[]).map((k) => ({ path: `keybindings.${k.action}`, value: k })) : [l]));
  if (ls.length === 0) return "Settings changed";
  if (ls.length > 1) return `${ls.length} settings changed`;
  const l = ls[0];
  if (l.path.startsWith("keybindings.")) {
    const k = l.value as Keybinding;
    return k.keys ? `${actionLabel(k.action)} is now ${k.keys}` : `Shortcut removed from ${actionLabel(k.action).toLowerCase()}`;
  }
  let label: string;
  try {
    label = entry(l.path).label;
  } catch {
    label = l.path;
  }
  if (typeof l.value === "boolean") return `${label} turned ${l.value ? "on" : "off"}`;
  if (Array.isArray(l.value)) return `${label} updated`;
  const words = VALUE_WORDS[l.path]?.(l.value) ?? String(l.value);
  const shown = words.length > 36 ? `${words.slice(0, 35)}…` : words;
  return shown === "" ? `${label} cleared` : `${label} set to ${shown}`;
}

// ---------------------------------------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------------------------------------

export function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) return "unknown";
  if (n < 1024) return `${Math.round(n)} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
}

export function formatCount(n: number): string {
  return Math.round(n).toLocaleString("en-US");
}

/** 90 becomes "1 h 30 min", 480 becomes "8 h", 10080 becomes "7 days". */
export function formatMinutes(min: number): string {
  if (!Number.isFinite(min) || min < 0) return "";
  const m = Math.round(min);
  if (m < 60) return `${m} min`;
  const days = Math.floor(m / 1440);
  const hours = Math.floor((m % 1440) / 60);
  const rest = m % 60;
  if (days >= 1 && hours === 0 && rest === 0) return days === 1 ? "1 day" : `${days} days`;
  if (days >= 1) return `${days} d ${hours} h`;
  return rest === 0 ? `${hours} h` : `${hours} h ${rest} min`;
}

/** Seconds as "45 s", "12 min", "1 h 30 min", "2 d 3 h". */
export function formatUptime(s: number): string {
  if (!Number.isFinite(s) || s < 0) return "";
  if (s < 60) return `${Math.floor(s)} s`;
  return formatMinutes(Math.floor(s / 60));
}

export function formatPercent(v: number, digits = 0): string {
  return `${(v * 100).toFixed(digits)}%`;
}

/** The accent a hue gives, per theme, for the preview. The defaults are the brass of the tokens (hue 88 dark, 75 light). */
export function accentFor(hue: number, theme: "dark" | "light"): { accent: string; ink: string; wash: string } {
  const h = Math.round(((hue % 360) + 360) % 360);
  if (theme === "dark") {
    return { accent: `oklch(0.83 0.135 ${h})`, ink: `oklch(0.20 0.03 ${h})`, wash: `oklch(0.83 0.135 ${h} / 0.12)` };
  }
  const lh = (h - 13 + 360) % 360;
  return { accent: `oklch(0.51 0.11 ${lh})`, ink: `oklch(0.99 0.01 ${lh})`, wash: `oklch(0.51 0.11 ${lh} / 0.10)` };
}

// ---------------------------------------------------------------------------------------------------------
// Validation (plain words; null means fine). Mirrors the Rust rules so the screen can explain before the store refuses.
// ---------------------------------------------------------------------------------------------------------

export function validateHttpUrl(v: string): string | null {
  const t = v.trim();
  if (!t) return "Type a web address that starts with http or https.";
  if (t.length > 2048) return "That address is too long.";
  let u: URL;
  try {
    u = new URL(t);
  } catch {
    return "That does not look like a web address. Start it with http or https.";
  }
  if (u.protocol !== "http:" && u.protocol !== "https:") return "The address must start with http or https.";
  if (!u.hostname) return "The address needs a host name, like example.com.";
  return null;
}

export function validateSearchUrl(v: string): string | null {
  const t = v.trim();
  if (!t.includes("{query}") && !t.includes("%s")) return "Put {query} where the search words go.";
  return validateHttpUrl(t.split("{query}").join("x").split("%s").join("x"));
}

export function validatePattern(v: string, existing: string[]): string | null {
  const t = v.trim();
  if (!t) return "Type a command first.";
  if (t.length > 200) return "Keep it under 200 characters.";
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f]/.test(t)) return "Use a single line.";
  if (existing.includes(t)) return "That one is already in the list.";
  if (existing.length >= 200) return "The list is full. Remove one first.";
  return null;
}

export function validateLine(v: string, max: number): string | null {
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f]/.test(v)) return "Use a single line.";
  if (v.length > max) return `Keep it under ${max} characters.`;
  return null;
}

export function clampNumber(v: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, v));
}

/** Reads a number a person typed: allows spaces, commas and a trailing unit. Null when there is no number. */
export function parseNumber(text: string): number | null {
  const cleaned = text.replace(/[,\s_]/g, "").replace(/[^0-9.\-]/g, "");
  if (!cleaned || cleaned === "-" || cleaned === ".") return null;
  const n = Number(cleaned);
  return Number.isFinite(n) ? n : null;
}

// ---------------------------------------------------------------------------------------------------------
// Models and choices
// ---------------------------------------------------------------------------------------------------------

export interface Choice { value: string; label: string; hint?: string }

export const MODEL_CHOICES: Choice[] = [
  { value: "opus", label: "Opus", hint: "Thorough, slower, uses the most quota" },
  { value: "sonnet", label: "Sonnet", hint: "Balanced, a good everyday choice" },
  { value: "haiku", label: "Haiku", hint: "Fast and light" },
  { value: "fable", label: "Fable", hint: "Strongest judgment" },
];

/** The model choices, plus the current value when it is a name we do not list (a full model id, for example). */
export function modelChoices(current: string, withNone = false): Choice[] {
  const list = [...MODEL_CHOICES];
  if (current && !list.some((c) => c.value === current)) list.push({ value: current, label: current, hint: "Custom name" });
  return withNone ? [{ value: "", label: "None", hint: "Wait instead of switching" }, ...list] : list;
}

export const EFFORT_CHOICES: Choice[] = [
  { value: "", label: "Model default" },
  { value: "low", label: "Low", hint: "Fastest, fewest tokens" },
  { value: "medium", label: "Medium", hint: "Balanced" },
  { value: "high", label: "High", hint: "Thinks longer, uses more tokens" },
  { value: "xhigh", label: "Extra high", hint: "Many more tokens" },
  { value: "max", label: "Max", hint: "Longest thinking, the most tokens" },
];

export const PERMISSION_CHOICES: Choice[] = [
  { value: "default", label: "Ask first", hint: "Asks before editing files or running commands" },
  { value: "acceptEdits", label: "Accept edits", hint: "Edits files freely, still asks for commands" },
  { value: "plan", label: "Plan only", hint: "Reads and plans, changes nothing" },
  { value: "auto", label: "Automatic", hint: "A safety check decides what is fine to run" },
  { value: "dontAsk", label: "Only what is allowed", hint: "Never asks, refuses everything not allowed" },
];

export const LOG_LEVEL_CHOICES: Choice[] = [
  { value: "error", label: "Errors only" },
  { value: "warn", label: "Warnings" },
  { value: "info", label: "Normal", hint: "The default" },
  { value: "debug", label: "Detailed", hint: "For finding problems" },
  { value: "trace", label: "Everything", hint: "Very large log" },
];

export const SEARCH_PRESETS: Choice[] = [
  { value: "https://duckduckgo.com/?q={query}", label: "DuckDuckGo" },
  { value: "https://www.google.com/search?q={query}", label: "Google" },
  { value: "https://www.bing.com/search?q={query}", label: "Bing" },
  { value: "https://search.brave.com/search?q={query}", label: "Brave" },
];

export const SHELL_PRESETS: Choice[] = [
  { value: "pwsh", label: "PowerShell 7" },
  { value: "powershell", label: "Windows PowerShell" },
  { value: "cmd", label: "Command Prompt" },
  { value: "bash", label: "Bash" },
];

// ---------------------------------------------------------------------------------------------------------
// Providers
// ---------------------------------------------------------------------------------------------------------

export interface ProviderLike {
  kind: string;
  path: string | null;
  version: string | null;
  logged_in: boolean | null;
  detail: string | null;
}

export const PROVIDER_NAMES: Record<string, string> = { claude: "Claude Code", codex: "Codex", mock: "Mock agent" };
export const LOGIN_COMMANDS: Record<string, string> = { claude: "claude login", codex: "codex login" };

export type ProviderGlyph = "retired" | "needs_you" | "failed" | "pending";

/** The state words, shared with the welcome screen: Ready, Not signed in, Not installed, Optional (Codex, when it is missing). */
export function providerStatus(p: ProviderLike): { glyph: ProviderGlyph; words: string; tone: "ok" | "warn" | "bad" | "neutral"; ready: boolean } {
  if (!p.path) {
    return p.kind === "codex"
      ? { glyph: "pending", words: "Optional", tone: "neutral", ready: false }
      : { glyph: "failed", words: "Not installed", tone: "bad", ready: false };
  }
  if (p.logged_in === false) return { glyph: "needs_you", words: "Not signed in", tone: "warn", ready: false };
  return { glyph: "retired", words: "Ready", tone: "ok", ready: true };
}

export interface HintPart { text: string; code?: boolean }

/** What to do about a provider that is not ready, in plain words. Null when it is ready. */
export function fixHint(p: ProviderLike): HintPart[] | null {
  const name = PROVIDER_NAMES[p.kind] ?? p.kind;
  if (!p.path) {
    if (p.kind === "codex") {
      return [{ text: `${name} is optional, because Longhaul works with Claude Code alone. To use it, install ${name}, then press Recheck.` }];
    }
    return [{ text: `${name} is not installed. Install it, then press Recheck. If it lives somewhere unusual, enter its location below.` }];
  }
  if (p.logged_in === false) {
    const cmd = LOGIN_COMMANDS[p.kind];
    return cmd
      ? [{ text: `${name} is installed but you are not signed in. Open a terminal, run ` }, { text: cmd, code: true }, { text: ", finish signing in, then press Recheck." }]
      : [{ text: `${name} is installed but you are not signed in. Sign in, then press Recheck.` }];
  }
  if (p.logged_in === null && p.detail) return [{ text: p.detail }];
  return null;
}

/** True when no provider is ready: nothing can run yet. */
export function noneReady(list: ProviderLike[] | null): boolean {
  return list !== null && list.every((p) => !providerStatus(p).ready);
}

// ---------------------------------------------------------------------------------------------------------
// Storage
// ---------------------------------------------------------------------------------------------------------

export interface DirEntryLike { name: string; is_dir: boolean; size: number }

/** From the listing of the data folder: the bytes of the ledger files (longhaul.db and its WAL files), and whether a blobs folder exists. */
export function ledgerFromListing(entries: DirEntryLike[]): { ledgerBytes: number; hasBlobs: boolean } {
  let ledgerBytes = 0;
  let hasBlobs = false;
  for (const e of entries) {
    if (!e.is_dir && /^longhaul\.db(-wal|-shm)?$/i.test(e.name)) ledgerBytes += e.size;
    if (e.is_dir && e.name.toLowerCase() === "blobs") hasBlobs = true;
  }
  return { ledgerBytes, hasBlobs };
}

/** Sums the files of blob shard listings. Hidden temporary files (names starting with a dot) are skipped. */
export function sumBlobs(listings: DirEntryLike[][]): { bytes: number; count: number } {
  let bytes = 0;
  let count = 0;
  for (const l of listings) {
    for (const e of l) {
      if (e.is_dir || e.name.startsWith(".")) continue;
      bytes += e.size;
      count++;
    }
  }
  return { bytes, count };
}
