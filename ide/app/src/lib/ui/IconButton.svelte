<!-- Square icon-only button. `label` is required: it is the accessible name and the tooltip text. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  export interface IconButtonProps extends HTMLButtonAttributes {
    label: string;
    /** Shortcut shown in the tooltip, for example "Ctrl+B". */
    keys?: string;
    size?: "sm" | "md";
    /** Shows the pressed (toggled on) state. */
    active?: boolean;
    /** Wrap in a Tooltip. Default true. */
    tooltip?: boolean;
    tooltipSide?: "top" | "right" | "bottom" | "left";
    children: Snippet;
  }
</script>

<script lang="ts">
  import Tooltip from "./Tooltip.svelte";
  let {
    label,
    keys,
    size = "md",
    active = false,
    tooltip = true,
    tooltipSide = "bottom",
    type = "button",
    children,
    class: cls = "",
    ...rest
  }: IconButtonProps = $props();
</script>

{#snippet button(props: Record<string, unknown>)}
  <button {...props} {type} class="ib {size} {cls}" class:active aria-label={label} aria-pressed={active || undefined} {...rest}>
    {@render children()}
  </button>
{/snippet}

{#if tooltip}
  <Tooltip text={label} {keys} side={tooltipSide}>
    {#snippet trigger(props)}{@render button(props)}{/snippet}
  </Tooltip>
{:else}
  {@render button({})}
{/if}

<style>
  .ib {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: var(--control-height);
    height: var(--control-height);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out);
  }
  .ib.sm { width: calc(var(--control-height) - 6px); height: calc(var(--control-height) - 6px); }
  .ib:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .ib:active:not(:disabled) { background: var(--bg-4); }
  .ib.active { background: var(--bg-4); color: var(--text-1); }
  .ib:disabled { color: var(--text-disabled); cursor: default; }
</style>
