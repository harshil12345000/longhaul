<!-- The task tree: indented rows with status glyph, title, what the agent is doing, the check in plain words and a
     Prove it button on every done task (the stored failing output, then the passing output). `compact` (the chat's
     right panel) puts the status word on the check line so the title keeps the width. -->
<script lang="ts">
  import type { EpisodeView, RunView } from "../../lib/ipc/gen";
  import { app } from "../../lib/state/app.svelte";
  import { StatusGlyph, Tooltip } from "../../lib/ui";
  import { OB_WORDS, checkDetail, checkWords, criticalPath, obGlyph, treeRows } from "./job.logic";
  import ProveIt from "./ProveIt.svelte";
  import FlaskConical from "@lucide/svelte/icons/flask-conical";
  import { advanced } from "./advanced.svelte";
  import { runs } from "./store.svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let { view, compact = false }: { view: RunView; compact?: boolean } = $props();
  /** Tasks whose proof is open. */
  let proofs = $state.raw<Set<string>>(new Set());
  function toggleProof(oid: string) {
    const next = new Set(proofs);
    if (next.has(oid)) next.delete(oid);
    else next.add(oid);
    proofs = next;
  }
  const proven = (s: string) => s === "discharged" || s === "accepted" || s === "provisional";
  const rows = $derived(treeRows(view.obligations, runs.collapsed));
  const crit = $derived(criticalPath(view.obligations));
  const paused = $derived(new Set(app.providers.filter((p) => p.health.type === "paused").map((p) => p.provider)));
  const liveEp = $derived.by(() => {
    const m = new Map<string, EpisodeView>();
    for (const e of view.episodes) if (e.state !== "ended") m.set(e.oid, e);
    return m;
  });
  let list: HTMLElement | undefined = $state();

  function detail(oid: string): string | null {
    const o = view.obligations.find((x) => x.obligation.id === oid)!;
    const e = liveEp.get(oid);
    if (e) {
      const last = e.progress[e.progress.length - 1];
      const what = e.state === "queued" ? "About to start" : last ?? "Starting";
      return advanced.on ? `${what} · try ${e.attempt}` : what;
    }
    if (o.obligation.status === "parked") {
      const q = view.steering.flatMap((s) => s.proposal.ops).find((op) => op.type === "park" && op.oid === oid);
      return q && q.type === "park" ? q.question : "Waiting for your answer";
    }
    if (o.obligation.status === "provisional") return "Passed its check. Open your Inbox to approve it.";
    if (o.last_failure) return o.last_failure;
    return null;
  }

  function keydown(e: KeyboardEvent) {
    const ids = rows.map((r) => r.ov.obligation.id);
    const i = runs.selected ? ids.indexOf(runs.selected) : -1;
    let next = -1;
    if (e.key === "ArrowDown" || e.key === "j") next = Math.min(ids.length - 1, i + 1);
    else if (e.key === "ArrowUp" || e.key === "k") next = Math.max(0, i - 1);
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = ids.length - 1;
    else if ((e.key === "ArrowRight" || e.key === "ArrowLeft") && i >= 0) {
      const r = rows[i];
      if (r.hasChildren && r.expanded === (e.key === "ArrowLeft")) runs.toggle(ids[i]);
      e.preventDefault();
      return;
    } else return;
    e.preventDefault();
    if (next >= 0) {
      runs.selected = ids[next];
      list?.querySelectorAll<HTMLElement>('[role="treeitem"]')[next]?.focus();
    }
  }
</script>

