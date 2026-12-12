<!-- Internal: renders MenuEntry rows for Menu and ContextMenu. -->
<script lang="ts">
  import { ContextMenu, DropdownMenu } from "bits-ui";
  import Check from "@lucide/svelte/icons/check";
  import Kbd from "./Kbd.svelte";
  import type { MenuEntry } from "./Menu.svelte";
  let { items, kind }: { items: MenuEntry[]; kind: "dropdown" | "context" } = $props();
  const M = $derived(kind === "dropdown" ? DropdownMenu : ContextMenu);
</script>

{#each items as it, i (i)}
  {#if it.kind === "separator"}
    <M.Separator class="rt-menu-sep" />
  {:else if it.kind === "label"}
    <div class="rt-menu-label">{it.label}</div>
  {:else}
    <M.Item class="rt-menu-item {it.danger ? 'danger' : ''}" disabled={it.disabled} onSelect={() => it.onSelect?.()} data-testid={it.testid}>
      {#if it.lead}
        <it.lead.component {...it.lead.props} />
      {/if}
      {#if it.checked !== undefined}
        <span class="slot">{#if it.checked}<Check size={14} aria-hidden="true" />{/if}</span>
      {:else if it.icon}
        <it.icon size={14} aria-hidden="true" />
      {/if}
      <span class="rt-menu-text"><span>{it.label}</span></span>
      {#if it.keys}<Kbd keys={it.keys} size="sm" />{/if}
    </M.Item>
  {/if}
{/each}

<style>
  .slot { width: 14px; display: inline-flex; color: var(--text-2); }
</style>
