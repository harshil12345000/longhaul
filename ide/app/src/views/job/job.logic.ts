// Pure logic for mission control: tree rows, critical path, "why this next", plan gate, fuel, replay markers.
// Erasable TypeScript only (tested with `node --experimental-strip-types --test job.logic.test.ts`).
import type {
  Bound, Caps, EpisodeView, Fuel, ObligationView, ObStatus, Oracle, Record as LedgerRecord, RunStatus, RunView, SteerOp, SteerTrigger,
} from "../../lib/ipc/gen";

export type Glyph = "running" | "quota" | "needs_you" | "retired" | "parked" | "failed" | "pending";

/** Plain status words for a task. */
export const OB_WORDS: Record<ObStatus, string> = {
  open: "Not started",
  active: "Working",
  discharged: "Done and checked",
  provisional: "Waiting for your OK",
  accepted: "Done and checked",
  parked: "Needs you",
  stale: "Needs a recheck",
  blocked: "Not started",
};

/** How a task is checked, in plain words. */
export function checkWords(o: Oracle): string {
  return o.kind.type === "command" ? "Automatic check" : o.kind.type === "panel_rubric" ? "AI review" : "You decide";
}

/** What the check does, in one sentence. */
export function checkDetail(o: Oracle): string {
  if (o.held_out) return "A hidden check the agents never see.";
  if (o.kind.type === "command") return `Runs ${o.kind.cmd}, which must pass.`;
  if (o.kind.type === "panel_rubric") return `AI reviewers look at ${o.kind.viewports.join(", ")} px wide screens: ${o.kind.rubric}`;
  return o.kind.prompt;
}

export interface Progress { done: number; total: number; waiting: number; needsYou: number; working: number; }

export function progress(obs: ObligationView[]): Progress {
  const p = { done: 0, total: obs.length, waiting: 0, needsYou: 0, working: 0 };
  for (const o of obs) {
    const s = o.obligation.status;
    if (isDone(s)) p.done++;
    else if (s === "provisional") p.waiting++;
    else if (s === "parked") p.needsYou++;
    else if (s === "active") p.working++;
  }
  return p;
}

/** Status glyph for an obligation. An active one whose provider is paused shows the quota hourglass. */
export function obGlyph(status: ObStatus, providerPaused = false): Glyph {
  switch (status) {
    case "active": return providerPaused ? "quota" : "running";
    case "discharged": case "accepted": return "retired";
    case "provisional": return "needs_you";
    case "parked": return "needs_you";
    case "stale": return "failed";
    default: return "pending";
  }
}

const DONE: ObStatus[] = ["discharged", "accepted"];
export const isDone = (s: ObStatus): boolean => DONE.includes(s);

export interface TreeRow {
  ov: ObligationView;
  depth: number;
  hasChildren: boolean;
  expanded: boolean;
}

/** Depth first rows of the refinement tree. Children of a collapsed row are skipped. */
export function treeRows(obs: ObligationView[], collapsed: ReadonlySet<string>): TreeRow[] {
  const byId = new Map(obs.map((o) => [o.obligation.id, o]));
  const kids = new Map<string, ObligationView[]>();
  const roots: ObligationView[] = [];
  for (const o of obs) {
    const p = o.obligation.parent;
    if (p && byId.has(p)) kids.set(p, [...(kids.get(p) ?? []), o]);
    else roots.push(o);
  }
  const out: TreeRow[] = [];
  const seen = new Set<string>();
  const walk = (o: ObligationView, depth: number) => {
    const id = o.obligation.id;
    if (seen.has(id)) return;
    seen.add(id);
    const ch = kids.get(id) ?? [];
    const expanded = !collapsed.has(id);
    out.push({ ov: o, depth, hasChildren: ch.length > 0, expanded });
    if (expanded) for (const c of ch) walk(c, depth + 1);
  };
  for (const r of roots) walk(r, 0);
  return out;
}

/**
 * The longest chain of unfinished obligations along dependency and refinement edges (a child waits for nothing
 * from its parent, but the parent is not done until its children are). Ties go to the higher weight.
 */
