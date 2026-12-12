// Long-horizon in the chat: the send path decision table, the plan card stage,
// the job cards of the transcript (plan, kept, thrown away, needs you, course correction, morning) and how they
// interleave with the chat's own rows. Pure and erasable TypeScript only:
// `node --experimental-strip-types --test lh.logic.test.ts`. Numbers shown to the person come from the jobs store
// (lib/state/jobs.svelte.ts); this file only orders and words things.
import type { Item, TurnItem } from "./chat.logic.ts";
import type { Record as LedgerRecord } from "../../lib/ipc/gen/Record.ts";
import type { ReviewCard } from "../../lib/ipc/gen/ReviewCard.ts";
import type { RunDigest } from "../../lib/ipc/gen/RunDigest.ts";
import type { RunStatus } from "../../lib/ipc/gen/RunStatus.ts";
import type { RunView } from "../../lib/ipc/gen/RunView.ts";

// ------------------------------------------------------------------------------------------------ the send path

export interface SendInput {
  /** The chat's Long-horizon chip. */
  longHorizon: boolean;
  /** A job linked to this chat is spending (running or paused): it is the only writer. */
  jobLive: boolean;
  /** Ctrl+Enter (or the Steer button). */
  ctrl: boolean;
  /** A chat turn is in flight. */
  running: boolean;
  /** The mode chosen in Ask first / Plan / Auto. */
  permission: string;
}

export type SendRoute =
  /** A normal chat message. `interrupt`: the old chat Steer (stop the turn, deliver this now). */
  | { kind: "chat"; permission: string; queue: boolean; interrupt: boolean }
  /** A read only side question to the chat's own Claude while the job works. */
  | { kind: "side"; permission: "plan"; queue: boolean }
  /** `Command::Steer` to the job: shown as a course correction card, never sent to the chat's Claude. */
  | { kind: "steer" };

/** The mode the chat's own Claude runs in: the chosen mode, or Plan (read only) while a job is the writer.
 *  Long-horizon does not force a mode: turning it on picks Auto once (see `toggleLongHorizon`), and the person
 *  may still pick Plan or Ask first afterwards. */
export function effectivePermission(o: Pick<SendInput, "longHorizon" | "jobLive" | "permission">): string {
  return o.jobLive ? "plan" : o.permission;
}

/** The link between the chip and the mode runs ONE way: Long-horizon on means Auto (the mode control switches to
 *  Auto), but picking Auto by hand never turns Long-horizon on, and turning Long-horizon off keeps the mode. */
export function toggleLongHorizon(on: boolean, permission: string): { longHorizon: boolean; permission: string } {
  return { longHorizon: on, permission: on ? "auto" : permission };
}

/** Picking a mode by hand changes only the mode: Long-horizon stays as it is. */
export function pickMode(longHorizon: boolean, value: string): { longHorizon: boolean; permission: string } {
  return { longHorizon, permission: value };
}

/** Where a message goes. Nothing here ever starts a job: only Approve on the plan card does. */
export function sendRoute(o: SendInput): SendRoute {
  if (o.jobLive && o.ctrl) return { kind: "steer" };
  if (o.jobLive) return { kind: "side", permission: "plan", queue: o.running };
  const permission = effectivePermission(o);
  if (o.ctrl && o.running) return { kind: "chat", permission, queue: false, interrupt: true };
  return { kind: "chat", permission, queue: o.running, interrupt: false };
}

/** What makes a job different from a model's own task list, said once and used by the chip and the empty state. */
export const LH_LINE = "Long-horizon: Longhaul only keeps work that passed a check it could not edit.";

/** The hint under the composer, in plain words: with Long-horizon on it always says which mode Claude works in
 *  and how to switch. */
export function composerHint(o: { longHorizon: boolean; jobLive: boolean; empty: boolean; permission?: string }): string | null {
  if (o.jobLive) return "The job is the only writer until it finishes. Enter asks a side question (read only), Ctrl+Enter steers the job.";
  if (!o.longHorizon) return null;
  const mode = o.permission ?? "auto";
  if (mode === "auto") return "Long-horizon is on: working on Auto. Pick Ask first to approve each step.";
  if (mode === "plan") return "Long-horizon is on: Claude plans first. Approve the plan to start a checked job.";
  return "Long-horizon is on: you approve each step. Pick Auto to let it work on its own.";
}

// ------------------------------------------------------------------------------------------------ the plan card

