<!-- The project tree: folders load on first expand, rows are virtualized, git letters on the right.
     Keyboard: arrows move, Right opens a folder, Left closes it or goes to the parent, Enter opens a file. -->
<script lang="ts">
  import { tick } from "svelte";
  import { VList, type VListHandle } from "virtua/svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import { files } from "./files.svelte";
  import { flattenTree, gitMarks, splitPath } from "./files.logic";
  import FileIcon from "./FileIcon.svelte";

  const rows = $derived(flattenTree(files.children, files.expanded));
  const marks = $derived(gitMarks(files.status?.files ?? []));
  let list: VListHandle | undefined = $state();
  let focused = $state("");
  const current = $derived(focused || files.selected || rows[0]?.entry.path || "");

  const WORDS: Record<string, string> = { M: "modified", A: "added", D: "deleted", R: "renamed", U: "untracked", C: "conflict" };

  function activate(path: string, dir: boolean) {
    focused = path;
    files.selected = path;
    if (dir) files.toggle(path);
    else files.openFile(path, true);
  }

  async function focusRow(i: number) {
    const r = rows[i];
    if (!r) return;
    focused = r.entry.path;
    files.selected = r.entry.path;
    list?.scrollToIndex(i, { align: "nearest" });
    await tick();
    document.getElementById(rowId(r.entry.path))?.focus();
  }

  const rowId = (p: string) => "ft-" + p.replace(/[^a-zA-Z0-9_-]/g, "_");

  function key(e: KeyboardEvent) {
    const i = rows.findIndex((r) => r.entry.path === current);
    const r = rows[i];
    if (e.key === "ArrowDown") focusRow(Math.min(rows.length - 1, i + 1));
    else if (e.key === "ArrowUp") focusRow(Math.max(0, i - 1));
    else if (e.key === "Home") focusRow(0);
    else if (e.key === "End") focusRow(rows.length - 1);
    else if (e.key === "ArrowRight" && r?.entry.is_dir) {
      if (!files.expanded.has(r.entry.path)) files.expand(r.entry.path);
      else focusRow(i + 1);
    } else if (e.key === "ArrowLeft" && r) {
      if (r.entry.is_dir && files.expanded.has(r.entry.path)) files.collapse(r.entry.path);
      else {
        const parent = splitPath(r.entry.path).dir;
        const pi = rows.findIndex((x) => x.entry.path === parent);
        if (pi >= 0) focusRow(pi);
      }
    } else if ((e.key === "Enter" || e.key === " ") && r) {
      if (r.entry.is_dir) files.toggle(r.entry.path);
      else files.openFile(r.entry.path);
    } else return;
    e.preventDefault();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="tree" role="tree" tabindex="-1" aria-label="Project files" data-testid="file-tree" onkeydown={key}>
  <VList bind:this={list} data={rows} getKey={(r) => r.entry.path} itemSize={26} class="vlist">
    {#snippet children(r)}
      {@const e = r.entry}
      {@const mark = e.is_dir ? marks.dirs.get(e.path) : marks.files.get(e.path)}
      {@const open = e.is_dir && files.expanded.has(e.path)}
      <div
        id={rowId(e.path)}
        class="row"
        class:selected={files.selected === e.path}
        class:ignored={e.ignored}
        role="treeitem"
        aria-level={r.depth + 1}
        aria-expanded={e.is_dir ? open : undefined}
        aria-selected={files.selected === e.path}
        tabindex={current === e.path ? 0 : -1}
        title={e.path}
        data-path={e.path}
        data-mark={mark}
        style:padding-left="calc({r.depth} * 14px + var(--s-3))"
        onclick={() => activate(e.path, e.is_dir)}
        ondblclick={() => !e.is_dir && files.openFile(e.path)}
        onkeydown={() => {}}
      >
        <span class="chev" class:open class:hide={!e.is_dir} aria-hidden="true"><ChevronRight size={12} /></span>
        <FileIcon name={e.name} dir={e.is_dir} {open} />
        <span class="name">{e.name}</span>
        {#if mark}
          {#if e.is_dir}<span class="dot" aria-label="contains changes"></span>
          {:else}<span class="mark" aria-label={WORDS[mark]}>{mark}</span>{/if}
        {/if}
      </div>
    {/snippet}
  </VList>
</div>

<style>
  .tree { --mark-warn: var(--warn); --mark-add: var(--success); --mark-del: var(--danger); }
  :global([data-theme="light"]) .tree { --mark-warn: oklch(from var(--warn) calc(l - 0.07) c h); --mark-add: oklch(from var(--success) calc(l - 0.06) c h); --mark-del: oklch(from var(--danger) calc(l - 0.06) c h); }
  .tree:focus-visible { box-shadow: none; }
  .tree { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .tree :global(.vlist) { flex: 1; min-height: 0; padding-bottom: var(--s-2); }
  .row {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: 26px;
    padding-right: var(--s-3);
    color: var(--text-2);
    cursor: pointer;
    white-space: nowrap;
    border-radius: 0;
  }
  :global([data-density="compact"]) .row { height: 22px; }
  .row:hover { background: var(--bg-3); color: var(--text-1); }
  .row.selected { background: var(--bg-4); color: var(--text-1); }
  .row:focus-visible { outline: none; box-shadow: inset 0 0 0 1px var(--accent); }
  .row.ignored .name { font-style: italic; color: var(--text-3); }
  .chev { display: inline-flex; color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); flex: none; }
  .chev.open { transform: rotate(90deg); }
  .chev.hide { visibility: hidden; }
  .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .row[data-mark="M"] .name { color: var(--mark-warn); }
  .row[data-mark="U"] .name, .row[data-mark="A"] .name { color: var(--mark-add); }
  .row[data-mark="D"] .name, .row[data-mark="C"] .name { color: var(--mark-del); }
  .mark { font-family: var(--font-mono); font-size: var(--fs-11); font-weight: 600; width: 12px; text-align: center; }
  .row[data-mark="M"] .mark { color: var(--mark-warn); }
  .row[data-mark="U"] .mark, .row[data-mark="A"] .mark { color: var(--mark-add); }
  .row[data-mark="D"] .mark, .row[data-mark="C"] .mark { color: var(--mark-del); }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; opacity: 0.9; margin-right: 3px; flex: none; }
  .row[data-mark] .dot { color: var(--text-3); }
  .row[data-mark="M"] .dot { color: var(--mark-warn); }
  .row[data-mark="U"] .dot, .row[data-mark="A"] .dot { color: var(--mark-add); }
</style>
