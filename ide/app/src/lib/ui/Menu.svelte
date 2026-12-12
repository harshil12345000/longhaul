<!-- Dropdown menu. Items are data; a `separator` item draws a line; `label` items are quiet group headings.
     The trigger snippet must spread `props` on a button. -->
<script module lang="ts">
  import type { Component, Snippet } from "svelte";
  export type MenuEntry =
    | {
        kind?: "item";
        label: string;
        keys?: string;
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        icon?: Component<any>;
        /** A leading component with props, for example a ProjectIcon. Wins over `icon`. */
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        lead?: { component: Component<any>; props: Record<string, unknown> };
        danger?: boolean;
        disabled?: boolean;
        /** Shows a check when true, an empty slot when false, nothing when undefined. */
        checked?: boolean;
        onSelect?: () => void;
        testid?: string;
      }
    | { kind: "separator" }
    | { kind: "label"; label: string };
  export interface MenuProps {
    items: MenuEntry[];
    trigger: Snippet<[Record<string, unknown>]>;
    align?: "start" | "center" | "end";
    side?: "top" | "right" | "bottom" | "left";
    open?: boolean;
  }
</script>

<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import MenuItems from "./MenuItems.svelte";
  import { overlay } from "./overlay.svelte";
  let { items, trigger, align = "start", side = "bottom", open = $bindable(false) }: MenuProps = $props();
  $effect(() => {
    if (open) return overlay.hold();
  });
</script>

<DropdownMenu.Root bind:open>
  <DropdownMenu.Trigger>
    {#snippet child({ props })}{@render trigger(props)}{/snippet}
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="rt-menu" {align} {side} sideOffset={4}>
      <MenuItems {items} kind="dropdown" />
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>
