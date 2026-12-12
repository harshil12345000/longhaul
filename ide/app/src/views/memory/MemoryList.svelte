<!-- The memory list: one calm row per fact. The text, a small kind label and where it came from. Edit and Forget
     sit at the end of the row (shown on hover and focus). A fact whose file changed says so and offers Still true.
     Facts read from the project's own files (CLAUDE.md) are shown, not edited here. -->
<script lang="ts">
  import { Button, Dialog, Textarea } from "../../lib/ui";
  import Pencil from "@lucide/svelte/icons/pencil";
  import X from "@lucide/svelte/icons/x";
  import TriangleAlert from "@lucide/svelte/icons/triangle-exclamation-point";
  import { TYPE_LABEL, ago } from "./memory.logic";
  import type { MemoryItem } from "./memory.logic";
  import { memory } from "./store.svelte";

  let editing = $state<string | null>(null);
  let draft = $state("");
  let saving = $state(false);
  let forgetting = $state<MemoryItem | null>(null);
  let forgetOpen = $state(false);

  function startEdit(it: MemoryItem) {
    editing = it.id;
    draft = it.text;
  }
  async function save(it: MemoryItem) {
    if (!draft.trim()) return;
    saving = true;
    const ok = await memory.update(it.id, { title: it.title, text: draft.trim() }, "Saved. Agents get the new wording from their next turn.");
    saving = false;
    if (ok) editing = null;
  }
  function askForget(it: MemoryItem) {
    forgetting = it;
    forgetOpen = true;
  }
</script>

<div class="wrap" data-testid="memory-list">
  {#if memory.shown.length === 0}
    <p class="none">Nothing matches "{memory.filters.query}". <button class="link" onclick={() => memory.setQuery("")}>Clear the search</button></p>
  {:else}
    <ul aria-label="What agents know">
      {#each memory.shown as it (it.id)}
        <li class="row" data-testid="memory-item" data-id={it.id}>
          {#if editing === it.id}
            <div class="edit">
              <Textarea label="Edit this fact" bind:value={draft} autosize maxRows={6} data-testid="memory-edit-text" />
              <div class="eb">
                <Button size="sm" variant="ghost" onclick={() => (editing = null)}>Cancel</Button>
                <Button size="sm" variant="primary" loading={saving} disabled={!draft.trim()} onclick={() => save(it)} data-testid="memory-edit-save">Save</Button>
              </div>
            </div>
          {:else}
            <div class="main">
              <p class="text">{it.text}</p>
              <p class="meta">
                <span class="kind">{TYPE_LABEL[it.type]}</span>
                <span class="from" title={it.origin.label} data-testid="memory-provenance">{it.origin.label}</span>
                <span class="when">{ago(it.at, memory.now)}</span>
              </p>
              {#if it.stale}
                <p class="stale" data-testid="memory-stale">
                  <TriangleAlert size={12} aria-hidden="true" /><span>{it.stale.reason} <button class="link" onclick={() => memory.update(it.id, { confirm: true }, "Marked as still true")}>Still true</button></span>
                </p>
              {/if}
            </div>
            {#if it.readOnly}
              <span class="ro" data-testid="memory-read-only" title="Edit {it.origin.label.split(' · ')[0]} itself to change it">From a file</span>
            {:else}
              <span class="acts">
                <button class="ic" aria-label="Edit: {it.title}" title="Edit" onclick={() => startEdit(it)} data-testid="memory-edit"><Pencil size={13} /></button>
                <button class="ic" aria-label="Forget: {it.title}" title="Forget" onclick={() => askForget(it)} data-testid="memory-forget"><X size={14} /></button>
              </span>
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<Dialog bind:open={forgetOpen} title="Forget this?" description="Agents stop getting it from their next turn. This cannot be undone." size="sm" data-testid="memory-forget-dialog">
  {#if forgetting}<p class="quote">{forgetting.text}</p>{/if}
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (forgetOpen = false)}>Keep it</Button>
    <Button variant="danger" data-testid="memory-forget-confirm" onclick={() => { forgetOpen = false; if (forgetting) void memory.forget(forgetting.id); }}>Forget</Button>
  {/snippet}
</Dialog>

<style>
  .wrap { min-width: 0; }
  ul { list-style: none; margin: 0; padding: 0; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--s-4); align-items: start; padding: var(--s-3) var(--s-2); border-bottom: 1px solid var(--border-subtle); border-radius: var(--radius-xs); }
  .row:hover { background: var(--bg-2); }
  .row:last-child { border-bottom: 0; }
  .main { min-width: 0; }
  p { margin: 0; }
  .text { font-size: var(--fs-13); line-height: var(--lh-prose); color: var(--text-1); overflow-wrap: anywhere; }
  .meta { display: flex; align-items: center; gap: var(--s-2); margin-top: var(--s-1); font-size: var(--fs-11); color: var(--text-3); min-width: 0; white-space: nowrap; }
  .kind { padding: 0 var(--s-2); border-radius: var(--radius-xs); background: var(--bg-3); color: var(--text-2); line-height: 17px; }
  .from { overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .when { flex: none; }
  .when::before { content: "·"; margin-right: var(--s-2); }
  .stale { display: grid; grid-template-columns: 12px minmax(0, 1fr); gap: var(--s-2); align-items: start; margin-top: var(--s-2); font-size: var(--fs-12); line-height: var(--lh-ui); color: var(--text-2); }
  .stale :global(svg) { color: var(--warn); margin-top: 3px; }
  .stale .link { margin-left: var(--s-1); }
  .acts { display: flex; gap: 2px; opacity: 0; transition: opacity var(--dur-instant) var(--ease-out); }
  .row:hover .acts, .row:focus-within .acts { opacity: 1; }
  .ic { display: grid; place-items: center; width: 26px; height: 26px; padding: 0; border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-2); cursor: pointer; }
  .ic:hover { background: var(--bg-4); color: var(--text-1); }
  .ic:focus-visible, .link:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .ro { font-size: var(--fs-11); color: var(--text-3); padding-top: 2px; white-space: nowrap; }
  .edit { grid-column: 1 / -1; display: flex; flex-direction: column; gap: var(--s-2); }
  .eb { display: flex; justify-content: flex-end; gap: var(--s-2); }
  .none { margin: var(--s-5) var(--s-2); font-size: var(--fs-13); color: var(--text-3); }
  .link { border: 0; background: none; padding: 0; font: inherit; color: var(--accent-text); text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
  .quote { margin: 0; padding: var(--s-3) var(--s-4); border-radius: var(--radius-sm); background: var(--bg-3); color: var(--text-1); overflow-wrap: anywhere; }
  @media (hover: none) { .acts { opacity: 1; } }
  @media (prefers-reduced-motion: reduce) { .acts { transition: none; } }
</style>
