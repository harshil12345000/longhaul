<!-- While a turn runs: a calm, centered line just above the composer. The wheel mark turns slowly and a
     shimmering verb turns over every 2 to 3 seconds ("Combobulating…", "Reading closely…"), picked by what
     Claude is doing and never the same twice in a row. Under it one collapsed row, "Thinking" with the elapsed
     time, holds everything verbose of this turn: its thinking and its tool calls. Nothing shows when idle, and no
     timer runs then. The shimmer and the turn stop under prefers-reduced-motion. -->
<script lang="ts">
  import { untrack } from "svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";
  import WheelMark from "../../lib/ui/WheelMark.svelte";
  import { statusLine } from "./chat.logic";
  import type { ChatTab } from "./chat.svelte";
  import { detailOf, elapsedWords, phaseOf, pickVerb, rotates, turnLog, verbDelay } from "./working.logic";

  let { tab, now }: { tab: ChatTab; now: number } = $props();

  const st = $derived(tab.state);
  const running = $derived(st.running);
  const phase = $derived(phaseOf(st));
  const moving = $derived(rotates(phase));
  const detail = $derived(running ? detailOf(st) : null);
  const plain = $derived(running ? statusLine(st, now) : null);
  const elapsed = $derived(st.turnStartedAt ? elapsedWords(now - st.turnStartedAt) : "");

  let verb = $state("");
  let timer = 0;
  function schedule(p: typeof phase) {
    timer = window.setTimeout(() => {
      verb = pickVerb(p, verb);
      schedule(p);
    }, verbDelay());
  }
  $effect(() => {
    const p = phase;
    const r = running;
    untrack(() => {
      clearTimeout(timer);
      timer = 0;
      if (!r) {
        verb = "";
        return;
      }
      verb = pickVerb(p, verb);
      if (rotates(p)) schedule(p);
    });
    return () => clearTimeout(timer);
  });

  // Collapsed by default, and closed again when the next turn starts.
  let open = $state(false);
  const turnAt = $derived(st.turnStartedAt);
  $effect(() => {
    void turnAt;
    untrack(() => (open = false));
  });
  const log = $derived(open ? turnLog(st.items, tab.cwd) : null);
</script>

{#if running}
  <div class="working" data-testid="working-indicator" data-phase={phase}>
    <div class="line">
      <span class="mark" class:turning={moving}><WheelMark size={15} /></span>
      {#key verb}<span class="verb" class:shimmer={moving} class:needs={phase === "waiting"} data-testid="working-verb">{verb}</span>{/key}
    </div>
    <button type="button" class="toggle" aria-expanded={open} aria-controls="thinking-log" data-testid="thinking-toggle" onclick={() => (open = !open)}>
      <ChevronRight size={12} aria-hidden="true" class={open ? "rot" : ""} />
      <span>Thinking</span>
      {#if elapsed}<span class="el">{elapsed}</span>{/if}
      {#if detail}<span class="detail" title={detail}>{detail}</span>{/if}
    </button>
    {#if open && log}
      <div class="log" id="thinking-log" data-testid="thinking-log">
        {#if !log.thinking.length && !log.tools.length}
          <p class="quiet">Nothing to read yet. Claude's reasoning and each step it takes show here as they happen.</p>
        {/if}
        {#each log.thinking as t, i (i)}
          <p class="thought">{t.text}</p>
        {/each}
        {#if log.tools.length}
          <ul class="tools" aria-label="Steps this turn">
            {#each log.tools as t (t.id)}
              <li class:err={t.error}>
                {#if !t.done}<span class="dot" role="img" aria-label="Running"></span>{:else if t.error}<X size={11} aria-label="Failed" />{:else}<Check size={11} aria-label="Done" />{/if}
                <span class="tw" title={t.words}>{t.words}</span>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
    <span class="sr" aria-live="polite">{plain}</span>
  </div>
{/if}

<style>
  .working {
    display: flex; flex-direction: column; align-items: center; gap: 2px; flex: none; max-width: 760px; width: 100%; margin: 0 auto;
    padding: var(--s-2) var(--s-6) var(--s-1); animation: in var(--dur-base) var(--ease-out);
  }
  @keyframes in { from { opacity: 0; transform: translateY(4px); } }
  .line { display: inline-flex; align-items: center; gap: var(--s-2); height: 22px; }
  .mark { display: inline-grid; place-items: center; color: var(--text-2); }
  .mark.turning { animation: turn 4.8s linear infinite; }
  @keyframes turn { to { transform: rotate(360deg); } }
  .verb { font-size: var(--fs-13); font-weight: var(--w-medium); color: var(--text-1); white-space: nowrap; animation: verb var(--dur-base) var(--ease-out); }
  @keyframes verb { from { opacity: 0; transform: translateY(3px); } }
  .verb.needs { color: var(--warn); }
  .shimmer {
    --base: color-mix(in oklch, var(--text-1) 72%, var(--text-2));
    background: linear-gradient(100deg, var(--base) 0%, var(--base) 38%, var(--text-1) 45%, color-mix(in oklch, var(--accent) 70%, var(--text-1)) 50%, var(--text-1) 55%, var(--base) 62%, var(--base) 100%);
    background-size: 260% 100%; -webkit-background-clip: text; background-clip: text; color: transparent;
    animation: verb var(--dur-base) var(--ease-out), sheen 2.4s linear infinite;
  }
  @keyframes sheen { from { background-position: 100% 0; } to { background-position: 0 0; } }
  .toggle {
    display: inline-flex; align-items: center; gap: var(--s-1); max-width: 100%; min-width: 0; height: 22px; padding: 0 var(--s-2);
    border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-3); font: inherit; font-size: var(--fs-12); cursor: pointer;
  }
  .toggle:hover { color: var(--text-1); background: var(--bg-2); }
  .toggle:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .toggle :global(.rot) { transform: rotate(90deg); }
  .toggle :global(svg) { flex: none; transition: transform var(--dur-fast) var(--ease-out); }
  .el { font-family: var(--font-mono); font-size: var(--fs-11); }
  .detail { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; color: var(--text-3); }
  .detail::before { content: "·"; margin: 0 var(--s-1); }
  .log {
    align-self: stretch; margin-top: var(--s-1); max-height: min(36vh, 300px); overflow: auto; padding: var(--s-3) var(--s-4);
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); animation: in var(--dur-fast) var(--ease-out);
  }
  .thought { margin: 0 0 var(--s-3); color: var(--text-2); font-size: var(--fs-13); line-height: var(--lh-prose); white-space: pre-wrap; user-select: text; }
  .quiet { margin: 0; color: var(--text-3); font-size: var(--fs-12); }
  .tools { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  .tools li { display: flex; align-items: center; gap: var(--s-2); min-width: 0; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); }
  .tools li :global(svg) { flex: none; color: var(--success, var(--text-3)); }
  .tools li.err { color: var(--danger); }
  .tools li.err :global(svg) { color: var(--danger); }
  .tw { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .dot { width: 6px; height: 6px; margin: 0 2.5px; border-radius: 50%; background: var(--accent); flex: none; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  @media (prefers-reduced-motion: reduce) {
    .mark.turning, .working, .verb, .log { animation: none; }
    .shimmer { animation: none; background: none; color: var(--text-1); }
  }
</style>
