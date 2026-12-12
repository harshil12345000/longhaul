// Pure helpers for the review queue: ranking, which keys mean which verdict for which card, staging and moving
// through the queue, the batch to send, and the "since you left" summary from ledger records.
// Erasable TypeScript only, tested by review.logic.test.ts with node --experimental-strip-types.
import type { ReviewCard } from "../../lib/ipc/gen/ReviewCard.ts";
import type { CardVerdict } from "../../lib/ipc/gen/CardVerdict.ts";
import type { Record as LedgerRecord } from "../../lib/ipc/gen/Record.ts";

export type Phase = "open" | "staged" | "sending";
export interface Entry {
  card: ReviewCard;
  verdict: CardVerdict | null;
  phase: Phase;
}

/** Most informative first (priority is expected information per second of the owner's time), then oldest. */
export function rank(cards: ReviewCard[]): ReviewCard[] {
  return [...cards].sort((a, b) => b.priority - a.priority || a.created - b.created);
}

/** Provisional changes take accept, reject or neither. Every other card is answered by picking an option. */
export function isPick(card: ReviewCard): boolean {
  return card.kind.type !== "provisional";
}

/** Inbox card types in plain words. */
export const KIND_LABEL: Record<ReviewCard["kind"]["type"], string> = {
  provisional: "Approve or reject",
  taste_line: "Pick a style",
  copy_pick: "Pick a style",
  question: "Answer a question",
};

export type KeyAction =
  | { type: "accept" }
  | { type: "reason"; verdict: "reject" | "neither" }
  | { type: "pick"; option: string }
  | { type: "move"; by: 1 | -1 }
  | { type: "undo" }
  | { type: "send" }
  | null;

/** What a key press means on this card. Keys without modifiers only, except Ctrl+Enter to send. */
export function keyAction(card: ReviewCard | null, key: string, ctrl: boolean): KeyAction {
  if (ctrl && key === "Enter") return { type: "send" };
  if (ctrl) return null;
  const k = key.length === 1 ? key.toLowerCase() : key;
  if (k === "j" || k === "ArrowDown") return { type: "move", by: 1 };
  if (k === "k" || k === "ArrowUp") return { type: "move", by: -1 };
  if (!card) return null;
  if (k === "Backspace" || k === "u") return { type: "undo" };
  if (k === "n") return { type: "reason", verdict: "neither" };
  if (!isPick(card)) {
    if (k === "a") return { type: "accept" };
    if (k === "r") return { type: "reason", verdict: "reject" };
    return null;
  }
  if (/^[1-9]$/.test(k)) {
    const opt = card.options[Number(k) - 1];
    return opt ? { type: "pick", option: opt.id } : null;
  }
  return null;
}

export function entries(cards: ReviewCard[]): Entry[] {
  return rank(cards).map((card) => ({ card, verdict: null, phase: "open" }));
}

/** Keeps staged verdicts and pending sends for cards that are still in the queue; new cards join as open. */
export function merge(prev: Entry[], cards: ReviewCard[]): Entry[] {
  const old = new Map(prev.map((e) => [e.card.id, e]));
  return rank(cards).map((card) => {
    const o = old.get(card.id);
    return o ? { ...o, card } : { card, verdict: null, phase: "open" as Phase };
  });
}

export function stage(list: Entry[], id: string, verdict: CardVerdict | null): Entry[] {
  return list.map((e) => (e.card.id === id && e.phase !== "sending" ? { ...e, verdict, phase: verdict ? "staged" : "open" } : e));
}

/** The next card still waiting for a verdict after index `from`, wrapping; -1 when every card has one. */
export function nextOpen(list: Entry[], from: number): number {
  for (let i = 1; i <= list.length; i++) {
    const j = (from + i) % list.length;
    if (list[j].phase === "open") return j;
  }
  return -1;
}

export function move(list: Entry[], at: number, by: 1 | -1): number {
  if (list.length === 0) return -1;
  return Math.min(list.length - 1, Math.max(0, at + by));
}

export function batch(list: Entry[]): { id: string; verdict: CardVerdict }[] {
  return list.filter((e) => e.phase === "staged" && e.verdict).map((e) => ({ id: e.card.id, verdict: e.verdict as CardVerdict }));
}

export function markSending(list: Entry[], ids: string[]): Entry[] {
  return list.map((e) => (ids.includes(e.card.id) ? { ...e, phase: "sending" } : e));
}

/** The kernel acknowledged: the card leaves the queue. A failed send goes back to staged. */
export function settle(list: Entry[], id: string, ok: boolean): Entry[] {
  return ok ? list.filter((e) => e.card.id !== id) : list.map((e) => (e.card.id === id ? { ...e, phase: "staged" } : e));
}

export function verdictWords(v: CardVerdict | null, card: ReviewCard): string {
  if (!v) return "";
  switch (v.type) {
    case "accept": return "Looks good";
    case "reject": return "Not quite";
    case "neither": return "None of these";
    case "pick": {
      const i = card.options.findIndex((o) => o.id === v.option);
      return i >= 0 ? `Picked ${card.options[i].label}` : "Picked";
    }
  }
}

export interface Since {
  away_s: number;
  retired: number;
  parked: number;
  questions: number;
  /** Share of the main provider window used while away, 0..1, or null when unknown. */
  quota_used: number | null;
  provider: string | null;
}

