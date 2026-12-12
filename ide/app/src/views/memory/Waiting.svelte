<!-- "Waiting for your OK (3)": what chats proposed to remember. The first two show inline with Keep and Forget;
     Review all opens the rest. Nothing is kept on its own in the desktop app. -->
<script lang="ts">
  import { Button, Dialog } from "../../lib/ui";
  import { TYPE_LABEL, waitingSplit, waitingTitle } from "./memory.logic";
  import type { MemoryItem } from "./memory.logic";
  import { memory } from "./store.svelte";

  let open = $state(false);
  const pending = $derived(memory.pending);
  const split = $derived(waitingSplit(pending));
</script>

{#snippet one(p: MemoryItem)}
  <li class="w" data-testid="memory-pending">
    <div class="wt">
      <p class="text">{p.text}</p>
      <p class="meta"><span class="kind">{TYPE_LABEL[p.type]}</span><span class="from" title={p.origin.label}>{p.origin.label}</span></p>
    </div>
    <div class="wa">
      <Button size="sm" variant="ghost" onclick={() => memory.dismiss([p.id])} aria-label="Forget: {p.title}" data-testid="memory-forget-one">Forget</Button>
      <Button size="sm" onclick={() => memory.approve([p.id])} aria-label="Keep: {p.title}" data-testid="memory-approve-one">Keep</Button>
    </div>
  </li>
{/snippet}

{#if pending.length}
  <section class="strip" data-testid="memory-waiting" aria-labelledby="mw-title">
    <header>
      <h2 id="mw-title">{waitingTitle(pending.length)}</h2>
      <span class="hint">Chats proposed these. Keep what is right.</span>
      <span class="sp"></span>
      {#if split.more}<Button size="sm" variant="ghost" onclick={() => (open = true)} data-testid="memory-review">Review all</Button>{/if}
      {#if pending.length > 1}<Button size="sm" variant="secondary" loading={memory.busy} onclick={() => memory.approve(pending.map((p) => p.id))} data-testid="memory-approve-all">Keep all</Button>{/if}
    </header>
    <ul>{#each split.inline as p (p.id)}{@render one(p)}{/each}</ul>
  </section>
{/if}

<Dialog bind:open title={waitingTitle(pending.length)} description="Keep what is right. Forgotten items are deleted and not asked again." size="lg" data-testid="memory-review-dialog">
  {#if pending.length === 0}
    <p class="done">All done.</p>
  {:else}
    <ul class="all">{#each pending as p (p.id)}{@render one(p)}{/each}</ul>
  {/if}
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Close</Button>
  {/snippet}
</Dialog>

<style>
  .strip { margin: 0 0 var(--s-5); padding: var(--s-3) var(--s-4); border-radius: var(--radius-md); background: var(--bg-2); border: 1px solid var(--border-subtle); }
  header { display: flex; align-items: center; gap: var(--s-3); min-width: 0; }
  h2 { margin: 0; font-size: var(--fs-13); font-weight: var(--w-strong); color: var(--text-1); white-space: nowrap; }
  .hint { font-size: var(--fs-12); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .sp { flex: 1; }
  ul { list-style: none; margin: var(--s-2) 0 0; padding: 0; }
  .all { margin: 0; max-height: 56vh; overflow: auto; }
  .w { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--s-4); align-items: center; padding: var(--s-2) 0; border-top: 1px solid var(--border-subtle); }
  .all .w:first-child { border-top: 0; }
  p { margin: 0; }
  .text { font-size: var(--fs-13); line-height: var(--lh-ui); color: var(--text-1); overflow-wrap: anywhere; }
  .meta { display: flex; gap: var(--s-2); margin-top: 2px; font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; min-width: 0; }
  .kind { padding: 0 var(--s-2); border-radius: var(--radius-xs); background: var(--bg-3); color: var(--text-2); line-height: 17px; }
  .from { overflow: hidden; text-overflow: ellipsis; min-width: 0; line-height: 17px; }
  .wa { display: flex; gap: var(--s-1); }
  .done { margin: var(--s-4) 0; color: var(--text-2); }
  @container memory (max-width: 720px) { .hint { display: none; } }
</style>
