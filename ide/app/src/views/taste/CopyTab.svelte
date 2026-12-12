<!-- Copy picker: each string's variants shown where they live (a button, a heading, an error banner, an empty
     state), with lint hits marked in place. Pick with 1 to 4; J and K move between strings. Right: the voice
     profile the picks are measured against. -->
<script lang="ts">
  import { Button, Chip, EmptyState, Kbd, Skeleton } from "../../lib/ui";
  import Check from "@lucide/svelte/icons/check";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import ShoppingBag from "@lucide/svelte/icons/shopping-bag";
  import { lab } from "./lab.svelte";
  import { segments } from "./taste.logic";
  import type { CopyVariant } from "./source";
  import VoicePanel from "./VoicePanel.svelte";

  let hover = $state<string | null>(null);
  const qs = $derived(lab.copy?.questions ?? []);
  const q = $derived(qs[lab.copyAt] ?? null);
  const picked = $derived(qs.filter((x) => x.picked).length);
  const active = $derived(hover ?? q?.picked ?? null);

  export function go(by: 1 | -1) {
    if (!qs.length) return;
    lab.copyAt = Math.max(0, Math.min(qs.length - 1, lab.copyAt + by));
    hover = null;
  }
  let advanceTimer: ReturnType<typeof setTimeout> | undefined;
  export function choose(i: number) {
    const v = q?.variants[i];
    if (!v) return;
    lab.pickCopy(v.id);
    clearTimeout(advanceTimer);
    const at = lab.copyAt;
    advanceTimer = setTimeout(() => {
      if (lab.copyAt !== at) return;
      const next = qs.findIndex((x, j) => j > at && !x.picked);
      if (next >= 0) { lab.copyAt = next; hover = null; }
    }, 380);
  }
</script>

