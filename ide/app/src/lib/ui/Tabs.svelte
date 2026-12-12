<!-- Tab strip with keyboard arrows. Active tab: 2 px accent top edge. Overflow scrolls, never wraps.
     Render the panel yourself from `value`, or pass `panel` to get role="tabpanel" wiring. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  export interface TabItem {
    id: string;
    label: string;
    /** Unsaved changes dot. */
    dirty?: boolean;
    /** Count badge. */
    count?: number;
    closable?: boolean;
    testid?: string;
  }
  export interface TabsProps {
    items: TabItem[];
    value?: string;
    label: string;
    variant?: "strip" | "pills";
    onclose?: (id: string) => void;
    onchange?: (id: string) => void;
    panel?: Snippet<[string]>;
  }
</script>

<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  let { items, value = $bindable(items[0]?.id ?? ""), label, variant = "strip", onclose, onchange, panel }: TabsProps = $props();
  const uid = $props.id();
  let list: HTMLDivElement | undefined = $state();

  function select(id: string) {
    value = id;
    onchange?.(id);
  }
  function keydown(e: KeyboardEvent) {
    const i = items.findIndex((t) => t.id === value);
    let n = -1;
    if (e.key === "ArrowRight") n = (i + 1) % items.length;
    else if (e.key === "ArrowLeft") n = (i - 1 + items.length) % items.length;
    else if (e.key === "Home") n = 0;
    else if (e.key === "End") n = items.length - 1;
    if (n < 0) return;
    e.preventDefault();
    select(items[n].id);
    list?.querySelectorAll<HTMLElement>('[role="tab"]')[n]?.focus();
  }
</script>

<div class="tabs {variant}" role="tablist" aria-label={label} bind:this={list} tabindex="-1" onkeydown={keydown}>
  {#each items as t (t.id)}
    <div class="tab" role="presentation" class:active={t.id === value}>
      <button
        type="button"
        role="tab"
        id="{uid}-{t.id}"
        aria-selected={t.id === value}
        aria-controls={panel ? `${uid}-${t.id}-panel` : undefined}
        tabindex={t.id === value ? 0 : -1}
        data-testid={t.testid}
        onclick={() => select(t.id)}
        onauxclick={(e) => e.button === 1 && t.closable && onclose?.(t.id)}
        onkeydown={(e) => e.key === "Delete" && t.closable && onclose?.(t.id)}
        aria-keyshortcuts={t.closable ? "Delete" : undefined}
      >
        <span class="label">{t.label}</span>
        {#if t.count}<span class="count">{t.count}</span>{/if}
        {#if t.dirty}<span class="dirty" aria-label="unsaved changes"></span>{/if}
        {#if t.closable}
          <!-- Pointer affordance only; keyboard users press Delete on the tab. -->
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <span class="close" aria-hidden="true" title="Close" onclick={(e) => { e.stopPropagation(); onclose?.(t.id); }}><X size={12} /></span>
        {/if}
      </button>
    </div>
  {/each}
</div>
{#if panel}
  <div role="tabpanel" id="{uid}-{value}-panel" aria-labelledby="{uid}-{value}" class="panel">{@render panel(value)}</div>
{/if}

<style>
  .tabs { display: flex; align-items: stretch; overflow-x: auto; overflow-y: hidden; scrollbar-width: none; min-width: 0; }
  .tabs:focus-visible { box-shadow: none; }
  .tab { position: relative; display: flex; align-items: center; flex: none; }
  .tab > button[role="tab"] {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: 100%;
    padding: 0 var(--s-4);
    border: 0;
    background: transparent;
    color: var(--text-3);
    font-weight: var(--w-medium);
    white-space: nowrap;
    cursor: pointer;
  }
  .tab > button[role="tab"]:hover { color: var(--text-1); }
  .label { max-width: 220px; overflow: hidden; text-overflow: ellipsis; }
  .count { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: var(--radius-xs); padding: 0 var(--s-1); }
  .dirty { width: 6px; height: 6px; border-radius: 50%; background: var(--text-2); }
  .close { display: inline-flex; align-items: center; justify-content: center; width: 18px; height: 18px; margin: 0 calc(var(--s-2) * -1) 0 0; padding: 0; border: 0; border-radius: var(--radius-xs); background: transparent; color: var(--text-3); cursor: pointer; opacity: 0; }
  .tab:hover .close, .tab.active .close { opacity: 1; }
  .close:hover { background: var(--bg-4); color: var(--text-1); }

  .strip { height: var(--tabstrip-height); }
  .strip .tab { border-right: 1px solid var(--border-subtle); }
  .strip .tab.active { background: var(--bg-1); }
  .strip .tab.active > button[role="tab"] { color: var(--text-1); }
  .strip .tab.active::before { content: ""; position: absolute; left: 0; right: 0; top: 0; height: 2px; background: var(--accent); }

  .pills { gap: var(--s-1); padding: var(--s-1); background: var(--bg-2); border-radius: var(--radius-sm); width: fit-content; max-width: 100%; }
  .pills .tab > button[role="tab"] { height: calc(var(--control-height) - 6px); padding: 0 var(--s-3); border-radius: var(--radius-xs); }
  .pills .tab.active > button[role="tab"] { background: var(--bg-4); color: var(--text-1); }
  .panel { min-height: 0; }
</style>
