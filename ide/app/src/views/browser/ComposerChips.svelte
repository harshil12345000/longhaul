<!-- Quotes from the browser pane waiting above the composer input: one removable pill per picked
     element or annotated screenshot, at most five. Hover or focus shows the picture and the snippet. On send
     the composer turns them into text before the message (composerRefs.logic.ts withRefs). -->
<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import SquareMousePointer from "@lucide/svelte/icons/square-mouse-pointer";
  import Highlighter from "@lucide/svelte/icons/highlighter";
  import { composerRefs, MAX_REFS } from "../../lib/state/composerRefs.svelte";
</script>

<ul class="refs" aria-label="Quoted from the browser ({composerRefs.items.length} of {MAX_REFS})">
  {#each composerRefs.items as r (r.id)}
    <li class="ref" data-testid="composer-chip">
      <span class="pill" tabindex="0" role="button" aria-describedby="ref-tip-{r.id}">
        {#if r.kind === "annotation"}<Highlighter size={12} aria-hidden="true" />{:else}<SquareMousePointer size={12} aria-hidden="true" />{/if}
        <span class="lbl">{r.label}</span>
      </span>
      <button type="button" class="x" aria-label="Remove the quote {r.label}" onclick={() => composerRefs.remove(r.id)}><X size={12} /></button>
      <div class="tip" role="tooltip" id="ref-tip-{r.id}">
        {#if r.png}<img src="data:image/png;base64,{r.png}" alt="" />{/if}
        {#if r.kind === "element"}
          <p class="mono sel">{r.selector}</p>
          {#if r.snippet}<pre class="mono">{r.snippet.length > 280 ? `${r.snippet.slice(0, 279)}…` : r.snippet}</pre>{/if}
        {:else if r.note}
          <p>{r.note}</p>
        {/if}
        <p class="url mono">{r.url}</p>
      </div>
    </li>
  {/each}
</ul>

<style>
  .refs { display: flex; flex-wrap: wrap; gap: var(--s-2); margin: 0; padding: var(--s-2) var(--s-3) 0; list-style: none; }
  .ref { position: relative; display: inline-flex; align-items: center; max-width: 100%; height: 26px; border: 1px solid var(--border-subtle); border-radius: 13px; background: var(--bg-2); color: var(--text-1); font-size: var(--fs-12); }
  .pill { display: inline-flex; align-items: center; gap: var(--s-1); min-width: 0; height: 100%; padding: 0 var(--s-1) 0 var(--s-3); border-radius: 13px 0 0 13px; cursor: default; }
  .pill :global(svg) { color: var(--accent); flex: none; }
  .pill:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .lbl { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 280px; font-family: var(--font-mono); font-size: var(--fs-11); }
  .x { display: inline-grid; place-items: center; width: 22px; height: 22px; margin-right: 2px; border: 0; border-radius: 50%; background: none; color: var(--text-3); cursor: pointer; }
  .x:hover { background: var(--bg-4); color: var(--text-1); }
  .x:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .tip {
    position: absolute; left: 0; bottom: calc(100% + 6px); z-index: 20; display: none; width: 320px; max-width: 70vw; padding: var(--s-2);
    border: 1px solid var(--border-strong); border-radius: var(--radius-md); background: var(--bg-1); box-shadow: 0 8px 28px rgb(0 0 0 / 0.28);
  }
  .ref:hover .tip, .pill:focus-visible ~ .tip { display: block; }
  .tip img { display: block; max-width: 100%; max-height: 140px; margin-bottom: var(--s-2); border-radius: var(--radius-xs); border: 1px solid var(--border-subtle); background: var(--bg-0); }
  .tip p { margin: 0 0 var(--s-1); color: var(--text-2); font-size: var(--fs-12); overflow-wrap: anywhere; }
  .tip .sel { color: var(--text-1); }
  .tip .url { color: var(--text-3); margin: 0; }
  .tip pre { margin: 0 0 var(--s-1); padding: var(--s-2); max-height: 110px; overflow: hidden; white-space: pre-wrap; overflow-wrap: anywhere; border-radius: var(--radius-xs); background: var(--bg-0); color: var(--text-2); font-size: var(--fs-11); }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); }
</style>
