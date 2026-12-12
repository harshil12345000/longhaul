<!-- What happened, as plain sentences with times, newest first. The default right column of a job. -->
<script lang="ts">
  import type { RunView } from "../../lib/ipc/gen";
  import { Skeleton, Why } from "../../lib/ui";
  import { app } from "../../lib/state/app.svelte";
  import { jobs } from "../../lib/state/jobs.svelte";
  import { queue } from "../review/queue.svelte";
  import Sunrise from "@lucide/svelte/icons/sunrise";
  import { hhmm, timelineCounts, timelineRows, type TimelineKind } from "./job.logic";
  import { runs } from "./store.svelte";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import Compass from "@lucide/svelte/icons/compass";
  import User from "@lucide/svelte/icons/user";
  import Dot from "@lucide/svelte/icons/dot";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";

  let { view }: { view: RunView } = $props();
  // Refetch the records whenever the job moves (the kernel pushes the view; no polling).
  $effect(() => {
    void view.last_seq;
    void runs.loadRecords();
  });
  const recs = $derived(runs.recordsRun === view.summary.run ? runs.records.filter((r) => r.seq <= view.last_seq) : []);
  const rows = $derived(timelineRows(recs, view.obligations));
  // Kept and thrown away come from the jobs store (the same records every screen counts); a replay is not a job.
  const job = $derived(jobs.byRun(view.summary.run));
  const counts = $derived(job && !runs.isReplay ? { kept: job.kept, thrown: job.thrown } : timelineCounts(rows));
  let filter = $state<"all" | TimelineKind>("all");
  const shown = $derived([...rows].reverse().filter((r) => filter === "all" || r.kind === filter));
  const CHIPS: Array<{ id: "all" | TimelineKind; label: string }> = [
    { id: "all", label: "Everything" }, { id: "kept", label: "Kept" }, { id: "thrown", label: "Thrown away" }, { id: "waited", label: "Waited" }, { id: "course", label: "Course corrections" },
  ];
  // The morning digest lives in the Inbox; this opens it with the summary showing.
  function openDigest() {
    queue.sinceOpen = true;
    app.open("review");
  }
  const ICON = { kept: CircleCheck, thrown: CircleX, waited: Hourglass, course: Compass, you: User, work: Dot, blocked: ShieldAlert };
</script>

<section class="tl" data-testid="night-timeline" aria-label="What happened">
  <header>
    <h3>What happened</h3>
    <p class="count" aria-live="polite"><b>{counts.kept}</b> kept, <b>{counts.thrown}</b> thrown away</p>
  </header>
  {#if !runs.isReplay && rows.length}
    <button class="digest" onclick={openDigest} data-testid="open-digest"><Sunrise size={13} aria-hidden="true" />Morning summary: what landed, what changed, what needs you<span class="go">Open in Inbox</span></button>
  {/if}
  <div class="chips" role="group" aria-label="Show">
    {#each CHIPS as c (c.id)}
      <button class="chip" class:on={filter === c.id} aria-pressed={filter === c.id} onclick={() => (filter = c.id)}>{c.label}</button>
    {/each}
  </div>
  {#if runs.recordsRun !== view.summary.run}
    <Skeleton lines={5} />
  {:else if shown.length === 0}
    <p class="none">{rows.length ? "Nothing of this kind yet." : view.summary.status === "finished" || view.summary.status === "stopped" ? "No steps were recorded for this job." : "Nothing has happened yet. Steps show up here as the agents work."}</p>
  {:else}
    <ol>
      {#each shown as r (r.seq)}
        {@const Ico = ICON[r.kind]}
        <li class={r.kind} data-testid="timeline-row">
          <span class="t">{hhmm(r.ts)}</span>
          <span class="ic"><Ico size={13} aria-hidden="true" /></span>
          <span class="x">{r.text}{#if r.why}<span class="why"><Why reason={r.why} advanced="Ledger step {r.seq}" /></span>{/if}</span>
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  .tl { display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-4); min-height: 0; }
  header { display: flex; align-items: baseline; justify-content: space-between; gap: var(--s-3); }
  h3 { margin: 0; font-size: var(--fs-13); font-weight: var(--w-strong); }
  .count { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .count b { color: var(--text-1); font-weight: var(--w-medium); font-variant-numeric: tabular-nums; }
  .chips { display: flex; gap: var(--s-1); flex-wrap: wrap; }
  .chip { height: 24px; padding: 0 var(--s-3); border: 1px solid var(--border-subtle); border-radius: 12px; background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .chip:hover { background: var(--bg-3); }
  .chip.on { background: var(--bg-4); color: var(--text-1); border-color: var(--border-strong); }
  .chip:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .none { margin: 0; color: var(--text-3); font-size: var(--fs-12); }
  ol { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  li { display: grid; grid-template-columns: 40px 16px minmax(0, 1fr); gap: var(--s-2); align-items: baseline; padding: 4px 0; font-size: var(--fs-13); }
  .t { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .ic { display: flex; align-self: center; color: var(--text-3); }
  .kept .ic { color: var(--success); }
  .thrown .ic { color: var(--danger); }
  .waited .ic { color: var(--info); }
  .you .ic { color: var(--warn); }
  .blocked .ic { color: var(--danger); }
  .why { margin-left: var(--s-2); font-size: var(--fs-12); }
  .digest { display: flex; align-items: center; gap: var(--s-2); width: 100%; padding: var(--s-2) var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-2); color: var(--text-2); font: inherit; font-size: var(--fs-12); text-align: left; cursor: pointer; }
  .digest:hover { background: var(--bg-3); color: var(--text-1); }
  .digest:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .digest :global(svg) { color: var(--text-3); flex: none; }
  .digest .go { margin-left: auto; color: var(--text-1); font-weight: var(--w-medium); white-space: nowrap; }
  .x { line-height: var(--lh-ui); overflow-wrap: anywhere; }
  .work .x { color: var(--text-2); }
</style>
