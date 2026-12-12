// How one project's chats are shown in the sidebar: group by, sort by, show filters and the owner's own
// sections. Pure, erasable TypeScript, tested by chatView.logic.test.ts. Saved per project inside the layout
// (layout.logic.ts `views`); the sort key itself stays in the layout's `sort` map.
//
//   buildView(items, { group, sort, dir, show, order, sections, members, collapsed }, now)
//     -> { groups: [{ key, label, kind, items, count, collapsed }], hidden, total }
//   limitGroups(groups, 10, (it) => it.keep) -> the first rows plus every chat that must stay visible

export type GroupBy = "none" | "date" | "status" | "section";
/** "recent" is Last updated (the name it was first saved under). */
export type SortKey = "recent" | "created" | "name" | "manual";
export type SortDir = "desc" | "asc";
export type ChatStatus = "needs" | "working" | "unread" | "done" | "idle" | "archived";
export type DateBucket = "today" | "yesterday" | "week" | "month" | "older";

export interface ShowOpts {
  /** Pinned chats on top of everything. */
  pinned: boolean;
  /** This project's archived chats join the list. */
  archived: boolean;
  unread: boolean;
  running: boolean;
  /** Only chats with a subagent working. */
  agents: boolean;
  /** The subagent count chip under a row. */
  chip: boolean;
  /** The time on the right of a row. */
  time: boolean;
}
export interface Section { id: string; name: string }
export interface ProjectView {
  group: GroupBy;
  dir: SortDir;
  show: ShowOpts;
  /** Group keys folded shut ("pinned", "date:today", "status:needs", "sec:<id>", "list"). */
  collapsed: string[];
  /** The owner's sections, top to bottom. */
  sections: Section[];
  /** Session id to section id. A chat sits in at most one section. */
  members: Record<string, string>;
}

export const DEFAULT_SHOW: ShowOpts = { pinned: true, archived: false, unread: false, running: false, agents: false, chip: true, time: true };
export const SHOW_KEYS = ["pinned", "archived", "unread", "running", "agents", "chip", "time"] as const;
/** The Show filters that hide chats (the others only change how a row looks or where it sits). */
export const FILTER_KEYS = ["unread", "running", "agents"] as const;
export const GROUPS: readonly GroupBy[] = ["none", "date", "status", "section"];
export const SORTS: readonly SortKey[] = ["recent", "created", "name", "manual"];
export const MAX_SECTIONS = 20;
export const MAX_SECTION_NAME = 30;
const MAX_MEMBERS = 2000;

export const GROUP_WORDS: Record<GroupBy, string> = { none: "None", date: "Date", status: "Status", section: "Section" };
export const SORT_WORDS: Record<SortKey, string> = { recent: "Last updated", created: "Date created", name: "Name", manual: "Manual order" };
export const SHOW_WORDS: Record<keyof ShowOpts, string> = {
  pinned: "Pinned on top", archived: "Archived chats", unread: "Unread only", running: "Running only",
  agents: "Chats with agents running", chip: "Subagent counts", time: "Timestamps",
};
export const DATE_WORDS: Record<DateBucket, string> = { today: "Today", yesterday: "Yesterday", week: "Previous 7 days", month: "Previous 30 days", older: "Older" };
export const DATE_ORDER: readonly DateBucket[] = ["today", "yesterday", "week", "month", "older"];
export const STATUS_WORDS: Record<ChatStatus, string> = { needs: "Needs you", working: "Working", unread: "Unread", done: "Done and checked", idle: "Other chats", archived: "Archived" };
export const STATUS_ORDER: readonly ChatStatus[] = ["needs", "working", "unread", "done", "idle", "archived"];

export function defaultView(): ProjectView {
  return { group: "none", dir: "desc", show: { ...DEFAULT_SHOW }, collapsed: [], sections: [], members: {} };
}

/** The direction a sort starts in when it is picked: newest first for dates, A to Z for names. */
export function naturalDir(sort: SortKey): SortDir {
  return sort === "name" ? "asc" : "desc";
}

/** Plain words for a direction under a sort key. */
export function dirWords(sort: SortKey, dir: SortDir): string {
  if (sort === "name") return dir === "asc" ? "A to Z" : "Z to A";
  return dir === "desc" ? "Newest first" : "Oldest first";
}

