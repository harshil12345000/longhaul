<!-- A slider for a number setting, with its live value in mono and a "back to default" button. Dragging moves
     the previews at once (sv.live); the value is saved when you let go, or 200 ms after the last key press.
     Shift with an arrow key moves 10 steps. `track` replaces the plain track, for example a hue strip. -->
<script lang="ts">
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import { app } from "../../lib/state/app.svelte";
  import { IconButton } from "../../lib/ui";
  import { entry } from "./catalog";
  import { DEFAULT_SETTINGS, RANGES, getPath } from "./defaults";
  import { sv } from "./screen.svelte";

  interface Props {
    path: string;
    step?: number;
    format?: (v: number) => string;
    /** A CSS background for the track. When set, the filled part is not drawn. */
    track?: string;
    width?: number;
    testid?: string;
  }
  let { path, step = 1, format = (v: number) => String(v), track, width = 220, testid }: Props = $props();

  const range = $derived(RANGES[path] ?? { min: 0, max: 100 });
  const stored = $derived(Number(getPath(app.settings, path) ?? range.min));
  const def = $derived(Number(getPath(DEFAULT_SETTINGS, path) ?? range.min));
  const value = $derived(sv.num(path, stored));
  const pct = $derived(((value - range.min) / (range.max - range.min || 1)) * 100);
  const label = $derived(entry(path).label);
  let timer: ReturnType<typeof setTimeout> | null = null;

  function round(v: number): number {
    return Number((Math.round(v / step) * step).toFixed(6));
  }
  function input(e: Event) {
    sv.setLive(path, round(Number((e.currentTarget as HTMLInputElement).value)));
  }
  function commit() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(async () => {
      timer = null;
      const v = sv.live[path];
      if (v === undefined) return;
      await sv.set(path, v);
      sv.clearLive(path);
    }, 200);
  }
  function keydown(e: KeyboardEvent) {
    if (!e.shiftKey) return;
    const dir = e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : 0;
    if (!dir) return;
    e.preventDefault();
    const v = Math.min(range.max, Math.max(range.min, round(value + dir * step * 10)));
    sv.setLive(path, v);
    commit();
  }
  async function reset() {
    sv.clearLive(path);
    await sv.set(path, def);
  }
</script>

<div class="range" style:--w="{width}px" style:--p="{pct}%">
  <div class="rail">
    <div class="track" style:background={track}></div>
    {#if !track}<div class="fill"></div>{/if}
    <input
      type="range"
      min={range.min}
      max={range.max}
      {step}
      value={value}
      aria-label={label}
      aria-valuetext={format(value)}
      data-testid={testid}
      oninput={input}
      onchange={commit}
      onkeydown={keydown}
      ondblclick={reset}
    />
  </div>
  <output class="val">{format(value)}</output>
  <span class="reset">
    {#if stored !== def}
      <IconButton label="Back to default ({format(def)})" size="sm" onclick={reset}><RotateCcw size={13} /></IconButton>
    {/if}
  </span>
</div>

<style>
  .range { display: flex; align-items: center; gap: var(--s-3); }
  .rail { position: relative; width: var(--w); height: 20px; }
  .track, .fill { position: absolute; top: 8px; height: 4px; border-radius: 2px; pointer-events: none; }
  .track { left: 0; right: 0; background: var(--bg-4); }
  .fill { left: 0; width: var(--p); background: var(--accent); }
  input { position: absolute; inset: 0; width: 100%; margin: 0; background: transparent; appearance: none; cursor: pointer; }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--text-1);
    border: 2px solid var(--bg-2);
    box-shadow: 0 0 0 1px var(--border-control);
  }
  input:focus-visible { box-shadow: none; }
  input:focus-visible::-webkit-slider-thumb { box-shadow: var(--focus-ring); }
  .val { width: 5.6ch; flex: none; font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); text-align: right; }
  .reset { display: inline-flex; width: calc(var(--control-height) - 6px); }
</style>
