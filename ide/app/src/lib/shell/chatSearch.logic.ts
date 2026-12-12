// Search across past chats: pure helpers for the command palette's Chats group and the sidebar search field.
// Erasable TypeScript only (tested by chatSearch.logic.test.ts with node --test).

/** Searches start at this many characters (one letter matches nearly every chat). */
export const MIN_QUERY = 2;

/** The query as the backend matches it: trimmed, whitespace collapsed. */
export function normalizeQuery(q: string): string {
  return q.trim().split(/\s+/).filter(Boolean).join(" ");
}

export function shouldSearch(q: string): boolean {
  return normalizeQuery(q).length >= MIN_QUERY;
}

function mergeRanges(r: Array<[number, number]>): Array<[number, number]> {
  const sorted = r.slice().sort((a, b) => a[0] - b[0]);
  const out: Array<[number, number]> = [];
  for (const [s, e] of sorted) {
    const last = out[out.length - 1];
    if (last && s <= last[1]) last[1] = Math.max(last[1], e);
    else out.push([s, e]);
  }
  return out;
}

function allIndexes(hay: string, needle: string): number[] {
  const out: number[] = [];
  if (!needle) return out;
  for (let at = hay.indexOf(needle); at >= 0; at = hay.indexOf(needle, at + needle.length)) out.push(at);
  return out;
}

/**
 * Where to highlight `query` in `text`, as [start, end) ranges. The whole query where it occurs; otherwise each
 * word of two or more characters. Case insensitive.
 */
export function hitRanges(text: string, query: string): Array<[number, number]> {
  const q = normalizeQuery(query).toLowerCase();
  if (!q || !text) return [];
  const t = text.toLowerCase();
  // toLowerCase keeps the length for the scripts the app shows; when it does not, highlight nothing rather than the wrong letters.
  if (t.length !== text.length) return [];
  const whole = allIndexes(t, q).map((i): [number, number] => [i, i + q.length]);
  if (whole.length) return mergeRanges(whole);
  const words = q.split(" ").filter((w) => w.length >= MIN_QUERY);
  return mergeRanges(words.flatMap((w) => allIndexes(t, w).map((i): [number, number] => [i, i + w.length])));
}

/** The folder name of a project path ("C:/dev/tideline-mobile" -> "tideline-mobile"). */
export function projectLabel(path: string): string {
  const parts = path.replace(/\\/g, "/").replace(/\/+$/, "").split("/");
  return parts[parts.length - 1] || path;
}

const MIN = 60e3;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** When a chat last had a message, in short plain words. */
export function whenLabel(ms: number, now: number): string {
  const d = Math.max(0, now - ms);
  if (d < MIN) return "just now";
  if (d < HOUR) return `${Math.floor(d / MIN)} min ago`;
  if (d < DAY) return `${Math.floor(d / HOUR)} h ago`;
  if (d < 2 * DAY) return "yesterday";
  if (d < 7 * DAY) return `${Math.floor(d / DAY)} days ago`;
  const date = new Date(ms);
  const sameYear = date.getFullYear() === new Date(now).getFullYear();
  return `${date.getDate()} ${MONTHS[date.getMonth()]}${sameYear ? "" : ` ${date.getFullYear()}`}`;
}

/** Drops answers to an older query: only the newest request may set the results. */
export class Latest {
  private n = 0;
  next(): number {
    return ++this.n;
  }
  isCurrent(ticket: number): boolean {
    return ticket === this.n;
  }
}
