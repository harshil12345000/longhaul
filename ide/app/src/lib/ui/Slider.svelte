<!-- Slider with a live mono value. Shift with an arrow key moves 10 steps; double click returns to `incumbent`.
     `band` draws the plausible range behind the track; `hatched` marks it as "only you can decide here". -->
<script module lang="ts">
  export interface SliderProps {
    value?: number;
    min?: number;
    max?: number;
    step?: number;
    label: string;
    /** Formats the live value, for example (v) => `${v}px`. */
    format?: (v: number) => string;
    /** Value to return to on double click. */
    incumbent?: number;
    /** Plausible range [low, high], drawn as a band. */
    band?: [number, number];
    hatched?: boolean;
    /** A tick mark, for example the judge cutoff. */
    tick?: number;
    disabled?: boolean;
    oninput?: (v: number) => void;
    "data-testid"?: string;
  }
</script>

<script lang="ts">
  let {
    value = $bindable(0),
    min = 0,
    max = 100,
    step = 1,
    label,
    format = (v: number) => String(v),
    incumbent,
    band,
    hatched = false,
    tick,
    disabled = false,
    oninput,
    "data-testid": testid,
  }: SliderProps = $props();
  const pct = (v: number) => ((v - min) / (max - min || 1)) * 100;
  const set = (v: number) => {
    const n = Math.min(max, Math.max(min, Math.round(v / step) * step));
    value = Number(n.toFixed(6));
    oninput?.(value);
  };
  function keydown(e: KeyboardEvent) {
    if (!e.shiftKey) return;
    const dir = e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : 0;
    if (!dir) return;
    e.preventDefault();
    set(value + dir * step * 10);
  }
</script>

<div class="slider" class:disabled style:--p="{pct(value)}%">
  <div class="top">
    <span class="lab">{label}</span>
    <output class="val">{format(value)}</output>
  </div>
  <div class="rail">
    <div class="track"></div>
    {#if band}<div class="band" class:hatched style:left="{pct(band[0])}%" style:width="{pct(band[1]) - pct(band[0])}%"></div>{/if}
    <div class="fill"></div>
    {#if tick !== undefined}<div class="tick" style:left="{pct(tick)}%"></div>{/if}
    <input
      type="range"
      {min}
      {max}
      {step}
      {disabled}
      aria-label={label}
      aria-valuetext={format(value)}
      data-testid={testid}
      value={value}
      oninput={(e) => set(Number((e.currentTarget as HTMLInputElement).value))}
      onkeydown={keydown}
      ondblclick={() => incumbent !== undefined && set(incumbent)}
    />
  </div>
</div>

<style>
  .slider { display: flex; flex-direction: column; gap: var(--s-1); min-width: 140px; }
  .slider.disabled { opacity: 0.55; }
  .top { display: flex; justify-content: space-between; align-items: baseline; gap: var(--s-3); }
  .lab { font-size: var(--fs-12); color: var(--text-2); }
  .val { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); }
  .rail { position: relative; height: 18px; }
  .track, .fill, .band { position: absolute; top: 7px; height: 4px; border-radius: 2px; pointer-events: none; }
  .track { left: 0; right: 0; background: var(--bg-4); }
  .band { background: color-mix(in oklch, var(--info) 35%, transparent); }
  .band.hatched { background: repeating-linear-gradient(135deg, color-mix(in oklch, var(--warn) 45%, transparent) 0 3px, transparent 3px 6px); }
  .fill { left: 0; width: var(--p); background: var(--accent); }
  .tick { position: absolute; top: 3px; width: 1px; height: 12px; background: var(--text-3); pointer-events: none; }
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    margin: 0;
    background: transparent;
    appearance: none;
    cursor: pointer;
  }
  input:disabled { cursor: default; }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--text-1);
    border: 2px solid var(--bg-1);
    box-shadow: 0 0 0 1px var(--border-control);
  }
  input:focus-visible { box-shadow: none; }
  input:focus-visible::-webkit-slider-thumb { box-shadow: var(--focus-ring); }
</style>
