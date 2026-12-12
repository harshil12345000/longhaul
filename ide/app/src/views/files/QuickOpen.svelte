<!-- Go to file (Ctrl+P): fuzzy search over every project file, arrows to move, Enter to open. -->
<script lang="ts">
  import { tick } from "svelte";
  import { Dialog, Spinner } from "../../lib/ui";
  import { files } from "./files.svelte";
  import { fuzzyFilter, splitPath } from "./files.logic";
  import FileIcon from "./FileIcon.svelte";

  let { open = $bindable(false), onpick }: { open?: boolean; onpick?: (path: string) => void } = $props();

  let q = $state("");
  let all = $state.raw<string[]>([]);
  let loading = $state(false);
  let index = $state(0);
  let input: HTMLInputElement | undefined = $state();
  const results = $derived(fuzzyFilter(q, all, 60));

  $effect(() => {
    if (!open) return;
    q = "";
    index = 0;
    loading = true;
    files.listAll().then((p) => {
      all = p;
      loading = false;
    });
    tick().then(() => input?.focus());
  });

  function pick(path: string | undefined) {
    if (!path) return;
    open = false;
    files.openFile(path);
    onpick?.(path);
  }

  function key(e: KeyboardEvent) {
    if (e.key === "ArrowDown") index = Math.min(results.length - 1, index + 1);
    else if (e.key === "ArrowUp") index = Math.max(0, index - 1);
    else if (e.key === "Enter") pick(results[index]);
    else return;
    e.preventDefault();
    tick().then(() => document.getElementById(`qo-${index}`)?.scrollIntoView({ block: "nearest" }));
  }
</script>

<Dialog bind:open title="Go to file" hideTitle size="md" top="12vh" data-testid="quick-open">
  <div class="qo">
    <input
      bind:this={input}
      bind:value={q}
      oninput={() => (index = 0)}
      onkeydown={key}
      placeholder="Go to file by name"
      aria-label="File name"
      role="combobox"
      aria-expanded="true"
      aria-controls="qo-list"
      aria-activedescendant={results.length ? `qo-${index}` : undefined}
      spellcheck="false"
      autocomplete="off"
      data-testid="quick-open-input"
    />
    <ul id="qo-list" role="listbox" aria-label="Files">
      {#if loading}
        <li class="note"><Spinner size={12} /> Listing files</li>
      {:else if !results.length}
        <li class="note">No file matches “{q}”.</li>
      {/if}
      {#each results as path, i (path)}
        {@const s = splitPath(path)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li id="qo-{i}" role="option" aria-selected={i === index} class:on={i === index} onclick={() => pick(path)} onmousemove={() => (index = i)} data-testid="quick-open-item">
          <FileIcon name={s.name} size={14} />
          <span class="name">{s.name}</span>
          <span class="dir">{s.dir}</span>
        </li>
      {/each}
    </ul>
  </div>
</Dialog>

<style>
  .qo { display: flex; flex-direction: column; gap: var(--s-2); margin: calc(var(--s-2) * -1) 0; }
  input {
    height: 36px;
    padding: 0 var(--s-3);
    border: 1px solid var(--border-control);
    border-radius: var(--radius-sm);
    background: var(--bg-0);
    color: var(--text-1);
    font: inherit;
    font-size: var(--fs-14);
    outline: none;
  }
  input:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  ul { list-style: none; margin: 0; padding: 0; max-height: min(52vh, 420px); overflow: auto; }
  li { display: flex; align-items: center; gap: var(--s-2); height: 30px; padding: 0 var(--s-3); border-radius: var(--radius-sm); cursor: pointer; color: var(--text-2); }
  li.on { background: var(--bg-4); color: var(--text-1); }
  .name { color: var(--text-1); white-space: nowrap; }
  .dir { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); }
  .note { cursor: default; color: var(--text-3); font-size: var(--fs-12); }
</style>
