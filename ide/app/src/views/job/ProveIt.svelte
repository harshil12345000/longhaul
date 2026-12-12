<!-- Prove it: the check's stored output from before the work (it failed on the starting code, as a real check
     must) and then from after (it passes). Used under a done task in the tree and in the Inspector. -->
<script lang="ts">
  import type { RunView } from "../../lib/ipc/gen";
  import { Skeleton } from "../../lib/ui";
  import { fmtDuration, shortHash } from "./job.logic";
  import { runs } from "./store.svelte";

  let { view, oid }: { view: RunView; oid: string } = $props();
  const ob = $derived(view.obligations.find((o) => o.obligation.id === oid)?.obligation ?? null);
  const loaded = $derived(runs.recordsRun === view.summary.run);
  const recs = $derived(loaded ? runs.records.filter((r) => r.seq <= view.last_seq) : []);
  $effect(() => {
    void view.last_seq;
    void runs.loadRecords();
  });

  /** The failing run on the starting code, stored when the plan was checked. */
  const before = $derived.by(() => {
    const r = recs.find((x) => x.event.type === "oracle_run" && x.event.oid === oid && x.event.phase === "admission" && x.event.exit_code !== 0);
    return r && r.event.type === "oracle_run" ? r.event : null;
  });
  /** The last passing run. */
  const after = $derived.by(() => {
    const ok = recs.filter((r) => r.event.type === "oracle_run" && r.event.oid === oid && r.event.exit_code === 0);
    const last = ok[ok.length - 1]?.event;
    return last && last.type === "oracle_run" ? last : null;
  });
</script>

<div class="proof" data-testid="proof">
  <div class="pc">
    <span class="pl">Before the work</span>
    {#if ob?.oracle.admission?.red_on_base}
      <p class="bad">Failed on the starting code{ob.oracle.admission.base_commit ? ` (${shortHash(ob.oracle.admission.base_commit)})` : ""}, as a real check must.</p>
      {#if before}<pre data-testid="proof-before">{before.output}</pre>
      {:else if !loaded}<Skeleton lines={2} />
      {:else}<p class="quiet">The failing output was not stored for this check.</p>{/if}
    {:else}
      <p class="quiet">No record of this check failing first.</p>
    {/if}
  </div>
  <div class="pc">
    <span class="pl">After the work</span>
    {#if after}
      <p class="good">Passes{after.duration_ms ? ` in ${fmtDuration(after.duration_ms)}` : ""}</p>
      <pre data-testid="proof-after">{after.output}</pre>
    {:else if !loaded}<Skeleton lines={2} />
    {:else}<p class="quiet">No stored output for this check.</p>{/if}
  </div>
</div>

<style>
  .proof { display: flex; flex-direction: column; gap: var(--s-2); margin-top: var(--s-1); font-size: var(--fs-12); }
  .pc { display: flex; flex-direction: column; gap: var(--s-1); padding: var(--s-2) var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-2); min-width: 0; }
  .pl { font-size: var(--fs-11); color: var(--text-3); }
  p { margin: 0; line-height: var(--lh-ui); }
  .bad { color: var(--danger); }
  .good { color: var(--success); }
  .quiet { color: var(--text-3); }
  pre { margin: 0; max-height: 160px; overflow: auto; font-family: var(--font-mono); font-size: var(--fs-11); line-height: var(--lh-code); white-space: pre-wrap; overflow-wrap: anywhere; color: var(--text-2); user-select: text; }
</style>
