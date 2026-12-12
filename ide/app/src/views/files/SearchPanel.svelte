<!-- Search in the project (fs.search), results grouped by file. Enter opens the first hit. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { Spinner } from "../../lib/ui";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import { files } from "./files.svelte";
  import { splitPath } from "./files.logic";
  import FileIcon from "./FileIcon.svelte";

  let input: HTMLInputElement | undefined = $state();
  let q = $state(files.query);
  let timer: ReturnType<typeof setTimeout> | null = null;

  const groups = $derived.by(() => {
    const m = new Map<string, typeof files.hits>();
    for (const h of files.hits) m.set(h.path, [...(m.get(h.path) ?? []), h]);
    return [...m.entries()];
  });

  function changed() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => files.search(q), 180);
  }

  onMount(() => {
    input?.focus();
    return () => timer && clearTimeout(timer);
  });

  /** Splits a line around the first match so the match can be marked. */
  function parts(text: string, col: number) {
    const i = Math.max(0, col - 1);
    const len = files.query.length;
    const start = Math.max(0, i - 24);
    return { pre: (start > 0 ? "…" : "") + text.slice(start, i).trimStart(), hit: text.slice(i, i + len), post: text.slice(i + len, i + len + 80) };
  }
</script>

<div class="search" data-testid="file-search">
  <div class="field">
    <Search size={13} aria-hidden="true" />
    <input
      bind:this={input}
      bind:value={q}
      placeholder="Search in files"
      aria-label="Search in files"
      spellcheck="false"
      oninput={changed}
      onkeydown={(e) => {
        if (e.key === "Enter" && files.hits[0]) files.openAt(files.hits[0].path, files.hits[0].line, files.hits[0].column);
        if (e.key === "Escape") files.searchOpen = false;
      }}
    />
    {#if files.searching}<Spinner size={12} />{/if}
    {#if q}<button type="button" class="clear" aria-label="Clear search" onclick={() => { q = ""; files.search(""); input?.focus(); }}><X size={12} /></button>{/if}
  </div>
  {#if files.searchError}
    <p class="note error" role="alert">{files.searchError}</p>
  {:else if files.query && !files.searching && !files.hits.length}
    <p class="note">No results for “{files.query}”.</p>
  {:else if files.hits.length}
    <p class="note">{files.hits.length} {files.hits.length === 1 ? "result" : "results"} in {groups.length} {groups.length === 1 ? "file" : "files"}</p>
  {/if}
  <ul class="results" aria-label="Search results">
    {#each groups as [path, hits] (path)}
      {@const p = splitPath(path)}
      <li>
        <div class="file" title={path}><FileIcon name={p.name} size={13} /><span class="name">{p.name}</span><span class="dir">{p.dir}</span><span class="n">{hits.length}</span></div>
        <ul>
          {#each hits.slice(0, 50) as h (h.line + ":" + h.column)}
            {@const s = parts(h.text, h.column)}
            <li><button type="button" class="hit" onclick={() => files.openAt(h.path, h.line, h.column)} title="Line {h.line}"><span class="ln">{h.line}</span><span class="txt">{s.pre}<mark>{s.hit}</mark>{s.post}</span></button></li>
          {/each}
        </ul>
      </li>
    {/each}
  </ul>
</div>

<style>
  .search { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .field { display: flex; align-items: center; gap: var(--s-2); margin: var(--s-1) var(--s-3) var(--s-2); padding: 0 var(--s-2); height: var(--control-height); border: 1px solid var(--border-control); border-radius: var(--radius-sm); background: var(--bg-0); color: var(--text-3); }
  .field:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  .field input { flex: 1; min-width: 0; border: 0; outline: none; background: transparent; color: var(--text-1); font: inherit; }
  .field input:focus-visible { box-shadow: none; }
  .clear { display: inline-flex; border: 0; padding: 2px; background: transparent; color: var(--text-3); cursor: pointer; border-radius: var(--radius-xs); }
  .clear:hover { color: var(--text-1); background: var(--bg-3); }
  .note { margin: 0 var(--s-4) var(--s-2); font-size: var(--fs-12); color: var(--text-3); }
  .note.error { color: var(--danger); }
  ul { list-style: none; margin: 0; padding: 0; }
  .results { flex: 1; min-height: 0; overflow: auto; }
  .file { display: flex; align-items: center; gap: var(--s-2); height: 24px; padding: 0 var(--s-3) 0 var(--s-4); }
  .name { color: var(--text-1); white-space: nowrap; }
  .dir { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); flex: 1; }
  .n { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: var(--radius-xs); padding: 0 var(--s-1); }
  .hit { display: flex; gap: var(--s-2); width: 100%; height: 24px; align-items: center; padding: 0 var(--s-3) 0 calc(var(--s-4) + 20px); border: 0; background: transparent; color: var(--text-2); text-align: left; cursor: pointer; font-family: var(--font-mono); font-size: var(--fs-11); }
  .hit:hover { background: var(--bg-3); color: var(--text-1); }
  .ln { color: var(--text-3); min-width: 18px; text-align: right; flex: none; }
  .txt { overflow: hidden; text-overflow: ellipsis; white-space: pre; }
  mark { background: oklch(from var(--accent) l c h / 0.25); color: var(--text-1); border-radius: 2px; }
</style>