<div class="copy">
  {#if lab.copyStatus === "error"}
    <EmptyState tone="error" title="Could not load the wording" body={lab.copyError || "The backend did not answer."} compact>
      {#snippet actions()}<Button variant="primary" onclick={() => lab.loadCopy()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if lab.copyStatus === "loading"}
    <div class="skel"><Skeleton lines={6} /></div>
  {:else if !q}
    <EmptyState title="No wording to pick yet" body="When a change adds or rewrites text people will read, the variants show up here for you to choose." compact data-testid="copy-empty" />
  {:else}
    <div class="main">
      <header>
        <div class="where">
          <div class="eyebrow">
            <span class="no">Wording {lab.copyAt + 1} of {qs.length}</span>
            <span class="key">{q.key}</span>
          </div>
          <h2>{q.where}</h2>
        </div>
        <div class="nav">
          <span class="prog" data-testid="copy-progress">{picked} of {qs.length} picked</span>
          <button type="button" class="nb" aria-label="Previous string" title="Previous (K)" disabled={lab.copyAt === 0} onclick={() => go(-1)}><ChevronLeft size={15} aria-hidden="true" /></button>
          <button type="button" class="nb" aria-label="Next string" title="Next (J)" disabled={lab.copyAt === qs.length - 1} onclick={() => go(1)}><ChevronRight size={15} aria-hidden="true" /></button>
        </div>
      </header>

      <div class="variants" data-testid="copy-variants" role="radiogroup" aria-label="Variants for {q.where}">
        {#each q.variants as v, i (q.key + v.id)}
          <button
            type="button"
            role="radio"
            class="variant"
            class:picked={q.picked === v.id}
            aria-checked={q.picked === v.id}
            data-testid="copy-variant"
            onclick={() => choose(i)}
            onmouseenter={() => (hover = v.id)}
            onmouseleave={() => (hover = null)}
            onfocus={() => (hover = v.id)}
            onblur={() => (hover = null)}
            style:animation-delay="{i * 30}ms"
          >
            <span class="vhead">
              <Kbd keys={String(i + 1)} size="sm" pressed={q.picked === v.id} />
              {#if q.picked === v.id}<span class="chosen"><Check size={12} strokeWidth={2.25} aria-hidden="true" /> Picked</span>{/if}
              {#if v.lint.length === 0}<span class="clean">No lint hits</span>{/if}
            </span>
            <span class="ctx ctx-{q.context}">
              {#if q.context === "button"}
                <span class="s-btn">{@render marked(v)}</span>
              {:else if q.context === "heading"}
                <span class="s-h">{@render marked(v)}</span>
              {:else if q.context === "error"}
                <span class="s-err"><CircleAlert size={15} strokeWidth={2} aria-hidden="true" /><span><span class="s-err-t">{@render marked(v)}</span>{#if q.around}<span class="s-err-b">{q.around}</span>{/if}</span></span>
              {:else}
                <span class="s-empty"><ShoppingBag size={18} strokeWidth={1.5} aria-hidden="true" />{#if q.around}<span class="s-empty-h">{q.around}</span>{/if}<span class="s-empty-b">{@render marked(v)}</span></span>
              {/if}
            </span>
            <span class="attrs">
              {#each v.lint as h (h.start)}<Chip tone="warn">{h.label}</Chip>{/each}
              {#each v.attrs as a (a)}<span class="attr">{a}</span>{/each}
            </span>
          </button>
        {/each}
      </div>
      <p class="hint"><Kbd keys="1" size="sm" /> to <Kbd keys={String(q.variants.length)} size="sm" /> pick <span class="sep"></span> <Kbd keys="J" size="sm" /> <Kbd keys="K" size="sm" /> next and previous string</p>
    </div>
    <VoicePanel voice={lab.copy?.voice ?? null} qkey={q.key} variant={active} variants={q.variants} />
  {/if}
</div>

{#snippet marked(v: CopyVariant)}{#each segments(v.text, v.lint) as s, j (j)}{#if s.hit}<mark title={s.hit.label}>{s.text}</mark>{:else}{s.text}{/if}{/each}{/snippet}

<style>
  .copy {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 280px;
    gap: var(--s-5);
    align-items: start;
    min-width: 0;
  }
  .skel { padding: var(--s-5); grid-column: 1 / -1; }
  .copy > :global(.empty) { grid-column: 1 / -1; }
  .main { display: flex; flex-direction: column; gap: var(--s-4); min-width: 0; }
  header { display: flex; align-items: flex-end; justify-content: space-between; gap: var(--s-4); min-width: 0; }
  .where { min-width: 0; }
  .eyebrow { display: flex; gap: var(--s-3); align-items: baseline; font-size: var(--fs-12); color: var(--text-3); }
  .no { font-family: var(--font-mono); color: var(--accent); }
  .key { font-family: var(--font-mono); font-size: var(--fs-11); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  h2 { margin: var(--s-1) 0 0; font-size: var(--fs-16); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); }
  .nav { display: flex; align-items: center; gap: var(--s-1); flex: none; }
  .prog { font-size: var(--fs-12); color: var(--text-3); margin-right: var(--s-2); font-family: var(--font-mono); }
  .nb { display: inline-flex; align-items: center; justify-content: center; width: 26px; height: 26px; border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-2); color: var(--text-2); cursor: pointer; }
  .nb:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .nb:disabled { opacity: 0.45; cursor: default; }
  .nb:focus-visible { outline: none; box-shadow: var(--focus-ring); }

  .variants { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--s-3); }
  .variant {
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    padding: var(--s-4);
    min-width: 0;
    text-align: left;
    font: inherit;
    color: inherit;
    background: var(--bg-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    box-shadow: var(--highlight-top);
    cursor: pointer;
    transition: border-color var(--dur-instant) var(--ease-out), background var(--dur-instant) var(--ease-out);
    animation: rise var(--dur-base) var(--ease-out) both;
  }
  .variant:hover { border-color: var(--border-control); }
  .variant.picked { border-color: var(--accent); background: color-mix(in oklch, var(--accent) 6%, var(--bg-2)); }
  .variant:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .vhead { display: flex; align-items: center; gap: var(--s-2); min-height: 18px; font-size: var(--fs-11); }
  .chosen { display: inline-flex; align-items: center; gap: 3px; color: var(--accent); font-weight: var(--w-strong); font-size: var(--fs-12); }
  .clean { margin-left: auto; color: var(--success); }
  .ctx { display: flex; align-items: center; min-height: 64px; padding: var(--s-3); border-radius: var(--radius-sm); background: var(--bg-1); border: 1px dashed var(--border-subtle); }
  .s-btn { display: inline-flex; align-items: center; height: 34px; padding: 0 var(--s-5); border-radius: var(--radius-sm); background: var(--text-1); color: var(--bg-1); font-weight: var(--w-strong); }
  .s-h { font-size: var(--fs-20); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); line-height: var(--lh-tight); }
  .s-err { display: flex; gap: var(--s-2); align-items: flex-start; width: 100%; padding: var(--s-3); border-left: 2px solid var(--danger); background: color-mix(in oklch, var(--danger) 8%, transparent); border-radius: var(--radius-xs); color: var(--text-1); }
  .s-err :global(svg) { color: var(--danger); flex: none; margin-top: 2px; }
  .s-err-t { display: block; font-weight: var(--w-strong); }
  .s-err-b { display: block; margin-top: 2px; font-size: var(--fs-12); color: var(--text-2); }
  .s-empty { display: flex; flex-direction: column; align-items: center; gap: var(--s-1); width: 100%; text-align: center; color: var(--text-2); }
  .s-empty :global(svg) { color: var(--text-3); }
  .s-empty-h { font-weight: var(--w-strong); color: var(--text-1); }
  .s-empty-b { font-size: var(--fs-13); }
  mark {
    background: color-mix(in oklch, var(--warn) 16%, transparent);
    color: inherit;
    text-decoration: underline wavy color-mix(in oklch, var(--warn) 85%, transparent);
    text-underline-offset: 3px;
    text-decoration-thickness: 1px;
    border-radius: 2px;
  }
  .attrs { display: flex; flex-wrap: wrap; gap: var(--s-1) var(--s-2); align-items: center; }
  .attr { font-size: var(--fs-11); color: var(--text-3); }
  .attr + .attr::before { content: "·"; margin-right: var(--s-2); color: var(--text-disabled); }
  .hint { display: flex; align-items: center; gap: var(--s-1); margin: 0; font-size: var(--fs-12); color: var(--text-3); flex-wrap: wrap; }
  .sep { width: var(--s-3); }
  @keyframes rise { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: none; } }
</style>
