<!-- The first run tour: a spotlight on a real element (by test id) and a small card beside it. A step whose
     element is not on screen shows the card in the middle instead. Esc skips, arrow keys move, Later resumes
     next launch. Mounted once by the shell. -->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { app } from "../state/app.svelte";
  import { viewById } from "../shell/registry";
  import { Button, WheelMark, overlay } from "../ui";
  import { TOUR_STEPS, hole, pickTarget, placeCard, type Rect, type Target } from "./tour.logic";
  import { tour } from "./tourState.svelte";
  import JobDiagram from "./JobDiagram.svelte";

  let card = $state<HTMLDivElement | null>(null);
  let cardW = $state(320);
  let cardH = $state(160);
  let vw = $state(typeof window !== "undefined" ? window.innerWidth : 1100);
  let vh = $state(typeof window !== "undefined" ? window.innerHeight : 700);
  let target = $state<Target>({ kind: "center" });

  const step = $derived(tour.current);
  const vp = $derived({ width: vw, height: vh });
  const spot = $derived(target.kind === "anchor" ? hole(target.rect, vp) : null);
  const place = $derived(placeCard(spot, { width: cardW, height: cardH }, vp));

  /** The first visible element with this test id, outside the tour itself. */
  function measure(id: string): Rect | null {
    for (const el of document.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)) {
      if (el.closest("[data-tour]")) continue;
      const r = el.getBoundingClientRect();
      if (r.width < 2 || r.height < 2) continue;
      return { top: r.top, left: r.left, width: r.width, height: r.height };
    }
    return null;
  }

  function locate(scroll = false) {
    vw = window.innerWidth;
    vh = window.innerHeight;
    const s = tour.current;
    if (scroll && s.anchors[0]) {
      const el = document.querySelector<HTMLElement>(`[data-testid="${s.anchors[0]}"]`);
      el?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
    }
    const rects: Record<string, Rect | null> = {};
    for (const id of s.anchors) rects[id] = measure(id);
    target = pickTarget(s, rects, { width: vw, height: vh });
  }

  // Each step: open its view if needed, then find its element. Views load lazily, so look again a few times.
  $effect(() => {
    if (!tour.open) return;
    const s = step;
    const timers: number[] = [];
    untrack(() => {
      if (s.view && app.activeView !== s.view && viewById(s.view)) app.open(s.view);
      target = { kind: "center" };
      tick().then(() => locate(true));
      for (const ms of [90, 260, 600, 1100]) timers.push(window.setTimeout(() => locate(ms === 260), ms));
    });
    return () => timers.forEach((t) => clearTimeout(t));
  });

  // While open: hold the overlay count (hides the native browser pane), follow resizes.
  $effect(() => {
    if (!tour.open) return;
    const release = overlay.hold();
    const onResize = () => locate();
    window.addEventListener("resize", onResize);
    return () => {
      release();
      window.removeEventListener("resize", onResize);
    };
  });

  // Focus the main button when the tour opens and whenever focus has left the card.
  $effect(() => {
    if (!tour.open) return;
    void tour.step;
    tick().then(() => {
      if (card && !card.contains(document.activeElement)) card.querySelector<HTMLElement>('[data-testid="tour-next"]')?.focus();
    });
  });

  function onKey(e: KeyboardEvent) {
    if (!tour.open) return;
    if (e.key === "Escape") {
      // The shell closes dialogs on a page change with a synthetic Escape; the tour changes pages itself.
      if (!e.isTrusted) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      tour.close("skip");
    } else if (e.key === "ArrowRight" && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      e.stopImmediatePropagation();
      tour.next();
    } else if (e.key === "ArrowLeft" && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      e.stopImmediatePropagation();
      tour.back();
    } else if (e.key === "Tab" && card) {
      // Modal while open: Tab cycles inside the card. Esc, Skip and Later always let the person out.
      const items = [...card.querySelectorAll<HTMLElement>("button:not(:disabled)")];
      if (!items.length) return;
      const i = items.indexOf(document.activeElement as HTMLElement);
      e.preventDefault();
      const n = e.shiftKey ? (i <= 0 ? items.length - 1 : i - 1) : i < 0 || i === items.length - 1 ? 0 : i + 1;
      items[n].focus();
    }
  }

  onMount(() => {
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  // Opens by itself once the app has booted, on a fresh profile only (tour.logic shouldAutoStart).
  $effect(() => {
    if (!app.ready) return;
    const t = window.setTimeout(() => tour.autoStart(), 500);
    return () => clearTimeout(t);
  });
</script>

{#if tour.open}
  <div class="tour" data-tour data-testid="tour">
    <div class="catch" class:dim={!spot} aria-hidden="true"></div>
    {#if spot}
      <div class="spot" aria-hidden="true" data-testid="tour-spot" style:top="{spot.top}px" style:left="{spot.left}px" style:width="{spot.width}px" style:height="{spot.height}px"></div>
    {/if}
    <div
      class="card"
      class:centered={!spot}
      class:wide={step.jobDiagram}
      bind:this={card}
      bind:offsetWidth={cardW}
      bind:offsetHeight={cardH}
      role="dialog"
      aria-modal="true"
      aria-labelledby="tour-title"
      aria-describedby="tour-body"
      data-testid="tour-card"
      data-step={step.id}
      data-side={place.side}
      style:top="{place.top}px"
      style:left="{place.left}px"
    >
      {#key tour.step}
        <div class="content">
          {#if step.id === "welcome"}<span class="mark"><WheelMark size={28} /></span>{/if}
          <div class="head">
            <h2 id="tour-title">{step.title}</h2>
            <button type="button" class="skip" data-testid="tour-skip" onclick={() => tour.close("skip")}>Skip tour</button>
          </div>
          <p id="tour-body" class="body">{step.body}</p>
          {#if step.jobDiagram}<div class="diagram"><JobDiagram testid="tour-jobs-step" /></div>{/if}
          {#if step.note}<p class="note">{step.note}</p>{/if}
          {#if target.kind === "center" && step.anchors.length > 0}
            <p class="note" data-testid="tour-not-here">{step.id === "project" ? "Open Chats to see the Add project button." : step.id === "plan" ? "You will see it after your first long-horizon message." : "It shows once a chat is open."}</p>
          {/if}
        </div>
      {/key}
      <div class="foot">
        <ol class="dots" aria-label="Step {tour.step + 1} of {TOUR_STEPS.length}">
          {#each TOUR_STEPS as s, i (s.id)}
            <li class:on={i === tour.step} class:done={i < tour.step} aria-current={i === tour.step ? "step" : undefined}><span class="sr">{s.title}</span></li>
          {/each}
        </ol>
        <div class="btns">
          <Button variant="ghost" size="sm" data-testid="tour-later" onclick={() => tour.close("later")}>Later</Button>
          {#if tour.step > 0}<Button variant="secondary" size="sm" data-testid="tour-back" onclick={() => tour.back()}>Back</Button>{/if}
          <Button variant="primary" size="sm" data-testid="tour-next" onclick={() => tour.next()}>{tour.last ? "Done" : "Next"}</Button>
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .tour { position: fixed; inset: 0; z-index: 60; }
  .catch { position: absolute; inset: 0; }
  .catch.dim { background: oklch(0.1 0.005 75 / 0.55); }
  :global([data-theme="light"]) .catch.dim { background: oklch(0.3 0.01 75 / 0.25); }
  .spot {
    position: absolute;
    border-radius: var(--radius-md);
    box-shadow: 0 0 0 1.5px var(--accent), 0 0 0 9999px oklch(0.1 0.005 75 / 0.55);
    pointer-events: none;
    transition: top var(--dur-fast) var(--ease-out), left var(--dur-fast) var(--ease-out), width var(--dur-fast) var(--ease-out), height var(--dur-fast) var(--ease-out);
  }
  :global([data-theme="light"]) .spot { box-shadow: 0 0 0 1.5px var(--accent), 0 0 0 9999px oklch(0.3 0.01 75 / 0.25); }
  .card {
    position: absolute;
    width: min(320px, calc(100vw - 24px));
    padding: var(--s-4) var(--s-4) var(--s-3);
    border-radius: var(--radius-lg);
    background: var(--bg-2);
    box-shadow: var(--shadow-overlay);
    color: var(--text-1);
    user-select: text;
    transition: top var(--dur-fast) var(--ease-out), left var(--dur-fast) var(--ease-out);
  }
  .card.centered { width: min(360px, calc(100vw - 24px)); }
  .card.wide { width: min(420px, calc(100vw - 24px)); }
  .diagram { margin-top: var(--s-3); padding: var(--s-3); border-radius: var(--radius-md); background: var(--bg-1); border: 1px solid var(--border-subtle); }
  .content { animation: tour-in var(--dur-fast) var(--ease-out); }
  @keyframes tour-in { from { opacity: 0; transform: translateY(2px); } }
  .mark { display: flex; color: var(--accent); margin-bottom: var(--s-3); }
  .head { display: flex; align-items: baseline; justify-content: space-between; gap: var(--s-3); }
  h2 { margin: 0; font-size: var(--fs-14); font-weight: var(--w-strong); color: var(--text-1); }
  .skip {
    flex: none;
    padding: 2px var(--s-1);
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-3);
    font-size: var(--fs-12);
    cursor: pointer;
  }
  .skip:hover { color: var(--text-1); background: var(--bg-3); }
  .skip:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .body { margin: var(--s-2) 0 0; font-size: var(--fs-13); line-height: 1.5; color: var(--text-2); }
  .note { margin: var(--s-2) 0 0; font-size: var(--fs-12); line-height: 1.45; color: var(--text-3); }
  .foot { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); margin-top: var(--s-4); }
  .dots { display: flex; gap: 5px; margin: 0; padding: 0; list-style: none; }
  .dots li { width: 6px; height: 6px; border-radius: 50%; background: var(--border-strong); }
  .dots li.done { background: var(--text-3); }
  .dots li.on { width: 16px; border-radius: 3px; background: var(--accent); }
  .btns { display: flex; align-items: center; gap: var(--s-1); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  @media (prefers-reduced-motion: reduce) {
    .spot, .card { transition: none; }
    .content { animation: none; }
  }
  :global([data-motion="reduce"]) .spot, :global([data-motion="reduce"]) .card { transition: none; }
  :global([data-motion="reduce"]) .content { animation: none; }
</style>
