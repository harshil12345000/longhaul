// Command palette ranking. Pure and erasable TypeScript (tested by palette.logic.test.ts).

export interface Candidate {
  id: string;
  title: string;
  section: string;
  keywords?: string[];
}

export interface FuzzyMatch {
  score: number;
  /** Matched character ranges in the text, [start, end) pairs, merged when adjacent. */
  ranges: Array<[number, number]>;
}

const isWordStart = (s: string, i: number) => i === 0 || /[\s\-_/.:]/.test(s[i - 1]) || (/[a-z]/.test(s[i - 1]) && /[A-Z]/.test(s[i]));

function merge(idx: number[]): Array<[number, number]> {
  const out: Array<[number, number]> = [];
  for (const i of idx) {
    const last = out[out.length - 1];
    if (last && last[1] === i) last[1] = i + 1;
    else out.push([i, i + 1]);
  }
  return out;
}

function scoreOf(text: string, idx: number[], contiguous: boolean): number {
  let s = 0;
  idx.forEach((i, k) => {
    s += 1;
    if (isWordStart(text, i)) s += 3;
    const consecutive = k > 0 && idx[k - 1] === i - 1;
    if (consecutive) s += 2;
    else if (k > 0 && !isWordStart(text, i)) s -= 1.5;
    if (k > 0) s -= Math.min(2, (i - idx[k - 1] - 1) * 0.1);
  });
  if (idx[0] === 0) s += 2;
  if (contiguous) s += 5;
  return s - text.length * 0.02;
}

/** Case-insensitive subsequence match. A contiguous match is preferred when one exists. */
export function fuzzy(query: string, text: string): FuzzyMatch | null {
  const q = query.trim().toLowerCase();
  if (!q) return { score: 0, ranges: [] };
  const t = text.toLowerCase();
  let best: FuzzyMatch | null = null;
  // Contiguous candidates, preferring word starts.
  for (let at = t.indexOf(q); at >= 0; at = t.indexOf(q, at + 1)) {
    const idx = Array.from({ length: q.length }, (_, k) => at + k);
    const sc = scoreOf(text, idx, true);
    if (!best || sc > best.score) best = { score: sc, ranges: merge(idx) };
  }
  if (best) return best;
  const idx: number[] = [];
  let from = 0;
  for (const ch of q) {
    if (ch === " ") continue;
    const i = t.indexOf(ch, from);
    if (i < 0) return null;
    idx.push(i);
    from = i + 1;
  }
  return { score: scoreOf(text, idx, false), ranges: merge(idx) };
}

export interface Ranked<T> {
  item: T;
  ranges: Array<[number, number]>;
  score: number;
}
export interface Group<T> {
  section: string;
  items: Array<Ranked<T>>;
}

/**
 * Groups candidates for display. Empty query: "Recent" first (in recent order, at most 5), then every section
 * in first-seen order. With a query: only matches, best first, sections ordered by their best match.
 */
export function rank<T extends Candidate>(items: T[], query: string, recent: string[]): Array<Group<T>> {
  const q = query.trim();
  if (!q) {
    const byId = new Map(items.map((i) => [i.id, i]));
    const rec = recent.map((id) => byId.get(id)).filter((i): i is T => !!i).slice(0, 5);
    const recIds = new Set(rec.map((i) => i.id));
    const groups: Array<Group<T>> = [];
    if (rec.length) groups.push({ section: "Recent", items: rec.map((item) => ({ item, ranges: [], score: 0 })) });
    const order: string[] = [];
    const map = new Map<string, Array<Ranked<T>>>();
    for (const item of items) {
      if (recIds.has(item.id)) continue;
      if (!map.has(item.section)) {
        map.set(item.section, []);
        order.push(item.section);
      }
      map.get(item.section)!.push({ item, ranges: [], score: 0 });
    }
    for (const s of order) groups.push({ section: s, items: map.get(s)! });
    return groups;
  }
  const hits: Array<Ranked<T>> = [];
  const lowerQ = q.toLowerCase();
  for (const item of items) {
    // A keyword or section match beats a scattered title match; a good title match keeps its highlight.
    const m = fuzzy(q, item.title);
    const kw = [...(item.keywords ?? []), item.section].map((k) => k.toLowerCase());
    const kwScore = kw.some((k) => k.startsWith(lowerQ)) ? 8 : kw.some((k) => k.includes(lowerQ)) ? 4 : 0;
    if (m && m.score >= kwScore) {
      hits.push({ item, ranges: m.ranges, score: m.score + (recent.includes(item.id) ? 1 : 0) });
      continue;
    }
    if (kwScore > 0) hits.push({ item, ranges: [], score: kwScore });
  }
  hits.sort((a, b) => b.score - a.score);
  const groups: Array<Group<T>> = [];
  const map = new Map<string, Group<T>>();
  for (const h of hits) {
    let g = map.get(h.item.section);
    if (!g) {
      g = { section: h.item.section, items: [] };
      map.set(h.item.section, g);
      groups.push(g);
    }
    g.items.push(h);
  }
  return groups;
}

/** Splits text into plain and matched parts for rendering highlights. */
export function segments(text: string, ranges: Array<[number, number]>): Array<{ text: string; hit: boolean }> {
  const out: Array<{ text: string; hit: boolean }> = [];
  let at = 0;
  for (const [s, e] of ranges) {
    if (s > at) out.push({ text: text.slice(at, s), hit: false });
    out.push({ text: text.slice(s, e), hit: true });
    at = e;
  }
  if (at < text.length) out.push({ text: text.slice(at), hit: false });
  return out;
}
