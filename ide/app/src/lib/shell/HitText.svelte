<!-- Text with the search query marked (chat search results). Marks are a quiet fill, never a colour alone. -->
<script lang="ts">
  import { hitRanges } from "./chatSearch.logic";
  import { segments } from "./palette.logic";

  let { text, query }: { text: string; query: string } = $props();
  const parts = $derived(segments(text, hitRanges(text, query)));
</script>

{#each parts as p, i (i)}{#if p.hit}<mark class="hit">{p.text}</mark>{:else}{p.text}{/if}{/each}

<style>
  .hit { background: color-mix(in oklch, var(--accent) 22%, transparent); color: var(--text-1); border-radius: 2px; padding: 0 1px; }
</style>
