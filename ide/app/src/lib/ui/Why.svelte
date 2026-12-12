<!-- "Why?" link for every automatic decision (nothing hidden). Opens a small popover with
     the reason in plain words, optional evidence links, and an optional raw block shown only when
     "Show advanced detail" is on. -->
<script module lang="ts">
  export interface WhyProps {
    reason: string;
    evidence?: Array<{ label: string; href?: string; onclick?: () => void }>;
    /** Raw detail (ids, numbers, JSON) for advanced users. */
    advanced?: string;
    /** Link text, default "Why?". */
    label?: string;
  }
</script>

<script lang="ts">
  import { Popover } from "bits-ui";
  import { prefs } from "../state/prefs.svelte";
  import { overlay } from "./overlay.svelte";
  let { reason, evidence = [], advanced, label = "Why?" }: WhyProps = $props();
  let open = $state(false);
  $effect(() => {
    if (open) return overlay.hold();
  });
</script>

<Popover.Root bind:open>
  <Popover.Trigger class="rt-why" data-testid="why-link">{label}</Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class="rt-why-pop" sideOffset={6} align="start" data-testid="why-popover">
      <p class="rt-why-reason">{reason}</p>
      {#if evidence.length}
        <ul class="rt-why-ev">
          {#each evidence as e, i (i)}
            <li>
              {#if e.href}<a href={e.href} target="_blank" rel="noopener noreferrer">{e.label}</a>
              {:else if e.onclick}<button type="button" onclick={() => { open = false; e.onclick?.(); }}>{e.label}</button>
              {:else}{e.label}{/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if advanced && prefs.advanced}<pre class="rt-why-raw">{advanced}</pre>{/if}
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>

<style>
  :global(.rt-why) {
    display: inline;
    padding: 0;
    border: 0;
    background: transparent;
    font: inherit;
    font-size: var(--fs-12);
    color: var(--text-2);
    text-decoration: underline dotted;
    text-underline-offset: 3px;
    cursor: help;
  }
  :global(.rt-why:hover) { color: var(--text-1); }
  :global(.rt-why-pop) {
    z-index: 55;
    max-width: 340px;
    padding: var(--s-3) var(--s-4);
    background: var(--bg-3);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-overlay);
    font-size: var(--fs-12);
    color: var(--text-1);
    line-height: var(--lh-prose);
    animation: rt-menu-in var(--dur-base) var(--ease-out);
    outline: none;
  }
  :global(.rt-why-reason) { margin: 0; text-wrap: pretty; }
  :global(.rt-why-ev) { margin: var(--s-2) 0 0; padding-left: var(--s-5); color: var(--text-2); }
  :global(.rt-why-ev a), :global(.rt-why-ev button) { color: var(--text-1); text-decoration: underline; background: none; border: 0; padding: 0; font: inherit; cursor: pointer; }
  :global(.rt-why-raw) {
    margin: var(--s-2) 0 0; padding: var(--s-2); max-height: 160px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere;
    font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); background: var(--bg-1); border-radius: var(--radius-sm);
  }
</style>
