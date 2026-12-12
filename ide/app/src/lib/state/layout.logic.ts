// The customizable layout: pure, erasable TypeScript, tested by layout.logic.test.ts.
// Orders are plain lists of ids. They are forward compatible: an id the app no longer knows is ignored, an id the
// saved order does not know yet (a new tab, a new chat) is placed by the caller's rule (start or end).

import { type ProjectView, parseViews } from "./chatView.logic.ts";

/** Puts `items` in the saved `order`. Items the order does not know keep their own relative order and go to the
 *  start (newest chats) or the end (new tabs, new projects). Ids in the order that match no item are ignored. */
export function applyOrder<T>(items: T[], idOf: (t: T) => string, order: readonly string[] | undefined, unknownAt: "start" | "end" = "end"): T[] {
  if (!order || !order.length) return items;
  const at = new Map<string, number>();
  order.forEach((id, i) => { if (!at.has(id)) at.set(id, i); });
  const known: T[] = [];
  const fresh: T[] = [];
  for (const t of items) (at.has(idOf(t)) ? known : fresh).push(t);
  known.sort((a, b) => (at.get(idOf(a)) ?? 0) - (at.get(idOf(b)) ?? 0));
  return unknownAt === "start" ? [...fresh, ...known] : [...known, ...fresh];
}

/** `list` with the item `id` moved to index `to` (clamped). Unchanged when the id is not in the list. */
export function moveTo(list: readonly string[], id: string, to: number): string[] {
  const from = list.indexOf(id);
  if (from < 0) return list.slice();
  const out = list.filter((x) => x !== id);
  const i = Math.max(0, Math.min(out.length, Math.round(to)));
  out.splice(i, 0, id);
  return out;
}

/** The saved order after `id` moved to index `to` inside `visible` (the list as shown, in shown order). The shown
 *  list comes first in its new order; ids the order knew that are not shown keep their order after it. */
export function reorder(order: readonly string[] | undefined, visible: readonly string[], id: string, to: number): string[] {
  const next = moveTo(visible, id, to);
  const shown = new Set(next);
  return [...next, ...(order ?? []).filter((x) => !shown.has(x))];
}

/** One step up (-1) or down (+1) for the keyboard: the new index, or null at an edge. */
export function step(visible: readonly string[], id: string, dir: -1 | 1): number | null {
  const i = visible.indexOf(id);
  if (i < 0) return null;
  const to = i + dir;
  return to < 0 || to >= visible.length ? null : to;
}

/**
 * Where a dragged row lands. `mids` are the middles of the rows (top to bottom, or left to right) as they are
 * shown, `pos` the pointer, `from` the dragged row's index. Returns the slot the line is drawn at (0..n, before
 * row `slot`) and the final index the row takes once it is moved (`to`, equal to `from` when nothing changes).
 */
export function dropSlot(mids: readonly number[], pos: number, from: number): { slot: number; to: number } {
  let slot = mids.length;
  for (let i = 0; i < mids.length; i++) if (pos < mids[i]) { slot = i; break; }
  const to = slot > from ? slot - 1 : slot;
  return { slot, to };
}

/** Plain words for a screen reader after a move. */
export function movedWords(name: string, to: number, total: number): string {
  return `Moved ${name} to position ${to + 1} of ${total}`;
}

/** Hides `id` unless it is one of `locked` or the last shown one. */
export function hide(hidden: readonly string[], id: string, all: readonly string[], locked: readonly string[] = []): string[] {
  if (locked.includes(id) || hidden.includes(id)) return hidden.slice();
  const shownAfter = all.filter((x) => x !== id && !hidden.includes(x));
  if (!shownAfter.length) return hidden.slice();
  return [...hidden, id];
}

export function show(hidden: readonly string[], id: string): string[] {
  return hidden.filter((x) => x !== id);
}

// ------------------------------------------------------------------------------------------------ the saved shape


/** How a project sorts its chats. "recent" is Last updated. "created" sorts by date created. */
export type ChatSort = "recent" | "created" | "name" | "manual";

export interface Layout {
  /** 2 since `views` was added; a version 1 file reads as is with default views. */
  v: 2;
  /** Project ids, top to bottom. */
  projects: string[];
  /** Per project id: chat ids (session id, or the tab key of a chat not saved yet), top to bottom. */
  chats: Record<string, string[]>;
  /** Per project id: how its chats are sorted. Missing: recent. */
  sort: Record<string, ChatSort>;
  /** Right panel tabs, left to right, for every chat. */
  panelTabs: string[];
  panelHidden: string[];
  /** Rail destinations (top group), top to bottom. */
  rail: string[];
  railHidden: string[];
  /** Per project id: group by, sort direction, show filters, folded groups and the owner's sections. */
  views: Record<string, ProjectView>;
}

