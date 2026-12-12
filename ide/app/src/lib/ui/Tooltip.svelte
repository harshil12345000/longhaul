<!-- Tooltip: 500 ms delay, instant within 1 s of another (needs a Tooltip.Provider, the shell mounts one).
     Text plus an optional key hint, 12 px, bg-4, no arrow. The trigger snippet must spread `props` on its element. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  export interface TooltipProps {
    text: string;
    keys?: string;
    side?: "top" | "right" | "bottom" | "left";
    trigger: Snippet<[Record<string, unknown>]>;
  }
</script>

<script lang="ts">
  import { Tooltip } from "bits-ui";
  import Kbd from "./Kbd.svelte";
  let { text, keys, side = "bottom", trigger }: TooltipProps = $props();
</script>

<Tooltip.Root>
  <Tooltip.Trigger>
    {#snippet child({ props })}{@render trigger(props)}{/snippet}
  </Tooltip.Trigger>
  <Tooltip.Portal>
    <Tooltip.Content {side} sideOffset={6} class="rt-tooltip">
      <span class="rt-tooltip-text">{text}</span>
      {#if keys}<Kbd {keys} size="sm" />{/if}
    </Tooltip.Content>
  </Tooltip.Portal>
</Tooltip.Root>

<style>
  :global(.rt-tooltip) {
    z-index: 60;
    display: flex;
    align-items: center;
    gap: var(--s-3);
    max-width: 320px;
    padding: var(--s-1) var(--s-3);
    min-height: 26px;
    font-size: var(--fs-12);
    color: var(--text-1);
    background: var(--bg-4);
    border-radius: var(--radius-sm);
    box-shadow: var(--shadow-overlay);
    animation: rt-tip-in var(--dur-fast) var(--ease-out);
  }
  :global(.rt-tooltip-text) { white-space: pre-line; }
  @keyframes rt-tip-in { from { opacity: 0; transform: translateY(2px); } }
</style>
