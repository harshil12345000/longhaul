<!-- Right click menu around any content. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { ContextMenu } from "bits-ui";
  import MenuItems from "./MenuItems.svelte";
  import type { MenuEntry } from "./Menu.svelte";
  import { overlay } from "./overlay.svelte";
  let { items, children }: { items: MenuEntry[]; children: Snippet } = $props();
  let open = $state(false);
  $effect(() => {
    if (open) return overlay.hold();
  });
</script>

<ContextMenu.Root bind:open>
  <ContextMenu.Trigger class="rt-ctx-trigger">{@render children()}</ContextMenu.Trigger>
  <ContextMenu.Portal>
    <ContextMenu.Content class="rt-menu">
      <MenuItems {items} kind="context" />
    </ContextMenu.Content>
  </ContextMenu.Portal>
</ContextMenu.Root>

<style>
  :global(.rt-ctx-trigger) { display: contents; }
</style>
