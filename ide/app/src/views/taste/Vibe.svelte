<!-- The vibe in your own words, plus a few chips. Agents read it before they touch anything visual or written. -->
<script lang="ts">
  import { Textarea } from "../../lib/ui";
  import { studio } from "./brief.svelte";
  import { VIBE_CHIPS } from "./style.logic";

  const doc = $derived(studio.doc);
  let text = $state("");
  let editing = false;
  $effect(() => {
    const v = doc?.vibe.text ?? "";
    if (!editing) text = v;
  });
</script>

<section class="vibe" data-testid="style-brief" aria-labelledby="vibe-title">
  <h3 id="vibe-title">Vibe</h3>
  <Textarea
    bind:value={text}
    label="The vibe, in your words"
    placeholder="For example: calm and trustworthy, like a good stationery shop. Nothing shouty."
    autosize
    maxRows={5}
    onfocus={() => (editing = true)}
    onblur={() => { editing = false; studio.setVibe(text.trim()); }}
    oninput={() => studio.setVibe(text)}
    data-testid="style-vibe"
  />
  <div class="chips" role="group" aria-label="Vibe words">
    {#each VIBE_CHIPS as c (c)}
      {@const on = doc?.vibe.chips.includes(c) ?? false}
      <button type="button" class="chip" class:on aria-pressed={on} onclick={() => studio.toggleChip(c)}>{c}</button>
    {/each}
  </div>
</section>

<style>
  .vibe { display: flex; flex-direction: column; gap: var(--s-3); min-width: 0; }
  h3 { margin: 0; font-size: var(--fs-13); font-weight: var(--w-strong); }
  .chips { display: flex; flex-wrap: wrap; gap: var(--s-2); }
  .chip {
    height: 26px; padding: 0 var(--s-3); border-radius: 13px; border: 1px solid var(--border-subtle);
    background: var(--bg-2); color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), border-color var(--dur-instant) var(--ease-out);
  }
  .chip:hover { border-color: var(--border-control); color: var(--text-1); }
  .chip.on { background: var(--accent-wash); border-color: var(--accent); color: var(--text-1); }
  .chip:focus-visible { outline: none; box-shadow: var(--focus-ring); }
</style>
