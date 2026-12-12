<!-- Skill chips above the composer input: skills picked from `/` or Tools wait here and go in with the
     next message as their SKILL.md (bounded, secrets hidden). The transcript shows only "Skill: <name>". -->
<script lang="ts">
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import X from "@lucide/svelte/icons/x";
  import { ondemand } from "./ondemand.svelte";

  let { chatKey }: { chatKey: string } = $props();
  const chips = $derived(ondemand.of(chatKey).chips);
</script>

{#if chips.length}
  <div class="skills" aria-label="Skills for your next message">
    {#each chips as name (name)}
      <span class="skill" data-testid="skill-chip" title="The {name} skill goes in with your next message">
        <Sparkles size={12} aria-hidden="true" />
        <span class="t">Skill: {name}</span>
        <button type="button" aria-label="Remove skill {name}" onclick={() => ondemand.removeChip(chatKey, name)}><X size={12} /></button>
      </span>
    {/each}
  </div>
{/if}

<style>
  .skills { display: flex; flex-wrap: wrap; gap: var(--s-2); padding: 0 var(--s-1); }
  .skill {
    display: inline-flex; align-items: center; gap: var(--s-1); height: 26px; padding: 0 var(--s-1) 0 var(--s-2); max-width: 260px;
    border: 1px solid color-mix(in oklch, var(--accent) 45%, var(--border-subtle)); border-radius: var(--radius-sm); background: var(--accent-wash);
    font-size: var(--fs-12); color: var(--text-1);
  }
  .skill :global(svg) { color: var(--accent); flex: none; }
  .t { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .skill button { display: inline-grid; place-items: center; width: 20px; height: 20px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-2); cursor: pointer; }
  .skill button:hover { color: var(--text-1); background: var(--bg-3); }
  .skill button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
</style>
