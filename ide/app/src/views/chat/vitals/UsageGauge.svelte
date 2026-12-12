<!-- One usage window as a slim gauge. The fill is what is LEFT (same number as the vitals ring), coloured calm, watch
     or danger with a glyph. The thin tick marks how much of the window's time is still to go (fill past the tick:
     ahead of pace); the hollow marker is what will be left at the reset at this pace. A sparkline of the readings
     seen this session sits beside the label when there are two or more. -->
<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import OctagonAlert from "@lucide/svelte/icons/octagon-alert";
  import { resetShort, sparkPoints, type UsageGauge, type UsagePoint } from "./vitals.logic";

  let { g, history, nowSec }: { g: UsageGauge; history: UsagePoint[]; nowSec: number } = $props();

  const pct = (n: number | null) => `${Math.round((n ?? 0) * 100)}%`;
  const spark = $derived(sparkPoints(history, g.window, g.resetsAt, 44, 12));
  const last = $derived(spark ? spark.split(" ").at(-1)!.split(",").map(Number) : null);
  const reset = $derived(resetShort(g.resetsAt, nowSec));
  const stateWord = $derived(g.state === "calm" ? "on track" : g.state === "watch" ? "watch" : "almost out");
  const label = $derived(
    `${g.label} window: ${g.words}` +
      (g.timeLeft !== null ? `, ${pct(g.timeLeft)} of the time left` : "") +
      (g.projectedLeft !== null ? `, about ${pct(g.projectedLeft)} left at the reset at this pace` : "") +
      (reset ? `, ${reset}` : "") +
      `. ${g.estimated ? "Estimated" : "Observed"}, ${stateWord}.`,
  );
</script>

<div class="g {g.state}" role="img" aria-label={label} title={label} data-testid="vitals-usage-gauge" data-window={g.window} data-state={g.state}>
  <div class="top">
    <span class="glyph" aria-hidden="true">
      {#if g.state === "calm"}<CircleCheck size={12} />{:else if g.state === "watch"}<TriangleAlert size={12} />{:else}<OctagonAlert size={12} />{/if}
    </span>
    <span class="name">{g.label}</span>
    {#if spark}
      <svg class="spark" width="48" height="16" viewBox="-2 -2 48 16" aria-hidden="true">
        <rect x="-2" y="-2" width="48" height="16" rx="3" />
        <polyline points={spark} />
        {#if last}<circle cx={last[0]} cy={last[1]} r="1.75" />{/if}
      </svg>
    {/if}
    <span class="left">{g.words}</span>
    {#if reset}<span class="reset">{reset}</span>{/if}
  </div>
  <div class="track" class:est={g.estimated} aria-hidden="true">
    <i class="fill" style:width={pct(g.left)}></i>
    {#if g.timeLeft !== null}<b class="now" style:left={pct(g.timeLeft)}></b>{/if}
    {#if g.projectedLeft !== null}<b class="end" style:left={pct(g.projectedLeft)}></b>{/if}
  </div>
</div>

<style>
  .g { display: flex; flex-direction: column; gap: 6px; min-width: 0; --tone: var(--success); }
  .g.watch { --tone: var(--warn); }
  .g.danger { --tone: var(--danger); }
  .top { display: flex; flex-wrap: wrap; align-items: center; gap: 2px var(--s-2); min-width: 0; font-size: var(--fs-12); }
  @container (max-width: 360px) { .spark { display: none; } }
  .glyph { display: inline-grid; color: var(--tone); flex: none; }
  .name { color: var(--text-1); white-space: nowrap; }
  .spark { flex: none; overflow: visible; }
  .spark rect { fill: var(--bg-3); }
  .spark polyline { fill: none; stroke: var(--text-2); stroke-width: 1.25; stroke-linejoin: round; stroke-linecap: round; }
  .spark circle { fill: var(--tone); }
  .left { margin-left: auto; font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); white-space: nowrap; }
  .reset { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; }
  .track { position: relative; height: 8px; border-radius: 4px; background: var(--bg-4); }
  .fill {
    position: absolute; inset: 0 auto 0 0; border-radius: 4px; background: var(--tone);
    transition: width var(--dur-slow) var(--ease-out);
  }
  .est .fill {
    background: repeating-linear-gradient(135deg, var(--tone) 0 3px, color-mix(in oklch, var(--tone) 55%, transparent) 3px 6px);
  }
  .now { position: absolute; top: -3px; bottom: -3px; width: 2px; margin-left: -1px; border-radius: 1px; background: var(--text-1); }
  .end {
    position: absolute; top: 50%; width: 8px; height: 8px; margin: -4px 0 0 -4px; transform: rotate(45deg);
    border: 1.5px solid var(--text-1); background: var(--bg-2); border-radius: 1px;
  }
</style>
