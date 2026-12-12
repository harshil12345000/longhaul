<!-- One long-horizon job, as the chat's right panel shows it (the Job tab) and, with `full`, as the Expand view
     (#runs) shows it. Compact: a header (status, Pause or Resume, Expand), the Safety card, the task tree (each task
     with its check in plain words and Prove it when done), then what happened (the Night timeline with Kept,
     Thrown away and Course corrections filters and a Why? on every correction), or the Inspector for the selected
     task. Full: the job header with the budget, the plan gate while the plan waits, and two columns.

     Props:
       runId      the job (run id).
       chatKey    the chat that owns the job (session id, else tab key).
       full       the Expand view layout.
       focusTask  a task to select (the chat sets it from a milestone card).
       active     true while the host is on screen; the panel then makes its job the active run. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import { kernel } from "../../lib/ipc/api";
  import { JOB_WORDS, jobs, needsWords } from "../../lib/state/jobs.svelte";
  import { RUN_GLYPH } from "../../lib/shell/runStatus";
  import { Button, EmptyState, Skeleton, StatusGlyph, Tabs, toast } from "../../lib/ui";
  import { RUN_PLANNING } from "./job.logic";
  import { advanced } from "./advanced.svelte";
  import { runs } from "./store.svelte";
  import RunHeader from "./RunHeader.svelte";
  import SafetyCard from "./SafetyCard.svelte";
  import PlanGate from "./PlanGate.svelte";
  import ObligationTree from "./ObligationTree.svelte";
  import ObligationGraph from "./ObligationGraph.svelte";
  import NightTimeline from "./NightTimeline.svelte";
  import Inspector from "./Inspector.svelte";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";

  let { runId, chatKey, full = false, focusTask = null, active = true }: {
    runId: string; chatKey: string; full?: boolean; focusTask?: string | null; active?: boolean;
  } = $props();

  const view = $derived(app.runView?.summary.run === runId ? app.runView : null);
  const job = $derived(jobs.byRun(runId));
  const replay = $derived(!!view && runs.isReplay);
  const planning = $derived(!!view && !replay && RUN_PLANNING.includes(view.summary.status));
  const runStatus = $derived(view?.summary.status ?? job?.runStatus ?? null);
  const failed = $derived(app.bootError ?? (app.kernelState === "offline" ? "The engine is offline." : runs.error));

  // While on screen, this job is the active run: the kernel pushes its view and the components read it.
  // Waits for the engine (a view asked for before it opened the project never answers).
  $effect(() => {
    const id = runId;
    if (!active || !id || !app.ready || app.kernelState !== "ready") return;
    const current = app.activeRun;
    const shown = app.runView?.summary.run;
    if (runs.loading || runs.error || app.bootError) return;
    if (current !== id || shown !== id) untrack(() => void runs.select(id));
  });

  // A milestone card in the chat asks for one task: select it once per request, after the view is in.
  let applied = "";
  $effect(() => {
    const f = focusTask;
    const ready = !!view;
    if (!f || !ready) return;
    const key = `${runId}:${f}`;
    if (key === applied) return;
    applied = key;
    untrack(() => (runs.selected = f));
  });

  let busy = $state(false);
  async function pauseResume() {
    if (!view) return;
    busy = true;
    try {
      if (view.summary.status === "running") await kernel.command({ type: "pause", run: runId, reason: "Paused by you" });
      else await kernel.command({ type: "resume", run: runId });
    } catch (e) {
      toast({ kind: "danger", title: "Nothing changed", description: e instanceof Error ? e.message : String(e) });
    } finally {
      busy = false;
    }
  }

  function expand() {
    app.activeRun = runId;
    app.open("runs");
  }

  async function retry() {
    runs.error = null;
    await runs.select(runId);
  }

  const statusWords = $derived(job ? JOB_WORDS[job.status] : runStatus === "running" ? "Working" : runStatus === "paused" ? "Paused" : "");
  const glyph = $derived(replay ? "parked" : runStatus ? RUN_GLYPH[runStatus] : "pending");
</script>

