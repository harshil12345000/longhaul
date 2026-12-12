<!-- The expanded session card (explains visually).
     It shows what the rings cannot: usage per window as gauges with pace and reset, context split by what fills it,
     this chat's switches as toggle chips, and where it works. Almost no prose: details live in tooltips. -->
<script lang="ts">
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import X from "@lucide/svelte/icons/x";
  import Cast from "@lucide/svelte/icons/cast";
  import Coffee from "@lucide/svelte/icons/coffee";
  import Bell from "@lucide/svelte/icons/bell";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import { untrack } from "svelte";
  import { app } from "../../../lib/state/app.svelte";
  import type { QuotaSample } from "../../../lib/ipc/gen";
  import { contextLevel, fmtCost, fmtTokens, heatSegments, sessionResources } from "../chat.logic";
  import type { ChatTab } from "../chat.svelte";
  import ContextBar from "./ContextBar.svelte";
  import StartupCost from "./StartupCost.svelte";
  import SwitchGrid, { type SwitchItem } from "./SwitchGrid.svelte";
  import UsageGauge from "./UsageGauge.svelte";
  import WhereChips from "./WhereChips.svelte";
  import { usageHistory } from "./history.svelte";
  import { ondemand } from "./ondemand.svelte";
  import { loadCounts } from "./ondemand.logic";
  import { contextParts, contextSegments, showCompact, startupTokens, usageGauge } from "./vitals.logic";

  let {
    tab, quota, limit, nowSec, pinned, onpin, onclose, onmemory,
  }: {
    tab: ChatTab; quota: QuotaSample[]; limit: number; nowSec: number; pinned: boolean;
    onpin: () => void; onclose: () => void; onmemory: () => void;
  } = $props();

  let el = $state<HTMLElement | null>(null);

  const st = $derived(tab.state);
  const used = $derived(st.contextTokens);
  const level = $derived(contextLevel(limit > 0 ? used / limit : 0));
  const heat = $derived(heatSegments(st.items));
  const startup = $derived(startupTokens(st.startupAt, heat));
  const segments = $derived(contextSegments(contextParts(heat, used, startup), limit));
  const res = $derived(sessionResources(st.items));

  $effect(() => {
    const q = quota;
    untrack(() => usageHistory.record(q));
  });

  const gauges = $derived(quota.map((q) => ({ g: usageGauge(q, nowSec, usageHistory.get(q.provider, q.window)), h: usageHistory.get(q.provider, q.window) })));

  const switches = $derived<SwitchItem[]>([
    { id: "remote", label: "Remote", icon: Cast, on: false, hint: "Control this chat from your phone.", locked: "Not offered for chats started here yet." },
    { id: "awake", label: "Awake", icon: Coffee, on: tab.keepAwake, hint: "Keep this computer awake while this chat works.", toggle: (c) => tab.setKeepAwake(c) },
    { id: "notify", label: "Notify", icon: Bell, on: tab.notify, hint: "Notify me when a reply finishes or needs me.", toggle: (c) => (tab.notify = c) },
    { id: "approve", label: "Auto approve", icon: ShieldCheck, on: tab.autoApprove, hint: "Reading, searching and listing files never ask.", toggle: (c) => (tab.autoApprove = c) },
    { id: "plan", label: "Plan first", icon: ListChecks, on: tab.permission === "plan", hint: "Claude plans and changes nothing until this is off.", toggle: (c) => tab.setPlanFirst(c) },
  ]);

  // Focus moves into the card when it opens so Tab and Escape work from the keyboard.
  $effect(() => {
    el?.focus({ preventScroll: true });
  });
</script>

