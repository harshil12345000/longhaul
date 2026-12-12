<!-- The context strip: a thin column of marks beside the transcript's scroll bar. Each mark is a message; a
     brighter mark uses more of the context window. Hovering a mark shows a card that names it in plain words
     ("Tool output from Bash: 2.7k tokens, 1.4% of your context window") and, only for big tool or file output,
     offers Trim, which folds it in this window (heat.logic.ts says what Trim really does). Clicking a mark jumps
     there and keeps the card open. The "?" at the top explains the strip and links to the switch in Settings. -->
<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import { prefs } from "../../lib/state/prefs.svelte";
  import { heatSegments, type HeatSegment, type Item } from "./chat.logic";
  import type { ChatTab } from "./chat.svelte";
  import { LEGEND, mainTool, markCard } from "./heat.logic";
  import { contextWindowFor } from "./vitals/vitals.logic";
  import { windows } from "./vitals/windows.svelte";

  let { tab, items, onjump }: { tab: ChatTab; items: Item[]; onjump: (index: number) => void } = $props();

  const segs = $derived(heatSegments(items));
  const max = $derived(Math.max(1, ...segs.map((s) => s.tokens)));
  const windowTokens = $derived(contextWindowFor(tab.model, tab.state.model, tab.state.windowSeen, windows.learned));
  const frac = $derived(windowTokens > 0 ? tab.state.contextTokens / windowTokens : 0);

  /** The mark the card is about; `pinned` after a click (the card then stays until Esc or a click elsewhere). */
  let shown = $state<{ seg: HeatSegment; index: number; top: number; pinned: boolean } | null>(null);
  let help = $state(false);
  let strip = $state<HTMLDivElement | null>(null);
  let hideTimer: ReturnType<typeof setTimeout> | undefined;

  const card = $derived(
    shown ? markCard(shown.seg, { tool: mainTool(items[shown.index]), windowTokens, trimmed: tab.trimmed.has(shown.seg.key), contextFrac: frac }) : null,
  );
  /** The one line legend rides on the first card ever shown, then never again (prefs.stripLegendSeen). */
  let legend = $state(!prefs.stripLegendSeen);

  function heat(s: HeatSegment): number {
    if (!s.tokens) return 0.08;
    return 0.18 + 0.82 * Math.sqrt(s.tokens / max);
  }

  function place(el: HTMLElement): number {
    const host = strip?.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    if (!host) return 0;
    return Math.max(0, Math.min(host.height - 150, r.top - host.top + r.height / 2 - 48));
  }

  function hover(e: PointerEvent, seg: HeatSegment, index: number) {
    clearTimeout(hideTimer);
    if (shown?.pinned) return;
    help = false;
    shown = { seg, index, top: place(e.currentTarget as HTMLElement), pinned: false };
  }

  function pick(e: MouseEvent, seg: HeatSegment, index: number) {
    clearTimeout(hideTimer);
    help = false;
    shown = { seg, index, top: place(e.currentTarget as HTMLElement), pinned: true };
    onjump(index);
  }

  function leave() {
    if (shown?.pinned) return;
    clearTimeout(hideTimer);
    hideTimer = setTimeout(close, 220);
  }

  function close() {
    if (shown && legend) {
      prefs.markStripLegendSeen();
      legend = false;
    }
    shown = null;
  }

  function trim(on: boolean) {
    if (!shown) return;
    tab.toggleTrim(shown.seg.key, on);
    shown = { ...shown, pinned: true };
  }

  async function openSettings() {
    help = false;
    app.open("settings");
    const m = await import("../settings/screen.svelte");
    m.sv.query = "context strip";
  }

  $effect(() => {
    if (!shown?.pinned && !help) return;
    const away = (e: PointerEvent | KeyboardEvent) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !(e.target as HTMLElement).closest(".heat")) {
        help = false;
        close();
      }
    };
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("keydown", away, true);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("keydown", away, true);
    };
  });
</script>