/** The plan Claude proposed in a turn: only a real plan (ExitPlanMode), never an ordinary answer. */
export function planOfTurnStrict(items: Item[], turnKey: string): string {
  const end = items.findIndex((i) => i.key === turnKey);
  if (end < 0) return "";
  for (let k = end - 1; k >= 0 && items[k].kind !== "user"; k--) {
    const it = items[k];
    if (it.kind !== "assistant") continue;
    for (let p = it.parts.length - 1; p >= 0; p--) {
      const part = it.parts[p];
      if (part.kind === "tool" && part.tool.name === "ExitPlanMode") {
        const v = (part.tool.input as { plan?: unknown } | null)?.plan;
        if (typeof v === "string" && v.trim()) return v.trim();
      }
    }
  }
  return "";
}

/** The newest finished Plan turn that produced a plan, or null. */
export function lastPlanTurn(items: Item[]): TurnItem | null {
  for (let k = items.length - 1; k >= 0; k--) {
    const it = items[k];
    if (it.kind !== "turn") continue;
    if (it.mode === "plan" && it.ok && !it.interrupted && planOfTurnStrict(items, it.key)) return it;
  }
  return null;
}

/** The plan as short steps for the card: numbered or bulleted lines, else the first lines. */
export function planSteps(plan: string, max = 8): string[] {
  const lines = plan.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const listed = lines.filter((l) => /^(\d+[.)]|[-*•])\s+/.test(l)).map((l) => l.replace(/^(\d+[.)]|[-*•])\s+/, ""));
  return (listed.length ? listed : lines).slice(0, max);
}

// ------------------------------------------------------------------------------------------------ testing the checks

/** One check on the plan card. "not_run" until the person presses "Test the checks" (a check is a command: nothing
 *  runs before the person asks). Then each turns green ("fails_now"), amber ("already_passes", "flaky") or red
 *  ("could_not_run"). */
export type CheckState = "not_run" | "testing" | "fails_now" | "already_passes" | "flaky" | "could_not_run";

export const CHECK_WORDS: Record<CheckState, string> = {
  not_run: "Not run yet",
  testing: "Running on your current code",
  fails_now: "Fails now, as it should",
  already_passes: "Already passes: not a real check",
  flaky: "Gave two different answers",
  could_not_run: "Could not run",
};

export function checkState(o: {
  admission: { red_on_base: boolean; stable: boolean } | null;
  /** The test run's exit code for this check, when the ledger has it (null: it did not run). */
  exit?: number | null | undefined;
  testing: boolean;
}): CheckState {
  if (o.exit === null) return "could_not_run";
  if (o.admission) return !o.admission.red_on_base ? "already_passes" : !o.admission.stable ? "flaky" : "fails_now";
  return o.testing ? "testing" : "not_run";
}

/** A check that blocks "Approve and start" until it is fixed, skipped or waived ("Run anyway"). */
export const isBlocking = (s: CheckState): boolean => s === "already_passes" || s === "flaky" || s === "could_not_run";

/** "Approve and start" only when every check (of a task not skipped) fails today, or the person waived it. */
export function canApprove(rows: Array<{ state: CheckState; waived: boolean; skipped: boolean }>): boolean {
  const live = rows.filter((r) => !r.skipped);
  return live.length > 0 && live.every((r) => r.state === "fails_now" || (r.waived && isBlocking(r.state)));
}

// ------------------------------------------------------------------------------------------------ sizing rule

export interface SizingInput {
  /** Steps in the plan. */
  tasks: number;
  /** Distinct files the plan names. */
  files: number;
  /** The planner's estimate of agent work in minutes, when it gave one. */
  estimateMin: number | null;
  /** The person said they will be away ("I'll be away"). */
  away: boolean;
  /** The project has a test command (package.json test script, cargo, pytest). */
  hasTests: boolean;
}

export interface Sizing { primary: "job" | "just"; why: string; reasons: number }

/** "Run as a checked job" leads only when at least two hold; else "Just do it" leads. On small crisp tasks a plain
 *  prompt beat the kernel in a real pilot (94% vs 66% of hidden tests, at 4.4 times the cost). */
export function sizing(o: SizingInput): Sizing {
  let n = 0;
  if (o.tasks >= 4 || o.files >= 6) n++;
  if (o.estimateMin !== null && o.estimateMin > 30) n++;
  if (o.away) n++;
  if (o.hasTests) n++;
  return n >= 2
    ? { primary: "job", why: "Big change: a checked job keeps it honest.", reasons: n }
    : { primary: "just", why: "Small change: just doing it is faster.", reasons: n };
}

