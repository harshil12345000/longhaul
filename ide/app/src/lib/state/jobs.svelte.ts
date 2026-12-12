// The ONE store of jobs (long-horizon runs) and their counts. Every number the app shows about jobs reads from
// here: the Inbox rail badge and window title, the Inbox digest, the sidebar Jobs filter and moon glyphs, Home's
// Tonight strip, the job header and the status bar. Rules live in jobs.logic.ts (tested).
//
//   import { jobs } from "../../lib/state/jobs.svelte";
//   jobs.all                    Job[] of every project seen this session (newest first)
//   jobs.forProject(path)       Job[] of one project folder
//   jobs.byRun(runId)           Job | null
//   jobs.totals                 { needsYou, waitingOk, landed, filesChanged, kept, thrown, checksPassed, checksRun, working, plans, jobs }
//   jobs.groups                 { needs, working, done } for lists
//   jobs.usage                  { provider, utilization, words: "38% left", estimated, resetsAt } or null
//   jobs.jobForChat(chatKey)    Job | null       (chatKey: the chat's session id, else its tab key)
//   jobs.chatForJob(runId)      chatKey | null
//   jobs.linkChat(chatKey, runId) / jobs.unlinkChat(chatKey) / jobs.rekeyChat(tabKey, sessionId)
//   jobs.records(runId)         ledger records of a job (loaded lazily, refreshed when the job moves on)
//   jobs.refresh(runId?)        reload views (after a command whose result the kernel does not push)
//
// The chat to job link lives in localStorage until the kernel persists `origin_chat` on the run (batch D2).
import { untrack } from "svelte";
import { kernel } from "../ipc/api";
import type { Record as LedgerRecord, RunSummary, RunView } from "../ipc/gen";
import { app } from "./app.svelte";
import { storageKey } from "./storageKey";
import { activeProvider, pickSample } from "../shell/quota.logic";
import {
  chatOf, groupJobs, jobOf, leftWords, link, normProject, rekey, totals, unlink, type ChatLinks, type Job,
} from "./jobs.logic";

export type { Job, JobStatus, JobTotals } from "./jobs.logic";
export { JOB_WORDS, jobLine, needsWords, progressFrac, leftWords } from "./jobs.logic";

const LINKS_KEY = storageKey("jobChatLinks");
/** At most one records fetch per job in this window, while the kernel pushes views. */
const RECORDS_EVERY_MS = 1500;

function readLinks(): ChatLinks {
  try {
    const v = JSON.parse(localStorage.getItem(LINKS_KEY) ?? "{}");
    return v && typeof v === "object" && !Array.isArray(v) ? (v as ChatLinks) : {};
  } catch {
    return {};
  }
}

class JobsStore {
  /** Latest view per run id. */
  private views = $state.raw<Record<string, RunView>>({});
  private recs = $state.raw<Record<string, LedgerRecord[]>>({});
  /** Run summaries per project folder seen this session (the kernel holds one project at a time). */
  private known = $state.raw<Record<string, RunSummary[]>>({});
  links = $state.raw<ChatLinks>(readLinks());
  /** True once the kernel answered for the open project (lists show a skeleton before). */
  loaded = $state(false);

  all = $derived.by((): Job[] => {
    const out: Job[] = [];
    for (const list of Object.values(this.known)) for (const s of list) out.push(jobOf(s, this.views[s.run] ?? null, this.recs[s.run] ?? null));
    return out.sort((a, b) => b.updated - a.updated);
  });
  totals = $derived(totals(this.all));
  groups = $derived(groupJobs(this.all));
  usage = $derived.by(() => {
    const p = activeProvider(app.providers, app.settings?.providers.default_chat_model ?? "");
    const s = p ? pickSample(p.quota) : null;
    if (!p || !s) return null;
    return { provider: p.provider as string, utilization: s.utilization, words: leftWords(s.utilization), estimated: s.source === "estimated", resetsAt: s.resets_at };
  });

  forProject(path: string): Job[] {
    const k = normProject(path);
    return this.all.filter((j) => j.project === k);
  }