/** True when the view options (not the sections, not the manual order) are all at their default. */
export function isDefaultView(v: ProjectView, sort: SortKey | undefined): boolean {
  const d = defaultView();
  return (sort ?? "recent") === "recent" && v.group === d.group && v.dir === d.dir && !v.collapsed.length && SHOW_KEYS.every((k) => v.show[k] === d.show[k]);
}

/** Back to the default view options. Sections and their chats stay: they are the owner's own content. */
export function resetView(v: ProjectView): ProjectView {
  return { ...defaultView(), sections: v.sections, members: v.members };
}

/** How many Show filters differ from the default (for the menu's value on the right). */
export function changedShow(show: ShowOpts): number {
  return SHOW_KEYS.filter((k) => show[k] !== DEFAULT_SHOW[k]).length;
}

// ------------------------------------------------------------------------------------------------ reading saved views

const str = (v: unknown, max: number): string | null => (typeof v === "string" && v.length > 0 && v.length <= max ? v : null);

/** Reads one saved project view. Anything unknown or damaged falls back to its default, field by field. */
export function parseView(raw: unknown): ProjectView {
  const base = defaultView();
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return base;
  const v = raw as Record<string, unknown>;
  const group = GROUPS.includes(v.group as GroupBy) ? (v.group as GroupBy) : base.group;
  const dir: SortDir = v.dir === "asc" || v.dir === "desc" ? v.dir : base.dir;
  const show = { ...base.show };
  if (v.show && typeof v.show === "object") for (const k of SHOW_KEYS) { const b = (v.show as Record<string, unknown>)[k]; if (typeof b === "boolean") show[k] = b; }
  const collapsed = Array.isArray(v.collapsed) ? [...new Set(v.collapsed.map((x) => str(x, 80)).filter((x): x is string => !!x))].slice(0, 100) : [];
  const sections: Section[] = [];
  if (Array.isArray(v.sections)) {
    for (const s of v.sections) {
      if (!s || typeof s !== "object") continue;
      const id = str((s as Record<string, unknown>).id, 40);
      const nameRaw = (s as Record<string, unknown>).name;
      const name = typeof nameRaw === "string" ? cleanName(nameRaw) : "";
      if (!id || !name || name.length > MAX_SECTION_NAME || sections.some((x) => x.id === id)) continue;
      sections.push({ id, name });
      if (sections.length >= MAX_SECTIONS) break;
    }
  }
  const known = new Set(sections.map((s) => s.id));
  const members: Record<string, string> = {};
  if (v.members && typeof v.members === "object" && !Array.isArray(v.members)) {
    let n = 0;
    for (const [sid, sec] of Object.entries(v.members as Record<string, unknown>)) {
      if (n >= MAX_MEMBERS) break;
      if (sid.length > 200 || typeof sec !== "string" || !known.has(sec)) continue;
      members[sid] = sec;
      n++;
    }
  }
  return { group, dir, show, collapsed, sections, members };
}

/** Reads every project's view. Views that equal the default are not kept. */
export function parseViews(raw: unknown): Record<string, ProjectView> {
  const out: Record<string, ProjectView> = {};
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return out;
  for (const [pid, v] of Object.entries(raw as Record<string, unknown>)) if (pid.length <= 400) out[pid] = parseView(v);
  return out;
}

// ------------------------------------------------------------------------------------------------ sections

export function cleanName(name: string): string {
  return name.replace(/\s+/g, " ").trim();
}

/** Why a section name cannot be used, or null when it can. `self`: the section being renamed. */
export function sectionNameError(name: string, sections: readonly Section[], self?: string): string | null {
  const n = cleanName(name);
  if (!n) return "Give the section a name.";
  if (n.length > MAX_SECTION_NAME) return `Use ${MAX_SECTION_NAME} characters or fewer.`;
  if (sections.some((s) => s.id !== self && s.name.toLocaleLowerCase() === n.toLocaleLowerCase())) return `There is already a section called “${n}”.`;
  if (!self && sections.length >= MAX_SECTIONS) return `A project can have up to ${MAX_SECTIONS} sections.`;
  return null;
}

/** Adds a section at the end (the caller gives a fresh id). Unchanged when the name is not allowed. */
export function addSection(v: ProjectView, id: string, name: string): ProjectView {
  if (sectionNameError(name, v.sections) || v.sections.some((s) => s.id === id)) return v;
  return { ...v, sections: [...v.sections, { id, name: cleanName(name) }] };
}