{#snippet legendLine()}
  <span class="legend" data-testid="strip-legend">
    <span class="mini" aria-hidden="true"><i style:--h="0.2"></i><i style:--h="0.55"></i><i style:--h="1"></i></span>
    <span>{LEGEND}</span>
  </span>
{/snippet}

{#if prefs.contextStrip && segs.length > 1}
  <div class="heat" bind:this={strip} data-testid="heat-strip">
    <button
      type="button"
      class="help"
      aria-label="What is this strip?"
      aria-expanded={help}
      data-testid="strip-help"
      onclick={() => { shown = null; help = !help; }}
    >?</button>
    <div class="marks" role="group" aria-label="Context used by each message">
      {#each segs as s, i (s.key)}
        <button
          type="button"
          class="seg {s.kind.replace(' ', '-')}"
          class:trim={tab.trimmed.has(s.key)}
          class:on={shown?.index === i}
          style:--h={heat(s)}
          aria-label={markCard(s, { tool: null, windowTokens, trimmed: tab.trimmed.has(s.key), contextFrac: 0 }).title}
          tabindex="-1"
          onpointerenter={(e) => hover(e, s, i)}
          onpointerleave={leave}
          onclick={(e) => pick(e, s, i)}
        ></button>
      {/each}
    </div>

    {#if card && shown}
      <div
        class="pop"
        style:top="{shown.top + 20}px"
        role="dialog"
        aria-label={card.title}
        data-testid="strip-card"
        tabindex="-1"
        onpointerenter={() => clearTimeout(hideTimer)}
        onpointerleave={leave}
      >
        {#if legend}{@render legendLine()}{/if}
        <p class="t" data-testid="heat-pop">{card.title}</p>
        <p class="n">{card.size}</p>
        {#if card.explain}<p class="q">{card.explain}</p>{/if}
        {#if card.trim || card.untrim || card.compact}
          <div class="acts">
            {#if card.trim}<button type="button" class="b primary" data-testid="heat-trim" onclick={() => trim(true)}>Trim</button>{/if}
            {#if card.untrim}<button type="button" class="b" data-testid="heat-untrim" onclick={() => trim(false)}>Undo trim</button>{/if}
            {#if card.compact}<button type="button" class="b" data-testid="heat-compact" onclick={() => { tab.compact(); close(); }}>Compact chat</button>{/if}
          </div>
        {/if}
      </div>
    {/if}

    {#if help}
      <div class="pop helpcard" role="dialog" aria-label="What is this strip?" data-testid="strip-help-card">
        <p class="t">What is this strip?</p>
        {@render legendLine()}
        <p class="q">Hover a mark to see what it is. Big tool output can be trimmed to keep the chat easy to read.</p>
        <button type="button" class="link" data-testid="strip-settings" onclick={openSettings}>Turn the strip off in Settings</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .heat {
    position: absolute; top: var(--s-2); bottom: var(--s-2); right: 8px; width: 16px; z-index: 3;
    display: flex; flex-direction: column; align-items: center; gap: var(--s-1);
  }
  .help {
    flex: none; width: 16px; height: 16px; padding: 0; border-radius: 50%;
    border: 1px solid var(--border-strong); background: var(--bg-2); color: var(--text-2);
    font: inherit; font-size: 10px; font-weight: var(--w-strong); line-height: 14px; cursor: pointer;
  }
  .help:hover, .help[aria-expanded="true"] { color: var(--text-1); background: var(--bg-3); }
  .help:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .marks { flex: 1; min-height: 0; width: 4px; display: flex; flex-direction: column; gap: 2px; }
  .seg {
    flex: 1 1 0; min-height: 2px; width: 100%; padding: 0; border: 0; border-radius: 1px; cursor: pointer;
    background: color-mix(in oklch, var(--accent) calc(var(--h) * var(--h) * 100%), var(--bg-4));
    opacity: calc(0.3 + var(--h) * 0.5);
    transition: transform var(--dur-instant) var(--ease-out);
  }
  .seg.you { background: color-mix(in oklch, var(--info) 35%, var(--bg-4)); }
  .seg.other { background: var(--bg-3); }
  .seg.trim { background: var(--bg-4); opacity: 0.5; }
  .seg:hover, .seg.on { transform: scaleX(2); opacity: 1; }

  .pop {
    position: absolute; right: 22px; width: 248px; padding: var(--s-3); border-radius: var(--radius-md); background: var(--bg-2);
    box-shadow: var(--shadow-overlay); animation: pop var(--dur-base) var(--ease-detent); transform-origin: right center; text-align: left;
  }
  .helpcard { top: 0; }
  @keyframes pop { from { opacity: 0; transform: translateX(4px) scale(0.97); } to { opacity: 1; transform: none; } }
  p { margin: 0; }
  .t { font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-1); }
  .n { font-size: var(--fs-12); color: var(--text-2); margin-top: 2px; }
  .q { font-size: var(--fs-12); line-height: var(--lh-ui); color: var(--text-2); margin-top: var(--s-2); }
  .legend {
    display: flex; align-items: center; gap: var(--s-2); margin: 0 0 var(--s-3); padding-bottom: var(--s-2);
    border-bottom: 1px solid var(--border-subtle); font-size: var(--fs-11); line-height: var(--lh-ui); color: var(--text-2);
  }
  .helpcard .legend { margin: var(--s-2) 0 0; padding: 0; border: 0; }
  .mini { flex: none; display: inline-flex; align-items: flex-end; gap: 2px; height: 14px; }
  .mini i {
    display: block; width: 4px; height: 14px; border-radius: 1px;
    background: color-mix(in oklch, var(--accent) calc(var(--h) * var(--h) * 100%), var(--bg-4)); opacity: calc(0.3 + var(--h) * 0.6);
  }
  .acts { display: flex; flex-wrap: wrap; gap: var(--s-2); margin-top: var(--s-3); }
  .b { height: 24px; padding: 0 var(--s-3); border-radius: var(--radius-sm); border: 1px solid var(--border-strong); background: var(--bg-3); color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .b:hover { background: var(--bg-4); }
  .b.primary { background: var(--accent); color: var(--accent-ink); border-color: transparent; }
  .b:focus-visible, .link:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .link { margin-top: var(--s-3); padding: 0; border: 0; background: none; font: inherit; font-size: var(--fs-12); color: var(--accent-text); text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
  @media (prefers-reduced-motion: reduce) { .pop { animation: none; } .seg { transition: none; } }
  :global([data-motion="reduce"]) .pop { animation: none; }
</style>
