<!-- A number setting with a mono field and a small stepper. It saves on Enter, on leaving the field and on each
     step, and keeps the value inside the allowed range (the same range the store enforces). -->
<script lang="ts">
  import Minus from "@lucide/svelte/icons/minus";
  import Plus from "@lucide/svelte/icons/plus";
  import { app } from "../../lib/state/app.svelte";
  import { entry } from "./catalog";
  import { RANGES, getPath } from "./defaults";
  import { sv } from "./screen.svelte";
  import { clampNumber, formatCount, parseNumber } from "./settings.logic";

  interface Props {
    path: string;
    step?: number;
    /** Shown after the number, for example "min". */
    unit?: string;
    /** A quiet line under the field that depends on the value, for example "8 h". */
    note?: (v: number) => string;
    width?: number;
    integer?: boolean;
    testid?: string;
  }
  let { path, step = 1, unit, note, width = 184, integer = true, testid }: Props = $props();

  const range = $derived(RANGES[path] ?? { min: 0, max: Number.MAX_SAFE_INTEGER });
  const stored = $derived(Number(getPath(app.settings, path) ?? 0));
  let draft = $state<string | null>(null);
  const shown = $derived(draft ?? formatCount(stored));
  const label = $derived(entry(path).label);

  async function save(n: number) {
    const v = clampNumber(integer ? Math.round(n) : n, range.min, range.max);
    draft = null;
    if (v === stored) return;
    await sv.set(path, v);
  }
  async function commit() {
    if (draft === null) return;
    const n = parseNumber(draft);
    if (n === null) {
      draft = null;
      return;
    }
    await save(n);
  }
  function nudge(dir: 1 | -1, e: MouseEvent | KeyboardEvent) {
    void save(stored + dir * step * (e.shiftKey ? 10 : 1));
  }
  function keydown(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void commit();
    } else if (e.key === "Escape" && draft !== null) {
      e.preventDefault();
      e.stopPropagation();
      draft = null;
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      nudge(e.key === "ArrowUp" ? 1 : -1, e);
    }
  }
</script>

{#key sv.rev}
  <div class="num" style:--w="{width}px">
    <div class="box">
      <button type="button" class="step" aria-label="Decrease {label}" disabled={stored <= range.min} onclick={(e) => nudge(-1, e)} tabindex="-1"><Minus size={13} aria-hidden="true" /></button>
      <input
        class="field"
        inputmode="numeric"
        autocomplete="off"
        spellcheck="false"
        aria-label={label}
        value={shown}
        data-testid={testid}
        oninput={(e) => (draft = e.currentTarget.value)}
        onblur={() => void commit()}
        onfocus={(e) => e.currentTarget.select()}
        onkeydown={keydown}
      />
      {#if unit}<span class="unit" aria-hidden="true">{unit}</span>{/if}
      <button type="button" class="step" aria-label="Increase {label}" disabled={stored >= range.max} onclick={(e) => nudge(1, e)} tabindex="-1"><Plus size={13} aria-hidden="true" /></button>
    </div>
    {#if note}<span class="note">{note(stored)}</span>{/if}
  </div>
{/key}

<style>
  .num { display: flex; flex-direction: column; align-items: flex-end; gap: 3px; }
  .box {
    display: flex;
    align-items: stretch;
    width: var(--w);
    height: var(--control-height);
    background: var(--bg-1);
    border: 1px solid var(--border-control);
    border-radius: var(--radius-sm);
    overflow: hidden;
    transition: border-color var(--dur-instant) var(--ease-out);
  }
  .box:hover { border-color: var(--text-3); }
  .box:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  .field {
    flex: 1;
    min-width: 0;
    padding: 0 var(--s-1);
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--text-1);
    font-family: var(--font-mono);
    font-size: var(--fs-12);
    text-align: right;
  }
  .field:focus-visible { box-shadow: none; }
  .unit { align-self: center; padding: 0 var(--s-2) 0 var(--s-1); color: var(--text-3); font-size: var(--fs-12); white-space: nowrap; }
  .step {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 26px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out);
  }
  .step:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .step:active:not(:disabled) { background: var(--bg-4); }
  .step:disabled { color: var(--text-disabled); cursor: default; }
  .note { font-size: var(--fs-11); color: var(--text-3); font-family: var(--font-mono); }
</style>