<div class="card" role="dialog" aria-label="This session" tabindex="-1" bind:this={el} data-testid="session-card">
  <div class="head">
    <span class="h">This session</span>
    {#if st.totals.turns}
      <span class="cost" data-testid="session-cost" title="Cost of this chat so far">{fmtCost(st.totals.costUsd)} · {st.totals.turns} {st.totals.turns === 1 ? "turn" : "turns"}</span>
    {/if}
    <button type="button" class="ib" aria-label={pinned ? "Unpin" : "Pin open"} title={pinned ? "Unpin" : "Pin open"} aria-pressed={pinned} onclick={onpin}>
      {#if pinned}<PinOff size={13} />{:else}<Pin size={13} />{/if}
    </button>
    <button type="button" class="ib" aria-label="Close" title="Close (Esc)" data-testid="session-card-close" onclick={onclose}><X size={13} /></button>
  </div>

  <div class="body">
    <section aria-label="Usage">
      <h3>Usage</h3>
      {#if gauges.length}
        {#each gauges as { g, h } (g.window)}<UsageGauge {g} history={h} {nowSec} />{/each}
        <p class="key" aria-hidden="true"><b class="k-now"></b>now<b class="k-end"></b>at reset</p>
      {:else}
        <div class="nogauge" data-testid="vitals-usage-gauge" data-state="none"><i></i><span>No reading</span></div>
      {/if}
    </section>

    <section aria-label="Context">
      <h3 title="Trim long chats from the strip on the transcript edge">Context <span class="num">{fmtTokens(used)} / {fmtTokens(limit)}</span></h3>
      <ContextBar {segments} {used} {limit} {level} compact={showCompact(used, limit)} oncompact={() => tab.compact()} />
    </section>

    <section aria-label="Startup" class="wide">
      <StartupCost
        {startup} setup={st.setup} slim={tab.slim} pending={tab.slimPending} onslim={(on) => (tab.slimOverride = on)}
        mode={tab.startup} loads={loadCounts(tab.startup, ondemand.of(tab.key).added, ondemand.inventory)} startupPending={tab.startupPending}
        onloadall={(on) => ondemand.setLoadAll(tab.key, on)} ontools={() => { onclose(); ondemand.openFor = tab.key; }}
      />
    </section>

    <section aria-label="Switches">
      <h3>This chat</h3>
      <SwitchGrid items={switches} />
    </section>

    <section aria-label="Where">
      <h3>Where</h3>
      <WhereChips cwd={tab.cwd} branch={app.branch} memory={res.memory} skills={res.skills} agents={res.agents} {onmemory} />
    </section>
  </div>
</div>

<style>
  .card {
    container-type: inline-size;
    position: absolute; left: var(--s-6); right: var(--s-6); bottom: calc(100% + var(--s-2)); z-index: 20;
    background: var(--bg-2); border-radius: var(--radius-lg); box-shadow: var(--shadow-overlay); padding: var(--s-3) var(--s-4) var(--s-4);
    transform-origin: bottom left; animation: spring var(--dur-slow) var(--ease-detent);
    max-height: min(520px, 62vh); overflow: auto;
  }
  .card:focus-visible { outline: 0; box-shadow: var(--shadow-overlay), var(--focus-ring); }
  @keyframes spring { from { opacity: 0; transform: translateY(8px) scale(0.96); } to { opacity: 1; transform: none; } }
  .head { display: flex; align-items: center; gap: var(--s-2); margin-bottom: var(--s-3); min-width: 0; }
  .h { flex: 1; font-weight: var(--w-strong); font-size: var(--fs-13); color: var(--text-1); }
  .cost { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; }
  .ib { display: inline-grid; place-items: center; width: 24px; height: 24px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-3); cursor: pointer; flex: none; }
  .ib:hover { color: var(--text-1); background: var(--bg-3); }
  .ib:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .body { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--s-4); }
  @container (min-width: 520px) {
    .body { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: var(--s-4) var(--s-6); }
    .wide { grid-column: 1 / -1; }
  }
  section { display: flex; flex-direction: column; gap: var(--s-3); min-width: 0; }
  h3 {
    margin: 0; font-size: var(--fs-11); font-weight: var(--w-strong); color: var(--text-3); text-transform: none; letter-spacing: 0.01em;
    display: flex; justify-content: space-between; align-items: baseline;
  }
  .num { font-family: var(--font-mono); font-weight: normal; color: var(--text-2); }
  .key { display: flex; align-items: center; gap: 6px; margin: calc(-1 * var(--s-1)) 0 0; font-size: var(--fs-11); color: var(--text-3); }
  .k-now { width: 2px; height: 10px; border-radius: 1px; background: var(--text-1); }
  .k-end { width: 7px; height: 7px; margin-left: var(--s-2); transform: rotate(45deg); border: 1.5px solid var(--text-1); border-radius: 1px; }
  .hint { margin: 0; font-size: var(--fs-11); color: var(--text-3); }
  .nogauge { display: flex; flex-direction: column; gap: 6px; font-size: var(--fs-12); color: var(--text-3); }
  .nogauge i { display: block; height: 8px; border-radius: 4px; background: var(--bg-4); }
</style>