/** Distinct file paths a plan names (cheap text match). */
export function planFiles(plan: string): number {
  const hits = plan.match(/(?:[\w.-]+\/)+[\w.-]+\.[a-z0-9]{1,6}\b|\b[\w-]+\.(?:ts|tsx|js|jsx|svelte|rs|py|go|css|sql|md|json|toml)\b/gi) ?? [];
  return new Set(hits.map((h) => h.toLowerCase())).size;
}

/** The planner's time estimate in minutes, if the plan says one ("about 45 minutes", "2 hours"). */
export function planEstimate(plan: string): number | null {
  const m = /(\d+(?:\.\d+)?)\s*(hours?|hrs?|h|minutes?|mins?)\b/i.exec(plan);
  if (!m) return null;
  const v = Number(m[1]);
  return /^h/i.test(m[2]) ? v * 60 : v;
}

/** "Just do it": the instruction the chat's own Claude gets, in the mode the person chose (never Plan). */
export function justDoIt(plan: string, permission: string): { text: string; permission: string } {
  return { text: `Go ahead with this plan now:\n\n${plan}`, permission: permission === "plan" ? "default" : permission };
}

export type PlanStage =
  /** Nothing to show. */
  | "none"
  /** A plan from the chat, no job yet: "Write the checks" creates a draft job (nothing runs, nothing is written). */
  | "proposal"
  /** The planner is turning the plan into tasks with checks. */
  | "drafting"
  /** Tasks and checks are ready to look over: Approve starts the job. */
  | "review"
  /** Approved: the card folds into one line. */
  | "approved";

export function planStage(o: { longHorizon: boolean; hasPlan: boolean; runStatus: RunStatus | null }): PlanStage {
  if (o.runStatus === "draft") return "drafting";
  if (o.runStatus === "plan_review") return "review";
  if (o.runStatus) return "approved";
  return o.longHorizon && o.hasPlan ? "proposal" : "none";
}

/** About 2k tokens: the kernel cuts the context at 8,000 characters too. */
export const CONTEXT_MAX_CHARS = 8000;

const clip = (s: string, n: number) => (s.length <= n ? s : s.slice(0, Math.max(0, n - 1)).trimEnd() + "…");

/** What the chat already settled, for `create_run`'s `context`: the plan first, then the conversation, newest
 *  lines kept when it is long. Never more than `max` characters. */
export function jobContext(items: Item[], turnKey: string, max = CONTEXT_MAX_CHARS): string {
  const plan = planOfTurnStrict(items, turnKey);
  const head = `The plan from the chat:\n${clip(plan, Math.floor(max * 0.6))}\n\nWhat the chat settled (newest last):\n`;
  const end = items.findIndex((i) => i.key === turnKey);
  const lines: string[] = [];
  for (const it of items.slice(0, end < 0 ? items.length : end)) {
    if (it.kind === "user") lines.push(`You: ${clip(it.text.replace(/\s+/g, " ").trim(), 600)}`);
    else if (it.kind === "assistant") {
      const text = it.parts.filter((p) => p.kind === "text").map((p) => (p as { text: string }).text).join(" ").replace(/\s+/g, " ").trim();
      if (text) lines.push(`Claude: ${clip(text, 600)}`);
    }
  }
  let budget = max - head.length;
  const kept: string[] = [];
  for (let k = lines.length - 1; k >= 0 && budget > 0; k--) {
    const l = lines[k];
    if (l.length + 1 > budget) {
      if (budget > 40) kept.unshift(clip(l, budget - 1));
      break;
    }
    kept.unshift(l);
    budget -= l.length + 1;
  }
  return clip(head + kept.join("\n"), max);
}

/** The job's goal: the chat's first request, in one line. */
export function jobGoal(items: Item[], fallback: string): string {
  const first = items.find((i) => i.kind === "user");
  const text = first && first.kind === "user" ? first.text.replace(/\s+/g, " ").trim() : "";
  return clip(text || fallback, 200);
}

// ------------------------------------------------------------------------------------------------ job cards

export interface Proof {
  /** The check's stored failing run on the base commit ("Fails now, as it should"). */
  before: string | null;
  beforeExit: number | null;
  /** The run that let the step land. */
  after: string | null;
  afterExit: number | null;
}

