<!-- The Team tab of a chat in one glance: a summary line and a segmented bar on top, then every subagent as a
     dense card, working first; finished ones fold into "Done (n)". Works from a 320 px panel up to a wide one. -->
<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import { segments, sortAgents, statsOf, summaryLine, type AgentInfo } from "./agents.logic";
  import AgentCard from "./AgentCard.svelte";

  let { agents, onjump }: { agents: AgentInfo[]; onjump?: (a: AgentInfo) => void } = $props();

  const stats = $derived(statsOf(agents));
  const sorted = $derived(sortAgents(agents));
  const active = $derived(sorted.filter((a) => a.state !== "done"));
  const done = $derived(sorted.filter((a) => a.state === "done"));
  const bar = $derived(segments(stats));

  let showDone = $state(false);
  let openId = $state<string | null>(null);
  const toggle = (id: string) => (openId = openId === id ? null : id);

  // Elapsed times of working agents tick once a second, only while one works.
  let now = $state(Date.now());
  $effect(() => {
    if (!stats.working && !stats.waiting) return;
    const t = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(t);
  });

  const LABEL: Record<string, string> = { working: "working", waiting: "waiting", failed: "failed", done: "done" };
</script>

<section class="ov" aria-label="Subagents" data-testid="agents-overview">
  <header class="sum">
    <p class="line" data-testid="team-summary">
      <span class="total">{summaryLine(stats).split(" · ")[0]}</span>
      {#each summaryLine(stats).split(" · ").slice(1) as part (part)}
        {@const st = part.split(" ")[1]}
        <span class="sep" aria-hidden="true">·</span><span class="part {st}"><span class="sw" aria-hidden="true"></span>{part}</span>
      {/each}
    </p>
    <div class="bar" role="img" aria-label={bar.map((s) => `${s.n} ${LABEL[s.state]}`).join(", ")}>
      {#each bar as s (s.state)}<span class="seg {s.state}" style:flex-grow={s.n}></span>{/each}
    </div>
  </header>

  {#if active.length}
    <ul class="list" aria-label="Working, waiting and failed">
      {#each active as a (a.id)}<AgentCard agent={a} {now} open={openId === a.id} ontoggle={() => toggle(a.id)} {onjump} />{/each}
    </ul>
  {:else}
    <p class="calm">Every subagent finished.</p>
  {/if}

  {#if done.length}
    <button type="button" class="group" aria-expanded={showDone} onclick={() => (showDone = !showDone)} data-testid="agents-done-toggle">
      <ChevronRight size={12} class={showDone ? "chev rot" : "chev"} aria-hidden="true" />
      Done <span class="n">({done.length})</span>
    </button>
    {#if showDone}
      <ul class="list" aria-label="Done">
        {#each done as a (a.id)}<AgentCard agent={a} {now} open={openId === a.id} ontoggle={() => toggle(a.id)} {onjump} />{/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .ov { container: ov / inline-size; display: flex; flex-direction: column; gap: var(--s-1); padding: var(--s-3) var(--s-2) var(--s-2); }
  .sum { display: flex; flex-direction: column; gap: var(--s-2); padding: 0 var(--s-3) var(--s-2); }
  .line { margin: 0; display: flex; flex-wrap: wrap; align-items: baseline; column-gap: var(--s-2); row-gap: 2px; font-size: var(--fs-12); color: var(--text-2); font-variant-numeric: tabular-nums; }
  .total { font-size: var(--fs-13); font-weight: var(--w-strong); color: var(--text-1); }
  .sep { color: var(--text-3); }
  .part { display: inline-flex; align-items: center; gap: 5px; white-space: nowrap; }
  .sw { width: 6px; height: 6px; border-radius: 50%; background: var(--text-3); }
  .part.working .sw, .seg.working { background: var(--info); }
  .part.done .sw, .seg.done { background: var(--success); }
  .part.waiting .sw, .seg.waiting { background: var(--warn); }
  .part.failed .sw, .seg.failed { background: var(--danger); }
  .bar { display: flex; gap: 2px; height: 6px; border-radius: 3px; overflow: hidden; background: var(--bg-3); }
  .seg { flex: 1 1 0; min-width: 4px; }
  .seg.done { opacity: 0.85; }
  .list { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: minmax(0, 1fr); gap: 1px; }
  @container ov (min-width: 620px) { .list { grid-template-columns: repeat(2, minmax(0, 1fr)); column-gap: var(--s-2); } }
  .calm { margin: 0; padding: var(--s-2) var(--s-3); font-size: var(--fs-12); color: var(--text-3); }
  .group {
    display: flex; align-items: center; gap: var(--s-2); margin-top: var(--s-2); height: 26px; padding: 0 var(--s-3); border: 0; border-radius: var(--radius-sm);
    background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); font-weight: var(--w-medium); cursor: pointer; text-align: left;
  }
  .group:hover { background: var(--bg-3); color: var(--text-1); }
  .group:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .group :global(.chev) { color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }
  .group :global(.chev.rot) { transform: rotate(90deg); }
  .n { color: var(--text-3); font-weight: var(--w-regular); font-family: var(--font-mono); font-size: var(--fs-11); }
</style>