export function criticalPath(obs: ObligationView[]): Set<string> {
  const open = new Map(obs.filter((o) => !isDone(o.obligation.status)).map((o) => [o.obligation.id, o]));
  // edges: prerequisite -> dependent
  const next = new Map<string, string[]>();
  const add = (a: string, b: string) => { if (open.has(a) && open.has(b)) next.set(a, [...(next.get(a) ?? []), b]); };
  for (const o of open.values()) {
    for (const d of o.obligation.deps) add(d, o.obligation.id);
    if (o.obligation.parent) add(o.obligation.id, o.obligation.parent);
  }
  const memo = new Map<string, { len: number; w: number; path: string[] }>();
  const best = (id: string, stack: Set<string>): { len: number; w: number; path: string[] } => {
    const hit = memo.get(id);
    if (hit) return hit;
    const self = open.get(id)!.obligation.weight;
    let tail = { len: 0, w: 0, path: [] as string[] };
    stack.add(id);
    for (const n of next.get(id) ?? []) {
      if (stack.has(n)) continue;
      const t = best(n, stack);
      if (t.len > tail.len || (t.len === tail.len && t.w > tail.w)) tail = t;
    }
    stack.delete(id);
    const r = { len: tail.len + 1, w: tail.w + self, path: [id, ...tail.path] };
    memo.set(id, r);
    return r;
  };
  let top = { len: 0, w: 0, path: [] as string[] };
  for (const id of open.keys()) {
    const r = best(id, new Set());
    if (r.len > top.len || (r.len === top.len && r.w > top.w)) top = r;
  }
  return top.len > 1 ? new Set(top.path) : new Set();
}

export interface Edge { from: string; to: string; kind: "refines" | "depends"; }

export function edges(obs: ObligationView[]): Edge[] {
  const ids = new Set(obs.map((o) => o.obligation.id));
  const out: Edge[] = [];
  for (const o of obs) {
    const id = o.obligation.id;
    if (o.obligation.parent && ids.has(o.obligation.parent)) out.push({ from: o.obligation.parent, to: id, kind: "refines" });
    for (const d of o.obligation.deps) if (ids.has(d)) out.push({ from: d, to: id, kind: "depends" });
  }
  return out;
}

export interface Candidate {
  oid: string;
  title: string;
  ready: boolean;
  running: boolean;
  /** Plain words, most important first. */
  reasons: string[];
}

/** The ordering the kernel uses among unfinished work, explained: running first, then ready, critical path, weight. */
export function whyNext(obs: ObligationView[]): Candidate[] {
  const byId = new Map(obs.map((o) => [o.obligation.id, o]));
  const crit = criticalPath(obs);
  const out: Array<Candidate & { score: number }> = [];
  for (const o of obs) {
    const ob = o.obligation;
    if (!["open", "active", "stale", "blocked"].includes(ob.status)) continue;
    const waiting = ob.deps.filter((d) => { const x = byId.get(d); return x && !isDone(x.obligation.status) && x.obligation.status !== "provisional"; });
    const running = ob.status === "active";
    const ready = running || waiting.length === 0;
    const reasons: string[] = [];
    if (running) reasons.push("Already running");
    else if (!ready) reasons.push(`Waits for ${waiting.join(", ")}`);
    else reasons.push(ob.deps.length ? `Everything it needs is done (${ob.deps.join(", ")})` : "Needs nothing else first");
    if (crit.has(ob.id)) reasons.push("On the longest path to done");
    reasons.push(`Priority ${fmtNum(ob.weight)}`);
    if (ob.status === "stale") reasons.push("A fact it relied on changed");
    reasons.push(`${ob.budget.attempts_left} ${ob.budget.attempts_left === 1 ? "try" : "tries"} left`);
    const score = (running ? 1000 : 0) + (ready ? 100 : 0) + (crit.has(ob.id) ? 10 : 0) + ob.weight;
    out.push({ oid: ob.id, title: ob.title, ready, running, reasons, score });
  }
  return out.sort((a, b) => b.score - a.score || a.oid.localeCompare(b.oid, undefined, { numeric: true })).map(({ score: _s, ...c }) => c);
}

export type AdmissionState = "pending" | "ok" | "already_green" | "flaky";

export function admissionState(o: Oracle): AdmissionState {
  const a = o.admission;
  if (!a) return "pending";
  if (!a.red_on_base) return "already_green";
  if (!a.stable) return "flaky";
  return "ok";
}

export const ADMISSION_WORDS: Record<AdmissionState, string> = {
  pending: "Testing the check",
  ok: "Fails now, as it should",
  already_green: "Already passes: not a real check",
  flaky: "Flaky: gave two different answers",
};

/** The plan can be approved only when every oracle is admitted. */
export function planReady(obs: ObligationView[]): { ready: boolean; pending: number; refused: number } {
  let pending = 0;
  let refused = 0;
  for (const o of obs) {
    const s = admissionState(o.obligation.oracle);
    if (s === "pending") pending++;
    else if (s !== "ok") refused++;
  }
  return { ready: obs.length > 0 && pending === 0 && refused === 0, pending, refused };
}

/** The printed worst case: the kernel's bound when it has one, else the caps. */
export function worstCase(bound: Bound | null, caps: Caps | null): Bound | null {
  if (bound) return bound;
  if (!caps) return null;
  return { episodes: caps.max_episodes, tokens: caps.max_tokens, wall_minutes: caps.max_wall_minutes };
}

