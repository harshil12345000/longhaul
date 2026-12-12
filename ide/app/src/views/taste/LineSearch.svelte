<!-- The line search: one knob, 5 to 7 positions along its plausible range, rendered live side by side. Keys 1 to 7
     (or arrows) highlight a position and the big preview shows it at full size; Enter keeps it and the range
     closes in; 0 says "none of these" and the range opens up. The next question follows at once. -->
<script lang="ts">
  import { Button, Kbd } from "../../lib/ui";
  import Check from "@lucide/svelte/icons/check";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import MoveHorizontal from "@lucide/svelte/icons/move-horizontal";
  import { lab } from "./lab.svelte";
  import Specimen from "./Specimen.svelte";
  import { BELIEF_WORDS, belief, categories, cssVars, formatRange, formatValue, groupOf, isCategorical } from "./taste.logic";

  const k = $derived(lab.focus);
  const pos = $derived(lab.line.pos);
  const fragment = $derived(k ? ({ type: "text", motion: "motion" } as Record<string, "text" | "motion">)[groupOf(k)] ?? "card" : "card");
  const NATIVE = 236;
  let stripW = $state(0);
  const gap = 8;
  const thumbW = $derived(pos.length ? (stripW - gap * (pos.length - 1)) / pos.length : 0);
  const zoom = $derived(Math.max(0.2, Math.min(1, thumbW / NATIVE)));
  const nearest = $derived.by(() => {
    if (!k || !pos.length) return -1;
    let best = 0;
    pos.forEach((v, i) => { if (Math.abs(v - k.value) < Math.abs(pos[best] - k.value)) best = i; });
    return Math.abs(pos[best] - k.value) < 1e-9 ? best : -1;
  });
  const rangeText = $derived(k ? formatRange(k, k.range_lo, k.range_hi) : "");
</script>

<section
  class="ls"
  data-testid="line-search"
  data-knob={k?.id ?? ""}
  data-range-width={k ? k.range_hi - k.range_lo : 0}
  aria-labelledby="ls-title"