export type JobCard =
  | { kind: "plan"; key: string; at: number }
  | { kind: "kept"; key: string; at: number; oid: string; title: string; check: string; commit: string; prevCommit: string; files: string[]; proof: Proof }
  | { kind: "thrown"; key: string; at: number; oid: string; title: string; check: string; reason: string; failing: string | null }
  | { kind: "needs"; key: string; at: number; card: ReviewCard; waitingOk: boolean }
  | { kind: "steer"; key: string; at: number; text: string }
  | { kind: "morning"; key: string; at: number };

export interface Steer { text: string; at: number }

export interface CardsInput {
  run: string;
  view: RunView | null;
  records: LedgerRecord[];
  digest: RunDigest | null;
  steers: Steer[];
  /** When the plan card sits in the transcript (just after its Plan turn), else the job's creation time. */
  planAt: number | null;
  /** Created time of the job (fallback for the plan card). */
  created: number;
  /** Finished or stopped: the morning card closes the job. */
  ended: boolean;
}

function checkOutputs(records: LedgerRecord[], oid: string, beforeSeq: number): { admission: { out: string; exit: number | null } | null; lastPass: { out: string; exit: number | null } | null; lastFail: string | null } {
  let admission: { out: string; exit: number | null } | null = null;
  let lastPass: { out: string; exit: number | null } | null = null;
  let lastFail: string | null = null;
  for (const r of records) {
    if (r.seq >= beforeSeq) break;
    const e = r.event;
    if (e.type !== "oracle_run" || e.oid !== oid) continue;
    if (e.phase === "admission") admission ??= { out: e.output, exit: e.exit_code };
    else if (e.exit_code === 0) lastPass = { out: e.output, exit: e.exit_code };
    else lastFail = e.output;
  }
  return { admission, lastPass, lastFail };
}

/** One card per meaningful event, oldest first. Progress, budget and quota records never become cards. */
/** A check in plain words: the command it runs, what the AI reviewers look for, or that a person decides. */
export function checkName(kind: { type: string; cmd?: string; rubric?: string } | null | undefined): string {
  if (!kind) return "its check";
  if (kind.type === "command" && kind.cmd) return kind.cmd;
  if (kind.type === "panel_rubric" && kind.rubric) return `AI reviewers: ${kind.rubric}`;
  if (kind.type === "human") return "you decide";
  return "its check";
}

export function jobCards(o: CardsInput): JobCard[] {
  const title = (oid: string) => o.view?.obligations.find((x) => x.obligation.id === oid)?.obligation.title ?? oid;
  const check = (oid: string) => checkName(o.view?.obligations.find((x) => x.obligation.id === oid)?.obligation.oracle?.kind as { type: string } | undefined);
  const base = o.view?.config?.base_commit ?? o.view?.summary.base_commit ?? "";
  const planAt = o.planAt ?? o.created;
  const out: JobCard[] = [{ kind: "plan", key: `job-${o.run}-plan`, at: planAt }];
  let prev = base;
  let lastTs = o.created;
  for (const r of o.records) {
    const e = r.event;
    lastTs = Math.max(lastTs, r.ts);
    if (e.type === "retire_commit") {
      const proofD = o.digest?.proofs.find((p) => p.oid === e.oid && (p.head_sha === null || p.head_sha === e.commit)) ?? o.digest?.proofs.find((p) => p.oid === e.oid) ?? null;
      const outs = checkOutputs(o.records, e.oid, r.seq);
      const proof: Proof = {
        before: proofD?.base_output ?? outs.admission?.out ?? null,
        beforeExit: proofD?.base_exit ?? outs.admission?.exit ?? null,
        after: (proofD?.head_sha === e.commit ? proofD?.head_output : null) ?? outs.lastPass?.out ?? null,
        afterExit: (proofD?.head_sha === e.commit ? proofD?.head_exit : null) ?? outs.lastPass?.exit ?? null,
      };
      out.push({ kind: "kept", key: `job-${o.run}-${r.seq}`, at: r.ts, oid: e.oid, title: title(e.oid), check: check(e.oid), commit: e.commit, prevCommit: prev, files: e.files, proof });
      prev = e.commit;
    } else if (e.type === "retire_restore") {
      out.push({ kind: "thrown", key: `job-${o.run}-${r.seq}`, at: r.ts, oid: e.oid, title: title(e.oid), check: check(e.oid), reason: e.reason, failing: checkOutputs(o.records, e.oid, r.seq).lastFail });
    }
  }
  for (const c of o.view?.cards ?? []) out.push({ kind: "needs", key: `job-${o.run}-card-${c.id}`, at: c.created, card: c, waitingOk: c.kind.type === "provisional" });
  o.steers.forEach((s, i) => out.push({ kind: "steer", key: `job-${o.run}-steer-${i}`, at: s.at, text: s.text }));
  if (o.ended) out.push({ kind: "morning", key: `job-${o.run}-morning`, at: Math.max(lastTs, o.view?.summary.updated ?? 0) + 1 });
  // The plan card always leads; the rest by time (stable).
  const [plan, ...rest] = out;
  rest.sort((a, b) => a.at - b.at);
  return [plan, ...rest];
}

