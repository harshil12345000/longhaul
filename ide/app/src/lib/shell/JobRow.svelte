<!-- One job in a list (sidebar Jobs filter, Home's Tonight strip): moon glyph, goal, "2 of 6 tasks · 1 needs you"
     from the jobs store, and a progress sliver. Clicking opens the job where it lives (its chat, else #runs). -->
<script lang="ts">
  import Moon from "@lucide/svelte/icons/moon";
  import { app } from "../state/app.svelte";
  import { jobLine, progressFrac, JOB_WORDS, type Job } from "../state/jobs.svelte";
  import { openJob } from "./projectActions";
  import { ago } from "./runStatus";

  let { job, showProject = false, testid = "job-row" }: { job: Job; showProject?: boolean; testid?: string } = $props();
  const folder = $derived(job.repoPath.replace(/\\/g, "/").replace(/\/+$/, "").split("/").pop() ?? "");
</script>

<button
  type="button"
  class="job {job.status}"
  class:current={app.activeRun === job.run}
  onclick={() => openJob(job.run)}
  title="{job.goal}: {JOB_WORDS[job.status]}"
  data-testid={testid}
  data-run={job.run}
>
  <span class="moon" aria-hidden="true"><Moon size={13} strokeWidth={2} /></span>
  <span class="body">
    <span class="goal">{job.goal}</span>
    <span class="meta">{#if showProject && folder}<span class="proj">{folder}</span> · {/if}<span class:needs={job.needsYou > 0}>{jobLine(job)}</span> · {ago(job.updated)}</span>
    <span class="sliver" aria-hidden="true"><span style:width="{Math.round(progressFrac(job) * 100)}%"></span></span>
  </span>
</button>

<style>
  .job {
    display: grid; grid-template-columns: 16px minmax(0, 1fr); gap: var(--s-2); width: 100%; padding: var(--s-2);
    border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-1); font: inherit; text-align: left; cursor: pointer;
  }
  .job:hover { background: var(--bg-3); }
  .job.current { background: var(--bg-4); }
  .job:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .moon { display: flex; padding-top: 2px; color: var(--text-3); }
  .working .moon { color: var(--accent-text); }
  .needs_you .moon, .plan .moon { color: var(--warn); }
  .done .moon { color: var(--success); }
  .body { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .goal { font-size: var(--fs-13); line-height: var(--lh-tight); overflow: hidden; text-overflow: ellipsis; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; }
  .meta { font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  /* Small amber text: mixed toward the text color so it passes contrast in the light theme too. */
  .needs { color: color-mix(in oklch, var(--warn) 78%, var(--text-1)); }
  .proj { color: var(--text-2); }
  .sliver { display: block; height: 2px; border-radius: 1px; background: var(--bg-4); overflow: hidden; }
  .sliver > span { display: block; height: 100%; background: var(--accent); }
  .done .sliver > span { background: var(--success); }
</style>
