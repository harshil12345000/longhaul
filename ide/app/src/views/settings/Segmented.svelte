<!-- A small group of choices where exactly one is on: theme, density, tab width. Arrow keys move and choose. -->
<script lang="ts">
  import type { Component } from "svelte";

  interface Item {
    value: string;
    label: string;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    icon?: Component<any>;
  }
  interface Props {
    items: Item[];
    value: string;
    label: string;
    onchange: (value: string) => void;
    "data-testid"?: string;
  }
  let { items, value, label, onchange, "data-testid": testid }: Props = $props();
  let group: HTMLDivElement | undefined = $state();

  function keydown(e: KeyboardEvent) {
    const i = items.findIndex((it) => it.value === value);
    let n = -1;
    if (e.key === "ArrowRight" || e.key === "ArrowDown") n = (i + 1) % items.length;
    else if (e.key === "ArrowLeft" || e.key === "ArrowUp") n = (i - 1 + items.length) % items.length;
    if (n < 0) return;
    e.preventDefault();
    onchange(items[n].value);
    group?.querySelectorAll<HTMLElement>('[role="radio"]')[n]?.focus();
  }
</script>

<div class="seg" role="radiogroup" aria-label={label} bind:this={group} tabindex="-1" onkeydown={keydown} data-testid={testid}>
  {#each items as it (it.value)}
    {@const on = it.value === value}
    <button type="button" role="radio" aria-checked={on} tabindex={on ? 0 : -1} class:on onclick={() => onchange(it.value)} data-value={it.value}>
      {#if it.icon}{@const Icon = it.icon}<Icon size={14} strokeWidth={1.75} aria-hidden="true" />{/if}
      <span>{it.label}</span>
    </button>
  {/each}
</div>

<style>
  .seg:focus-visible { box-shadow: none; }
  .seg { display: inline-flex; gap: 2px; padding: 2px; background: var(--bg-1); border: 1px solid var(--border-control); border-radius: var(--radius-sm); }
  button {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    height: calc(var(--control-height) - 6px);
    padding: 0 var(--s-3);
    border: 0;
    border-radius: calc(var(--radius-sm) - 2px);
    background: transparent;
    color: var(--text-2);
    font-weight: var(--w-medium);
    white-space: nowrap;
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out);
  }
  button:hover { color: var(--text-1); background: var(--bg-3); }
  button.on { background: var(--bg-4); color: var(--text-1); box-shadow: var(--highlight-top); }
  button:focus-visible { position: relative; z-index: 1; }
</style>
