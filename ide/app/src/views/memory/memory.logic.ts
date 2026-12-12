// Memory page logic: the item and link shapes, filtering and search, neighbours, and the plain words the page
// shows. Pure functions only (erasable TypeScript), tested with node --experimental-strip-types --test.
import type { MemoryFact, MemoryKind } from "../../lib/ipc/gen";

export type MemoryType = "decision" | "fact" | "preference" | "warning" | "file" | "source" | "summary";
export type LinkKind = "relates" | "depends" | "replaces" | "contradicts";
export type OriginKind = "chat" | "job" | "file" | "you";

export interface Origin {
  kind: OriginKind;
  /** Plain title, for example the chat name or "src/lib/cart.ts". */
  label: string;
}

export interface Use {
  kind: "chat" | "job";
  id: string;
  title: string;
  /** How many turns or steps pulled this item into context. */
  times: number;
  /** ISO time of the last use. */
  at: string;
}

export interface MemoryItem {
  id: string;
  type: MemoryType;
  /** Short name shown on the graph and in lists. */
  title: string;
  /** The full memory, one or two sentences. */
  text: string;
  origin: Origin;
  /** ISO time it was learned. */
  at: string;
  /** 0..1 */
  confidence: number;
  /** Total uses by agents (sets the node size). */
  uses: number;
  usedBy: Use[];
  pinned: boolean;
  /** A file whose content hash this item depends on. */
  file?: string;
  /** Set when the depended on file changed after the item was learned. */
  stale?: { reason: string; at: string };
  tags?: string[];
  /** One of the project's own memory files (CLAUDE.md, AGENTS.md): change the file, not the memory. */
  readOnly?: boolean;
}

export interface MemoryLink {
  from: string;
  to: string;
  kind: LinkKind;
}

export interface MemoryGraph {
  project: string;
  items: MemoryItem[];
  links: MemoryLink[];
  /** Proposed by agents, waiting for the owner. */
  pending: MemoryItem[];
  autoApprove: boolean;
}

export const TYPES: readonly MemoryType[] = ["decision", "fact", "preference", "warning", "file", "source", "summary"];

/** The kinds you can add or a chat can propose (what the backend stores). */
export const KINDS: readonly MemoryType[] = ["fact", "decision", "preference", "warning"];

export const TYPE_LABEL: Record<MemoryType, string> = {
  decision: "Decision",
  fact: "Fact",
  preference: "Preference",
  warning: "Warning",
  file: "File or module",
  source: "Source",
  summary: "Summary",
};

export const TYPE_PLURAL: Record<MemoryType, string> = {
  decision: "Decisions",
  fact: "Facts",
  preference: "Preferences",
  warning: "Warnings",
  file: "Files",
  source: "Sources",
  summary: "Summaries",
};

/** Node and dot color per type, from the theme tokens only (so light and dark both work). */
export const TYPE_COLOR: Record<MemoryType, string> = {
  decision: "var(--accent)",
  fact: "var(--info)",
  preference: "var(--success)",
  warning: "var(--warn)",
  file: "var(--text-3)",
  source: "color-mix(in oklch, var(--danger) 60%, var(--info))",
  summary: "color-mix(in oklch, var(--success) 45%, var(--info))",
};

/** How a link reads from the item that owns it ("from") and from the other end. */
export const LINK_WORDS: Record<LinkKind, { out: string; in: string }> = {
  relates: { out: "Relates to", in: "Relates to" },
  depends: { out: "Depends on", in: "Needed by" },
  replaces: { out: "Replaces", in: "Replaced by" },
  contradicts: { out: "Contradicts", in: "Contradicts" },
};

export const ORIGIN_LABEL: Record<OriginKind, string> = {
  chat: "From a chat",
  job: "From a long-horizon job",
  file: "Read from a file",
  you: "Added by you",
};

export type Recent = "any" | "day" | "week" | "month";

export interface Filters {
  query: string;
  types: ReadonlySet<MemoryType>;
  source: "any" | OriginKind;
  recent: Recent;
  /** A chat or job id, or "any". */
  usedBy: string;
  staleOnly: boolean;
}

export const NO_FILTERS: Filters = {
  query: "",
  types: new Set(TYPES),
  source: "any",
  recent: "any",
  usedBy: "any",
  staleOnly: false,
};

const RECENT_MS: Record<Recent, number> = { any: Infinity, day: 86_400_000, week: 7 * 86_400_000, month: 30 * 86_400_000 };

/** Lowercased words of the query; every word must appear in the item's title, text, tags, file or origin. */
export function matchesQuery(item: MemoryItem, query: string): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const hay = [item.title, item.text, item.file ?? "", item.origin.label, ...(item.tags ?? [])].join(" ").toLowerCase();
  return words.every((w) => hay.includes(w));
}

