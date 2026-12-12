// Chat management in the sidebar: custom titles, pins, archive and Recently deleted. Pure and erasable
// TypeScript, tested by manage.logic.test.ts. The marks come from `chat_marks` (Longhaul's own file; Claude's
// transcript is never edited), the trash from `chat_trash_list`.

export interface Mark { session_id: string; title: string | null; pinned: boolean; archived: boolean }
export interface Trashed { id: string; session_id: string; title: string; account_id: string; project: string; deleted_ms: number; purge_ms: number }
export interface SessionLike { session_id: string; title: string; updated_ms: number }

export const UNDO_MS = 8000;
export const MAX_TITLE = 200;
const DAY = 86_400_000;

export function markMap<M extends Mark>(list: M[]): Record<string, M> {
  const out: Record<string, M> = {};
  for (const m of list) out[m.session_id] = m;
  return out;
}

/** The custom title when there is one, else the chat's own. */
export function titleOf(sessionId: string | null | undefined, fallback: string, marks: Record<string, Mark>): string {
  const t = sessionId ? marks[sessionId]?.title : null;
  return t && t.trim() ? t : fallback;
}

/** A title as the backend keeps it: one line, trimmed; null when empty (back to the chat's own title). */
export function cleanTitle(input: string): string | null {
  const t = input.replace(/\s+/g, " ").trim();
  return t ? t.slice(0, MAX_TITLE) : null;
}

export interface Sorted<T> { pinned: T[]; rest: T[]; archived: T[] }

/**
 * Splits past sessions for the sidebar: deleted ones are left out, archived ones go to the Archived group, pinned
 * ones come first (newest first inside each group, as the list arrives). Titles get the custom title.
 */
export function sortSessions<T extends SessionLike>(list: T[], marks: Record<string, Mark>, trashed: Set<string>): Sorted<T> {
  const out: Sorted<T> = { pinned: [], rest: [], archived: [] };
  for (const s of list) {
    if (trashed.has(s.session_id)) continue;
    const m = marks[s.session_id];
    const shown = m?.title ? { ...s, title: m.title } : s;
    if (m?.archived) out.archived.push(shown);
    else if (m?.pinned) out.pinned.push(shown);
    else out.rest.push(shown);
  }
  return out;
}

/** Open chats keep their order; pinned ones move to the top. Archived and deleted open chats are not hidden here:
 *  archiving or deleting closes them first. */
export function pinFirst<T extends { sessionId: string | null }>(tabs: T[], marks: Record<string, Mark>): T[] {
  const pinned = tabs.filter((t) => t.sessionId && marks[t.sessionId]?.pinned);
  return pinned.length ? [...pinned, ...tabs.filter((t) => !pinned.includes(t))] : tabs;
}

/** "6 days left", "1 day left", "less than a day left". */
export function purgeWords(purgeMs: number, now: number): string {
  const left = purgeMs - now;
  if (left < DAY) return "less than a day left";
  const d = Math.floor(left / DAY);
  return `${d} ${d === 1 ? "day" : "days"} left`;
}

/** Recently deleted items still inside their 7 days, newest first. */
export function liveTrash(list: Trashed[], now: number): Trashed[] {
  return list.filter((t) => t.purge_ms > now).sort((a, b) => b.deleted_ms - a.deleted_ms);
}

/** Why a chat cannot be deleted or archived right now, or null when it can. */
export function blockReason(c: { sessionId: string | null; running: boolean; jobLive?: boolean }): string | null {
  if (!c.sessionId) return "Send a message first: this chat is not saved yet.";
  if (c.running || c.jobLive) return "This chat is running. Stop it first.";
  return null;
}

/** The plain confirmation for Delete, naming the chat. */
export function deleteWords(title: string): { title: string; body: string } {
  const name = title.length > 60 ? `${title.slice(0, 57)}...` : title;
  return {
    title: `Delete “${name}”?`,
    body: "It moves to Recently deleted for 7 days, then it is removed for good. You can put it back until then.",
  };
}
