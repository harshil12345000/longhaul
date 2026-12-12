<!-- "Claude reads this in every chat of this project": the Style brief is appended to each chat's system prompt.
     Preview shows exactly the text that is sent (asked from the backend, after saving a waiting change). -->
<script lang="ts">
  import { Button, Dialog } from "../../lib/ui";
  import MessageSquareText from "@lucide/svelte/icons/message-square-text";
  import type { StyleBrief } from "../../lib/ipc/gen";
  import { studio } from "./brief.svelte";
  import { styleSource } from "./source";

  let open = $state(false);
  let brief = $state.raw<StyleBrief | null>(null);
  let failed = $state("");
  let loading = $state(false);

  function summary(b: StyleBrief): string {
    const parts = [`${b.chars} of ${b.max_chars} characters`, `${b.principles} ${b.principles === 1 ? "principle" : "principles"}`];
    if (b.guesses_left_out) parts.push(`${b.guesses_left_out} ${b.guesses_left_out === 1 ? "guess" : "guesses"} left out`);
    return parts.join(" · ");
  }

  async function preview() {
    open = true;
    loading = true;
    failed = "";
    try {
      await studio.flush();
      brief = await styleSource.brief(false);
    } catch (e) {
      failed = e instanceof Error ? e.message : String(e);
      brief = null;
    } finally {
      loading = false;
    }
  }
</script>

<div class="reads" data-testid="style-claude-reads">
  <MessageSquareText size={14} aria-hidden="true" />
  <span>Claude reads this in every chat of this project: principles you are sure of, the vibe and what to avoid. Guesses stay out until they are surer.</span>
  <Button size="sm" variant="ghost" onclick={preview} data-testid="style-brief-preview">Preview</Button>
</div>

<Dialog bind:open title="What Claude reads" description="Added to the end of Claude's instructions when a chat in this project starts, with the project memory you kept (Memory page). Nothing else is added." size="lg" data-testid="style-brief-dialog">
  {#if loading}
    <p class="muted">Getting the brief…</p>
  {:else if failed}
    <p class="muted">The brief could not be made: {failed}</p>
  {:else if brief && brief.text}
    <pre class="text" data-testid="style-brief-text">{brief.text}</pre>
    <p class="muted">{summary(brief)}</p>
  {:else}
    <p class="muted" data-testid="style-brief-text">Nothing yet. Write a principle you are sure of, or a vibe, and it shows up here.</p>
  {/if}
  {#snippet footer()}
    <Button variant="primary" onclick={() => (open = false)}>Done</Button>
  {/snippet}
</Dialog>

<style>
  .reads { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-2) var(--s-3); border-radius: var(--radius-md); background: var(--bg-2); border: 1px solid var(--border-subtle); font-size: var(--fs-12); color: var(--text-2); line-height: var(--lh-ui); }
  .reads > :global(svg) { flex: none; color: var(--text-3); }
  .reads span { flex: 1; min-width: 0; }
  .text { margin: 0; padding: var(--s-3) var(--s-4); max-height: 52vh; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; font-family: var(--font-mono); font-size: var(--fs-12); line-height: var(--lh-ui); color: var(--text-1); background: var(--bg-0); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); }
  .muted { margin: var(--s-3) 0 0; font-size: var(--fs-12); color: var(--text-3); }
</style>
