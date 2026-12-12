<!-- The voice profile: the owner's sample texts, the stylometric bands built from them (the hovered or picked
     variant is marked on each band), and the principles learned from past picks. -->
<script lang="ts">
  import Quote from "@lucide/svelte/icons/quote";
  import type { CopyVariant, VoiceProfile } from "./source";
  import { bandPos } from "./taste.logic";

  interface Props { voice: VoiceProfile | null; qkey: string; variant: string | null; variants: CopyVariant[] }
  let { voice, qkey, variant, variants }: Props = $props();
  const idx = $derived(variants.findIndex((v) => v.id === variant));
  const m = $derived(voice && variant ? voice.measures[qkey]?.[variant] ?? null : null);
  const fmt = (n: number) => (Number.isInteger(n) ? String(n) : n.toFixed(1));
</script>

<aside class="voice" aria-labelledby="voice-title" data-testid="voice-profile">
  <h2 id="voice-title">Your voice</h2>
  {#if !voice}
    <p class="none">No samples yet. Add 10 to 30 texts you wrote and Longhaul learns how you sound.</p>
  {:else}
    <section>
      <h3>Bands from your writing</h3>
      <p class="sub">{idx >= 0 ? `Variant ${idx + 1} marked on each band` : "Hover a variant to see where it falls"}</p>
      <ul class="bands">
        {#each voice.bands as b (b.id)}
          {@const v = m ? m[b.id] ?? null : null}
          {@const p = bandPos(b.min, b.max, b.lo, b.hi, v)}
          <li>
            <div class="bt"><span>{b.label}</span><span class="bv" class:out={p.inside === false}>{v === null ? `${fmt(b.lo)} to ${fmt(b.hi)}` : fmt(v)}</span></div>
            <div class="bar" aria-hidden="true">
              <span class="band" style:left="{p.lo * 100}%" style:width="{Math.max(2, (p.hi - p.lo) * 100)}%"></span>
              {#if p.v !== null}<span class="dot" class:out={!p.inside} style:left="{p.v * 100}%"></span>{/if}
            </div>
            {#if p.inside === false}<span class="warn">Outside your band</span>{/if}
          </li>
        {/each}
      </ul>
    </section>
    <section>
      <h3>Learned from your picks</h3>
      <ul class="learned">
        {#each voice.learned as l (l.text)}
          <li><span>{l.text}</span><span class="sup" title="Supported by {l.support} picks">{l.support}</span></li>
        {/each}
      </ul>
    </section>
    <section>
      <h3>Samples</h3>
      <ul class="samples">
        {#each voice.samples as s (s.text)}
          <li><Quote size={12} strokeWidth={2} aria-hidden="true" /><span><span class="st">{s.text}</span><span class="src">{s.source}</span></span></li>
        {/each}
      </ul>
    </section>
  {/if}
</aside>

<style>
  .voice { display: flex; flex-direction: column; gap: var(--s-5); padding: var(--s-4); background: var(--bg-2); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); min-width: 0; }
  h2 { margin: 0; font-size: var(--fs-13); font-weight: var(--w-strong); }
  h3 { margin: 0 0 var(--s-2); font-size: var(--fs-11); font-weight: var(--w-strong); letter-spacing: var(--tracking-caps); text-transform: uppercase; color: var(--text-3); }
  .sub { margin: calc(-1 * var(--s-1)) 0 var(--s-3); font-size: var(--fs-11); color: var(--text-3); }
  .none { margin: 0; font-size: var(--fs-12); color: var(--text-2); }
  ul { list-style: none; margin: 0; padding: 0; }
  .bands { display: flex; flex-direction: column; gap: var(--s-3); }
  .bt { display: flex; justify-content: space-between; gap: var(--s-2); font-size: var(--fs-12); color: var(--text-2); }
  .bv { font-family: var(--font-mono); color: var(--text-1); white-space: nowrap; }
  .bv.out { color: var(--warn); }
  .bar { position: relative; height: 6px; margin-top: 4px; border-radius: 3px; background: var(--bg-4); }
  .band { position: absolute; top: 0; bottom: 0; border-radius: 3px; background: color-mix(in oklch, var(--success) 55%, transparent); }
  .dot { position: absolute; top: -3px; width: 12px; height: 12px; margin-left: -6px; border-radius: 50%; background: var(--text-1); border: 2px solid var(--bg-2); transition: left var(--dur-base) var(--ease-out); }
  .dot.out { background: var(--warn); }
  .warn { font-size: var(--fs-11); color: var(--warn); }
  .learned { display: flex; flex-direction: column; gap: var(--s-2); }
  .learned li { display: flex; justify-content: space-between; gap: var(--s-3); font-size: var(--fs-12); color: var(--text-1); line-height: var(--lh-ui); }
  .sup { flex: none; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .samples { display: flex; flex-direction: column; gap: var(--s-3); }
  .samples li { display: flex; gap: var(--s-2); font-size: var(--fs-12); }
  .samples :global(svg) { flex: none; margin-top: 3px; color: var(--text-3); }
  .st { display: block; color: var(--text-1); line-height: var(--lh-ui); }
  .src { display: block; margin-top: 2px; font-size: var(--fs-11); color: var(--text-3); }
</style>
