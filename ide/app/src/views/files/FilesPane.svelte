<!-- FilesPane: tree, search and editor (diff tabs too), size agnostic. In a chat's right panel
     (`placement="panel"`) the explorer is a column when the pane is at least 640 px wide and a drawer below
     that. As the full Files page (`placement="page"`) the explorer and source control fill the shell sidebar.
     Ctrl+P goes to a file, Ctrl+Shift+F searches, Ctrl+S saves, Ctrl+W closes a tab. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import SidebarSlot from "../../lib/shell/SidebarSlot.svelte";
  import { Button, Dialog, EmptyState, IconButton, Kbd, Skeleton, Tabs } from "../../lib/ui";
  import type { TabItem } from "../../lib/ui";
  import Search from "@lucide/svelte/icons/search";
  import FolderTree from "@lucide/svelte/icons/folder-tree";
  import ListCollapse from "@lucide/svelte/icons/list-collapse";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileSearch from "@lucide/svelte/icons/file-search";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import { files } from "./files.svelte";
  import { canPreview, canShowImage, firstFileToOpen, languageLabel, splitPath } from "./files.logic";
  import { fileUrl } from "../browser/browser.logic";
  import { openInBrowser } from "../browser/nav.svelte";
  import Globe from "@lucide/svelte/icons/globe";
  import FileTree from "./FileTree.svelte";
  import GitPanel from "./GitPanel.svelte";
  import SearchPanel from "./SearchPanel.svelte";
  import Editor from "./Editor.svelte";
  import DiffView from "./DiffView.svelte";
  import QuickOpen from "./QuickOpen.svelte";

  let { placement = "panel" }: { placement?: "page" | "panel" } = $props();

  let closing = $state<string | null>(null);
  let closeOpen = $state(false);
  let quickOpen = $state(false);
  let drawer = $state(false);
  let autoOpened = "";

  // Load the project when the folder changes (shared by every pane), then open something worth looking at.
  $effect(() => {
    const cwd = app.cwd;
    untrack(() => files.ensure(cwd)).then(() => {
      if (!cwd || autoOpened === cwd || files.tabs.length || files.treeError) return;
      autoOpened = cwd;
      const changed = files.status?.files.find((f) => f.worktree === "M" || f.index === "M");
      const top = files.children[""] ?? [];
      const target = changed?.path ?? firstFileToOpen(top);
      if (target) files.openFile(target);
    });
  });

  // The page listens on the window (focus may be in the sidebar); a panel only when focus is inside it.
  $effect(() => {
    if (placement !== "page") return;
    const onKey = (e: KeyboardEvent) => {
      if (app.activeView === "files") shortcut(e);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const items = $derived<TabItem[]>(
    files.tabs.map((t) => ({
      id: t.id,
      label: t.kind === "diff" ? `${t.title} · ${t.staged ? "staged" : "changes"}` : t.title,
      dirty: t.dirty,
      closable: true,
      testid: t.kind === "diff" ? "diff-tab" : "editor-tab",
    })),
  );
  const tab = $derived(files.activeTab);
  const crumbs = $derived(tab ? tab.path.split("/") : []);
  /** A local html file opens in the built-in browser. */
  const pageUrl = $derived(tab?.kind === "file" && canPreview(splitPath(tab.path).name) ? fileUrl(files.abs(tab.path)) : null);

  function requestClose(id: string) {
    const t = files.tabs.find((x) => x.id === id);
    if (t?.dirty) {
      closing = id;
      closeOpen = true;
    } else files.close(id);
  }
  async function closeChoice(save: boolean) {
    const id = closing;
    closeOpen = false;
    closing = null;
    if (!id) return;
    const t = files.tabs.find((x) => x.id === id);
    if (save && t && !(await files.save(t.path))) return;
    files.close(id);
  }

  function shortcut(e: KeyboardEvent) {
    const ctrl = e.ctrlKey || e.metaKey;
    if (!ctrl || e.altKey) return;
    const k = e.key.toLowerCase();
    if (k === "p" && !e.shiftKey && app.cwd) quickOpen = true;
    else if (k === "f" && e.shiftKey && app.cwd) {
      files.searchOpen = true;
      drawer = true;
    } else if (k === "w" && !e.shiftKey && files.active) requestClose(files.active);
    else if (k === "s" && !e.shiftKey && tab?.kind === "file") files.save(tab.path);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

{#snippet explorer(withGit: boolean)}
  <div class="side">
    {#if !app.cwd}
      <p class="sidenote">Open a project to see its files.</p>
    {:else if files.treeError}
      <p class="sidenote error">The files could not be listed.</p>
    {:else if files.loading && !files.children[""]}
      <div class="sidepad"><Skeleton lines={6} /></div>
    {:else if files.searchOpen}
      <SearchPanel />
    {:else}
      <FileTree />
    {/if}
    {#if withGit && app.cwd && !files.treeError}
      <div class="gitwrap"><GitPanel /></div>
    {/if}
  </div>
{/snippet}

{#snippet explorerActions()}
  {#if files.searchOpen}
    <IconButton label="Show files" size="sm" onclick={() => (files.searchOpen = false)}><FolderTree size={14} /></IconButton>
  {:else}
    <IconButton label="Search in files" keys="Ctrl+Shift+F" size="sm" disabled={!app.cwd || !!files.treeError} onclick={() => (files.searchOpen = true)}><Search size={14} /></IconButton>
    <IconButton label="Collapse folders" size="sm" disabled={!files.expanded.size} onclick={() => files.collapseAll()}><ListCollapse size={14} /></IconButton>
  {/if}
{/snippet}

{#snippet editorArea()}
  {#if !app.cwd && app.bootError}
    <EmptyState tone="error" title="The project could not be loaded" body={app.bootError} data-testid="files-error">
      {#snippet actions()}<Button variant="primary" onclick={() => app.boot()}>Try again</Button>{/snippet}
      Nothing was changed on disk.
    </EmptyState>
  {:else if !app.cwd}
    <EmptyState title="No project open" body="Open a project folder to browse its files, edit them and review what changed." data-testid="files-empty">
      {#snippet icon()}<FolderOpen size={40} strokeWidth={1.25} />{/snippet}
      {#snippet actions()}<Button variant="primary" onclick={() => app.chooseProject()}>Open a project</Button>{/snippet}
    </EmptyState>
  {:else if files.treeError}
    <EmptyState tone="error" title="The project files could not be read" body={files.treeError} data-testid="files-error">
      {#snippet actions()}<Button variant="primary" onclick={() => files.load(app.cwd)}>Try again</Button>{/snippet}
      Check that the folder still exists and that Longhaul may read it.
    </EmptyState>
  {:else if !files.tabs.length}
    <EmptyState compact={placement === "panel"} title="No file open" body="Pick a file in the tree, or go to one by name." data-testid="files-empty">
      {#snippet actions()}<Button onclick={() => (quickOpen = true)}>{#snippet icon()}<FileSearch size={14} />{/snippet}Go to file</Button>{/snippet}
      <Kbd keys="Ctrl+P" size="sm" /> goes to a file, <Kbd keys="Ctrl+Shift+F" size="sm" /> searches inside files
    </EmptyState>
  {:else}
    <div class="tabs">
      <Tabs {items} value={files.active} label="Open files" onchange={(id) => (files.active = id)} onclose={requestClose} />
    </div>
    {#if tab?.kind === "file"}
      <nav class="crumbs" aria-label="File path">
        <ol>
          {#each crumbs as c, i (i)}
            <li class:last={i === crumbs.length - 1}>{#if i > 0}<ChevronRight size={11} aria-hidden="true" />{/if}<span>{c}</span></li>
          {/each}
        </ol>
        <span class="lang">{canShowImage(splitPath(tab.path).name) ? "Image" : languageLabel(splitPath(tab.path).name)}</span>
        {#if tab.dirty}<span class="unsaved">Unsaved <Kbd keys="Ctrl+S" size="sm" /></span>{/if}
        {#if pageUrl}{@const page = pageUrl}<IconButton label="Open in the browser" size="sm" data-testid="files-open-in-browser" onclick={() => openInBrowser(page)}><Globe size={13} /></IconButton>{/if}
      </nav>
      <Editor path={tab.path} />
    {:else if tab?.kind === "diff"}
      {#key tab.id}
        <DiffView path={tab.path} staged={tab.staged} onopen={(p) => files.openFile(p)} />
      {/key}
    {/if}
  {/if}
{/snippet}

{#if placement === "page"}
  <SidebarSlot view="files" title={files.searchOpen ? "Search" : "Explorer"} actions={explorerActions}>
    {@render explorer(true)}
  </SidebarSlot>
  <section class="files" aria-label="Files">
    {@render editorArea()}
  </section>
{:else}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section class="files panel" aria-label="Files" data-testid="files-pane" onkeydown={shortcut}>
    <div class="body">
      <aside class="explorer" class:open={drawer} aria-label="Project files">
        <header>
          <h3>{files.searchOpen ? "Search" : "Files"}</h3>
          <div class="acts">{@render explorerActions()}</div>
        </header>
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="explorer-body" onclick={(e) => { if ((e.target as Element).closest('[role="treeitem"]:not([aria-expanded]), .hit')) drawer = false; }}>
          {@render explorer(false)}
        </div>
      </aside>
      {#if drawer}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="scrim" onclick={() => (drawer = false)}></div>
      {/if}
      <div class="main">
        <div class="mainbar">
          <IconButton label={drawer ? "Hide files" : "Show files"} size="sm" active={drawer} class="drawer-toggle" onclick={() => (drawer = !drawer)}><PanelLeft size={14} /></IconButton>
          <button type="button" class="goto" disabled={!app.cwd} onclick={() => (quickOpen = true)}>
            <FileSearch size={13} aria-hidden="true" /><span>Go to file</span><Kbd keys="Ctrl+P" size="sm" />
          </button>
        </div>
        {@render editorArea()}
      </div>
    </div>
  </section>
{/if}

<QuickOpen bind:open={quickOpen} onpick={() => (drawer = false)} />

<Dialog bind:open={closeOpen} title="Save changes to {files.tabs.find((t) => t.id === closing)?.title ?? 'this file'}?" size="sm">
  <p class="dialog-body">Your edits are lost if you close without saving.</p>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => { closeOpen = false; closing = null; }}>Cancel</Button>
    <Button onclick={() => closeChoice(false)}>Close without saving</Button>
    <Button variant="primary" onclick={() => closeChoice(true)}>Save</Button>
  {/snippet}
</Dialog>

<style>
  .dialog-body { margin: 0; color: var(--text-2); line-height: var(--lh-prose); }
  .side { height: 100%; display: flex; flex-direction: column; min-height: 0; }
  .side > :global(.tree), .side > :global(.search) { flex: 1 1 140px; min-height: 120px; }
  .gitwrap { flex: 0 1 auto; max-height: 58%; min-height: 0; display: flex; flex-direction: column; }
  .sidenote { margin: var(--s-3) var(--s-4); color: var(--text-3); font-size: var(--fs-12); line-height: var(--lh-prose); }
  .sidenote.error { color: var(--danger); }
  .sidepad { padding: var(--s-3) var(--s-4); flex: 1; }
  .files { flex: 1; min-height: 0; min-width: 0; display: flex; flex-direction: column; background: var(--bg-1); }
  .tabs { flex: none; border-bottom: 1px solid var(--border-subtle); background: var(--bg-0); min-width: 0; }
  .tabs :global(.tabs) { height: 32px; }
  .crumbs { display: flex; align-items: center; gap: var(--s-3); height: 26px; padding: 0 var(--s-4); flex: none; font-size: var(--fs-12); color: var(--text-3); border-bottom: 1px solid var(--border-subtle); min-width: 0; }
  .crumbs ol { display: flex; align-items: center; gap: var(--s-1); list-style: none; margin: 0; padding: 0; min-width: 0; flex: 1; overflow: hidden; white-space: nowrap; }
  .crumbs li { display: inline-flex; align-items: center; gap: var(--s-1); }
  .crumbs li.last { color: var(--text-1); }
  .lang { flex: none; }
  .unsaved { display: inline-flex; align-items: center; gap: var(--s-2); flex: none; color: var(--text-2); }

  /* panel layout */
  .panel { container: filespane / inline-size; height: 100%; }
  .body { position: relative; flex: 1; min-height: 0; display: flex; }
  .explorer { width: 232px; flex: none; display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--border-subtle); background: var(--bg-1); }
  .explorer header { display: flex; align-items: center; justify-content: space-between; height: 32px; padding: 0 var(--s-2) 0 var(--s-4); flex: none; }
  .explorer h3 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); }
  .acts { display: flex; gap: var(--s-1); }
  .explorer-body { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .main { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .mainbar { display: flex; align-items: center; gap: var(--s-2); height: 32px; padding: 0 var(--s-2); flex: none; border-bottom: 1px solid var(--border-subtle); }
  .mainbar :global(.drawer-toggle) { display: none; }
  .goto { flex: 1; min-width: 0; display: inline-flex; align-items: center; gap: var(--s-2); height: calc(var(--control-height) - 4px); padding: 0 var(--s-2); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-0); color: var(--text-3); font: inherit; font-size: var(--fs-12); cursor: pointer; text-align: left; }
  .goto span { flex: 1; }
  .goto:hover:not(:disabled) { border-color: var(--border-strong); color: var(--text-2); }
  .scrim { display: none; }
  @container filespane (max-width: 639px) {
    .explorer {
      position: absolute;
      top: 0;
      bottom: 0;
      left: 0;
      z-index: 6;
      width: min(300px, 86%);
      box-shadow: var(--shadow-overlay);
      transform: translateX(-102%);
      visibility: hidden;
      transition: transform var(--dur-base) var(--ease-out), visibility 0s linear var(--dur-base);
    }
    .explorer.open { transform: none; visibility: visible; transition: transform var(--dur-base) var(--ease-out); }
    .scrim { display: block; position: absolute; inset: 0; z-index: 5; background: oklch(0 0 0 / 0.25); }
    .mainbar :global(.drawer-toggle) { display: inline-flex; }
  }
</style>