// ------------------------------------------------------------------------------------------------ the transcript

export type Entry = Item | JobCard;
export const isJobCard = (e: Entry): e is JobCard => e.kind === "plan" || e.kind === "kept" || e.kind === "thrown" || e.kind === "needs" || e.kind === "steer" || e.kind === "morning";

/** The chat's rows with the job's cards placed by time. Rows without a known time (a restored history) count as
 *  older than everything; times never go backwards along the chat's own order. */
export function mergeEntries(items: Item[], timeOf: (key: string) => number, cards: JobCard[]): Entry[] {
  if (!cards.length) return items;
  const sorted = [...cards].sort((a, b) => a.at - b.at);
  const out: Entry[] = [];
  let c = 0;
  let t = 0;
  for (const it of items) {
    t = Math.max(t, timeOf(it.key) || 0);
    while (c < sorted.length && sorted[c].at < t) out.push(sorted[c++]);
    out.push(it);
  }
  while (c < sorted.length) out.push(sorted[c++]);
  return out;
}

// ------------------------------------------------------------------------------------------------ words

/** "about $0.04" (or "cost not reported"), or "about 1.2M tokens": money only with Show advanced detail, because
 *  a subscription does not pay per token and a dollar figure would mislead. */
export function costWords(actuals: { cost_usd: number | null; tokens: number } | null, money: boolean): string {
  if (!actuals) return "";
  if (money) {
    if (actuals.cost_usd === null) return "cost not reported";
    return actuals.cost_usd < 0.01 ? "less than $0.01" : `about $${actuals.cost_usd.toFixed(2)}`;
  }
  const t = actuals.tokens;
  const n = t >= 1e6 ? `${(t / 1e6).toFixed(1).replace(/\.0$/, "")}M` : t >= 1e3 ? `${Math.round(t / 1e3)}k` : String(t);
  return `about ${n} tokens`;
}

/** The morning card's one sentence. Every number comes from the jobs store. */
export function morningSentence(j: { status: string; landed: number; total: number; thrown: number; filesChanged: number; branch: string }, cost: string): string {
  const head = j.status === "stopped" ? "Stopped" : "Done and checked";
  const parts = [`${j.landed} of ${j.total} ${j.total === 1 ? "task" : "tasks"} landed`];
  if (j.thrown) parts.push(`${j.thrown} ${j.thrown === 1 ? "step" : "steps"} thrown away`);
  parts.push(`${j.filesChanged} ${j.filesChanged === 1 ? "file" : "files"} changed on ${j.branch}`);
  return `${head}: ${parts.join(", ")}.${cost ? ` It used ${cost}.` : ""}`;
}

/** The budget in plain words. */
export function budgetWords(b: { episodes: number; tokens: number; wall_minutes: number | null } | null): string {
  if (!b) return "The budget is shown once the tasks are written.";
  const t = b.tokens >= 1e6 ? `${(b.tokens / 1e6).toFixed(1).replace(/\.0$/, "")}M` : `${Math.round(b.tokens / 1e3)}k`;
  const h = b.wall_minutes ? `, within ${Math.round(b.wall_minutes / 6) / 10} hours` : "";
  return `At most ${b.episodes} steps and about ${t} tokens of your usage${h}. It never grows while the job runs.`;
}

/** The account is out of usage: offer "Continue on" another account. */
export function outOfUsage(rate: { status: string; utilization: number | null } | null): boolean {
  if (!rate) return false;
  return rate.status === "rejected" || rate.status === "blocked" || (rate.utilization ?? 0) >= 1;
}
