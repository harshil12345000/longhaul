<!-- The five stages of a job as a small numbered path (tour.logic JOB_STAGES). The stage where a task is kept or
     undone draws both outcomes. Used by the tour's "What is a job?" step and the chat's job card. -->
<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import { JOB_STAGES } from "./tour.logic";

  let { testid }: { testid?: string } = $props();
</script>

<ol class="path" data-testid={testid}>
  {#each JOB_STAGES as s, i (s.lead)}
    <li>
      <span class="n" aria-hidden="true">{i + 1}</span>
      <div class="c">
        <p><strong>{s.lead}</strong> {s.text}</p>
        {#if s.fork}
          <span class="fork" aria-hidden="true">
            <span class="o kept"><Check size={11} strokeWidth={2.5} />check passes: kept</span>
            <span class="o undone"><Undo2 size={11} strokeWidth={2.25} />fails: undone</span>
          </span>
        {/if}
      </div>
    </li>
  {/each}
</ol>

<style>
  .path { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  li { position: relative; display: grid; grid-template-columns: 18px minmax(0, 1fr); gap: var(--s-3); padding-bottom: var(--s-2); }
  li:last-child { padding-bottom: 0; }
  /* the thin path joining the numbers */
  li:not(:last-child)::before { content: ""; position: absolute; left: 8.5px; top: 19px; bottom: 1px; width: 1px; background: var(--border-strong); }
  .n {
    display: grid; place-items: center; width: 18px; height: 18px; border-radius: 50%;
    border: 1px solid var(--border-strong); background: var(--bg-3); color: var(--text-1);
    font-family: var(--font-mono); font-size: 10px; line-height: 1;
  }
  .c { min-width: 0; padding-top: 1px; }
  p { margin: 0; font-size: var(--fs-12); line-height: 1.45; color: var(--text-2); }
  strong { font-weight: var(--w-medium); color: var(--text-1); }
  .fork { display: flex; flex-wrap: wrap; gap: var(--s-2); margin-top: var(--s-1); }
  .o { display: inline-flex; align-items: center; gap: 3px; padding: 0 var(--s-2); border-radius: var(--radius-xs); font-size: var(--fs-11); line-height: 18px; border: 1px solid var(--border-subtle); }
  .kept { color: var(--text-1); background: color-mix(in oklch, var(--success) 10%, transparent); }
  .kept :global(svg) { color: var(--success); }
  .undone { color: var(--text-2); background: var(--bg-3); }
</style>
