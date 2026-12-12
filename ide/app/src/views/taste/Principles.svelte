<!-- Principles: short sentences the agents follow, grouped by dimension, each with how sure we are and the evidence.
     Click a sentence to edit it. Inherited ones carry a marker; editing one overrides it here only. -->
<script lang="ts">
  import { Button, Chip, Input, Select } from "../../lib/ui";
  import CornerDownRight from "@lucide/svelte/icons/corner-down-right";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import X from "@lucide/svelte/icons/x";
  import { studio } from "./brief.svelte";
  import { CONFIDENCE_WORDS, DIMENSIONS, confidence, type DimensionId, type Shown } from "./style.logic";

  const confTone = { guess: "provisional", likely: "info", sure: "success" } as const;
  const groups = $derived(
    DIMENSIONS.filter((d) => !studio.filter || d.id === studio.filter)
      .map((d) => ({ ...d, items: studio.shown.filter((x) => x.p.dimension === d.id) }))
      .filter((g) => g.items.length || g.id === studio.filter),
  );
  let editing = $state<string | null>(null);
  let draft = $state("");
  let open = $state<string | null>(null);
  let newText = $state("");
  let newDim = $state<string>("voice");
  $effect(() => { if (studio.filter) newDim = studio.filter; });

  function start(x: Shown) {
    editing = x.p.id;
    draft = x.p.text;
  }
  function save(x: Shown) {
    const t = draft.trim();
    editing = null;
    if (t === x.p.text) return;
    if (x.from) studio.overridePrinciple(x.p, t);
    else studio.editPrinciple(x.p.id, t);
  }
  function key(e: KeyboardEvent, x: Shown) {
    if (e.key === "Enter") { e.preventDefault(); save(x); }
    else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); editing = null; }
  }
  function add() {
    if (!newText.trim()) return;
    studio.addPrinciple(newDim as DimensionId, newText);
    newText = "";
  }
  const fromWords = (f: Shown["from"]) => (f === "personal" ? "From your personal defaults" : "From the project");
  const focusInput = (el: HTMLInputElement) => { el.focus(); el.select(); };
</script>

