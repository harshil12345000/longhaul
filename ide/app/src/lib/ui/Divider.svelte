<!-- 1 px divider, horizontal or vertical, with an optional quiet label. -->
<script lang="ts">
  let { vertical = false, label }: { vertical?: boolean; label?: string } = $props();
</script>

{#if label && !vertical}
  <div class="labelled" role="separator"><span>{label}</span></div>
{:else}
  <div class="div" class:vertical role="separator" aria-orientation={vertical ? "vertical" : "horizontal"}></div>
{/if}

<style>
  .div { height: 1px; background: var(--border-subtle); flex: none; }
  .div.vertical { width: 1px; height: auto; align-self: stretch; }
  .labelled { display: flex; align-items: center; gap: var(--s-3); font-size: var(--fs-12); color: var(--text-3); }
  .labelled::before, .labelled::after { content: ""; flex: 1; height: 1px; background: var(--border-subtle); }
</style>
