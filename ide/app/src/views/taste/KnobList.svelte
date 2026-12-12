<!-- The knobs, grouped (shape, space, type, color, motion). Each slider draws the plausible range as a band that
     narrows as answers arrive; a hatched band means no answer yet, only your stated profile. -->
<script lang="ts">
  import { Select, Slider } from "../../lib/ui";
  import Crosshair from "@lucide/svelte/icons/crosshair";
  import { lab } from "./lab.svelte";
  import { BELIEF_WORDS, GROUPS, belief, categories, formatValue, groupOf, isCategorical, stepOf } from "./taste.logic";
  import type { Knob } from "../../lib/ipc/gen";

  const grouped = $derived(GROUPS.map((g) => ({ ...g, knobs: lab.knobs.filter((k) => groupOf(k) === g.id) })).filter((g) => g.knobs.length));
  const LEVELS = [0.25, 0.55, 0.9];
  const levelOf = (k: Knob) => (k.importance >= 0.75 ? 3 : k.importance >= 0.45 ? 2 : 1);
  const LEVEL_WORDS = ["", "low", "medium", "high"];
  function cycle(k: Knob) {
    const l = levelOf(k);
    lab.setImportance(k.id, LEVELS[l % 3]);
  }
</script>

<div class="knobs" data-testid="knob-list">
  <p class="sum"><span class="n">{lab.answers}</span> answers so far across {lab.knobs.length} knobs</p>
  {#each grouped as g (g.id)}
    <section aria-labelledby="kg-{g.id}">
      <h3 id="kg-{g.id}">{g.label}</h3>
      {#each g.knobs as k (k.id)}
        {@const lvl = levelOf(k)}
        <div
          class="row"
          class:focus={lab.focusId === k.id}
          data-testid="knob-row"
          data-knob={k.id}
          data-range-width={k.range_hi - k.range_lo}
          onfocusin={() => lab.ask(k.id)}
        >
          {#if isCategorical(k)}
            <div class="cat">
              <span class="lab">{k.label}</span>
              <Select
                size="sm"
                label={k.label}
                value={String(Math.round(k.value))}
                items={categories(k).map((o, i) => ({ value: String(i), label: o }))}
                onValueChange={(v) => lab.setValue(k.id, Number(v))}
              />
            </div>
          {:else}
            <Slider
              label={k.label}
              value={k.value}
              min={k.min}
              max={k.max}
              step={stepOf(k)}
              format={(v) => formatValue(k, v)}
              band={[k.range_lo, k.range_hi]}
              hatched={k.answers === 0}
              oninput={(v) => lab.setValue(k.id, v)}
            />
          {/if}
          <div class="meta">
            <span class="belief b-{belief(k)}">{BELIEF_WORDS[belief(k)]}</span>
            {#if k.answers}<span class="ans">{k.answers} {k.answers === 1 ? "answer" : "answers"}</span>{/if}
            <span class="grow"></span>
            <button
              type="button"
              class="imp"
              title="Importance: {LEVEL_WORDS[lvl]}. Click to change"
              aria-label="{k.label} importance: {LEVEL_WORDS[lvl]}. Change"
              onclick={() => cycle(k)}
            >
              {#each [1, 2, 3] as i (i)}<span class="pip" class:on={i <= lvl}></span>{/each}
            </button>
            <button
              type="button"
              class="ask"
              class:on={lab.focusId === k.id}
              aria-label="Ask me about {k.label.toLowerCase()}"
              title="Ask me about this knob"
              onclick={() => { lab.tab = "knobs"; lab.ask(k.id); }}
            ><Crosshair size={13} strokeWidth={1.75} aria-hidden="true" /></button>
          </div>
        </div>
      {/each}
    </section>
  {/each}
</div>

<style>
  .knobs { padding: 0 0 var(--s-5); }
  .sum { margin: 0; padding: 0 var(--s-4) var(--s-3); font-size: var(--fs-12); color: var(--text-3); }
  .sum .n { font-family: var(--font-mono); color: var(--text-1); }
  section + section { margin-top: var(--s-2); }
  h3 {
    margin: 0;
    padding: var(--s-3) var(--s-4) var(--s-1);
    font-size: var(--fs-11);
    font-weight: var(--w-strong);
    letter-spacing: var(--tracking-caps);
    text-transform: uppercase;
    color: var(--text-3);
  }
  .row {
    position: relative;
    padding: var(--s-2) var(--s-4) var(--s-1);
    transition: background var(--dur-instant) var(--ease-out);
  }
  .row:hover { background: var(--bg-2); }
  .row.focus { background: var(--bg-3); }
  .cat { display: flex; flex-direction: column; gap: var(--s-1); }
  .lab { font-size: var(--fs-12); color: var(--text-2); }
  .meta { display: flex; align-items: center; gap: var(--s-2); min-height: 20px; font-size: var(--fs-11); color: var(--text-3); }
  .grow { flex: 1; }
  .belief.b-sure { color: var(--success); }
  .belief.b-fairly { color: var(--text-2); }
  .ans { font-family: var(--font-mono); }
  .imp, .ask {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: 20px;
    padding: 0 var(--s-1);
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
  }
  .imp:hover, .ask:hover { background: var(--bg-3); color: var(--text-1); }
  .imp:focus-visible, .ask:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .pip { width: 3px; height: 9px; border-radius: 1px; background: var(--bg-4); }
  .pip:nth-child(2) { height: 11px; }
  .pip:nth-child(3) { height: 13px; }
  .pip.on { background: var(--text-2); }
  .ask.on { color: var(--accent); }
</style>
