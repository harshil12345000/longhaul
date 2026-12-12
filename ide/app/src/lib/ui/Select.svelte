<!-- Single choice select on bits-ui. Type-ahead, check on the right of the chosen item. -->
<script module lang="ts">
  export interface SelectItem {
    value: string;
    label: string;
    /** Quiet second line, for example the relative cost of a model. */
    hint?: string;
    disabled?: boolean;
  }
  export interface SelectProps {
    value?: string;
    items: SelectItem[];
    /** Accessible name; also shown above the trigger when `showLabel`. */
    label: string;
    showLabel?: boolean;
    placeholder?: string;
    size?: "sm" | "md";
    disabled?: boolean;
    onValueChange?: (value: string) => void;
    "data-testid"?: string;
  }
</script>

<script lang="ts">
  import { Select } from "bits-ui";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import { overlay } from "./overlay.svelte";

  let {
    value = $bindable(""),
    items,
    label,
    showLabel = false,
    placeholder = "Choose",
    size = "md",
    disabled = false,
    onValueChange,
    "data-testid": testid,
  }: SelectProps = $props();
  let open = $state(false);
  const current = $derived(items.find((i) => i.value === value));
  $effect(() => {
    if (open) return overlay.hold();
  });
</script>

<div class="sel">
  {#if showLabel}<span class="lab">{label}</span>{/if}
  <Select.Root type="single" bind:value bind:open {items} {disabled} onValueChange={(v) => onValueChange?.(v)}>
    <Select.Trigger class="rt-select {size}" aria-label={label} data-testid={testid}>
      <span class="val" class:placeholder={!current}>{current?.label ?? placeholder}</span>
      <ChevronDown size={14} aria-hidden="true" />
    </Select.Trigger>
    <Select.Portal>
      <Select.Content class="rt-menu" sideOffset={4} align="start">
        <Select.Viewport>
          {#each items as it (it.value)}
            <Select.Item value={it.value} label={it.label} disabled={it.disabled} class="rt-menu-item">
              {#snippet children({ selected })}
                <span class="rt-menu-text">
                  <span>{it.label}</span>
                  {#if it.hint}<span class="rt-menu-hint">{it.hint}</span>{/if}
                </span>
                {#if selected}<Check size={14} aria-hidden="true" />{/if}
              {/snippet}
            </Select.Item>
          {/each}
        </Select.Viewport>
      </Select.Content>
    </Select.Portal>
  </Select.Root>
</div>

<style>
  .sel { display: inline-flex; flex-direction: column; gap: var(--s-1); min-width: 0; }
  .lab { font-size: var(--fs-12); color: var(--text-2); font-weight: var(--w-medium); }
  :global(.rt-select) {
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-2);
    min-width: 120px;
    height: var(--control-height);
    padding: 0 var(--s-2) 0 var(--s-3);
    background: var(--bg-1);
    color: var(--text-1);
    border: 1px solid var(--border-control);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  :global(.rt-select.sm) { height: calc(var(--control-height) - 4px); min-width: 0; font-size: var(--fs-12); }
  :global(.rt-select:hover) { border-color: var(--text-3); }
  :global(.rt-select[data-state="open"]) { border-color: var(--accent); }
  :global(.rt-select[data-disabled]) { color: var(--text-disabled); border-color: var(--border-subtle); cursor: default; }
  .val { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .val.placeholder { color: var(--text-3); }
</style>
