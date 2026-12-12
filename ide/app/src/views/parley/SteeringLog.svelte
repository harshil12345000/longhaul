<!-- The steering log: what triggered each proposal, what it proposed, the kernel's verdict and the fuel it spent. -->
<script lang="ts">
  import type { SteerEntry } from "../../lib/ipc/gen";
  import { Chip, Tabs, Why } from "../../lib/ui";
  import { fmtClock, fuelSpent, opWords, triggerWords } from "../job/job.logic";
  import { parley } from "./parley.svelte";
  import { advanced } from "../job/advanced.svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let { entries, titleOf = (x: string) => x }: { entries: SteerEntry[]; titleOf?: (oid: string) => string } = $props();
  const words = (e: SteerEntry) => e.proposal.ops.map((op) => opWords(op, titleOf)).join("; ");
  const shown = $derived(
    [...entries].reverse().filter((e) => parley.filter === "all" || (parley.filter === "applied") === (e.verdict.type === "applied")),
  );
  const applied = $derived(entries.filter((e) => e.verdict.type === "applied").length);
</script>

<section class="log" data-testid="steering-log" aria-label="Course corrections">
  <header>
    <h2>Course corrections <span class="count">{entries.length}</span></h2>
    <Tabs variant="pills" label="Filter course corrections" bind:value={parley.filter}
      items={[{ id: "all", label: "All" }, { id: "applied", label: "Applied", count: applied }, { id: "rejected", label: "Not applied", count: entries.length - applied }]} />
  </header>
  {#if shown.length === 0}
    <p class="none">{entries.length ? "Nothing matches this filter." : "Nothing surprising so far. Small reorderings are free and not listed."}</p>
  {:else}
    <ol>
      {#each shown as e (e.seq)}
        {@const ok = e.verdict.type === "applied"}
        {@const fuel = fuelSpent(e.proposal.ops, ok)}
        {@const open = parley.expanded === e.seq}
        <li class:rejected={!ok}>
          <button class="row" aria-expanded={open} onclick={() => (parley.expanded = open ? null : e.seq)} data-testid="steer-row">
            <ChevronRight size={12} class={open ? "chev open" : "chev"} aria-hidden="true" />
            <span class="seq mono">{advanced.on ? e.seq : ""}</span>
            <span class="trig" title={triggerWords(e.trigger, titleOf)}>{triggerWords(e.trigger, titleOf)}</span>
            <span class="what" title={words(e)}>{words(e)}</span>
            <Chip tone={ok ? "verified" : "danger"}>{ok ? "Applied" : "Not applied"}</Chip>
            <span class="fuel mono" title="Taken from the course correction budget">{fuel ? `${fuel} from budget` : "free"}</span>
          </button>
          {#if open}
            <div class="more">
              <p>{e.proposal.rationale}</p>
              <span><Why label="Why did this happen?" reason="{triggerWords(e.trigger, titleOf)}. {e.proposal.rationale}" advanced="Ledger step {e.seq}" /></span>
              {#if e.verdict.type === "rejected"}<p class="reason"><b>Why Longhaul said no:</b> {e.verdict.reason}</p>{/if}
              <p class="quiet mono">{fmtClock(e.ts)}</p>
            </div>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  .log { display: flex; flex-direction: column; min-height: 0; border-top: 1px solid var(--border-subtle); background: var(--bg-1); }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); padding: var(--s-2) var(--s-5); flex: none; }
  h2 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); display: flex; gap: var(--s-2); align-items: baseline; }
  .count { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); font-weight: var(--w-regular); }
  .none { margin: 0; padding: var(--s-2) var(--s-5) var(--s-4); color: var(--text-3); font-size: var(--fs-12); }
  ol { list-style: none; margin: 0; padding: 0 var(--s-3) var(--s-3); overflow: auto; flex: 1; min-height: 0; }
  .row {
    display: grid; grid-template-columns: 12px 28px minmax(110px, 0.8fr) minmax(0, 2fr) auto 92px; align-items: center; gap: var(--s-3);
    width: 100%; min-height: var(--row-height); padding: 3px var(--s-2); border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-1); font: inherit; font-size: var(--fs-12); text-align: left; cursor: pointer;
  }
  .row:hover { background: var(--bg-3); }
  .row:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .row :global(.chev) { color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }
  .row :global(.chev.open) { transform: rotate(90deg); }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); }
  .seq { color: var(--text-3); text-align: right; }
  .trig { color: var(--text-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .what { color: var(--text-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .rejected .what { color: var(--text-2); }
  .fuel { color: var(--text-3); text-align: right; }
  .more { padding: var(--s-1) var(--s-3) var(--s-3) 60px; display: flex; flex-direction: column; gap: var(--s-1); font-size: var(--fs-12); color: var(--text-2); line-height: var(--lh-prose); }
  .more p { margin: 0; }
  .reason b { color: var(--text-1); font-weight: var(--w-medium); }
  .quiet { color: var(--text-3); }
  @container team (max-width: 640px) { .row { grid-template-columns: 12px 28px minmax(0, 1fr) auto; } .trig, .fuel { display: none; } }
</style>
