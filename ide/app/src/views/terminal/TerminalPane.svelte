<!-- TerminalPane: tabbed terminals for one folder, size agnostic (works from 360 px wide). Mounted in a chat's
     right panel (`placement="panel"`, with `chatId`), in the shell dock (`placement="dock"`) and as the full
     Terminal page (`placement="page"`). Each tab owns one Xterm. -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import { Button, EmptyState, IconButton, Kbd } from "../../lib/ui";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import Search from "@lucide/svelte/icons/search";
  import Eraser from "@lucide/svelte/icons/eraser";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import Play from "@lucide/svelte/icons/play";
  import { Menu } from "../../lib/ui";
  import type { MenuEntry } from "../../lib/ui";
  import Xterm from "./Xterm.svelte";
  import { devServers } from "../browser/nav.svelte";
  import { composerBridge, fenced } from "../files/bridge.svelte";
  import { overlay } from "../../lib/ui";
  import { tick as nextTick } from "svelte";
  import { TermTabs } from "./terminals.svelte";
  import { exitWords, folderName, shellLabel } from "./terminal.logic";

  interface Props {
    /** Folder the shells start in. Defaults to the open project. */
    cwd?: string;
    /** The chat this pane belongs to: dev servers it prints are offered in that chat's Preview. */
    chatId?: string;
    placement?: "page" | "panel" | "dock";
    /** Panel only: whether the pane is showing (WebGL and focus follow it). Defaults to true. */
    visible?: boolean;
    /** Commands the agent ran in this chat, offered by "Run what the agent ran". */
    agentCommands?: string[];
  }
  let { cwd: cwdProp, chatId, placement = "panel", visible: visibleProp, agentCommands = [] }: Props = $props();

  const tabs = new TermTabs();
  const panes: Record<number, Xterm | undefined> = $state({});
  let editing = $state<number | null>(null);
  let editValue = $state("");
  let editInput: HTMLInputElement | undefined = $state();
  let searchOpen = $state(false);
  let query = $state("");
  let found = $state(true);
  let searchInput: HTMLInputElement | undefined = $state();

  const cwd = $derived(cwdProp ?? app.cwd);
  const visible = $derived(
    placement === "dock" ? app.dockView !== "" : placement === "page" ? app.activeView === "terminal" : (visibleProp ?? true),
  );
  const agentItems = $derived<MenuEntry[]>([
    { kind: "label", label: "Commands the agent ran" },
    ...[...new Set(agentCommands)].slice(-12).reverse().map((c) => ({
      label: c.length > 60 ? c.slice(0, 57) + "..." : c,
      onSelect: () => runCommand(c),
    })),
  ]);

  // Selection menu (right click on a selection): Copy, Send to chat, Paste.
  let menu = $state<{ x: number; y: number; text: string } | null>(null);
  let menuEl: HTMLDivElement | undefined = $state();
  let releaseOverlay: (() => void) | null = null;
  async function openMenu(x: number, y: number, text: string) {
    menu = { x, y, text };
    releaseOverlay ??= overlay.hold();
    await nextTick();
    menuEl?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
  }
  function closeMenu() {
    menu = null;
    releaseOverlay?.();
    releaseOverlay = null;
    panes[tabs.active]?.focus();
  }
  async function menuAction(kind: "copy" | "send" | "paste") {
    const text = menu?.text ?? "";
    const p = panes[tabs.active];
    if (kind === "copy") navigator.clipboard?.writeText(text).catch(() => {});
    else if (kind === "send") {
      composerBridge.insert(fenced(text, "text"), chatId);
      p?.clearSelection();
    } else {
      try {
        const clip = await navigator.clipboard.readText();
        if (clip) p?.paste(clip);
      } catch {
        /* clipboard blocked */
      }
    }
    closeMenu();
  }
  function menuKey(e: KeyboardEvent) {
    const items = [...(menuEl?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Escape") closeMenu();
    else if (e.key === "ArrowDown") items[(i + 1) % items.length]?.focus();
    else if (e.key === "ArrowUp") items[(i - 1 + items.length) % items.length]?.focus();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  /** Commands waiting for a new tab's shell to start. */
  const pending: Record<number, string> = {};
  function runCommand(cmd: string) {
    const t = tabs.current;
    if (t && t.status === "running") panes[t.key]?.send(cmd + "\r");
    else pending[tabs.add().key] = cmd;
  }
  const current = $derived(tabs.current);

  onMount(() => {
    if (tabs.tabs.length === 0) tabs.add();
  });

  function newTab() {
    tabs.add();
  }

  async function startRename(key: number) {
    const t = tabs.tabs.find((x) => x.key === key);
    if (!t) return;
    editing = key;
    editValue = t.title;
    await tick();
    editInput?.select();
  }
  function commitRename() {
    if (editing !== null) tabs.rename(editing, editValue);
    editing = null;
    panes[tabs.active]?.focus();
  }

  function close(key: number) {
    tabs.close(key);
    delete panes[key];
    if (tabs.active) queueMicrotask(() => panes[tabs.active]?.focus());
  }

  async function openSearch() {
    searchOpen = true;
    await tick();
    searchInput?.select();
  }
  function closeSearch() {
    searchOpen = false;
    query = "";
    found = true;
    panes[tabs.active]?.clearSearch();
    panes[tabs.active]?.focus();
  }
  function runSearch(backwards = false) {
    const p = panes[tabs.active];
    if (!p) return;
    found = query === "" || p.find(query, backwards);
  }

  function tablistKey(e: KeyboardEvent) {
    if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
      e.preventDefault();
      tabs.step(e.key === "ArrowRight" ? 1 : -1);
      tick().then(() => document.getElementById(`term-tab-${placement}-${tabs.active}`)?.focus());
    } else if (e.key === "F2") {
      e.preventDefault();
      startRename(tabs.active);
    } else if (e.key === "Delete") {
      e.preventDefault();
      close(tabs.active);
    }
  }

  function viewKey(e: KeyboardEvent) {
    const ctrl = e.ctrlKey || e.metaKey;
    if (ctrl && e.shiftKey && e.code === "Backquote") {
      e.preventDefault();
      newTab();
    } else if (ctrl && (e.key === "PageDown" || e.key === "PageUp")) {
      e.preventDefault();
      tabs.step(e.key === "PageDown" ? 1 : -1);
    } else if (ctrl && !e.shiftKey && (e.key === "f" || e.key === "F")) {
      e.preventDefault();
      openSearch();
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="terminals {placement}" aria-label="Terminals" data-testid="terminal-pane" onkeydown={viewKey}>
  <header class="bar">
    <div class="tabs" data-testid="term-tabs">
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="list" role="tablist" aria-label="Terminal tabs" onkeydown={tablistKey}>
      {#each tabs.tabs as t (t.key)}
        <div class="tab" class:active={t.key === tabs.active}>
          {#if editing === t.key}
            <input
              class="rename"
              bind:this={editInput}
              bind:value={editValue}
              aria-label="Terminal name"
              maxlength="40"
              onblur={commitRename}
              onkeydown={(e) => {
                e.stopPropagation();
                if (e.key === "Enter" || e.key === "Escape") e.preventDefault(); // no stray keypress into the shell
                if (e.key === "Enter") commitRename();
                else if (e.key === "Escape") {
                  editing = null;
                  panes[tabs.active]?.focus();
                }
              }}
            />
          {:else}
            <button
              type="button"
              role="tab"
              id="term-tab-{placement}-{t.key}"
              aria-selected={t.key === tabs.active}
              tabindex={t.key === tabs.active ? 0 : -1}
              title="{t.title}. Double click to rename."
              data-testid="term-tab"
              data-status={t.status}
              onclick={() => {
                tabs.select(t.key);
                panes[t.key]?.focus();
              }}
              ondblclick={() => startRename(t.key)}
              onauxclick={(e) => e.button === 1 && close(t.key)}
            >
              <span class="glyph" data-status={t.status} data-ok={t.code === 0 || undefined} aria-hidden="true"><SquareTerminal size={13} strokeWidth={1.75} /></span>
              <span class="label">{t.title}</span>
              {#if t.status === "exited"}<span class="sr">, {exitWords(t.code).toLowerCase()}</span>{/if}
              {#if t.status === "failed"}<span class="sr">, could not start</span>{/if}
            </button>
            <!-- Mouse affordance only: the keyboard closes the selected tab with Delete, so the tablist holds only tabs. -->
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <span class="close" aria-hidden="true" title="Close {t.title}" onclick={() => close(t.key)}><X size={12} /></span>
          {/if}
        </div>
      {/each}
    </div>
      <IconButton label="New terminal" keys="Ctrl+Shift+Backtick" size="sm" data-testid="term-new" onclick={newTab}><Plus size={14} /></IconButton>
    </div>
    <div class="meta">
      {#if current && current.status !== "failed"}
        <span class="where" title={cwd || "Home folder"}>
          <span class="mono">{shellLabel(current.shell || app.settings?.terminal.shell || null)}</span>
          <span class="sep" aria-hidden="true">in</span>
          <span class="mono">{cwd ? folderName(cwd) : "home"}</span>
        </span>
      {/if}
      {#if agentCommands.length}
        <Menu items={agentItems} align="end">
          {#snippet trigger(props)}
            <button {...props} type="button" class="agentrun" data-testid="term-agent-run" title="Run a command the agent ran">
              <Play size={12} aria-hidden="true" /><span class="agentlabel">Run what the agent ran</span>
            </button>
          {/snippet}
        </Menu>
      {/if}
      {#if current?.status === "exited"}
        <Button size="sm" variant="secondary" onclick={() => current && tabs.restart(current.key)}>
          {#snippet icon()}<RotateCw size={13} />{/snippet}Restart
        </Button>
      {/if}
      <IconButton label="Find in terminal" keys="Ctrl+F" size="sm" active={searchOpen} disabled={!current || current.status === "failed"} onclick={() => (searchOpen ? closeSearch() : openSearch())}><Search size={14} /></IconButton>
      <IconButton label="Clear terminal" size="sm" disabled={!current || current.status === "failed"} onclick={() => panes[tabs.active]?.clear()}><Eraser size={14} /></IconButton>
    </div>
  </header>

  <div class="viewport" data-testid="term-viewport">
    {#each tabs.tabs as t (t.key)}
      <div class="slot" hidden={t.key !== tabs.active}>
        {#if t.status === "failed"}
          <EmptyState tone="error" title="The terminal could not start" body={t.error ?? "The shell did not open."} data-testid="terminal-error">
            {#snippet actions()}
              <Button variant="primary" onclick={() => tabs.restart(t.key)}>Try again</Button>
              <Button onclick={() => app.open("settings")}>Choose a shell</Button>
            {/snippet}
          </EmptyState>
        {:else}
          {#key t.gen}
            <Xterm
              bind:this={panes[t.key]}
              {cwd}
              shell={t.shell}
              active={visible && t.key === tabs.active}
              onstart={(info) => {
                t.status = "running";
                t.pid = info.pid;
                const cmd = pending[t.key];
                if (cmd) {
                  delete pending[t.key];
                  panes[t.key]?.send(cmd + "\r");
                }
              }}
              onexit={(code) => {
                t.status = "exited";
                t.code = code;
              }}
              onfail={(msg) => {
                t.status = "failed";
                t.error = msg;
              }}
              onsearch={openSearch}
              onurl={(url) => devServers.add(chatId, url)}
              onselectionmenu={openMenu}
              {chatId}
            />
          {/key}
        {/if}
      </div>
    {/each}

    {#if tabs.tabs.length === 0}
      <EmptyState title="No terminal open" body={cwd ? `Open a shell in ${folderName(cwd)}.` : "Open a shell in your home folder."} compact={placement === "dock"}>
        {#snippet actions()}
          <Button variant="primary" onclick={newTab}>{#snippet icon()}<Plus size={14} />{/snippet}New terminal</Button>
        {/snippet}
        <Kbd keys="Ctrl+Shift+`" size="sm" /> opens another one
      </EmptyState>
    {/if}

    {#if menu}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="menu-scrim" onclick={closeMenu} oncontextmenu={(e) => { e.preventDefault(); closeMenu(); }}></div>
      <div class="rt-menu selmenu" role="menu" aria-label="Selection" tabindex="-1" bind:this={menuEl} style:left="{menu.x}px" style:top="{menu.y}px" onkeydown={menuKey} data-testid="term-selection-menu">
        <div class="rt-menu-item" role="menuitem" tabindex="-1" onclick={() => menuAction("copy")} onkeydown={(e) => e.key === "Enter" && menuAction("copy")}>Copy<span class="rt-menu-hint">Ctrl+C</span></div>
        <div class="rt-menu-item" role="menuitem" tabindex="-1" data-testid="term-send-to-chat" onclick={() => menuAction("send")} onkeydown={(e) => e.key === "Enter" && menuAction("send")}>Send to chat</div>
        <div class="rt-menu-sep" role="separator"></div>
        <div class="rt-menu-item" role="menuitem" tabindex="-1" onclick={() => menuAction("paste")} onkeydown={(e) => e.key === "Enter" && menuAction("paste")}>Paste<span class="rt-menu-hint">Ctrl+V</span></div>
      </div>
    {/if}

    {#if searchOpen}
      <div class="find" role="search">
        <Search size={13} aria-hidden="true" />
        <input
          bind:this={searchInput}
          bind:value={query}
          class:miss={!found}
          aria-label="Find in terminal"
          aria-invalid={!found}
          placeholder="Find"
          spellcheck="false"
          oninput={() => runSearch()}
          onkeydown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter") runSearch(e.shiftKey);
            else if (e.key === "Escape") closeSearch();
          }}
        />
        {#if !found}<span class="none">No results</span>{/if}
        <IconButton label="Previous match" keys="Shift+Enter" size="sm" onclick={() => runSearch(true)}><ChevronUp size={14} /></IconButton>
        <IconButton label="Next match" keys="Enter" size="sm" onclick={() => runSearch()}><ChevronDown size={14} /></IconButton>
        <IconButton label="Close find" keys="Esc" size="sm" onclick={closeSearch}><X size={14} /></IconButton>
      </div>
    {/if}
  </div>
</section>

<style>
  .menu-scrim { position: fixed; inset: 0; z-index: 49; }
  .selmenu { position: fixed; }
  .selmenu .rt-menu-item:focus { background: var(--bg-4); outline: none; }
  .agentrun { display: inline-flex; align-items: center; gap: var(--s-1); height: calc(var(--control-height) - 4px); padding: 0 var(--s-2); margin-right: var(--s-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: transparent; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap; }
  .agentrun:hover { background: var(--bg-3); color: var(--text-1); }
  @container term (max-width: 460px) {
    .terminals .where, .terminals .agentlabel { display: none; }
    .terminals .find input { width: 110px; }
  }
  .terminals { container: term / inline-size; display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; height: 100%; background: var(--bg-1); }
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-4);
    height: var(--tabstrip-height);
    padding: 0 var(--s-2) 0 var(--s-2);
    border-bottom: 1px solid var(--border-subtle);
    flex: none;
    min-width: 0;
  }
  .dock .bar { height: calc(var(--tabstrip-height) - 4px); border-bottom: 0; }
  .tabs { display: flex; align-items: center; gap: var(--s-1); min-width: 0; }
  .list { display: flex; align-items: center; gap: var(--s-1); min-width: 0; overflow-x: auto; scrollbar-width: none; }
  .tab { position: relative; display: flex; align-items: center; flex: none; border-radius: var(--radius-sm); }
  .tab > button[role="tab"] {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: calc(var(--control-height) - 4px);
    padding: 0 var(--s-6) 0 var(--s-3);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-3);
    font-weight: var(--w-medium);
    white-space: nowrap;
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out);
  }
  .tab > button[role="tab"]:hover { color: var(--text-1); background: var(--bg-3); }
  .tab.active > button[role="tab"] { color: var(--text-1); background: var(--bg-3); }
  .label { max-width: 160px; overflow: hidden; text-overflow: ellipsis; }
  .glyph { display: inline-flex; color: var(--text-3); }
  .tab.active .glyph { color: var(--accent); }
  .glyph[data-status="exited"] { color: var(--text-3) !important; }
  .glyph[data-status="exited"]:not([data-ok]) { color: var(--danger) !important; }
  .glyph[data-status="failed"] { color: var(--danger) !important; }
  .close {
    position: absolute;
    right: var(--s-1);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
    opacity: 0;
  }
  .tab:hover .close, .tab.active .close { opacity: 1; }
  .close:hover { background: var(--bg-4); color: var(--text-1); }
  .rename {
    width: 140px;
    height: calc(var(--control-height) - 4px);
    padding: 0 var(--s-2);
    border: 1px solid var(--accent);
    border-radius: var(--radius-sm);
    background: var(--bg-0);
    color: var(--text-1);
    font: inherit;
    outline: none;
  }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  .meta { display: flex; align-items: center; gap: var(--s-1); flex: none; }
  .where { display: flex; align-items: baseline; gap: var(--s-1); margin-right: var(--s-2); color: var(--text-3); font-size: var(--fs-12); white-space: nowrap; }
  .where .mono { font-family: var(--font-mono); color: var(--text-2); }
  .sep { color: var(--text-3); }
  .viewport { position: relative; flex: 1; min-height: 0; display: flex; }
  .slot { position: absolute; inset: 0; display: flex; }
  .slot[hidden] { display: none; }
  .find {
    position: absolute;
    top: var(--s-3);
    right: var(--s-5);
    z-index: 5;
    display: flex;
    align-items: center;
    gap: var(--s-1);
    padding: var(--s-1) var(--s-1) var(--s-1) var(--s-3);
    border-radius: var(--radius-md);
    background: var(--bg-3);
    color: var(--text-3);
    box-shadow: var(--shadow-overlay);
  }
  .find input {
    width: 180px;
    height: calc(var(--control-height) - 4px);
    padding: 0 var(--s-2);
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: var(--bg-1);
    color: var(--text-1);
    font: inherit;
    font-family: var(--font-mono);
    font-size: var(--fs-12);
    outline: none;
  }
  .find input:focus { border-color: var(--accent); }
  .find input.miss { border-color: var(--danger); }
  .none { font-size: var(--fs-12); color: var(--danger); white-space: nowrap; }
</style>