export interface FuelPart { key: string; label: string; used: number; max: number; text: string; }

export function fuelParts(fuel: Fuel | null, caps: Caps | null): FuelPart[] {
  if (!fuel || !caps) return [];
  const ep = Math.max(0, caps.max_episodes - fuel.episodes_left);
  const tok = Math.max(0, caps.max_tokens - fuel.tokens_left);
  const st = Math.max(0, caps.max_steer_fuel - fuel.steer_fuel);
  return [
    { key: "episodes", label: "Steps", used: ep, max: caps.max_episodes, text: `${ep} of ${caps.max_episodes}` },
    { key: "tokens", label: "Tokens", used: tok, max: caps.max_tokens, text: `${fmtTokens(tok)} of ${fmtTokens(caps.max_tokens)}` },
    { key: "steer", label: "Course corrections", used: st, max: caps.max_steer_fuel, text: `${st} of ${caps.max_steer_fuel}` },
  ];
}

export function inFlight(view: RunView): EpisodeView[] {
  return view.episodes.filter((e) => e.state !== "ended");
}

export type MarkerKind = "retire" | "squash" | "park" | "steer" | "quota" | "question";
export interface Marker { seq: number; kind: MarkerKind; }

export function markers(records: LedgerRecord[]): Marker[] {
  const out: Marker[] = [];
  for (const r of records) {
    const e = r.event;
    let k: MarkerKind | null = null;
    if (e.type === "retire_commit") k = "retire";
    else if (e.type === "retire_restore") k = "squash";
    else if (e.type === "status" && e.status === "parked") k = "park";
    else if (e.type === "steered") k = "steer";
    else if (e.type === "provider_paused" || e.type === "provider_resumed") k = "quota";
    else if (e.type === "card_created") k = "question";
    if (k) out.push({ seq: r.seq, kind: k });
  }
  return out;
}

export const MARKER_WORDS: Record<MarkerKind, string> = {
  retire: "Kept a checked change", squash: "Threw a change away", park: "Needs you", steer: "Course correction", quota: "Usage", question: "Asked you",
};

export function triggerWords(t: SteerTrigger | null, title: (oid: string) => string = (x) => x): string {
  if (!t) return "An agent suggested it";
  switch (t.type) {
    case "two_parks_in_subtree": return `Two tasks under "${title(t.parent)}" got stuck`;
    case "parent_check_failed_after_children": return `"${title(t.parent)}" failed after its parts passed`;
    case "human_reject": return `You rejected "${title(t.oid)}"`;
    case "panel_split": return `AI reviewers disagreed on "${title(t.oid)}"`;
    case "same_failure_on_siblings": return "Two tasks failed the same way";
    case "stalemate": return `A conversation went in circles`;
    case "bound_exceeds_quota": return "The budget is more than the usage left";
  }
}

/** A course correction in words. `title` turns a task id into its title (ids are advanced detail). */
export function opWords(op: SteerOp, title: (oid: string) => string = (x) => x): string {
  switch (op.type) {
    case "split": return `Split "${title(op.oid)}" into ${op.children.length} smaller tasks`;
    case "park": return `Ask you: ${op.question}`;
    case "reweight": return `Do "${title(op.oid)}" ${op.weight > 1 ? "earlier" : "later"}`;
    case "note": return `Note for "${title(op.oid)}": ${op.text}`;
    case "add": return `Add the task "${op.draft.title}"`;
    case "drop": return `Drop "${title(op.oid)}": ${op.reason}`;
  }
}

/** Steering fuel an applied proposal spends: one per added or split off obligation. */
export function fuelSpent(ops: SteerOp[], applied: boolean): number {
  if (!applied) return 0;
  return ops.reduce((n, op) => n + (op.type === "add" ? 1 : op.type === "split" ? op.children.length : 0), 0);
}

export const RUN_LIVE: RunStatus[] = ["running", "paused"];
export const RUN_PLANNING: RunStatus[] = ["draft", "plan_review", "ready"];

export function fmtTokens(n: number): string {
  if (n >= 1e6) return `${trim(n / 1e6)}M`;
  if (n >= 1e3) return `${trim(n / 1e3)}k`;
  return String(Math.round(n));
}
function trim(x: number): string {
  return x >= 100 ? String(Math.round(x)) : x >= 10 ? x.toFixed(1).replace(/\.0$/, "") : x.toFixed(2).replace(/\.?0+$/, "");
}
export function fmtNum(x: number): string {
  return Number.isInteger(x) ? String(x) : x.toFixed(2).replace(/0+$/, "");
}
/** "4 min 12 s", "38 s", "2 h 5 min". */
export function fmtDuration(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s} s`;
  const m = Math.floor(s / 60);
  if (m < 60) return s % 60 ? `${m} min ${s % 60} s` : `${m} min`;
  return `${Math.floor(m / 60)} h ${m % 60} min`;
}
export function fmtClock(ms: number): string {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(d.getSeconds()).padStart(2, "0")}`;
}
export function shortHash(h: string): string {
  return h.slice(0, 7);
}
/** Natural order for ids like O2, O10. */
export function byId(a: string, b: string): number {
  return a.localeCompare(b, undefined, { numeric: true });
}

