<!-- Session Vitals: one quiet line above the composer with usage and context rings, the
     model chip and chips that appear only when non zero; one smart nudge at a time; the gauges expand the
     session card (vitals/SessionCard.svelte) in place with a short spring. Esc closes it; a click outside closes it
     unless it is pinned. Usage is always "N% left": the shared number from jobs.usage (the status bar's) when it is
     Claude's, else the highest used Claude window, the same pick. -->
<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import { app } from "../../lib/state/app.svelte";
  import { jobs } from "../../lib/state/jobs.svelte";
  import { pickSample, usageTooltip } from "../../lib/shell/quota.logic";
  import ModelPicker, { type ModelChoice } from "../../lib/ui/ModelPicker.svelte";
  import { accounts } from "../../lib/state/accounts.svelte";
  import Ring from "./Ring.svelte";
  import SessionCard from "./vitals/SessionCard.svelte";
  import { contextWindowFor, usageState } from "./vitals/vitals.logic";
  import { windows } from "./vitals/windows.svelte";
  import { effortLevel } from "../../lib/ui/models";
  import { untrack } from "svelte";
  import {
    contextLevel, fmtTokens, modelLabel, pickNudge, sessionResources,
  } from "./chat.logic";
  import type { ChatTab } from "./chat.svelte";

  let { tab, now }: { tab: ChatTab; now: number } = $props();

  let open = $state(false);
  let memOpen = $state(false);
  /** Transcript rows that read a memory file (removing the memory trims them). */
  function memoryRows(m: string): string[] {
    const keys: string[] = [];
    for (const it of st.items) {
      if (it.kind !== "assistant") continue;
      if (it.parts.some((p) => p.kind === "tool" && JSON.stringify(p.tool.input).replace(/\\+/g, "/").includes(m))) keys.push(it.key);
    }
    return keys;
  }
  let pinned = $state(false);
  let root = $state<HTMLElement | null>(null);
  /** The gauge that opened the card; focus goes back to it when the card closes from the keyboard. */
  let opener: HTMLElement | null = null;

  function toggle(e: MouseEvent) {
    opener = e.currentTarget as HTMLElement;
    open = !open;
  }
  function close(refocus = true) {
    open = false;
    if (refocus) opener?.focus({ preventScroll: true });
  }

  const st = $derived(tab.state);
  const nowSec = $derived(Math.floor(now / 1000));
  const quota = $derived(app.providers.find((p) => p.provider === "claude")?.quota ?? []);
  const sample = $derived(pickSample(quota));
  /** The one usage number: the status bar's when it shows Claude, else the same pick from Claude's windows. */
  const shared = $derived(jobs.usage?.provider === "claude" ? jobs.usage : null);
  const usageLeft = $derived(
    shared ? (shared.utilization === null ? null : Math.max(0, 1 - shared.utilization)) : sample && sample.utilization !== null ? Math.max(0, 1 - sample.utilization) : null,
  );
  const usageTone = $derived(usageLeft === null ? "neutral" : ({ calm: "success", watch: "warn", danger: "danger" } as const)[usageState(usageLeft)]);
  // The window follows the picker at once: changing the model updates the context window.
  const limit = $derived(contextWindowFor(tab.model, st.model, st.windowSeen, windows.learned));
  $effect(() => {
    const seen = st.windowSeen;
    if (seen) untrack(() => windows.learn(seen.model, seen.window));
  });
  // The picker's account row shows each account's email as a tooltip: ask the CLIs once (only with 2 or more accounts).
  $effect(() => {
    if (accounts.show) untrack(() => accounts.ensureEmails());
  });
  const pick = $derived(tab.pendingPick);
  const pickWords = $derived(pick ? `${modelLabel(pick.model)}${pick.effort && pick.effort !== "null" ? `, ${effortLevel(pick.effort).label.toLowerCase()} effort` : ""}` : "");
  const ctxFrac = $derived(st.contextTokens / limit);
  const level = $derived(contextLevel(ctxFrac));
  const res = $derived(sessionResources(st.items));
  const nudge = $derived(
    pickNudge({ contextFrac: ctxFrac, usageLeft, provider: "claude", queued: tab.queue.length, pending: st.pending, dismissed: tab.dismissed }),
  );
  const choice = $derived<ModelChoice>({ provider: "claude", model: tab.model, effort: tab.effort, auto: tab.auto });

  function apply(v: ModelChoice) {
    tab.model = v.model;
    tab.effort = v.effort;
    tab.auto = v.auto;
  }

  function act(id: string) {
    if (id === "compact") tab.compact();
    else if (id === "queued-waiting") document.querySelector<HTMLElement>('[data-testid="permission-card"]')?.scrollIntoView({ block: "center", behavior: "smooth" });
    else if (id.startsWith("switch-")) {
      open = true;
    }
    tab.dismiss(id);
  }

  $effect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector(".mp")) { e.stopPropagation(); close(); }
    };
    const onDown = (e: PointerEvent) => {
      const t = e.target as HTMLElement;
      if (!pinned && root && !root.contains(t) && !t.closest(".mp")) close(false);
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", onDown, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", onDown, true);
    };
  });

  const usageTitle = $derived(sample ? usageTooltip("claude", sample, nowSec) : "No usage reading yet");