export function matches(item: MemoryItem, f: Filters, now: number): boolean {
  if (!f.types.has(item.type)) return false;
  if (f.source !== "any" && item.origin.kind !== f.source) return false;
  if (f.recent !== "any" && now - Date.parse(item.at) > RECENT_MS[f.recent]) return false;
  if (f.usedBy !== "any" && !item.usedBy.some((u) => u.id === f.usedBy)) return false;
  if (f.staleOnly && !item.stale) return false;
  return matchesQuery(item, f.query);
}

/** Ids of the items that pass the filters. */
export function filterIds(items: readonly MemoryItem[], f: Filters, now: number): Set<string> {
  const out = new Set<string>();
  for (const it of items) if (matches(it, f, now)) out.add(it.id);
  return out;
}

/** True when any filter narrows the set. */
export function isFiltered(f: Filters): boolean {
  return f.query.trim() !== "" || f.types.size !== TYPES.length || f.source !== "any" || f.recent !== "any" || f.usedBy !== "any" || f.staleOnly;
}

/** Sort for the list: pinned first, then out of date (they need attention), then most used, then newest. */
export function rank(items: readonly MemoryItem[]): MemoryItem[] {
  return [...items].sort(
    (a, b) =>
      Number(b.pinned) - Number(a.pinned) ||
      Number(!!b.stale) - Number(!!a.stale) ||
      b.uses - a.uses ||
      Date.parse(b.at) - Date.parse(a.at) ||
      a.id.localeCompare(b.id),
  );
}

export interface Neighbour {
  item: MemoryItem;
  kind: LinkKind;
  /** How the relation reads from the selected item, for example "Depends on" or "Replaced by". */
  words: string;
}

export function neighbours(id: string, items: readonly MemoryItem[], links: readonly MemoryLink[]): Neighbour[] {
  const byId = new Map(items.map((i) => [i.id, i]));
  const out: Neighbour[] = [];
  for (const l of links) {
    if (l.from === id && byId.has(l.to)) out.push({ item: byId.get(l.to)!, kind: l.kind, words: LINK_WORDS[l.kind].out });
    else if (l.to === id && byId.has(l.from)) out.push({ item: byId.get(l.from)!, kind: l.kind, words: LINK_WORDS[l.kind].in });
  }
  const order: LinkKind[] = ["contradicts", "depends", "replaces", "relates"];
  return out.sort((a, b) => order.indexOf(a.kind) - order.indexOf(b.kind) || b.item.uses - a.item.uses);
}

/** Ids of the item and everything one link away, for highlighting on hover. */
export function neighbourhood(id: string, links: readonly MemoryLink[]): Set<string> {
  const s = new Set([id]);
  for (const l of links) {
    if (l.from === id) s.add(l.to);
    if (l.to === id) s.add(l.from);
  }
  return s;
}

/** Every chat and job that used any item, most used first, for the "Used by" filter. */
export function users(items: readonly MemoryItem[]): { id: string; title: string; kind: "chat" | "job"; times: number }[] {
  const m = new Map<string, { id: string; title: string; kind: "chat" | "job"; times: number }>();
  for (const it of items) {
    for (const u of it.usedBy) {
      const e = m.get(u.id) ?? { id: u.id, title: u.title, kind: u.kind, times: 0 };
      e.times += u.times;
      m.set(u.id, e);
    }
  }
  return [...m.values()].sort((a, b) => b.times - a.times || a.title.localeCompare(b.title));
}

/** "just now", "5 min ago", "3 h ago", "yesterday", "4 days ago", "Nov 2". */
export function ago(iso: string, now: number): string {
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return "";
  const s = Math.max(0, (now - t) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86_400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 2 * 86_400) return "yesterday";
  if (s < 30 * 86_400) return `${Math.floor(s / 86_400)} days ago`;
  return new Date(t).toLocaleDateString("en", { month: "short", day: "numeric" });
}

/** "High", "Medium" or "Low" with the percentage. */
export function confidenceWords(c: number): string {
  const p = Math.round(Math.min(Math.max(c, 0), 1) * 100);
  const w = c >= 0.8 ? "High" : c >= 0.55 ? "Medium" : "Low";
  return `${w}, ${p}%`;
}

/** "5 new things learned", "1 new thing learned". */
export function learnedHeadline(n: number): string {
  return `${n} new ${n === 1 ? "thing" : "things"} learned`;
}

/** Facts that come with a checkable source: a file or a doc the kernel can re-read. Auto approve takes only these. */
export function autoApprovable(item: MemoryItem): boolean {
  return item.type === "fact" && (item.origin.kind === "file" || !!item.file);
}

/** Items a chat or job pulled into its context, most used there first (the chat's "Memory 5" chip). */
export function memoryUsedIn(items: readonly MemoryItem[], chatId: string): MemoryItem[] {
  const times = (it: MemoryItem) => it.usedBy.find((u) => u.id === chatId)?.times ?? 0;
  return items.filter((it) => times(it) > 0).sort((a, b) => times(b) - times(a) || a.title.localeCompare(b.title));
}

