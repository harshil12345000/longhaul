<!-- Smart asking: two or three distinct directions of a real screen of this project, side by side. Pick the one that
     feels more like your product (keys 1 to 3, Enter), say why if you like: the why becomes a principle. Asked
     only where we are unsure, never twice, and "Stop asking about this" ends a topic. -->
<script lang="ts">
  import { Button, Chip, Input, Kbd } from "../../lib/ui";
  import Check from "@lucide/svelte/icons/check";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import { app } from "../../lib/state/app.svelte";
  import { studio } from "./brief.svelte";
  import Specimen from "./Specimen.svelte";
  import { CONFIDENCE_WORDS, DIMENSIONS } from "./style.logic";

  const q = $derived(studio.question);
  const dim = $derived(q ? DIMENSIONS.find((d) => d.id === q.dimension) : null);
  const name = $derived(app.projectName || "your product");
  const NATIVE = 620;
  let cellW = $state(0);
  const z = $derived(cellW ? Math.min(1, cellW / NATIVE) : 0.4);
  const confTone = { guess: "provisional", likely: "info", sure: "success" } as const;

  function whyKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      studio.confirm();
    }
  }
</script>

<section class="dirs" data-testid="style-directions" aria-labelledby="dir-title">
  {#if q && dim}
    <header>
      <div class="eyebrow">
        <Sparkles size={13} strokeWidth={1.75} aria-hidden="true" />
        <span>{dim.label}</span>
        <span class="dot" aria-hidden="true"></span>
        <span class="muted">We are not sure yet, so we ask</span>
      </div>
      <h2 id="dir-title">Which feels more like {name}?</h2>
      <p class="sub">Three directions for the {q.screen.toLowerCase()}. Pick one. Saying why is optional; your reason becomes a principle the agents follow.</p>
    </header>
    <div class="grid" role="radiogroup" tabindex="-1" aria-label="Directions">
      {#each q.directions as d, i (q.id + d.id)}
        <button
          type="button"
          role="radio"
          class="dir"
          class:picked={studio.pick === d.id}
          aria-checked={studio.pick === d.id}
          data-testid="style-direction"
          onclick={() => studio.choose(d.id)}
          ondblclick={() => { studio.pick = d.id; studio.confirm(); }}
          style:animation-delay="{i * 40}ms"
        >
          <span class="shot" bind:clientWidth={cellW}>
            <span class="native" style:zoom={z} style:width="{NATIVE}px" style:height="{240 / z}px">
              <Specimen vars={d.vars} label="{q.screen} in the {d.name} direction" />
            </span>
          </span>
          <span class="cap">
            <Kbd keys={String(i + 1)} size="sm" pressed={studio.pick === d.id} />
            <span class="nm">{d.name}</span>
            {#if studio.pick === d.id}<Check size={14} strokeWidth={2.25} aria-hidden="true" />{/if}
          </span>
          <span class="sum">{d.summary}</span>
        </button>
      {/each}
    </div>
    <div class="answer">
      <div class="why">
        <Input bind:value={studio.why} label="Why? (optional)" placeholder="For example: it feels like a shop I would trust" onkeydown={whyKey} data-testid="style-why" />
      </div>
      <Button variant="primary" disabled={!studio.pick} onclick={() => studio.confirm()} data-testid="style-pick">
        This one
        {#snippet trailing()}<Kbd keys="Enter" size="sm" />{/snippet}
      </Button>
      <Button variant="ghost" onclick={() => studio.skip()}>Not sure, skip</Button>
      <Button variant="ghost" onclick={() => studio.stop()} data-testid="style-stop">Stop asking about this</Button>
    </div>
  {:else}
    <div class="done">
      <Check size={18} strokeWidth={2} aria-hidden="true" />
      <div>
        <h2 id="dir-title">Nothing to ask right now</h2>
        <p>{studio.scope.kind === "project"
          ? "We only ask where we are unsure, and never the same thing twice. New questions arrive in your Inbox when agents build new screens."
          : `Questions are about the whole project. Switch to This project to answer them; here you edit ${studio.scopeLabel.toLowerCase()} directly.`}</p>
      </div>
    </div>
  {/if}
  {#if studio.learned}
    {#key studio.questionNo}
      <p class="learned" data-testid="style-learned" aria-live="polite">
        <span class="lk">Learned</span> “{studio.learned.text}”
        <Chip tone={confTone[studio.learned.confidence]}>{CONFIDENCE_WORDS[studio.learned.confidence]}</Chip>
        {#if studio.learned.confidence === "guess"}<span class="muted">It stays a guess until three of your answers agree.</span>{/if}
      </p>
    {/key}
  {/if}
</section>

<style>
  .dirs {
    display: flex; flex-direction: column; gap: var(--s-4); padding: var(--s-5); min-width: 0;
    background: var(--bg-2); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); box-shadow: var(--highlight-top);
  }
  .eyebrow { display: flex; align-items: center; gap: var(--s-2); font-size: var(--fs-12); color: var(--accent); }
  .dot { width: 3px; height: 3px; border-radius: 50%; background: var(--text-3); }
  .muted { color: var(--text-3); }
  h2 { margin: var(--s-1) 0 0; font-size: var(--fs-20); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); line-height: var(--lh-tight); }
  .sub { margin: var(--s-1) 0 0; color: var(--text-2); max-width: 72ch; }
  .grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--s-3); }
  .dir {
    display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-2) var(--s-2) var(--s-3); min-width: 0;
    background: var(--bg-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-md);
    color: inherit; font: inherit; text-align: left; cursor: pointer;
    transition: border-color var(--dur-instant) var(--ease-out), transform var(--dur-fast) var(--ease-out);
    animation: rise var(--dur-base) var(--ease-out) both;
  }
  .dir:hover { border-color: var(--border-control); }
  .dir.picked { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); transform: translateY(-2px); }
  .dir:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .shot { display: block; height: 240px; overflow: hidden; border-radius: var(--radius-sm); outline: 1px solid var(--border-subtle); }
  .native { display: block; pointer-events: none; }
  .cap { display: flex; align-items: center; gap: var(--s-2); padding: 0 var(--s-1); }
  .nm { font-weight: var(--w-strong); color: var(--text-1); }
  .cap :global(svg) { color: var(--accent); margin-left: auto; }
  .sum { padding: 0 var(--s-1); font-size: var(--fs-12); color: var(--text-2); }
  .answer { display: flex; align-items: flex-end; gap: var(--s-2); flex-wrap: wrap; }
  .why { flex: 1 1 240px; min-width: 200px; }
  .done { display: flex; gap: var(--s-3); align-items: flex-start; color: var(--success); }
  .done h2 { margin: 0; font-size: var(--fs-16); }
  .done p { margin: var(--s-1) 0 0; color: var(--text-2); }
  .learned { display: flex; align-items: center; gap: var(--s-2); flex-wrap: wrap; margin: 0; font-size: var(--fs-12); color: var(--text-1); animation: rise var(--dur-base) var(--ease-out) both; }
  .lk { font-weight: var(--w-strong); color: var(--success); }
  @keyframes rise { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: none; } }
  @container style (max-width: 640px) { .grid { grid-template-columns: minmax(0, 1fr); } .shot { height: 180px; } }
</style>