export function renameSection(v: ProjectView, id: string, name: string): ProjectView {
  if (sectionNameError(name, v.sections, id)) return v;
  return { ...v, sections: v.sections.map((s) => (s.id === id ? { ...s, name: cleanName(name) } : s)) };
}

/** One place up (-1) or down (+1). */
export function moveSection(v: ProjectView, id: string, dir: -1 | 1): ProjectView {
  const i = v.sections.findIndex((s) => s.id === id);
  const j = i + dir;
  if (i < 0 || j < 0 || j >= v.sections.length) return v;
  const next = v.sections.slice();
  [next[i], next[j]] = [next[j], next[i]];
  return { ...v, sections: next };
}

/** Removes a section; its chats go back to the list. */
export function deleteSection(v: ProjectView, id: string): ProjectView {
  const members: Record<string, string> = {};
  for (const [sid, sec] of Object.entries(v.members)) if (sec !== id) members[sid] = sec;
  return { ...v, sections: v.sections.filter((s) => s.id !== id), members, collapsed: v.collapsed.filter((k) => k !== `sec:${id}`) };
}

/** Puts a chat in a section (null: out of any section). A chat sits in at most one. */
export function setSection(v: ProjectView, sessionId: string, sectionId: string | null): ProjectView {
  const members = { ...v.members };
  if (sectionId === null || !v.sections.some((s) => s.id === sectionId)) delete members[sessionId];
  else members[sessionId] = sectionId;
  return { ...v, members };
}

/** Drops section entries of chats that no longer exist (`known`: every session id the project still has). */
export function pruneMembers(v: ProjectView, known: ReadonlySet<string>): ProjectView {
  const stale = Object.keys(v.members).filter((sid) => !known.has(sid));
  if (!stale.length) return v;
  const members = { ...v.members };
  for (const sid of stale) delete members[sid];
  return { ...v, members };
}

// ------------------------------------------------------------------------------------------------ the list

export interface ViewItem<T = unknown> {
  /** The session id, or the tab key of a chat not saved yet. */
  id: string;
  name: string;
  updated: number;
  created: number;
  pinned: boolean;
  unread: boolean;
  archived: boolean;
  status: ChatStatus;
  /** A subagent of this chat is working. */
  agents: boolean;
  /** Never hidden by "Show N more" (an open chat). */
  keep: boolean;
  ref: T;
}

const DAY = 86_400_000;
function dayStart(ms: number): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** Which date group a time falls in, by the local calendar day of `now`. */
export function dateBucket(ms: number, now: number): DateBucket {
  const today = dayStart(now);
  if (ms >= today) return "today";
  const yesterday = dayStart(today - DAY / 2);
  if (ms >= yesterday) return "yesterday";
  if (ms >= today - 7 * DAY) return "week";
  if (ms >= today - 30 * DAY) return "month";
  return "older";
}

const byName = (a: ViewItem, b: ViewItem) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true });
const byId = (a: ViewItem, b: ViewItem) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

/**
 * Sorts chats. Ties are broken the same way in both directions (name A to Z, then id), so the order never jumps.
 * Manual: the saved order; chats it does not know yet come first, newest first.
 */
export function sortItems<T>(items: readonly ViewItem<T>[], sort: SortKey, dir: SortDir, order?: readonly string[]): ViewItem<T>[] {
  const sign = dir === "asc" ? 1 : -1;
  if (sort === "manual") {
    const fresh = sortItems(items, "recent", "desc");
    if (!order?.length) return fresh;
    const at = new Map<string, number>();
    order.forEach((id, i) => { if (!at.has(id)) at.set(id, i); });
    const known = fresh.filter((t) => at.has(t.id)).sort((a, b) => at.get(a.id)! - at.get(b.id)!);
    return [...fresh.filter((t) => !at.has(t.id)), ...known];
  }
  const out = items.slice();
  if (sort === "name") out.sort((a, b) => sign * byName(a, b) || b.updated - a.updated || byId(a, b));
  else {
    const k = sort === "created" ? "created" : "updated";
    out.sort((a, b) => sign * (a[k] - b[k]) || byName(a, b) || byId(a, b));
  }
  return out;
}

/** The chats the Show filters keep, and how many they hide (archived chats count only when they are shown). */
export function filterItems<T>(items: readonly ViewItem<T>[], show: ShowOpts): { shown: ViewItem<T>[]; hidden: number } {
  const base = show.archived ? items : items.filter((t) => !t.archived);
  const shown = base.filter((t) => (!show.unread || t.unread) && (!show.running || t.status === "working" || t.status === "needs") && (!show.agents || t.agents));
  return { shown, hidden: base.length - shown.length };
}