<section class="job" class:full data-testid="job-panel" data-run={runId} data-chat={chatKey} aria-label="Job">
  {#if failed && !view}
    <EmptyState compact tone="error" title="The job did not load" body="Longhaul's engine did not answer, so the job is not shown. Nothing was changed." data-testid="job-error">
      {#snippet actions()}<Button variant="primary" size="sm" onclick={retry}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if !view}
    <div class="loading" aria-busy="true"><Skeleton lines={6} /></div>
  {:else if full}
    <RunHeader {view} />
    {#if !replay}<div class="safety"><SafetyCard branch={view.summary.branch} compact ended={runStatus === "finished" || runStatus === "stopped"} /></div>{/if}
    {#if planning}
      <PlanGate {view} />
    {:else}
      <div class="cols">
        <section class="left" aria-label="Tasks">
          <div class="lefthead">
            <h2>Tasks <span class="count">{view.obligations.length}</span></h2>
            {#if advanced.on}<Tabs variant="pills" label="Task layout" items={[{ id: "tree", label: "List" }, { id: "graph", label: "Graph", testid: "layout-graph" }]} bind:value={runs.layout} />{/if}
          </div>
          {#if runs.layout === "graph" && advanced.on}
            <ObligationGraph {view} />
          {:else}
            <div class="scroll" data-testid="job-tree"><ObligationTree {view} compact /></div>
          {/if}
        </section>
        <div class="right">
          {#if runs.selected}<Inspector {view} />{:else}<NightTimeline {view} />{/if}
        </div>
      </div>
    {/if}
  {:else}
    <header class="jh">
      <span class="g"><StatusGlyph status={glyph} size={14} label="" /></span>
      <div class="ti">
        <h2 title={view.summary.goal}>{view.summary.goal}</h2>
        <p class="sub" data-testid="job-status">
          {#if replay || job?.status !== "needs_you"}<span class="st">{replay ? "Recorded job" : statusWords}</span>{/if}
          {#if job && job.total}<span>{job.progressWords}</span>{/if}
          {#if job?.needsYou}<span class="needs">{needsWords(job.needsYou)}</span>{/if}
        </p>
      </div>
      <div class="acts">
        {#if !replay && (runStatus === "running" || runStatus === "paused")}
          <Button size="sm" loading={busy} onclick={pauseResume} data-testid="job-pause">
            {#snippet icon()}{#if runStatus === "running"}<Pause size={13} />{:else}<Play size={13} />{/if}{/snippet}
            {runStatus === "running" ? "Pause" : "Resume"}
          </Button>
        {/if}
        <Button size="sm" variant="ghost" onclick={expand} title="Open this job full width" data-testid="expand-job">{#snippet icon()}<Maximize2 size={13} />{/snippet}Expand</Button>
      </div>
    </header>
    <div class="stack">
      {#if !replay}<SafetyCard branch={view.summary.branch} compact ended={runStatus === "finished" || runStatus === "stopped"} />{/if}
      {#if planning}
        <p class="note" data-testid="job-plan-note">
          {view.summary.status === "draft" ? "The plan is being written." : "This plan waits for your OK. Approve it on the plan card in the chat, or expand to edit it."}
        </p>
      {/if}
      <section class="tasks" aria-label="Tasks">
        <h3>Tasks <span class="count">{view.obligations.length}</span></h3>
        {#if view.obligations.length}
          <div data-testid="job-tree"><ObligationTree {view} compact /></div>
        {:else}
          <p class="quiet">Tasks show here once the plan is written.</p>
        {/if}
      </section>
      {#if !planning}
        <div class="detail">
          {#if runs.selected}<Inspector {view} />{:else}<NightTimeline {view} />{/if}
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .job { container: runs / inline-size; display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; background: var(--bg-1); }
  .job:not(.full) { overflow: auto; }
  .loading { padding: var(--s-4); }
  .job > :global(.empty) { flex: 1; }

  /* Compact (right panel) */
  .jh { display: grid; grid-template-columns: 16px minmax(0, 1fr) auto; align-items: start; gap: var(--s-2); padding: var(--s-3) var(--s-3) var(--s-2) var(--s-4); border-bottom: 1px solid var(--border-subtle); position: sticky; top: 0; z-index: 2; background: var(--bg-1); }
  .g { display: flex; padding-top: 3px; }
  .ti { min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  h2 { margin: 0; font-size: var(--fs-13); font-weight: var(--w-strong); line-height: var(--lh-tight); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub { margin: 0; display: flex; flex-wrap: wrap; gap: 0 var(--s-2); font-size: var(--fs-12); color: var(--text-3); }
  .sub > span + span::before { content: "·"; margin-right: var(--s-2); color: var(--text-3); }
  .st { color: var(--text-2); }
  .needs { color: var(--text-1); font-weight: var(--w-medium); }
  .acts { display: flex; gap: var(--s-1); align-items: center; }
  .stack { display: flex; flex-direction: column; gap: var(--s-1); padding: var(--s-2) 0 var(--s-4); }
  .stack > :global(.safe) { margin: 0 var(--s-2); }
  .note { margin: 0 var(--s-4); padding: var(--s-2) var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-2); color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-ui); }
  .tasks { display: flex; flex-direction: column; }
  h3, .lefthead h2 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); display: flex; gap: var(--s-2); align-items: baseline; }
  h3 { padding: var(--s-2) var(--s-4) 0; }
  .count { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); font-weight: var(--w-regular); }
  .quiet { margin: 0; padding: var(--s-2) var(--s-4); color: var(--text-3); font-size: var(--fs-12); }
  .detail { border-top: 1px solid var(--border-subtle); }
  .detail :global(.insp) { height: auto; overflow: visible; }
  .detail :global(.tl) { padding: var(--s-3) var(--s-4); }

  /* Full (Expand view) */
  .safety { border-bottom: 1px solid var(--border-subtle); padding: var(--s-1) var(--s-2); flex: none; }
  .cols { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(300px, 1fr) minmax(300px, 1fr); }
  .left { display: flex; flex-direction: column; min-height: 0; min-width: 0; border-right: 1px solid var(--border-subtle); }
  .lefthead { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); padding: var(--s-3) var(--s-4) var(--s-2); flex: none; }
  .scroll { flex: 1; min-height: 0; overflow: auto; }
  .right { min-height: 0; min-width: 0; overflow: auto; display: flex; flex-direction: column; }
  @container runs (min-width: 1100px) { .cols { grid-template-columns: minmax(0, 1.15fr) minmax(360px, 1fr); } }
</style>
