// Pure rules for jobs (a long-horizon run seen from the chat): status, progress and the counts every screen shows.
// ONE function per fact, so the rail badge, the Inbox digest, the sidebar, Home and the status bar can never
// disagree. Erasable TypeScript only: `node --experimental-strip-types --test jobs.logic.test.ts`.
import type { ObStatus } from "../ipc/gen/ObStatus.ts";
import type { Record as LedgerRecord } from "../ipc/gen/Record.ts";
import type { ReviewCard } from "../ipc/gen/ReviewCard.ts";
import type { RunStatus } from "../ipc/gen/RunStatus.ts";
import type { RunSummary } from "../ipc/gen/RunSummary.ts";
import type { RunView } from "../ipc/gen/RunView.ts";

/** The five states a job is shown in. */
export type JobStatus = "plan" | "working" | "needs_you" | "done" | "stopped";

export const JOB_WORDS: Record<JobStatus, string> = {
  plan: "Plan to approve",
  working: "Working",
  needs_you: "Needs you",
  done: "Done and checked",
  stopped: "Stopped",
};

export interface Job {
  run: string;
  /** Normalized project folder (forward slashes, lower case), for grouping per project. */
  project: string;
  /** The folder as the kernel reported it. */
  repoPath: string;
  goal: string;
  branch: string;
  runStatus: RunStatus;
  status: JobStatus;
  /** Tasks done and checked, and all tasks. */
  done: number;
  total: number;
  /** "2 of 6 tasks", or "Writing the plan" before there are tasks. */
  progressWords: string;
  /** Open decisions that block work: questions and style picks. */
  needsYou: number;
  /** Changes that landed with their checks passed and wait for your OK. */
  waitingOk: number;
  /** Tasks that landed and were checked (the same number as `done`). */
  landed: number;
  /** Distinct files the kept steps changed. */
  filesChanged: number;
  /** Steps kept and thrown away (from the ledger). */
  kept: number;
  thrown: number;
  checksPassed: number;
  checksRun: number;
  /** Share of the job's own token budget that is left, 0..1, or null before it starts. */
  budgetLeft: number | null;
  /** Epoch ms. */
  updated: number;
  started: number | null;
  /** True while the kernel is spending on it (running or paused). */
  live: boolean;
}

export const normProject = (p: string): string => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();

const DONE: ObStatus[] = ["discharged", "accepted"];

/** Blocking decisions (questions, style picks) versus changes waiting for an OK. One rule for every screen. */
export function cardCounts(cards: ReviewCard[]): { needsYou: number; waitingOk: number } {
  let needsYou = 0;
  let waitingOk = 0;
  for (const c of cards) {
    if (c.kind.type === "provisional") waitingOk++;
    else needsYou++;
  }
  return { needsYou, waitingOk };
}

/** Facts read from the ledger: kept and thrown away steps, files changed by kept steps, checks run and passed. */
export function ledgerFacts(records: LedgerRecord[]): { kept: number; thrown: number; files: number; checksPassed: number; checksRun: number } {
  let kept = 0;
  let thrown = 0;
  let checksPassed = 0;
  let checksRun = 0;
  const files = new Set<string>();
  for (const r of records) {
    const e = r.event;
    if (e.type === "retire_commit") {
      kept++;
      for (const f of e.files) files.add(f);
    } else if (e.type === "retire_restore") thrown++;
    else if (e.type === "oracle_run" && e.phase !== "admission") {
      checksRun++;
      if (e.exit_code === 0) checksPassed++;
    }
  }
  return { kept, thrown, files: files.size, checksPassed, checksRun };
}

export function jobStatus(run: RunStatus, needsYou: number): JobStatus {
  if (run === "draft" || run === "plan_review" || run === "ready") return "plan";
  if (run === "finished") return "done";
  if (run === "stopped") return "stopped";
  return needsYou > 0 ? "needs_you" : "working";
}

/** One job from what the kernel gave: its summary, its view when loaded, its records when loaded. */
export function jobOf(summary: RunSummary, view: RunView | null, records: LedgerRecord[] | null): Job {
  const obs = view?.obligations ?? [];
  const done = obs.filter((o) => DONE.includes(o.obligation.status)).length;
  const total = obs.length;
  const { needsYou, waitingOk } = cardCounts(view?.cards ?? []);
  const lf = ledgerFacts(records ?? []);
  const caps = view?.config?.caps ?? null;
  const fuel = view?.fuel ?? null;
  const runStatus = view?.summary.status ?? summary.status;
  const progressWords = total
    ? `${done} of ${total} ${total === 1 ? "task" : "tasks"}`
    : runStatus === "draft" ? "Writing the plan" : runStatus === "finished" ? "Finished" : "No tasks yet";
  return {
    run: summary.run,
    project: normProject(summary.repo_path),
    repoPath: summary.repo_path,
    goal: summary.goal,
    branch: summary.branch,
    runStatus,
    status: jobStatus(runStatus, needsYou),
    done,
    total,
    progressWords,
    needsYou,
    waitingOk,
    landed: done,
    filesChanged: lf.files,
    kept: lf.kept,
    thrown: lf.thrown,
    checksPassed: lf.checksPassed,
    checksRun: lf.checksRun,
    budgetLeft: caps && fuel && caps.max_tokens > 0 ? Math.max(0, Math.min(1, fuel.tokens_left / caps.max_tokens)) : null,
    updated: Math.max(summary.updated, view?.summary.updated ?? 0),
    started: view?.summary.started ?? summary.started,
    live: runStatus === "running" || runStatus === "paused",
  };
}