/** Counts what happened in the ledger after `since` (ms): kept steps, parked obligations, new cards, quota used. */
export function sinceFromRecords(records: LedgerRecord[], since: number, now: number): Since {
  let retired = 0, parked = 0, questions = 0;
  let first: { u: number; p: string; w: string } | null = null;
  let last: { u: number; p: string; w: string } | null = null;
  for (const r of records) {
    if (r.ts <= since) continue;
    const e = r.event;
    if (e.type === "retire_commit") retired++;
    else if (e.type === "status" && e.status === "parked") parked++;
    else if (e.type === "card_created") questions++;
    else if (e.type === "quota" && e.sample.window === "five_hour") {
      if (e.sample.utilization === null) continue;
      const s = { u: e.sample.utilization, p: String(e.sample.provider), w: String(e.sample.window) };
      if (!first) first = s;
      if (s.p === first.p) last = s;
    }
  }
  const used = first && last ? Math.max(0, last.u - first.u) : null;
  return { away_s: Math.max(0, Math.round((now - since) / 1000)), retired, parked, questions, quota_used: used, provider: first?.p ?? null };
}

export function awayWords(s: number): string {
  if (s < 90) return "a minute ago";
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return d === 1 ? "yesterday" : `${d} days ago`;
}

export function plural(n: number, one: string, many = one + "s"): string {
  return `${n} ${n === 1 ? one : many}`;
}

// ---------------------------------------------------------------- morning digest

export interface Landed {
  id: string;
  title: string;
  files: string[];
  added: number;
  removed: number;
  /** Checks that passed before it landed. */
  checks: number;
  /** True when it waited for your OK; false when it landed on its own after its checks passed. */
  asked: boolean;
  /** Unified diff, when the backend sent one. */
  diff: string | null;
}

export interface Digest {
  landed: Landed[];
  files: number;
  added: number;
  removed: number;
  checksPassed: number;
  checksRun: number;
  usage: { share: number; source: "observed" | "estimated"; provider: string } | null;
  needsYou: number;
}

/** "7 decisions, about 6 minutes": 50 seconds per decision, rounded up to whole minutes. */
export function reviewTime(decisions: number): string {
  if (decisions <= 0) return "nothing to decide";
  const min = Math.max(1, Math.ceil((decisions * 50) / 60));
  return `${plural(decisions, "decision")}, about ${plural(min, "minute")}`;
}

/** The digest from ledger records after `since` (ms): what landed, what it touched, checks, usage. */
export function digestFromRecords(records: LedgerRecord[], since: number, needsYou: number): Digest {
  const landed: Landed[] = [];
  const passByOid = new Map<string, number>();
  let checksPassed = 0, checksRun = 0;
  let first: number | null = null, last: number | null = null, provider = "", source: "observed" | "estimated" = "observed";
  const titles = new Map<string, string>();
  for (const r of records) {
    const e = r.event;
    if (e.type === "plan_admitted") for (const o of e.obligations) titles.set(o.id, o.title);
    if (r.ts <= since) continue;
    if (e.type === "oracle_run") {
      checksRun++;
      if (e.exit_code === 0) { checksPassed++; passByOid.set(e.oid, (passByOid.get(e.oid) ?? 0) + 1); }
    } else if (e.type === "retire_commit") {
      landed.push({ id: `${e.oid}:${e.commit}`, title: titles.get(e.oid) ?? e.oid, files: e.files, added: 0, removed: 0, checks: passByOid.get(e.oid) ?? 0, asked: false, diff: null });
    } else if (e.type === "quota" && e.sample.window === "five_hour" && e.sample.utilization !== null) {
      if (first === null) { first = e.sample.utilization; provider = String(e.sample.provider); source = e.sample.source; }
      if (String(e.sample.provider) === provider) last = e.sample.utilization;
    }
  }
  const files = new Set(landed.flatMap((l) => l.files)).size;
  return {
    landed, files, added: 0, removed: 0, checksPassed, checksRun,
    usage: first !== null && last !== null ? { share: Math.max(0, last - first), source, provider } : null,
    needsYou,
  };
}

// ---------------------------------------------------------------- trust ledger

export interface TrustRow { role: string; claims: number; passed: number; rate: number | null }

/** Per agent role: finished pieces of work (claims) and how many of them passed their checks and landed. */
export function trustLedger(records: LedgerRecord[]): TrustRow[] {
  const roleOf = new Map<string, string>();
  const rows = new Map<string, TrustRow>();
  const row = (role: string) => {
    let r = rows.get(role);
    if (!r) { r = { role, claims: 0, passed: 0, rate: null }; rows.set(role, r); }
    return r;
  };
  for (const r of records) {
    const e = r.event;
    if (e.type === "episode_planned") roleOf.set(e.eid, e.role);
    else if (e.type === "episode_ended" && e.exit.type === "clean") row(roleOf.get(e.eid) ?? "agent").claims++;
    else if (e.type === "retire_commit") row(roleOf.get(e.eid) ?? "agent").passed++;
  }
  return [...rows.values()]
    .map((r) => ({ ...r, rate: r.claims ? Math.min(1, r.passed / r.claims) : null }))
    .sort((a, b) => b.claims - a.claims);
}

// ---------------------------------------------------------------- the two state names

export type Group = "needs" | "ok";
export const GROUP_LABEL: Record<Group, string> = { needs: "Needs you", ok: "Waiting for your OK" };

/** Blocked work (questions, style picks) needs you; landed, reversible work waits for your OK. */
export function groupOf(card: ReviewCard): Group {
  return card.kind.type === "provisional" ? "ok" : "needs";
}

/** "Needs you" first, then "Waiting for your OK"; each keeps its ranking. */
export function grouped(list: Entry[]): Entry[] {
  return [...list.filter((e) => groupOf(e.card) === "needs"), ...list.filter((e) => groupOf(e.card) === "ok")];
}
