<!-- 24 px frame row. Left: kernel, the active job (jobs store: same words and counts as everywhere else), green
     tree, branch, folder. Right: "Demo data" in a plain browser, the usage left ("Claude 62% left",
     StatusBarUsage). When space is short, usage stays; the branch goes first, then the folder.
     The reset countdown re-renders through ONE one-shot timer set for the next moment any text changes. -->
<script lang="ts">
  import { app } from "../state/app.svelte";
  import { StatusGlyph, Tooltip } from "../ui";
  import StatusBarUsage from "./StatusBarUsage.svelte";
  import { formatReset } from "./quota.logic";
  import { RUN_GLYPH } from "./runStatus";
  import { openJob } from "./projectActions";
  import { prefs } from "../state/prefs.svelte";
  import { jobs, jobLine } from "../state/jobs.svelte";
  import { isTauri } from "../ipc/index";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import Check from "@lucide/svelte/icons/check";

  let now = $state(Math.floor(Date.now() / 1000));

  $effect(() => {
    const t = now;
    let next: number | null = null;
    for (const p of app.providers)
      for (const q of p.quota) {
        const n = formatReset(q.resets_at, t).nextChange;
        if (n !== null && (next === null || n < next)) next = n;
      }
    if (next === null) return;
    const h = setTimeout(() => (now = Math.floor(Date.now() / 1000)), Math.max(250, (next - t) * 1000 + 50));
    return () => clearTimeout(h);
  });

  const run = $derived(app.activeRunSummary);
  const job = $derived(jobs.byRun(run?.run));
  const kernelWords = $derived(
    app.kernelState === "ready" ? "Connected" : app.kernelState === "starting" ? "Connecting" : "Offline",
  );
  const branch = $derived(run?.branch ?? app.branch);
</script>

<footer class="status" data-testid="statusbar">
  <div class="left">
    <span class="item kernel" class:offline={app.kernelState === "offline"} title={app.bootError ?? kernelWords}>
      <span class="dot {app.kernelState}" aria-hidden="true"></span>{kernelWords}
    </span>
    {#if run}
      <button type="button" class="item btn" onclick={() => openJob(run.run)} title="Job: {run.goal}" data-testid="status-job">
        <StatusGlyph status={RUN_GLYPH[run.status]} size={12} label="" />
        {#if prefs.advanced}<span class="mono">{run.run}</span>{:else}<span class="trunc goal">{run.goal}</span>{/if}
        {#if job}<span class="muted">{jobLine(job)}</span>{/if}
      </button>
      {#if run.head_commit}
        <Tooltip text="Your main branch has only checked work. Last checked commit {run.head_commit}." side="top">
          {#snippet trigger(props)}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (focusable so keyboard users can open the tooltip) -->
            <span {...props} class="item green" tabindex="0" role="status" aria-label="All kept work is checked">
              <Check size={12} strokeWidth={3} aria-hidden="true" />all checked{#if prefs.advanced} <span class="mono muted">{run.head_commit}</span>{/if}
            </span>
          {/snippet}
        </Tooltip>
      {/if}
    {/if}
    {#if branch}
      <span class="item branch" title="Branch {branch}"><GitBranch size={12} aria-hidden="true" /><span class="mono trunc">{branch}</span></span>
    {/if}
    {#if app.cwd}<span class="item mono muted trunc cwd" title={app.cwd}>{app.cwd}</span>{/if}
  </div>
  <div class="right">
    {#if !isTauri}
      <Tooltip text="Made up project, shown in the browser" side="top">
        {#snippet trigger(props)}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex (focusable so keyboard users can open the tooltip) -->
          <span {...props} class="item demo" tabindex="0" role="note" data-testid="demo-badge">Demo data</span>
        {/snippet}
      </Tooltip>
    {/if}
    <StatusBarUsage {now} />
  </div>
</footer>

<style>
  .status {
    grid-area: status;
    container: status / inline-size;
    display: flex;
    align-items: stretch;
    justify-content: space-between;
    gap: var(--s-4);
    height: var(--statusbar-height);
    padding: 0 var(--s-2);
    background: var(--bg-0);
    border-top: 1px solid var(--border-subtle);
    font-size: var(--fs-12);
    font-variation-settings: "wdth" var(--wdth-dense);
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
  }
  .left, .right { display: flex; align-items: stretch; gap: var(--s-1); min-width: 0; }
  .left { overflow: hidden; }
  .right { flex: none; }
  .item { display: inline-flex; align-items: center; gap: var(--s-1); padding: 0 var(--s-2); border-radius: var(--radius-xs); min-width: 0; }
  .btn { border: 0; background: transparent; color: inherit; font: inherit; font-variation-settings: inherit; cursor: pointer; }
  .btn:hover { background: var(--bg-3); color: var(--text-1); }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); }
  .muted { color: var(--text-3); }
  .trunc { overflow: hidden; text-overflow: ellipsis; }
  .cwd { flex-shrink: 1; }
  .goal { max-width: 260px; }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--success); margin-right: 2px; }
  .dot.starting { background: var(--text-3); }
  .dot.offline { background: var(--danger); }
  .kernel.offline { color: var(--danger); }
  .green { color: var(--success); }
  .demo { color: var(--text-2); border: 1px solid var(--border-subtle); margin: 3px 0; padding: 0 var(--s-2); }
  .green .muted { margin-left: 2px; }
  .cwd { max-width: 320px; }
  /* Priority when space is short: usage (never hidden), then the folder, then the branch. */
  @container status (max-width: 1100px) { .branch { display: none; } }
  @container status (max-width: 1000px) { .cwd { max-width: 200px; } }
  @container status (max-width: 860px) { .cwd { display: none; } }
</style>