<div class="tree" class:adv={advanced.on} class:compact role="tree" aria-label="Tasks" data-testid="obligation-tree" bind:this={list} tabindex="-1" onkeydown={keydown}>
  {#each rows as r, i (r.ov.obligation.id)}
    {@const o = r.ov.obligation}
    {@const ep = liveEp.get(o.id)}
    {@const d = detail(o.id)}
    {@const sel = runs.selected === o.id}
    <div
      class="row"
      class:sel
      class:active={o.status === "active"}
      role="treeitem"
      aria-level={r.depth + 1}
      aria-selected={sel}
      aria-expanded={r.hasChildren ? r.expanded : undefined}
      tabindex={sel || (!runs.selected && i === 0) ? 0 : -1}
      style:--depth={r.depth}
      data-testid="obligation-row"
      data-oid={o.id}
      onclick={() => (runs.selected = o.id)}
      onkeydown={(e) => e.key === "Enter" && (runs.selected = o.id)}
    >
      <span class="twisty">
        {#if r.hasChildren}
          <button class="chev" class:open={r.expanded} tabindex="-1" aria-label={r.expanded ? `Collapse ${o.id}` : `Expand ${o.id}`} onclick={(e) => { e.stopPropagation(); runs.toggle(o.id); }}>
            <ChevronRight size={12} />
          </button>
        {/if}
      </span>
      <span class="g"><StatusGlyph status={obGlyph(o.status, !!ep && paused.has(ep.model.provider))} size={13} label={OB_WORDS[o.status]} /></span>
      {#if advanced.on}
        <span class="id">{#if crit.has(o.id)}<span class="crit" title="On the longest path to done"></span>{/if}{o.id}</span>
      {/if}
      <span class="main">
        <span class="t" title={o.title}>{o.title}</span>
        {#if d}<span class="d" title={d}>{d}</span>{/if}
        <span class="c">
          {#if compact}<span class="word st-{obGlyph(o.status)}">{OB_WORDS[o.status]}</span><span class="sep" aria-hidden="true">·</span>{/if}
          <span class="cx" title={checkDetail(o.oracle)} data-testid="task-check">{checkDetail(o.oracle)}</span>
        </span>
        {#if proven(o.status)}
          <span class="pv">
            <button type="button" class="prove" aria-expanded={proofs.has(o.id)} onclick={(e) => { e.stopPropagation(); toggleProof(o.id); }} onkeydown={(e) => e.stopPropagation()} data-testid="prove-it">
              <FlaskConical size={12} aria-hidden="true" />{proofs.has(o.id) ? "Hide the proof" : "Prove it"}
            </button>
          </span>
        {/if}
      </span>
      {#if !compact || advanced.on}
      <span class="chips">
        {#if advanced.on}
          <span class="tier">{checkWords(o.oracle)}</span>
          <Tooltip text="Tries left: {o.budget.attempts_left} more tries, {o.budget.escalations_left} with a stronger model, {o.budget.reopens_left} reopens after you say no">
            {#snippet trigger(props)}
              <span {...props} class="measure" aria-label="{o.budget.attempts_left} tries left">{o.budget.attempts_left} tries left</span>
            {/snippet}
          </Tooltip>
        {/if}
        {#if !compact}<span class="word st-{obGlyph(o.status)}">{OB_WORDS[o.status]}</span>{/if}
      </span>
      {/if}
      {#if proofs.has(o.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (only stops the row from taking the click) -->
        <div class="proofrow" onclick={(e) => e.stopPropagation()}><ProveIt {view} oid={o.id} /></div>
      {/if}
      {#if ep && ep.state !== "queued"}<span class="bar" aria-hidden="true"><span style:width="{Math.min(95, 20 + ep.progress.length * 18)}%"></span></span>{/if}
    </div>
  {/each}
</div>

<style>
  .tree { display: flex; flex-direction: column; padding: var(--s-1) var(--s-2) var(--s-4); outline: none; }
  .row {
    position: relative; display: grid; grid-template-columns: 14px 16px minmax(0, 1fr) auto; align-items: start; column-gap: var(--s-2);
    padding: 5px var(--s-2) 5px calc(var(--s-2) + var(--depth) * 18px); border-radius: var(--radius-sm); cursor: pointer; min-height: var(--row-height);
  }
  .row:hover { background: var(--bg-3); }
  .row.sel { background: var(--bg-4); }
  .row:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .twisty, .g { display: flex; align-items: center; height: 18px; }
  .chev { display: grid; place-items: center; width: 14px; height: 14px; padding: 0; border: 0; background: none; color: var(--text-3); cursor: pointer; transition: transform var(--dur-fast) var(--ease-out); }
  .chev.open { transform: rotate(90deg); }
  .id { display: inline-flex; align-items: center; gap: 4px; height: 18px; font-size: var(--fs-12); font-weight: var(--w-medium); color: var(--text-3); }
  .crit { width: 6px; height: 6px; border-radius: 1px; background: var(--accent); transform: rotate(45deg); }
  .main { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
  .t { line-height: 18px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .d { font-size: var(--fs-12); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .row.active .d { color: var(--text-2); }
  .c { display: flex; align-items: baseline; gap: var(--s-1); min-width: 0; font-size: var(--fs-12); color: var(--text-3); }
  .c .word { flex: none; }
  .sep { flex: none; }
  .cx { min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pv { display: flex; padding-top: 2px; }
  .prove {
    display: inline-flex; align-items: center; gap: 5px; height: 22px; padding: 0 var(--s-2); border: 1px solid var(--border-strong); border-radius: var(--radius-sm);
    background: var(--bg-2); color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer;
  }
  .prove:hover { background: var(--bg-3); }
  .prove[aria-expanded="true"] { background: var(--bg-4); }
  .prove:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .proofrow { grid-column: 3 / -1; padding: 0 0 var(--s-2); cursor: auto; }
  .chips { display: flex; align-items: center; gap: var(--s-2); height: 18px; font-size: var(--fs-11); }
  .compact:not(.adv) .row { grid-template-columns: 14px 16px minmax(0, 1fr); }
  .tier { padding: 0 6px; border-radius: var(--radius-xs); background: var(--bg-3); color: var(--text-2); line-height: 16px; }
  .row.sel .tier { background: var(--bg-2); }
  .measure { color: var(--text-3); }
  .adv .row { grid-template-columns: 14px 16px auto minmax(0, 1fr) auto; }
  .word { color: var(--text-3); white-space: nowrap; font-size: var(--fs-12); }
  .word.st-running { color: var(--text-1); }
  .word.st-needs_you { color: var(--warn); }
  .word.st-retired { color: var(--success); }
  .bar { position: absolute; left: calc(var(--s-2) + var(--depth) * 18px + 38px); right: var(--s-2); bottom: 1px; height: 2px; border-radius: 1px; background: var(--bg-3); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width var(--dur-slow) var(--ease-out); }
  @container runs (max-width: 820px) { .tier { display: none; } }
</style>