<section class="principles" data-testid="style-principles" aria-labelledby="pr-title">
  <div class="head">
    <h3 id="pr-title">Principles</h3>
    {#if studio.filter}
      <button type="button" class="clear" onclick={() => (studio.filter = null)}><X size={12} aria-hidden="true" /> Show all dimensions</button>
    {:else}
      <span class="count">{studio.shown.length} the agents follow{studio.scope.kind !== "personal" ? ` in ${studio.scopeLabel.toLowerCase()}` : ""}</span>
    {/if}
  </div>

  {#each groups as g (g.id)}
    <div class="group">
      <h4>{g.label}</h4>
      {#if g.items.length === 0}<p class="none">Nothing yet. Write one below, or answer a question about it.</p>{/if}
      <ul>
        {#each g.items as x (x.p.id)}
          {@const c = confidence(x.p)}
          <li class="p" class:inherited={!!x.from} data-testid="style-principle" data-confidence={c}>
            {#if editing === x.p.id}
              <input class="edit" bind:value={draft} use:focusInput onkeydown={(e) => key(e, x)} onblur={() => save(x)} aria-label="Edit principle" />
            {:else}
              <button type="button" class="text" title={x.from ? "Edit to override it here" : "Edit"} onclick={() => start(x)}>{x.p.text}</button>
            {/if}
            <div class="meta">
              <Chip tone={confTone[c]} title={c === "guess" ? "Fewer than three answers back it" : undefined}>{CONFIDENCE_WORDS[c]}</Chip>
              {#if x.from}<span class="inh"><CornerDownRight size={12} aria-hidden="true" /> {fromWords(x.from)}</span>{/if}
              <button type="button" class="link" aria-expanded={open === x.p.id} onclick={() => (open = open === x.p.id ? null : x.p.id)}>
                Why? <span class="n">{x.p.stated ? "you said so" : `${x.p.answers} ${x.p.answers === 1 ? "answer" : "answers"}`}</span>
              </button>
              <span class="grow"></span>
              {#if x.from}
                <Button size="sm" variant="ghost" onclick={() => studio.overridePrinciple(x.p)}>Override here</Button>
              {:else}
                {#if studio.scope.kind !== "personal"}
                  <button type="button" class="icon" aria-label="Add to my personal defaults" title="Add to my personal defaults (other projects only use it if you turn that on)" onclick={() => studio.toPersonal(x.p)}><UserPlus size={13} aria-hidden="true" /></button>
                {/if}
                <button type="button" class="icon" aria-label="Remove principle" title="Remove" onclick={() => studio.removePrinciple(x.p.id)}><Trash2 size={13} aria-hidden="true" /></button>
              {/if}
            </div>
            {#if open === x.p.id}
              <ul class="ev">
                {#each x.p.evidence as e, i (i)}<li>{e}</li>{/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/each}

  <form class="add" onsubmit={(e) => { e.preventDefault(); add(); }}>
    <div class="dim"><Select size="sm" label="Dimension" items={DIMENSIONS.map((d) => ({ value: d.id, label: d.label }))} bind:value={newDim} /></div>
    <div class="txt"><Input bind:value={newText} size="sm" label="New principle" placeholder="Write a principle, for example: never use stock photos" data-testid="style-new-principle" /></div>
    <Button size="sm" type="submit" disabled={!newText.trim()}>Add</Button>
  </form>
</section>

<style>
  .principles { display: flex; flex-direction: column; gap: var(--s-4); min-width: 0; }
  .head { display: flex; align-items: baseline; justify-content: space-between; gap: var(--s-3); }
  h3 { margin: 0; font-size: var(--fs-13); font-weight: var(--w-strong); }
  .count { font-size: var(--fs-12); color: var(--text-3); }
  .clear { display: inline-flex; align-items: center; gap: var(--s-1); border: 0; background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; padding: 2px var(--s-1); border-radius: var(--radius-xs); }
  .clear:hover { color: var(--text-1); background: var(--bg-3); }
  .group { display: flex; flex-direction: column; gap: var(--s-2); }
  h4 { margin: 0; font-size: var(--fs-11); font-weight: var(--w-strong); letter-spacing: var(--tracking-caps); text-transform: uppercase; color: var(--text-3); }
  .none { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-2); }
  .p { display: flex; flex-direction: column; gap: var(--s-1); padding: var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); min-width: 0; }
  .p.inherited { background: transparent; border-style: dashed; }
  .text { padding: 0; border: 0; background: none; color: var(--text-1); font: inherit; font-size: var(--fs-14); line-height: var(--lh-ui); text-align: left; cursor: text; border-radius: var(--radius-xs); }
  .p.inherited .text { color: var(--text-2); }
  .text:hover { text-decoration: underline dotted var(--text-3); text-underline-offset: 3px; }
  .text:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .edit { width: 100%; padding: 2px var(--s-2); margin: -3px calc(-1 * var(--s-2)) -1px; border: 1px solid var(--accent); border-radius: var(--radius-sm); background: var(--bg-1); color: var(--text-1); font: inherit; font-size: var(--fs-14); }
  .edit:focus { outline: none; }
  .meta { display: flex; align-items: center; gap: var(--s-2); font-size: var(--fs-12); color: var(--text-3); flex-wrap: wrap; min-height: 24px; }
  .inh { display: inline-flex; align-items: center; gap: 3px; }
  .link { border: 0; background: none; padding: 0 var(--s-1); color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; border-radius: var(--radius-xs); }
  .link:hover { color: var(--text-1); }
  .link .n { color: var(--text-3); }
  .link:focus-visible, .icon:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .grow { flex: 1; }
  .icon { display: inline-flex; align-items: center; justify-content: center; width: 24px; height: 24px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-3); cursor: pointer; }
  .icon:hover { background: var(--bg-3); color: var(--text-1); }
  .ev { margin-top: var(--s-1); padding-left: var(--s-4); gap: 2px; border-left: 2px solid var(--border-subtle); }
  .ev li { font-size: var(--fs-12); color: var(--text-2); }
  .add { display: flex; gap: var(--s-2); align-items: flex-end; flex-wrap: wrap; }
  .dim { width: 190px; }
  .txt { flex: 1 1 220px; min-width: 0; }
</style>
