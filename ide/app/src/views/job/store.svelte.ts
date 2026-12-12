// View state for mission control, the plan gate, replay and Parley. The run itself lives in `app.runView`
// (the kernel pushes it); this store holds the selection, the replay controls and the records cache.
import { app } from "../../lib/state/app.svelte";
import { kernel } from "../../lib/ipc/api";
import type { Record as LedgerRecord, RunId } from "../../lib/ipc/gen";

export const SPEEDS = [0.5, 1, 2, 4, 8, 16];

class RunsStore {
  /** Plain words for the last load failure, or null. */
  error = $state<string | null>(null);
  loading = $state(false);
  /** Selected obligation id. */
  selected = $state<string | null>(null);
  collapsed = $state.raw<Set<string>>(new Set());
  layout = $state<"tree" | "graph">("tree");
  inspectorTab = $state("overview");
  wizardOpen = $state(false);
  /** Filled by "Run this overnight" in a chat: the wizard starts with this goal and plan text. */
  prefill = $state.raw<{ goal: string; planText?: string } | null>(null);

  /** Opens the new job wizard, optionally prefilled. Chat calls this. */
  openWizard(prefill?: { goal: string; planText?: string }): void {
    this.prefill = prefill ?? null;
    if (app.activeView !== "runs") app.open("runs");
    this.wizardOpen = true;
  }

  /** Records of the active run, for the closure, oracle history and replay markers. */
  records = $state.raw<LedgerRecord[]>([]);
  recordsRun = $state<RunId | null>(null);
  private recordsSeq = -1;

  /** Replay runs opened in this session (the demo, or one opened from the welcome screen or palette). */
  replayRuns = $state.raw<Set<string>>(new Set());
  playing = $state(false);
  speed = $state(1);
  /** The run to go back to from a replay. */
  lastLive = $state<RunId | null>(null);

  /** The obligation the inspector shows: the selection, else the running one, else the first. */
  get current(): string | null {
    const obs = app.runView?.obligations ?? [];
    if (this.selected && obs.some((o) => o.obligation.id === this.selected)) return this.selected;
    return (obs.find((o) => o.obligation.status === "active") ?? obs[0])?.obligation.id ?? null;
  }

  get isReplay(): boolean {
    const r = app.activeRun;
    if (!r) return false;
    return this.replayRuns.has(r) || (app.kernelState === "ready" && !app.runs.some((x) => x.run === r) && app.runView?.summary.run === r);
  }

  /** Loads the active run's view if the kernel has not pushed it yet. */
  async ensure(): Promise<void> {
    if (app.bootError) return;
    const run = app.activeRun ?? app.runs.find((r) => r.status === "running")?.run ?? app.runs[0]?.run ?? null;
    if (!run) return;
    if (app.runView?.summary.run === run) return;
    await this.select(run);
  }

  async select(run: RunId): Promise<void> {
    if (!this.replayRuns.has(run)) this.lastLive = run;
    if (this.playing) await this.pause();
    app.activeRun = run;
    this.loading = app.runView?.summary.run !== run;
    this.error = null;
    try {
      const v = await kernel.view(run);
      if (app.activeRun === run) app.runView = v;
      this.selected = null;
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.loading = false;
    }
  }

  async refreshRuns(): Promise<void> {
    app.runs = await kernel.runs();
  }

  /** Fetches the records of the active run when the run or its last seq changed. */
  async loadRecords(): Promise<void> {
    const run = app.activeRun;
    const seq = app.runView?.last_seq ?? 0;
    if (!run) return;
    if (this.recordsRun === run && (this.isReplay || this.recordsSeq >= seq)) return;
    try {
      const recs = await kernel.records(run, 0, 5000);
      if (app.activeRun !== run) return;
      this.records = recs;
      this.recordsRun = run;
      this.recordsSeq = recs.length ? recs[recs.length - 1].seq : 0;
    } catch {
      /* records are an extra: the views still work without them */
    }
  }

  async openDemo(): Promise<void> {
    if (app.activeRun && !this.replayRuns.has(app.activeRun)) this.lastLive = app.activeRun;
    const run = await kernel.replayOpen("demo");
    this.replayRuns = new Set([...this.replayRuns, run]);
    this.playing = false;
    app.activeRun = run;
    this.selected = null;
    if (app.activeView !== "runs") app.open("runs");
  }

  async backToLive(): Promise<void> {
    if (this.playing) await this.pause();
    const target = this.lastLive ?? app.runs.find((r) => r.status === "running")?.run ?? app.runs[0]?.run;
    if (target) await this.select(target);
  }

  get seq(): number {
    return app.runView?.last_seq ?? 0;
  }
  get lastSeq(): number {
    return this.records.length ? this.records[this.records.length - 1].seq : this.seq;
  }

  async seek(seq: number): Promise<void> {
    const run = app.activeRun;
    if (!run || !this.isReplay) return;
    if (this.playing) await this.pause();
    const target = Math.max(0, Math.min(this.lastSeq, Math.round(seq)));
    await kernel.replaySeek(run, target);
  }

  async step(delta: number): Promise<void> {
    const seqs = this.records.map((r) => r.seq);
    const cur = this.seq;
    const next = delta > 0 ? seqs.find((s) => s > cur) : [...seqs].reverse().find((s) => s < cur);
    await this.seek(next ?? cur + delta);
  }

  async play(): Promise<void> {
    const run = app.activeRun;
    if (!run || !this.isReplay) return;
    if (this.seq >= this.lastSeq) await kernel.replaySeek(run, 0);
    this.playing = true;
    await kernel.replayPlay(run, this.speed);
  }

  async pause(): Promise<void> {
    const run = app.activeRun;
    this.playing = false;
    if (run && this.replayRuns.has(run)) await kernel.replayPause(run);
  }

  async setSpeed(s: number): Promise<void> {
    this.speed = s;
    if (this.playing && app.activeRun) await kernel.replayPlay(app.activeRun, s);
  }

  toggle(oid: string): void {
    const next = new Set(this.collapsed);
    if (next.has(oid)) next.delete(oid);
    else next.add(oid);
    this.collapsed = next;
  }
}

export const runs = new RunsStore();