export interface JobTotals {
  jobs: number;
  /** The Needs you number: the rail badge, the window title, the Inbox digest, Home and the sidebar all show this. */
  needsYou: number;
  waitingOk: number;
  landed: number;
  filesChanged: number;
  kept: number;
  thrown: number;
  checksPassed: number;
  checksRun: number;
  working: number;
  plans: number;
}

export function totals(jobs: Job[]): JobTotals {
  const t: JobTotals = { jobs: jobs.length, needsYou: 0, waitingOk: 0, landed: 0, filesChanged: 0, kept: 0, thrown: 0, checksPassed: 0, checksRun: 0, working: 0, plans: 0 };
  for (const j of jobs) {
    t.needsYou += j.needsYou;
    t.waitingOk += j.waitingOk;
    t.landed += j.landed;
    t.filesChanged += j.filesChanged;
    t.kept += j.kept;
    t.thrown += j.thrown;
    t.checksPassed += j.checksPassed;
    t.checksRun += j.checksRun;
    if (j.live) t.working++;
    if (j.status === "plan") t.plans++;
  }
  return t;
}

export interface JobGroups { needs: Job[]; working: Job[]; done: Job[] }

/** Sidebar groups: Needs you (decisions or a plan to approve), Working, Done (finished or stopped). Newest first. */
export function groupJobs(jobs: Job[]): JobGroups {
  const by = (a: Job, b: Job) => b.updated - a.updated;
  const sorted = [...jobs].sort(by);
  return {
    needs: sorted.filter((j) => j.status === "needs_you" || j.status === "plan"),
    working: sorted.filter((j) => j.status === "working"),
    done: sorted.filter((j) => j.status === "done" || j.status === "stopped"),
  };
}

/** "38% left": the one usage wording. `utilization` is the used share, 0..1. */
export function leftWords(utilization: number | null | undefined): string {
  if (utilization === null || utilization === undefined) return "usage not known";
  return `${Math.round(Math.max(0, Math.min(1, 1 - utilization)) * 100)}% left`;
}

/** The progress sliver width, 0..1. */
export function progressFrac(j: Pick<Job, "done" | "total">): number {
  return j.total ? j.done / j.total : 0;
}

/** "2 need you", "1 needs you". */
export function needsWords(n: number): string {
  return `${n} ${n === 1 ? "needs" : "need"} you`;
}

/** The status line of a job bar or a sidebar row: "2 of 6 tasks · 1 needs you". */
export function jobLine(j: Job): string {
  const parts = [j.status === "plan" ? JOB_WORDS.plan : j.progressWords];
  if (j.needsYou) parts.push(needsWords(j.needsYou));
  else if (j.status === "done" || j.status === "stopped") parts.push(JOB_WORDS[j.status].toLowerCase());
  return parts.join(" · ");
}

// ---------------------------------------------------------------- chat to job links

/** chatKey to run id. Until the kernel persists `origin_chat`, the app keeps this map in localStorage. */
export type ChatLinks = Record<string, string>;

export function link(links: ChatLinks, chatKey: string, run: string): ChatLinks {
  return links[chatKey] === run ? links : { ...links, [chatKey]: run };
}

export function unlink(links: ChatLinks, chatKey: string): ChatLinks {
  if (!(chatKey in links)) return links;
  const { [chatKey]: _, ...rest } = links;
  return rest;
}

/** A chat got a lasting id (its session id): move the link from the temporary key to it. */
export function rekey(links: ChatLinks, from: string, to: string): ChatLinks {
  if (from === to || !(from in links)) return links;
  const { [from]: run, ...rest } = links;
  return { ...rest, [to]: run };
}

/** The chat a job belongs to, if any. */
export function chatOf(links: ChatLinks, run: string): string | null {
  for (const [k, v] of Object.entries(links)) if (v === run) return k;
  return null;
}

// ---------------------------------------------------------------- false "done" caught

/** How many times a builder said it was done and its check then failed: episodes that ended cleanly, followed by a
 *  failing check run on that task before the next episode. Counted once per episode. This is what Longhaul adds
 *  over a model ticking its own task list. */
export function rejectedClaims(records: LedgerRecord[]): number {
  const oidOf = new Map<string, string>();
  const claimed = new Map<string, string>(); // oid -> eid that ended cleanly and was not judged yet
  let n = 0;
  for (const r of records) {
    const e = r.event;
    if (e.type === "episode_planned") {
      oidOf.set(e.eid, e.oid);
      claimed.delete(e.oid);
    } else if (e.type === "episode_ended") {
      const oid = oidOf.get(e.eid);
      if (oid && e.exit.type === "clean") claimed.set(oid, e.eid);
    } else if (e.type === "oracle_run" && (e.phase === "candidate" || e.phase === "regression") && claimed.has(e.oid)) {
      if (e.exit_code !== 0) n++;
      claimed.delete(e.oid);
    }
  }
  return n;
}
