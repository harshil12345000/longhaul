<!-- The pinned job bar above the composer: "Job: 2 of 6 tasks · 1 needs you", a progress sliver, Pause or Resume and
     Open job (the Job tab of the right panel). Every number is the jobs store's. -->
<script lang="ts">
  import Moon from "@lucide/svelte/icons/moon";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import { jobLine, progressFrac, jobs, type Job } from "../../lib/state/jobs.svelte";
  import { rejectedClaims } from "../../lib/state/jobs.logic";
  import type { ChatTab } from "./chat.svelte";

  let { tab, job }: { tab: ChatTab; job: Job } = $props();
  const paused = $derived(job.runStatus === "paused");
  const frac = $derived(progressFrac(job));
  /** Times a builder said "done" and the check said no: what a model's own task list would have kept. */
  const caught = $derived(rejectedClaims(jobs.records(job.run)));
  const tone = $derived(job.status === "needs_you" || job.status === "plan" ? "needs" : job.status === "done" ? "done" : job.status === "stopped" ? "stopped" : "working");
</script>

<div class="bar" data-testid="job-bar" data-status={job.status} role="status" aria-label="Job of this chat">
  <Moon size={13} aria-hidden="true" class="moon" />
  <span class="line" title={job.goal}><b>Job:</b> {jobLine(job)}{#if paused} · paused{/if}{#if caught > 0}<span class="caught" data-testid="false-done" title="The model said these were done; the check said no, so the work was not kept."> · {caught} false done caught</span>{/if}</span>
  <span class="grow"></span>
  {#if job.live}
    <button type="button" class="b" data-testid="job-pause" disabled={tab.lhBusy === "pause"} onclick={() => tab.pauseJob(!paused)}>
      {#if paused}<Play size={12} aria-hidden="true" />Resume{:else}<Pause size={12} aria-hidden="true" />Pause{/if}
    </button>
  {/if}
  <button type="button" class="b" data-testid="job-open" onclick={() => tab.openJob()}><PanelRight size={12} aria-hidden="true" />Open job</button>
  <span class="sliver {tone}" aria-hidden="true"><span style="width: {Math.round(frac * 100)}%"></span></span>
</div>

<style>
  .bar {
    position: relative; display: flex; align-items: center; gap: var(--s-2); max-width: 712px; width: calc(100% - 2 * var(--s-6)); margin: 0 auto var(--s-2);
    height: 32px; padding: 0 var(--s-1) 0 var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2);
    font-size: var(--fs-12); color: var(--text-2); overflow: hidden; flex: none;
  }
  .bar :global(.moon) { color: var(--accent); flex: none; }
  .line { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .line b { color: var(--text-1); font-weight: var(--w-medium); }
  .grow { flex: 1; }
  .caught { color: var(--text-1); }
  .b {
    display: inline-flex; align-items: center; gap: var(--s-1); height: 24px; padding: 0 var(--s-2); border: 0; border-radius: var(--radius-sm);
    background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap; flex: none;
  }
  .b:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .b:disabled { color: var(--text-disabled); cursor: default; }
  .b:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .sliver { position: absolute; left: 0; right: 0; bottom: 0; height: 2px; background: var(--bg-3); }
  .sliver span { display: block; height: 100%; background: var(--accent); transition: width var(--dur-base) var(--ease-out); }
  .sliver.needs span { background: var(--warn); }
  .sliver.done span { background: var(--success); }
  .sliver.stopped span { background: var(--text-3); }
</style>
