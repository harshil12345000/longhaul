<!-- One subagent in the Team tab: status glyph, name, model, one line of what it does now, time and tokens.
     Click expands it inline: the task it got, its latest messages, its result and a jump to its card in the chat. -->
<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import CornerDownRight from "@lucide/svelte/icons/corner-down-right";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ArrowUpRight from "@lucide/svelte/icons/arrow-up-right";
  import { fmtClock } from "../../job/job.logic";
  import { elapsed, tokensWords, type AgentInfo } from "./agents.logic";

  let { agent: a, now, open = false, ontoggle, onjump }: { agent: AgentInfo; now: number; open?: boolean; ontoggle: () => void; onjump?: (a: AgentInfo) => void } = $props();

  const WORD: Record<AgentInfo["state"], string> = { working: "Working", waiting: "Waiting", done: "Done", failed: "Failed" };
  const took = $derived(elapsed((a.endedAt ?? now) - a.startedAt));
  const cost = $derived(a.costUsd != null ? `$${a.costUsd.toFixed(2)}` : "");
  const tok = $derived(tokensWords(a.tokens).replace(" tokens", " tok"));
  const bodyId = $derived(`agent-body-${a.id}`);
</script>

<li class="card {a.state}" class:open data-testid="agent-card" data-state={a.state}>
  <button type="button" class="head" aria-expanded={open} aria-controls={bodyId} onclick={ontoggle} data-testid="agent-row" title={a.role}>
    <span class="glyph" role="img" aria-label={WORD[a.state]}>
      {#if a.state === "done"}<Check size={10} strokeWidth={3} />
      {:else if a.state === "failed"}<X size={10} strokeWidth={3} />
      {:else if a.state === "waiting"}<Hourglass size={9} strokeWidth={2.5} />
      {:else}<span class="pulse"></span>{/if}
    </span>
    <span class="l1">
      <span class="nm">{a.name}</span>
      {#if a.model}<span class="model">{a.model}</span>{/if}
      <span class="time" title={a.endedAt ? `Took ${took}` : `Running for ${took}`}>{took}</span>
    </span>
    <span class="l2">
      {#if a.state === "waiting" && a.waitingOn}
        <span class="on" data-testid="agent-waiting-on"><CornerDownRight size={11} aria-hidden="true" />waiting on {a.waitingOn}</span>
      {:else}
        <span class="now">{a.now}</span>
      {/if}
      {#if tok || cost}<span class="use" title={[tokensWords(a.tokens), cost].filter(Boolean).join(", ")}>{tok}{#if tok && cost}<span class="cost"> · {cost}</span>{:else if cost}<span class="cost">{cost}</span>{/if}</span>{/if}
    </span>
    <span class="chev" aria-hidden="true"><ChevronDown size={12} /></span>
  </button>
  {#if open}
    <div class="body" id={bodyId}>
      <p class="task"><span class="k">Task</span>{a.role}</p>
      {#if a.state === "waiting"}<p class="task"><span class="k">Now</span>{a.now}</p>{/if}
      {#if a.notes.length}
        <ol class="notes" aria-label="Latest messages">
          {#each a.notes.slice(-4) as n, i (i)}
            <li><span class="from">{n.from}</span><span class="at">{fmtClock(n.at)}</span><p>{n.text}</p></li>
          {/each}
        </ol>
      {/if}
      {#if a.result && a.state !== "working"}
        <div class="result" class:bad={a.state === "failed"}><span class="k">{a.state === "failed" ? "Why it stopped" : "Result"}</span><p>{a.result}</p></div>
      {/if}
      {#if onjump}
        <button type="button" class="jump" onclick={() => onjump?.(a)} data-testid="agent-jump">Jump to transcript<ArrowUpRight size={12} aria-hidden="true" /></button>
      {/if}
    </div>
  {/if}
</li>

<style>
  .card { list-style: none; border-radius: var(--radius-md); }
  .card.open { background: var(--bg-2); box-shadow: inset 0 0 0 1px var(--border-subtle); }
  .head {
    display: grid; grid-template-columns: 16px minmax(0, 1fr) 12px; grid-template-areas: "g l1 c" ". l2 c"; column-gap: var(--s-3); row-gap: 1px;
    width: 100%; padding: 7px var(--s-3); border: 0; border-radius: var(--radius-md); background: none; color: var(--text-1); font: inherit; text-align: left; cursor: pointer;
  }
  .head:hover { background: var(--bg-3); }
  .open .head:hover { background: transparent; }
  .head:focus-visible, .jump:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .glyph { grid-area: g; align-self: center; display: grid; place-items: center; width: 16px; height: 16px; border-radius: 50%; color: var(--bg-0); }
  .done .glyph { background: var(--success); }
  .failed .glyph { background: var(--danger); }
  .waiting .glyph { background: var(--warn); }
  .working .glyph { background: transparent; }
  .pulse { position: relative; width: 8px; height: 8px; border-radius: 50%; background: var(--info); }
  .pulse::after { content: ""; position: absolute; inset: -4px; border-radius: 50%; border: 1.5px solid var(--info); opacity: 0; animation: ping 1.8s var(--ease-out) infinite; }
  @keyframes ping { 0% { transform: scale(0.5); opacity: 0.8; } 80%, 100% { transform: scale(1.3); opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .pulse::after { animation: none; } }
  .l1 { grid-area: l1; display: flex; align-items: baseline; gap: var(--s-2); min-width: 0; }
  .nm { font-size: var(--fs-13); font-weight: var(--w-medium); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .done .nm { color: var(--text-2); font-weight: var(--w-regular); }
  .model { flex: none; padding: 0 5px; border-radius: var(--radius-xs); background: var(--bg-3); color: var(--text-2); font-family: var(--font-mono); font-size: 10px; line-height: 15px; }
  .time { margin-left: auto; flex: none; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); font-variant-numeric: tabular-nums; }
  .working .time { color: var(--text-2); }
  .l2 { grid-area: l2; display: flex; align-items: center; gap: var(--s-3); min-width: 0; font-size: var(--fs-12); }
  .now { flex: 1; min-width: 0; color: var(--text-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .done .now { color: var(--text-3); }
  .failed .now { color: var(--danger); }
  .on { flex: 1; min-width: 0; display: inline-flex; align-items: center; gap: 4px; color: var(--warn); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .on :global(svg) { flex: none; }
  @container ov (max-width: 380px) { .cost { display: none; } }
  .use { flex: none; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; }
  .chev { grid-area: c; align-self: center; display: grid; place-items: center; color: var(--text-3); opacity: 0; transition: transform var(--dur-fast) var(--ease-out), opacity var(--dur-instant); }
  .head:hover .chev, .head:focus-visible .chev, .open .chev { opacity: 1; }
  .open .chev { transform: rotate(180deg); }
  .body { display: flex; flex-direction: column; gap: var(--s-3); padding: 0 var(--s-3) var(--s-3) calc(var(--s-3) + 16px + var(--s-3)); font-size: var(--fs-12); }
  .k { display: block; margin-bottom: 2px; font-size: var(--fs-11); color: var(--text-3); }
  .task { margin: 0; color: var(--text-1); line-height: var(--lh-prose); }
  .notes { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-2); }
  .notes li { display: grid; grid-template-columns: auto auto; justify-content: start; column-gap: var(--s-2); }
  .from { font-weight: var(--w-medium); color: var(--text-1); }
  .at { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .notes p { grid-column: 1 / -1; margin: 0; color: var(--text-2); line-height: var(--lh-prose); overflow-wrap: anywhere; }
  .result p { margin: 0; color: var(--text-1); line-height: var(--lh-prose); overflow-wrap: anywhere; white-space: pre-line; max-height: 9em; overflow: auto; }
  .result.bad p { color: var(--danger); }
  .jump { align-self: flex-start; display: inline-flex; align-items: center; gap: 4px; padding: 0; border: 0; background: none; color: var(--accent-text); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .jump:hover { text-decoration: underline; }
</style>