export type TimelineKind = "kept" | "thrown" | "waited" | "course" | "you" | "work" | "blocked";
export interface TimelineRow { seq: number; ts: number; kind: TimelineKind; text: string; /** Plain reason, for a Why? on course corrections. */ why?: string; }

const PROVIDER: Record<string, string> = { claude: "Claude", codex: "Codex", mock: "Mock" };

/** The night timeline: ledger records as plain sentences, oldest first. Noise (progress, budget, quota samples) is left out. */
export function timelineRows(records: LedgerRecord[], obs: ObligationView[]): TimelineRow[] {
  const title = (oid: string) => obs.find((o) => o.obligation.id === oid)?.obligation.title ?? oid;
  const out: TimelineRow[] = [];
  for (const r of records) {
    const e = r.event;
    let row: [TimelineKind, string] | null = null;
    switch (e.type) {
      case "plan_approved": row = ["you", "You approved the plan"]; break;
      case "run_started": row = ["work", "Started work"]; break;
      case "run_paused": row = ["waited", `Paused: ${e.reason}`]; break;
      case "run_resumed": row = ["work", "Resumed"]; break;
      case "run_stopped": row = ["work", `Stopped: ${e.reason}`]; break;
      case "run_finished": row = ["work", `Finished: ${e.summary}`]; break;
      case "episode_planned": row = ["work", `${e.role.charAt(0).toUpperCase()}${e.role.slice(1)} started on: ${title(e.oid)}`]; break;
      case "retire_commit": row = ["kept", `Kept: ${title(e.oid)} passes its check`]; break;
      case "retire_restore": row = ["thrown", `Thrown away: ${e.reason}`]; break;
      case "oracle_run": if (e.exit_code !== 0 && e.phase !== "admission") row = ["thrown", `Check failed on ${title(e.oid)}: ${e.output}`]; break;
      case "provider_paused": row = ["waited", `Waiting for ${PROVIDER[e.provider] ?? e.provider} usage to reset${e.until ? ` (until ${hhmm(e.until)})` : ""}`]; break;
      case "provider_resumed": row = ["waited", `${PROVIDER[e.provider] ?? e.provider} usage is back, work goes on`]; break;
      case "steered": row = ["course", `Course correction${e.verdict.type === "applied" ? "" : " (not applied)"}: ${e.proposal.ops.map((op) => opWords(op, title)).join("; ")}`]; break;
      case "status": if (e.status === "parked") row = ["you", `Needs you: ${title(e.oid)}`]; else if (e.status === "provisional") row = ["you", `Waiting for your OK: ${title(e.oid)}`]; break;
      case "card_created": row = ["you", `Asked you: ${e.card.title}`]; break;
      case "violation": row = ["blocked", `Blocked an unsafe action: ${e.detail}`]; break;
      default: break;
    }
    if (!row) continue;
    const item: TimelineRow = { seq: r.seq, ts: r.ts, kind: row[0], text: row[1] };
    if (e.type === "steered") {
      const said = e.verdict.type === "rejected" ? `Longhaul said no: ${e.verdict.reason}` : e.proposal.rationale ? `The agents said: ${e.proposal.rationale}` : "";
      item.why = said ? `${triggerWords(e.trigger, title)}. ${said}` : `${triggerWords(e.trigger, title)}.`;
    }
    out.push(item);
  }
  return out;
}

export function timelineCounts(rows: TimelineRow[]): { kept: number; thrown: number } {
  let kept = 0;
  let thrown = 0;
  for (const r of rows) {
    if (r.kind === "kept") kept++;
    else if (r.kind === "thrown") thrown++;
  }
  return { kept, thrown };
}

/** "07:00" for a ms or s timestamp. */
export function hhmm(t: number): string {
  const d = new Date(t < 1e12 ? t * 1000 : t);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** Minutes from now until the next time the clock shows `hh:mm` (today or tomorrow). */
export function minutesUntil(clock: string, now: Date): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(clock.trim());
  if (!m) return null;
  const t = new Date(now);
  t.setHours(Number(m[1]), Number(m[2]), 0, 0);
  if (t.getTime() <= now.getTime()) t.setDate(t.getDate() + 1);
  return Math.round((t.getTime() - now.getTime()) / 60000);
}
