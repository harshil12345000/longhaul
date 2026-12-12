<!-- The context window as ONE stacked bar split by what fills it (system, messages, tools, files) with a legend of
     chips for the parts that use tokens. Empty context shows one empty track. Compact appears past half full. -->
<script lang="ts">
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import { Button } from "../../../lib/ui";
  import { fmtTokens } from "../chat.logic";
  import type { ContextSegment } from "./vitals.logic";

  let {
    segments, used, limit, level, compact, oncompact,
  }: { segments: ContextSegment[]; used: number; limit: number; level: "ok" | "warn" | "danger"; compact: boolean; oncompact: () => void } = $props();

  const pct = $derived(limit > 0 ? Math.round((used / limit) * 100) : 0);
  const label = $derived(
    segments.length
      ? `Context ${fmtTokens(used)} of ${fmtTokens(limit)}, ${pct}%: ${segments.map((s) => `${s.label} ${fmtTokens(s.tokens)}`).join(", ")}`
      : `Context empty, 0 of ${fmtTokens(limit)}`,
  );
</script>

<div class="ctx {level}" data-testid="vitals-context-bar">
  <div class="track" role="img" aria-label={label} title={label}>
    {#each segments as s (s.key)}<i class="seg {s.key}" style:width="{s.frac * 100}%"></i>{/each}
  </div>
  <div class="legend">
    {#if segments.length}
      {#each segments as s (s.key)}
        <span class="chip" data-testid="vitals-context-chip" data-kind={s.key}><i class="dot {s.key}" aria-hidden="true"></i>{s.label}<span class="n">{fmtTokens(s.tokens)}</span></span>
      {/each}
    {:else}
      <span class="empty">Empty</span>
    {/if}
    {#if compact}
      <span class="act"><Button size="sm" data-testid="session-compact" onclick={oncompact}><Minimize2 size={12} />Compact</Button></span>
    {/if}
  </div>
</div>

<style>
  .ctx { display: flex; flex-direction: column; gap: var(--s-2); min-width: 0; }
  .track { display: flex; height: 8px; border-radius: 4px; background: var(--bg-4); overflow: hidden; gap: 0; }
  .seg { display: block; height: 100%; min-width: 2px; transition: width var(--dur-slow) var(--ease-out); }
  .seg + .seg { box-shadow: inset 1px 0 0 var(--bg-2); }
  .system { background: var(--text-3); }
  .messages { background: var(--accent); }
  .tools { background: var(--info); }
  .files { background: color-mix(in oklch, var(--success) 70%, var(--info)); }
  .warn .track { box-shadow: 0 0 0 1px var(--warn); }
  .danger .track { box-shadow: 0 0 0 1px var(--danger); }
  .legend { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-1) var(--s-2); min-height: 22px; }
  .chip {
    display: inline-flex; align-items: center; gap: 6px; height: 20px; padding: 0 var(--s-2) 0 6px; border-radius: 10px;
    background: var(--bg-3); color: var(--text-2); font-size: var(--fs-11); white-space: nowrap;
  }
  .dot { width: 8px; height: 8px; border-radius: 2px; flex: none; }
  .n { font-family: var(--font-mono); color: var(--text-1); }
  .empty { font-size: var(--fs-12); color: var(--text-3); }
  .act { margin-left: auto; }
  .act :global(button) { gap: 4px; }
</style>