>
  {#if k}
    <header>
      <div class="q">
        <div class="eyebrow">
          <span class="qno">Question {lab.questionNo}</span>
          <span class="dot" aria-hidden="true"></span>
          <span>{BELIEF_WORDS[belief(k)]}</span>
        </div>
        <h2 id="ls-title">Which {k.label.toLowerCase()} looks best?</h2>
        <p class="range">
          <MoveHorizontal size={13} strokeWidth={1.75} aria-hidden="true" />
          {#if isCategorical(k)}
            <b data-testid="line-range">{pos.length}</b> of {categories(k).length} still in play
          {:else}
            Plausible range <b data-testid="line-range">{rangeText}</b>
            <span class="of">of {formatRange(k, k.min, k.max)}</span>
          {/if}
        </p>
      </div>
      <div class="acts">
        <Button variant="ghost" size="sm" onclick={() => lab.skip()} data-testid="line-skip">
          Ask something else
          {#snippet trailing()}<Kbd keys="S" size="sm" />{/snippet}
        </Button>
      </div>
    </header>

    <div
      class="strip"
      role="radiogroup"
      tabindex="-1"
      aria-label="Positions along {k.label.toLowerCase()}"
      bind:clientWidth={stripW}
      style:--gap="{gap}px"
      onmouseleave={() => (lab.hover = null)}
    >
      {#each pos as v, i (k.id + ":" + v)}
        <button
          type="button"
          role="radio"
          class="pos"
          class:picked={lab.pick === i}
          aria-checked={lab.pick === i}
          aria-label="Position {i + 1}: {formatValue(k, v)}"
          data-testid="line-pos"
          onclick={() => lab.choose(i)}
          ondblclick={() => { lab.choose(i); lab.confirm(); }}
          onmouseenter={() => (lab.hover = i)}
          style:animation-delay="{i * 22}ms"
        >
          <span class="thumb" style:--z={zoom}>
            <span class="native" class:play={lab.pick === i || lab.hover === i} style:width="{NATIVE}px"><Specimen vars={cssVars(lab.knobs, { id: k.id, value: v })} {fragment} label="{k.label} at {formatValue(k, v)}" /></span>
          </span>
          <span class="cap">
            <Kbd keys={String(i + 1)} size="sm" pressed={lab.pick === i} />
            <span class="val">{formatValue(k, v)}</span>
            {#if i === nearest}<span class="now">now</span>{/if}
          </span>
        </button>
      {/each}
    </div>

    <footer>
      <div class="status" aria-live="polite">
        {#if lab.last}
          {#key lab.questionNo}
            <span class="narrowed" data-testid="line-narrowed">
              <Check size={13} strokeWidth={2} aria-hidden="true" />
              {#if lab.last.from === lab.last.to}
                {lab.last.label} is already as wide as it goes. Asking about something else.
              {:else}
                {lab.last.label} {lab.last.widened ? "widened" : "narrowed"}: <span class="mono">{lab.last.from}</span>
                <ArrowRight size={12} strokeWidth={2} aria-hidden="true" /> <span class="mono">{lab.last.to}</span>
              {/if}
            </span>
          {/key}
        {:else if lab.line.dropped}
          <span class="muted">{lab.line.dropped} {lab.line.dropped === 1 ? "position is" : "positions are"} hidden: the button label would be hard to read.</span>
        {:else}
          <span class="muted">Hover or press a number to see it full size below.</span>
        {/if}
      </div>
      <Button variant="secondary" size="sm" onclick={() => lab.none()} data-testid="line-none">
        None of these
        {#snippet trailing()}<Kbd keys="0" size="sm" />{/snippet}
      </Button>
      <Button variant="primary" size="sm" disabled={lab.pick === null} onclick={() => lab.confirm()} data-testid="line-confirm">
        Keep {lab.pick !== null && pos[lab.pick] !== undefined ? formatValue(k, pos[lab.pick]) : "this one"}
        {#snippet trailing()}<Kbd keys="Enter" size="sm" />{/snippet}
      </Button>
    </footer>
  {:else}
    <div class="done">
      <Check size={18} strokeWidth={2} aria-hidden="true" />
      <div>
        <h2 id="ls-title">Nothing left to ask</h2>
        <p>Every knob that matters has a narrow range. Drag a knob, or press its target to ask about it again.</p>
      </div>
    </div>
  {/if}
</section>

<style>
  .ls {
    display: flex;
    flex-direction: column;
    gap: var(--s-4);
    padding: var(--s-5);
    background: var(--bg-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    box-shadow: var(--highlight-top);
    min-width: 0;
    container-type: inline-size;
  }
  header { display: flex; align-items: flex-start; justify-content: space-between; gap: var(--s-4); min-width: 0; }
  .q { min-width: 0; }
  .eyebrow { display: flex; align-items: center; gap: var(--s-2); font-size: var(--fs-12); color: var(--text-3); }
  .qno { font-family: var(--font-mono); color: var(--accent); }
  .dot { width: 3px; height: 3px; border-radius: 50%; background: var(--text-3); }
  h2 { margin: var(--s-1) 0 0; font-size: var(--fs-16); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); color: var(--text-1); }
  .range { display: flex; align-items: center; gap: var(--s-2); margin: var(--s-1) 0 0; font-size: var(--fs-12); color: var(--text-2); flex-wrap: wrap; }
  .range b { font-family: var(--font-mono); font-weight: 600; color: var(--text-1); }
  .of { color: var(--text-3); }
  .acts { flex: none; }

  .strip { display: flex; gap: var(--gap); min-width: 0; }
  .pos {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    cursor: pointer;
    text-align: left;
    animation: rise var(--dur-base) var(--ease-out) both;
  }
  .thumb {
    position: relative;
    display: block;
    height: 132px;
    border-radius: var(--radius-sm);
    overflow: hidden;
    outline: 1px solid var(--border-subtle);
    outline-offset: 0;
    transition: outline-color var(--dur-instant) var(--ease-out), transform var(--dur-fast) var(--ease-out);
  }
  .native { display: block; height: calc(132px / var(--z)); zoom: var(--z); pointer-events: none; }
  .pos:hover .thumb { outline-color: var(--border-control); }
  .pos.picked .thumb { outline: 2px solid var(--accent); transform: translateY(-2px); }
  .pos:focus-visible { outline: none; }
  .pos:focus-visible .thumb { box-shadow: var(--focus-ring); }
  .cap { display: flex; align-items: center; gap: var(--s-2); min-width: 0; font-size: var(--fs-12); }
  .val { font-family: var(--font-mono); color: var(--text-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pos.picked .val { color: var(--text-1); }
  .now { font-size: var(--fs-11); color: var(--text-3); margin-left: auto; }

  footer { display: flex; align-items: center; gap: var(--s-3); min-width: 0; }
  .status { flex: 1; min-width: 0; font-size: var(--fs-12); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .muted { color: var(--text-3); }
  .narrowed { display: inline-flex; align-items: center; gap: var(--s-1); color: var(--text-2); animation: rise var(--dur-base) var(--ease-out) both; }
  .narrowed :global(svg:first-child) { color: var(--success); }
  .mono { font-family: var(--font-mono); color: var(--text-1); }

  .done { display: flex; gap: var(--s-3); align-items: flex-start; color: var(--success); }
  .done h2 { margin: 0; }
  .done p { margin: var(--s-1) 0 0; color: var(--text-2); font-size: var(--fs-13); }

  @keyframes rise { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: none; } }
  @container (max-width: 560px) { .status { display: none; } }
</style>
