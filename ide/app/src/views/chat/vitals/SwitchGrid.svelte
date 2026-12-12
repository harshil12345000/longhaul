<!-- This chat's switches as a compact two column grid of toggle chips: icon and a one or two word label. The
     description lives in the tooltip and in aria-description. A switch that is not offered shows a lock and its
     reason in the tooltip. -->
<script module lang="ts">
  import type { Component } from "svelte";
  export interface SwitchItem {
    id: string;
    label: string;
    hint: string;
    icon: Component<{ size?: number }>;
    on: boolean;
    /** Why it cannot be used, when it cannot. */
    locked?: string;
    toggle?: (on: boolean) => void;
  }
</script>

<script lang="ts">
  import Lock from "@lucide/svelte/icons/lock";
  import Check from "@lucide/svelte/icons/check";
  import { Tooltip } from "../../../lib/ui";

  let { items }: { items: SwitchItem[] } = $props();
  const uid = $props.id();
</script>

<div class="grid" role="group" aria-label="Chat switches" data-testid="vitals-switches">
  {#each items as s (s.id)}
    {@const Icon = s.icon}
    <Tooltip text={s.locked ?? s.hint} side="top">
      {#snippet trigger(props)}
        <button
          {...props}
          type="button"
          class="sw"
          class:on={s.on}
          class:locked={!!s.locked}
          aria-pressed={s.locked ? undefined : s.on}
          aria-disabled={s.locked ? "true" : undefined}
          aria-describedby="{uid}-{s.id}"
          data-testid="vitals-switch-{s.id}"
          onclick={() => { if (!s.locked) s.toggle?.(!s.on); }}
        >
          <span class="ic" aria-hidden="true">{#if s.locked}<Lock size={13} />{:else}<Icon size={13} />{/if}</span>
          <span class="lb">{s.label}</span>
          {#if s.on && !s.locked}<span class="ck" aria-hidden="true"><Check size={12} /></span>{/if}
        </button>
      {/snippet}
    </Tooltip>
    <span hidden id="{uid}-{s.id}">{s.locked ?? s.hint}</span>
  {/each}
</div>

<style>
  .grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--s-1) var(--s-2); }
  .sw {
    display: flex; align-items: center; gap: var(--s-2); height: 28px; min-width: 0; padding: 0 var(--s-2);
    border-radius: var(--radius-sm); border: 1px solid var(--border-subtle); background: none; color: var(--text-2);
    font: inherit; font-size: var(--fs-12); cursor: pointer; text-align: left;
    transition: background var(--dur-instant), border-color var(--dur-instant), color var(--dur-instant);
  }
  .sw:hover { background: var(--bg-3); color: var(--text-1); }
  .sw.on { background: var(--accent-wash); border-color: color-mix(in oklch, var(--accent) 55%, transparent); color: var(--text-1); }
  .sw.on .ic { color: var(--accent-text); }
  .sw.locked { cursor: not-allowed; color: var(--text-3); border-style: dashed; }
  .sw.locked:hover { background: none; color: var(--text-3); }
  .ic { display: inline-grid; flex: none; color: var(--text-3); }
  .lb { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ck { display: inline-grid; flex: none; color: var(--accent-text); }
  .sw:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
</style>