  byRun(run: string | null | undefined): Job | null {
    return run ? (this.all.find((j) => j.run === run) ?? null) : null;
  }

  records(run: string): LedgerRecord[] {
    return this.recs[run] ?? [];
  }

  jobForChat(chatKey: string | null | undefined): Job | null {
    if (!chatKey) return null;
    return this.byRun(this.links[chatKey]);
  }

  chatForJob(run: string): string | null {
    return chatOf(this.links, run);
  }

  linkChat(chatKey: string, run: string): void {
    this.setLinks(link(this.links, chatKey, run));
  }

  unlinkChat(chatKey: string): void {
    this.setLinks(unlink(this.links, chatKey));
  }

  /** Call when a new chat gets its session id, so the link survives a restart. */
  rekeyChat(from: string, to: string): void {
    this.setLinks(rekey(this.links, from, to));
  }

  private setLinks(next: ChatLinks): void {
    if (next === this.links) return;
    this.links = next;
    try {
      localStorage.setItem(LINKS_KEY, JSON.stringify(next));
    } catch {
      /* not remembered */
    }
  }

  /** A view the kernel pushed or a view a screen fetched. */
  ingest(v: RunView): void {
    const prev = this.views[v.summary.run];
    if (prev === v) return;
    this.views = { ...this.views, [v.summary.run]: v };
    if (!prev || prev.last_seq !== v.last_seq) this.scheduleRecords(v.summary.run, v.last_seq);
  }

  private recSeq = new Map<string, number>();
  private recTimer = new Map<string, ReturnType<typeof setTimeout>>();
  private recLast = new Map<string, number>();

  private scheduleRecords(run: string, seq: number): void {
    if ((this.recSeq.get(run) ?? -1) >= seq || this.recTimer.has(run)) return;
    const wait = Math.max(0, (this.recLast.get(run) ?? 0) + RECORDS_EVERY_MS - Date.now());
    this.recTimer.set(run, setTimeout(() => {
      this.recTimer.delete(run);
      this.recLast.set(run, Date.now());
      kernel.records(run, 0, 5000).then((r) => {
        this.recSeq.set(run, r.length ? r[r.length - 1].seq : seq);
        this.recs = { ...this.recs, [run]: r };
      }, () => this.recSeq.set(run, seq));
    }, wait));
  }

  private fetching = new Set<string>();

  /** Loads the views of runs the store has not seen yet (or every run with `force`). */
  async refresh(run?: string, force = false): Promise<void> {
    const runs = run ? app.runs.filter((r) => r.run === run) : app.runs;
    await Promise.all(runs.map(async (r) => {
      if ((!force && !run && this.views[r.run]) || this.fetching.has(r.run)) return;
      this.fetching.add(r.run);
      try {
        this.ingest(await kernel.view(r.run));
      } catch {
        /* the job still shows from its summary */
      } finally {
        this.fetching.delete(r.run);
      }
    }));
  }

  private started = false;

  /** Starts following the kernel. The shell calls it once. */
  start(): void {
    if (this.started) return;
    this.started = true;
    app.onView((v) => this.ingest(v));
    $effect.root(() => {
      $effect(() => {
        const runs = app.runs;
        const cwd = normProject(app.cwd);
        const ready = app.kernelState !== "starting";
        const byProject: Record<string, RunSummary[]> = {};
        for (const r of runs) (byProject[normProject(r.repo_path)] ??= []).push(r);
        // Read and write untracked: this effect must never depend on what it writes.
        untrack(() => {
          const next = { ...this.known };
          // The open project's list is replaced as a whole, so a removed run disappears.
          for (const k of Object.keys(next)) if (k === cwd || byProject[k]) delete next[k];
          if (cwd) next[cwd] = [];
          Object.assign(next, byProject);
          this.known = next;
          if (ready) this.loaded = true;
          void this.refresh();
        });
      });
      $effect(() => {
        const v = app.runView;
        if (v) untrack(() => this.ingest(v));
      });
    });
  }
}

export const jobs = new JobsStore();
