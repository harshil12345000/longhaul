<!-- Memory: what agents in this project are told before they start. One calm list (the text, a small kind
     label, where it came from), a search box, an Add a fact field, and what waits for your OK. -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import { Button, EmptyState, Input, Skeleton } from "../../lib/ui";
  import Search from "@lucide/svelte/icons/search";
  import { memory } from "./store.svelte";
  import MemoryList from "./MemoryList.svelte";
  import Waiting from "./Waiting.svelte";

  const project = $derived(app.projectName || "this project");
  const empty = $derived(!!memory.graph && memory.items.length === 0 && memory.pending.length === 0);
  let slow = $state(false);
  let searchEl: HTMLInputElement | null = $state(null);
  let addEl: HTMLInputElement | null = $state(null);
  let text = $state("");
  let adding = $state(false);
  let showAdd = $state(false);

  onMount(() => {
    const t = setTimeout(() => (slow = true), 300);
    void memory.load();
    return () => clearTimeout(t);
  });

  function keydown(e: KeyboardEvent) {
    if (e.key === "/" && !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) && app.activeView === "memory") {
      e.preventDefault();
      searchEl?.focus();
    }
  }
  async function add(e: SubmitEvent) {
    e.preventDefault();
    const t = text.trim();
    if (!t) return;
    adding = true;
    const ok = await memory.add("fact", t.split(/[.!?]/)[0].slice(0, 48), t);
    adding = false;
    if (ok) text = "";
  }
  async function firstAdd() {
    showAdd = true;
    await tick();
    addEl?.focus();
  }
</script>

<svelte:window onkeydown={keydown} />

{#snippet addForm()}
  <form class="add" onsubmit={add} data-testid="memory-add">
    <div class="field">
      <Input bind:ref={addEl} size="sm" bind:value={text} placeholder="Add a fact agents should know, like: we use pnpm, never npm" aria-label="Add a fact" data-testid="memory-add-text" />
    </div>
    <Button size="sm" type="submit" variant="primary" loading={adding} disabled={!text.trim()} data-testid="memory-add-save">Add</Button>
  </form>
{/snippet}

<div class="page">
  <div class="col">
    <header class="head">
      <h1>Memory</h1>
      <p>What agents in {project} are told before they start. Correct or forget anything here.</p>
    </header>

    {#if memory.unavailable}
      <div class="state">
        <EmptyState title="Memory is not in this build yet" body="Nothing is shown and nothing is made up. Each project gets its own memory once it lands." data-testid="memory-empty" />
      </div>
    {:else if memory.error}
      <div class="state">
        <EmptyState tone="error" title="Memory did not load" body="The Longhaul backend did not answer. Nothing was changed." data-testid="memory-error">
          {#snippet actions()}<Button variant="primary" onclick={() => memory.load(true)}>Try again</Button>{/snippet}
        </EmptyState>
      </div>
    {:else if !memory.graph}
      <div class="loading" aria-busy="true">{#if slow}<Skeleton lines={6} />{/if}</div>
    {:else if empty && !showAdd}
      <div class="state">
        <EmptyState title="Nothing remembered yet" body="Add a fact your agents should always know, or keep what a chat proposes." data-testid="memory-empty">
          {#snippet actions()}<Button variant="primary" onclick={firstAdd} data-testid="memory-add">Add a fact</Button>{/snippet}
        </EmptyState>
      </div>
    {:else}
      {@render addForm()}
      <Waiting />
      {#if memory.items.length}
        <div class="search">
          <Input bind:ref={searchEl} size="sm" value={memory.filters.query} oninput={(e: Event) => memory.setQuery((e.currentTarget as HTMLInputElement).value)} placeholder="Search {memory.items.length} {memory.items.length === 1 ? 'fact' : 'facts'}" aria-label="Search memory" data-testid="memory-search">
            {#snippet icon()}<Search size={14} />{/snippet}
          </Input>
        </div>
        <MemoryList />
      {/if}
    {/if}
  </div>
</div>

<style>
  .page { container: memory / inline-size; display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; overflow: auto; background: var(--bg-1); }
  .col { width: 100%; max-width: 760px; margin: 0 auto; padding: var(--s-6) var(--s-6) var(--s-8); display: flex; flex-direction: column; flex: 1; }
  .head { margin-bottom: var(--s-5); }
  h1 { margin: 0 0 var(--s-1); font-size: var(--fs-20); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); color: var(--text-1); line-height: var(--lh-tight); }
  .head p { margin: 0; font-size: var(--fs-13); color: var(--text-2); line-height: var(--lh-ui); }
  .add { display: flex; gap: var(--s-2); margin-bottom: var(--s-5); }
  .field { flex: 1; min-width: 0; }
  .search { margin-bottom: var(--s-2); }
  .state { flex: 1; display: grid; place-items: center; padding: var(--s-6) 0; }
  .loading { padding: var(--s-2) 0; }
  @container memory (max-width: 720px) { .col { padding: var(--s-5) var(--s-5) var(--s-6); } }
</style>