</script>

<div class="vitals" bind:this={root} data-testid="vitals">
  {#if open}
    <SessionCard
      {tab} {quota} {limit} {nowSec} {pinned}
      onpin={() => (pinned = !pinned)}
      onclose={() => close()}
      onmemory={() => { memOpen = true; if (!pinned) open = false; }}
    />
  {/if}

  {#if memOpen && res.memory.length}
    <div class="mem" role="dialog" aria-label="Memory in this chat" data-testid="memory-list">
      <div class="card-head"><span class="h">Memory in this chat</span><button type="button" class="ib" aria-label="Close" onclick={() => (memOpen = false)}><X size={13} /></button></div>
      <p class="quiet">What Claude read about this project. Removed items are left out of future turns.</p>
      <ul>
        {#each res.memory as m (m)}
          {@const keys = memoryRows(m)}
          {@const removed = keys.length > 0 && keys.every((k) => tab.trimmed.has(k))}
          <li class:removed>
            <span class="mono" title={m}>{m}</span>
            {#if removed}
              <button type="button" class="link" onclick={() => keys.forEach((k) => tab.toggleTrim(k, false))}>Put back</button>
            {:else}
              <button type="button" class="link" data-testid="memory-remove" onclick={() => keys.forEach((k) => tab.toggleTrim(k, true))}>Remove from this chat</button>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/if}

  {#if nudge}
    <div class="nudge" role="status" data-testid="nudge">
      <span>{nudge.text}</span>
      <button type="button" class="nact" onclick={() => act(nudge.id)}>{nudge.action}</button>
      <button type="button" class="ib" aria-label="Dismiss" onclick={() => tab.dismiss(nudge.id)}><X size={12} /></button>
    </div>
  {/if}

  <div class="bar-line">
    <button type="button" class="gauge" title={usageTitle} aria-expanded={open} data-testid="vitals-usage" onclick={toggle}>
      <Ring value={usageLeft ?? 0} tone={usageTone} estimated={shared ? shared.estimated : sample?.source === "estimated"} />
      <span class="num">{usageLeft === null ? "Usage" : `${Math.round(usageLeft * 100)}% left`}</span>
    </button>
    <button type="button" class="gauge {level}" title="Context: {fmtTokens(st.contextTokens)} of {fmtTokens(limit)} tokens" aria-expanded={open} data-testid="vitals-context" onclick={toggle}>
      <Ring value={ctxFrac} tone={level === "ok" ? "accent" : level} />
      <span class="num">{fmtTokens(st.contextTokens)} of {fmtTokens(limit)}</span>
    </button>
    <ModelPicker
      value={choice} onapply={apply} allowed={["claude"]} data-testid="composer-model" effortTestid="composer-effort"
      accounts={accounts.list.filter((a) => a.kind === "claude").map((a) => ({ ...a, email: accounts.email(a.id) }))}
      account={tab.runAccount ?? accounts.current(tab.key, tab.sessionId, tab.cwd)}
      onaccount={(id) => { if (tab.empty && !tab.chatId) accounts.choose(tab.key, tab.cwd, id); }}
      accountNote={tab.empty && !tab.chatId ? null : "This chat already started here. To move it, use Continue on another account."}
    />
    {#if res.memory.length}<button type="button" class="chip" aria-expanded={memOpen} data-testid="vitals-memory" onclick={() => (memOpen = !memOpen)}>Memory {res.memory.length}</button>{/if}
    {#if res.skills.length}<button type="button" class="chip" onclick={() => (open = true)}>Skills {res.skills.length}</button>{/if}
    {#if tab.queue.length}<span class="chip q">Queued {tab.queue.length}</span>{/if}
    {#if pick}<span class="chip q" data-testid="vitals-pending" title="The model and effort you picked apply from your next message">Next message: {pickWords}</span>{/if}
  </div>
</div>

<style>
  .vitals { position: relative; max-width: 760px; width: 100%; margin: 0 auto; padding: 0 var(--s-6); }
  .bar-line { display: flex; align-items: center; gap: var(--s-2); height: 30px; min-width: 0; flex-wrap: nowrap; overflow: hidden; }
  .gauge {
    display: inline-flex; align-items: center; gap: var(--s-1); height: 24px; padding: 0 var(--s-2) 0 var(--s-1); border-radius: 12px;
    border: 0; background: none; color: var(--text-2); font: inherit; cursor: pointer; white-space: nowrap;
  }
  .gauge:hover { background: var(--bg-3); color: var(--text-1); }
  .gauge.warn .num { color: var(--warn); }
  .gauge.danger .num { color: var(--danger); }
  .num { font-family: var(--font-mono); font-size: var(--fs-11); }
  .chip {
    height: 22px; padding: 0 var(--s-2); border-radius: 11px; border: 1px solid var(--border-subtle); background: none; color: var(--text-3);
    font: inherit; font-size: var(--fs-11); cursor: pointer; white-space: nowrap; display: inline-flex; align-items: center;
  }
  .chip:hover { color: var(--text-1); }
  .chip.q { cursor: default; color: var(--text-2); }
  .nudge {
    display: flex; align-items: center; gap: var(--s-3); margin-bottom: var(--s-2); padding: var(--s-1) var(--s-1) var(--s-1) var(--s-3);
    border-radius: var(--radius-md); background: var(--accent-wash); color: var(--text-1); font-size: var(--fs-12);
    animation: rise var(--dur-base) var(--ease-out);
  }
  .nudge span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .nact { height: 22px; padding: 0 var(--s-3); border-radius: var(--radius-sm); border: 0; background: var(--accent); color: var(--accent-ink); font: inherit; font-size: var(--fs-12); font-weight: var(--w-medium); cursor: pointer; }
  .ib { display: inline-grid; place-items: center; width: 22px; height: 22px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-3); cursor: pointer; }
  .ib:hover { color: var(--text-1); background: var(--bg-3); }
  .mem {
    position: absolute; left: var(--s-6); bottom: calc(100% + var(--s-2)); z-index: 20; width: min(380px, calc(100% - 2 * var(--s-6)));
    background: var(--bg-2); border-radius: var(--radius-lg); box-shadow: var(--shadow-overlay); padding: var(--s-3) var(--s-4);
    animation: spring var(--dur-slow) var(--ease-detent); transform-origin: bottom left;
  }
  .mem ul { list-style: none; margin: var(--s-3) 0 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-2); }
  .mem li { display: flex; align-items: center; gap: var(--s-3); justify-content: space-between; min-width: 0; }
  .mem li.removed .mono { color: var(--text-3); text-decoration: line-through; }
  .link { background: none; border: 0; padding: 0; color: var(--accent); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap; }
  .link:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .card-head { display: flex; align-items: center; gap: var(--s-1); margin-bottom: var(--s-2); }
  .card-head .h { flex: 1; font-weight: var(--w-strong); font-size: var(--fs-13); }
  .quiet { margin: 0; font-size: var(--fs-12); color: var(--text-3); line-height: var(--lh-ui); }
  .mono { margin: 0; font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  @keyframes spring { from { opacity: 0; transform: translateY(8px) scale(0.96); } to { opacity: 1; transform: none; } }
  @keyframes rise { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: none; } }
  .gauge:focus-visible, .chip:focus-visible, .ib:focus-visible, .nact:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
</style>
