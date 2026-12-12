<!-- Sidebar: every dimension of style and how sure we are about it in the current scope. Click one to see only its
     principles. -->
<script lang="ts">
  import { studio } from "./brief.svelte";
  import { CONFIDENCE_WORDS, DIMENSIONS, dimensionConfidence } from "./style.logic";

  const ps = $derived(studio.shown.map((x) => x.p));
  const stopped = $derived(studio.state?.project.stopped ?? []);
</script>

<div class="dims" data-testid="style-dimensions">
  <p class="sum">Style is more than corners. Here is what we know for <b>{studio.scopeLabel.toLowerCase()}</b>.</p>
  <ul>
    {#each DIMENSIONS as d (d.id)}
      {@const c = dimensionConfidence(ps, d.id)}
      {@const n = ps.filter((p) => p.dimension === d.id).length}
      <li>
        <button
          type="button"
          class="row"
          class:cur={studio.filter === d.id}
          aria-pressed={studio.filter === d.id}
          onclick={() => { studio.tab = "brief"; studio.filter = studio.filter === d.id ? null : d.id; }}
        >
          <span class="meter m-{c ?? 'none'}" aria-hidden="true"><i></i><i></i><i></i></span>
          <span class="txt">
            <span class="lab">{d.label}</span>
            <span class="hint">{d.hint}</span>
          </span>
          <span class="st">
            {#if stopped.includes(d.id)}Not asking{:else if c}{CONFIDENCE_WORDS[c]}{:else}Not yet{/if}
            {#if n}<span class="n">{n}</span>{/if}
          </span>
        </button>
      </li>
    {/each}
  </ul>
</div>

<style>
  .sum { margin: 0; padding: 0 var(--s-4) var(--s-3); font-size: var(--fs-12); color: var(--text-3); }
  .sum b { color: var(--text-2); font-weight: var(--w-medium); }
  ul { list-style: none; margin: 0; padding: 0 var(--s-2); display: flex; flex-direction: column; gap: 1px; }
  .row {
    display: grid; grid-template-columns: 14px minmax(0, 1fr) auto; gap: var(--s-2); align-items: center; width: 100%;
    padding: var(--s-2); border: 0; border-radius: var(--radius-sm); background: none;
    color: inherit; font: inherit; text-align: left; cursor: pointer;
  }
  .row:hover { background: var(--bg-3); }
  .row.cur { background: var(--bg-4); }
  .row:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .meter { display: flex; gap: 2px; align-items: flex-end; height: 12px; }
  .meter i { width: 3px; border-radius: 1px; background: var(--bg-4); }
  .meter i:nth-child(1) { height: 6px; }
  .meter i:nth-child(2) { height: 9px; }
  .meter i:nth-child(3) { height: 12px; }
  .m-guess i:nth-child(1), .m-likely i:nth-child(-n + 2), .m-sure i { background: var(--text-2); }
  .m-sure i { background: var(--success); }
  .txt { display: flex; flex-direction: column; min-width: 0; }
  .lab { font-size: var(--fs-13); color: var(--text-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hint { font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .st { display: inline-flex; align-items: center; gap: var(--s-1); font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; }
  .n { font-family: var(--font-mono); color: var(--text-2); }
</style>