export const PANEL_TABS = ["job", "changes", "files", "terminal", "preview", "team"] as const;
export const RAIL_ITEMS = ["chat", "review", "memory", "taste", "library"] as const;
/** Chats and Settings always stay on the rail. */
export const RAIL_LOCKED = ["chat", "settings"] as const;

export function emptyLayout(): Layout {
  return { v: 2, projects: [], chats: {}, sort: {}, panelTabs: [...PANEL_TABS], panelHidden: [], rail: [...RAIL_ITEMS], railHidden: [], views: {} };
}

const ids = (v: unknown, max = 500): string[] =>
  Array.isArray(v) ? [...new Set(v.filter((x): x is string => typeof x === "string" && x.length > 0 && x.length <= 200))].slice(0, max) : [];

/** Reads a saved layout. Anything damaged or unknown falls back to the default; never throws. Ids are kept as
 *  saved: unknown ones are ignored when the order is applied, so a tab that comes back later finds its place. */
export function parseLayout(raw: string | null | undefined): Layout {
  const base = emptyLayout();
  if (!raw) return base;
  let v: Record<string, unknown>;
  try {
    const p: unknown = JSON.parse(raw);
    if (!p || typeof p !== "object" || Array.isArray(p)) return base;
    v = p as Record<string, unknown>;
  } catch {
    return base;
  }
  const chats: Record<string, string[]> = {};
  if (v.chats && typeof v.chats === "object") for (const [k, list] of Object.entries(v.chats as Record<string, unknown>)) { const l = ids(list); if (l.length) chats[k] = l; }
  const sort: Record<string, ChatSort> = {};
  if (v.sort && typeof v.sort === "object") for (const [k, s] of Object.entries(v.sort as Record<string, unknown>)) if (s === "recent" || s === "created" || s === "name" || s === "manual") sort[k] = s;
  const panelTabs = ids(v.panelTabs);
  const rail = ids(v.rail);
  return {
    v: 2,
    projects: ids(v.projects),
    chats,
    sort,
    panelTabs: panelTabs.length ? panelTabs : base.panelTabs,
    panelHidden: ids(v.panelHidden),
    rail: rail.length ? rail : base.rail,
    railHidden: ids(v.railHidden).filter((x) => !(RAIL_LOCKED as readonly string[]).includes(x)),
    views: parseViews(v.views),
  };
}

/** The tabs to show, in order: hidden ones are left out, except `current` (a tab the chat opened on purpose). */
export function shownTabs<T>(tabs: T[], idOf: (t: T) => string, order: readonly string[], hidden: readonly string[], current?: string | null): T[] {
  return applyOrder(tabs, idOf, order, "end").filter((t) => !hidden.includes(idOf(t)) || idOf(t) === current);
}

/** Chats sorted for a project: recent (as the list arrives), by name, or the person's own order. */
export function sortChats<T>(items: T[], idOf: (t: T) => string, nameOf: (t: T) => string, mode: ChatSort | undefined, order: readonly string[] | undefined): T[] {
  if (mode === "name") return items.slice().sort((a, b) => nameOf(a).localeCompare(nameOf(b), undefined, { sensitivity: "base", numeric: true }));
  if (mode === "manual") return applyOrder(items, idOf, order, "start");
  return items;
}

// ------------------------------------------------------------------------------------------------ read and unread

export interface UnreadMark { unread?: boolean }

/** A chat shows the unread dot when its own flag (a turn ended while another chat showed) or its saved mark says so. */
export function isUnread(sessionId: string | null | undefined, tabUnread: boolean, marks: Record<string, UnreadMark>): boolean {
  return tabUnread || (!!sessionId && !!marks[sessionId]?.unread);
}

/** How many chats are unread: saved marks (not archived or deleted) plus open chats not saved yet. */
export function unreadCount(marks: Record<string, UnreadMark & { archived?: boolean }>, trashed: Set<string>, tabs: Array<{ sessionId: string | null; unread: boolean }>): number {
  const seen = new Set<string>();
  let n = 0;
  for (const [id, m] of Object.entries(marks)) if (m.unread && !m.archived && !trashed.has(id)) { seen.add(id); n++; }
  for (const t of tabs) if (t.unread && !(t.sessionId && (seen.has(t.sessionId) || trashed.has(t.sessionId) || marks[t.sessionId]?.archived))) n++;
  return n;
}

/** The session ids of a project that are unread, for "Mark all as read". */
export function unreadIds(sessionIds: readonly string[], marks: Record<string, UnreadMark>): string[] {
  return sessionIds.filter((id) => !!marks[id]?.unread);
}