export interface ViewGroup<T = unknown> {
  key: string;
  /** Empty: no header (the plain list). */
  label: string;
  kind: "pinned" | "section" | "date" | "status" | "list";
  sectionId?: string;
  items: ViewItem<T>[];
  /** Chats in the group before "Show N more" trims it. */
  count: number;
  collapsed: boolean;
}

export interface ViewOpts {
  group: GroupBy;
  sort: SortKey;
  dir: SortDir;
  show: ShowOpts;
  order?: readonly string[];
  sections: readonly Section[];
  members: Readonly<Record<string, string>>;
  collapsed: readonly string[];
}

/**
 * The groups of a project's chat list, top to bottom: Pinned (unless turned off), then the owner's sections (in
 * every grouping, empty ones too so a chat can be dropped on them), then the rest grouped by the chosen grouping.
 */
export function buildView<T>(items: readonly ViewItem<T>[], o: ViewOpts, now: number): { groups: ViewGroup<T>[]; hidden: number; total: number } {
  const { shown, hidden } = filterItems(items, o.show);
  const sorted = sortItems(shown, o.sort, o.dir, o.order);
  const shut = new Set(o.collapsed);
  const groups: ViewGroup<T>[] = [];
  const add = (key: string, label: string, kind: ViewGroup["kind"], list: ViewItem<T>[], sectionId?: string) =>
    groups.push({ key, label, kind, items: list, count: list.length, collapsed: shut.has(key), ...(sectionId ? { sectionId } : {}) });

  const taken = new Set<string>();
  if (o.show.pinned) {
    const pinned = sorted.filter((t) => t.pinned && !t.archived);
    pinned.forEach((t) => taken.add(t.id));
    if (pinned.length) add("pinned", "Pinned", "pinned", pinned);
  }
  const secIds = new Set(o.sections.map((s) => s.id));
  for (const s of o.sections) {
    const list = sorted.filter((t) => !taken.has(t.id) && o.members[t.id] === s.id);
    add(`sec:${s.id}`, s.name, "section", list, s.id);
  }
  const rest = sorted.filter((t) => !taken.has(t.id) && !secIds.has(o.members[t.id] ?? ""));
  const above = groups.length > 0;
  if (o.group === "date") {
    for (const b of DATE_ORDER) {
      const list = rest.filter((t) => dateBucket(t.updated, now) === b);
      if (list.length) add(`date:${b}`, DATE_WORDS[b], "date", list);
    }
  } else if (o.group === "status") {
    for (const st of STATUS_ORDER) {
      const list = rest.filter((t) => t.status === st);
      if (list.length) add(`status:${st}`, STATUS_WORDS[st], "status", list);
    }
  } else if (rest.length) {
    add("list", o.group === "section" && o.sections.length ? "Not in a section" : above ? "Chats" : "", "list", rest);
  }
  return { groups, hidden, total: shown.length };
}

/**
 * The first `max` chats of the list (folded groups do not count), plus every chat that must stay visible. Groups
 * left with no chat go away, except sections (a place to drop chats). `more`: how many chats are left out.
 */
export function limitGroups<T>(groups: readonly ViewGroup<T>[], max: number, keep: (t: ViewItem<T>) => boolean): { groups: ViewGroup<T>[]; more: number } {
  let n = 0;
  let more = 0;
  const out: ViewGroup<T>[] = [];
  for (const g of groups) {
    if (g.collapsed) { out.push(g); continue; }
    const items: ViewItem<T>[] = [];
    for (const t of g.items) {
      if (n < max || keep(t)) { items.push(t); n++; }
      else more++;
    }
    if (items.length || g.kind === "section" || !g.items.length) out.push(items.length === g.items.length ? g : { ...g, items });
  }
  return { groups: out, more };
}

/** The status of a chat for grouping: what needs the owner first. */
export function chatStatus(c: { archived: boolean; needsYou: boolean; working: boolean; unread: boolean; done: boolean }): ChatStatus {
  if (c.archived) return "archived";
  if (c.needsYou) return "needs";
  if (c.working) return "working";
  if (c.unread) return "unread";
  if (c.done) return "done";
  return "idle";
}