/** "Used in Fix checkout totals and 2 more", or "" when unused. */
export function usedInLine(item: MemoryItem): string {
  if (item.usedBy.length === 0) return "";
  const [first, ...rest] = [...item.usedBy].sort((a, b) => b.times - a.times);
  return rest.length ? `Used in ${first.title} and ${rest.length} more` : `Used in ${first.title}`;
}

/** Uses summed per kind, for the inspector line "Used 14 times in 3 chats and 1 job". */
export function useSummary(item: MemoryItem): string {
  if (item.usedBy.length === 0) return "Not used by an agent yet";
  const chats = item.usedBy.filter((u) => u.kind === "chat").length;
  const jobs = item.usedBy.length - chats;
  const parts: string[] = [];
  if (chats) parts.push(`${chats} ${chats === 1 ? "chat" : "chats"}`);
  if (jobs) parts.push(`${jobs} ${jobs === 1 ? "job" : "jobs"}`);
  return `Used ${item.uses} ${item.uses === 1 ? "time" : "times"} in ${parts.join(" and ")}`;
}

// ---------------------------------------------------------------- the real backend (memory_list and friends)

/** A short name from the first sentence, at most 56 characters. */
export function titleOf(text: string): string {
  const first = text.trim().split(/(?<=[.!?])\s/)[0] ?? "";
  const t = first.replace(/[.!?]+$/, "");
  return t.length > 56 ? t.slice(0, 55).trimEnd() + "…" : t;
}

/** Where a fact came from, as a short provenance chip: "CLAUDE.md · 3f9a1c2", "Chat 1a2b3c4d" or "You". */
export function provenance(f: Pick<MemoryFact, "source">): { kind: OriginKind; label: string } {
  const s = f.source;
  if (s.type === "file") return { kind: "file", label: s.hash ? `${s.path} · ${s.hash.slice(0, 7)}` : s.path };
  if (s.type === "chat") return { kind: "chat", label: `Chat ${s.chat_id.slice(0, 8)}` };
  return { kind: "you", label: "You" };
}

/** One stored fact (or read only memory file) as a Memory page item. */
export function factToItem(f: MemoryFact): MemoryItem {
  const file = f.source.type === "file" ? f.source.path : undefined;
  const at = new Date(f.created || 0).toISOString();
  const type: MemoryType = f.read_only ? "source" : f.kind;
  return {
    id: f.id,
    type,
    title: f.read_only && file ? file : titleOf(f.text) || f.text.slice(0, 56),
    text: f.text,
    origin: provenance(f),
    at,
    confidence: f.confirmed ? 1 : 0.5,
    uses: f.uses,
    usedBy: [],
    pinned: false,
    file: file && !file.startsWith("~") ? file : undefined,
    stale: f.stale
      ? { reason: f.read_only ? `${file} changed since you last looked at it.` : `${file ?? "Its source"} changed after this was learned.`, at: new Date(f.last_used ?? f.created ?? 0).toISOString() }
      : undefined,
    readOnly: f.read_only || undefined,
  };
}

/** The page's graph from the backend list: confirmed facts are memory, unconfirmed ones wait for your OK. */
export function graphFromFacts(project: string, facts: readonly MemoryFact[]): MemoryGraph {
  return {
    project,
    items: facts.filter((f) => f.confirmed).map(factToItem),
    links: [],
    pending: facts.filter((f) => !f.confirmed).map(factToItem),
    autoApprove: false,
  };
}

/** For backend items, which count uses but do not list the chats: "Given to 3 chats", or the usual summary. */
export function givenSummary(item: MemoryItem): string {
  if (item.usedBy.length === 0 && item.uses > 0) return `Given to ${item.uses} ${item.uses === 1 ? "chat" : "chats"} as project memory`;
  return useSummary(item);
}

/** The backend kind for a page type (only the four stored kinds; anything else is a fact). */
export function kindOf(t: MemoryType): MemoryKind {
  return t === "decision" || t === "preference" || t === "warning" ? t : "fact";
}

// ---------------------------------------------------------------- when the Memory tab earns its place

/** The rail shows Memory only when it has something in it: at least one fact, or something waiting for your OK.
 *  It stays reachable from the command palette and /memory, and stays in the rail while you are on the page. */
export function memoryUseful(m: { items: number; pending: number; unavailable?: boolean; error?: boolean }, onPage = false): boolean {
  if (onPage) return true;
  if (m.unavailable || m.error) return false;
  return m.items > 0 || m.pending > 0;
}

/** "Waiting for your OK (3)". */
export function waitingTitle(n: number): string {
  return `Waiting for your OK (${n})`;
}

/** Up to `max` waiting items show inline; the rest open in Review all. */
export function waitingSplit<T>(pending: readonly T[], max = 2): { inline: T[]; more: number } {
  return { inline: pending.slice(0, max), more: Math.max(0, pending.length - max) };
}
