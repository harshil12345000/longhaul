<!-- What the system believes you like: each knob's best value so far and how sure it is, in plain words. Bars
     show the plausible range inside the knob's full span and narrow as answers arrive. A knob that stayed narrow
     over several answers may become a rule, but only with an explicit approve. -->
<script lang="ts">
  import { Button } from "../../lib/ui";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Ruler from "@lucide/svelte/icons/ruler";
  import { lab } from "./lab.svelte";
  import { BELIEF_WORDS, belief, formatRange, formatValue } from "./taste.logic";
  import type { Knob } from "../../lib/ipc/gen";

  let showAll = $state(false);
  const answered = $derived(lab.knobs.filter((k) => k.answers > 0).sort((a, b) => b.importance - a.importance || b.answers - a.answers));
  const prior = $derived(lab.knobs.filter((k) => k.answers === 0));
  const pct = (k: Knob, v: number) => ((v - k.min) / (k.max - k.min || 1)) * 100;
</script>

<section class="beliefs" aria-labelledby="bel-title" data-testid="beliefs">
  <h2 id="bel-title">What the system believes you like</h2>

  {#each lab.proposals.slice(0, 1) as k (k.id)}
    <div class="rule" data-testid="rule-proposal">
      <div class="rule-head"><Ruler size={14} strokeWidth={1.75} aria-hidden="true" /> Make this a rule?</div>
      <p>{k.label} has stayed between <b>{formatRange(k, k.range_lo, k.range_hi)}</b> over {k.answers} answers. A rule flags any change outside it.</p>
      <div class="rule-acts">
        <Button size="sm" variant="secondary" onclick={() => lab.approveRule(k)} data-testid="rule-approve">Approve rule</Button>
        <Button size="sm" variant="ghost" onclick={() => lab.dismissRule(k)}>Not now</Button>
        {#if lab.proposals.length > 1}<span class="more-rules">{lab.proposals.length - 1} more after this</span>{/if}
      </div>
    </div>
  {/each}

  <ul class="list">
    {#each answered as k (k.id)}
      {@render row(k)}
    {/each}
    {#if showAll}
      {#each prior as k (k.id)}
        {@render row(k)}
      {/each}
    {/if}
  </ul>
  {#if prior.length}
    <button type="button" class="more" aria-expanded={showAll} onclick={() => (showAll = !showAll)}>
      <ChevronDown size={13} strokeWidth={2} aria-hidden="true" style="transform: rotate({showAll ? 180 : 0}deg)" />
      {showAll ? "Hide" : "Show"} {prior.length} {prior.length === 1 ? "knob" : "knobs"} still at your stated profile
    </button>
  {/if}
</section>

{#snippet row(k: Knob)}
  {@const b = belief(k)}
  <li class="row">
    <div class="top">
      <span class="name" title={k.label}>{k.label}</span>
      <span class="val">{formatValue(k, k.value)}</span>
    </div>
    <div class="bar" aria-hidden="true">
      <span class="band b-{b}" style:left="{pct(k, k.range_lo)}%" style:width="{Math.max(1.5, pct(k, k.range_hi) - pct(k, k.range_lo))}%"></span>
      <span class="mark" style:left="{pct(k, k.value)}%"></span>
    </div>
    <div class="words"><span class="w-{b}">{BELIEF_WORDS[b]}</span>{#if k.answers}<span class="n">{k.answers}</span>{/if}</div>
  </li>
{/snippet}

<style>
  .beliefs { display: flex; flex-direction: column; gap: var(--s-3); min-width: 0; }
  h2 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); }
  .rule {
    padding: var(--s-3) var(--s-4);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-2);
    animation: rise var(--dur-base) var(--ease-out) both;
  }
  .rule-head { display: flex; align-items: center; gap: var(--s-2); font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-1); }
  .rule p { margin: var(--s-1) 0 var(--s-3); font-size: var(--fs-12); color: var(--text-2); line-height: var(--lh-ui); }
  .rule b { font-family: var(--font-mono); font-weight: 600; color: var(--text-1); }
  .rule-acts { display: flex; align-items: center; gap: var(--s-2); }
  .more-rules { margin-left: auto; font-size: var(--fs-11); color: var(--text-3); }
  .list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-3); }
  .row { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .top { display: flex; justify-content: space-between; gap: var(--s-3); font-size: var(--fs-12); min-width: 0; }
  .name { color: var(--text-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .val { font-family: var(--font-mono); color: var(--text-2); white-space: nowrap; }
  .bar { position: relative; height: 6px; border-radius: 3px; background: var(--bg-4); }
  .band { position: absolute; top: 0; bottom: 0; border-radius: 3px; background: color-mix(in oklch, var(--info) 55%, transparent); transition: left var(--dur-slow) var(--ease-out), width var(--dur-slow) var(--ease-out); }
  .band.b-sure { background: var(--success); }
  .band.b-profile { background: repeating-linear-gradient(135deg, color-mix(in oklch, var(--text-3) 60%, transparent) 0 2px, transparent 2px 4px); }
  .mark { position: absolute; top: -2px; width: 2px; height: 10px; margin-left: -1px; border-radius: 1px; background: var(--text-1); transition: left var(--dur-slow) var(--ease-out); }
  .words { display: flex; justify-content: space-between; font-size: var(--fs-11); color: var(--text-3); }
  .w-sure { color: var(--success); }
  .n { font-family: var(--font-mono); }
  .more {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    align-self: flex-start;
    padding: var(--s-1) var(--s-2);
    margin-left: calc(-1 * var(--s-2));
    border: 0;
    border-radius: var(--radius-xs);
    background: none;
    color: var(--text-2);
    font: inherit;
    font-size: var(--fs-12);
    cursor: pointer;
  }
  .more:hover { background: var(--bg-3); color: var(--text-1); }
  .more:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  @keyframes rise { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: none; } }
</style>
