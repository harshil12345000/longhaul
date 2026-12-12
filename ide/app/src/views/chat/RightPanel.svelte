<!-- The right panel of a chat: work surfaces only. Job (first, only on a chat that owns a
     long-horizon job), Changes, Explorer (the project's files), Terminal, Preview, Team.
     Closed by default, resizable from its left edge, width and last tab remembered per chat, Ctrl+Alt+B toggles.
     Panes come from their own view folders and load lazily the first time their tab shows; a missing pane shows
     a quiet placeholder. -->
<script lang="ts">
  import type { Component } from "svelte";
  import X from "@lucide/svelte/icons/x";
  import Plus from "@lucide/svelte/icons/plus";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import { layout } from "../../lib/state/layout.svelte";
  import { PANEL_TABS } from "../../lib/state/layout.logic";
  import { sortable } from "../../lib/shell/sortable";
  import { Menu, type MenuEntry } from "../../lib/ui";
  import { app } from "../../lib/state/app.svelte";
  import { Spinner } from "../../lib/ui";
  import { agentCommands, changedFiles, devServerUrl, summarizeTool } from "./chat.logic";
  import type { ChatTab, PanelTab } from "./chat.svelte";
  import { teamFromChat, type ChatSubagent } from "../parley/team.logic";
  import { jobs } from "../../lib/state/jobs.svelte";

  let { tab }: { tab: ChatTab } = $props();
  /** "job" is in the chat's PanelTab type too; the union keeps this file compiling either way. */
  type Tab = PanelTab | "job";

  // The chat's job, if it started one (the jobs store holds the chat to job link).
  const job = $derived(jobs.jobForChat(tab.sessionId) ?? jobs.jobForChat(tab.key) ?? jobs.jobForChat(tab.resumeId));
  const chatKey = $derived(tab.sessionId ?? tab.key);
  /** A task the chat asked the Job tab to show (from a milestone card), when the chat sets one. */
  const focusTask = $derived((tab.panel as { focusTask?: string | null }).focusTask ?? null);

  const WORK: Array<{ id: Tab; label: string; file: string }> = [
    { id: "changes", label: "Changes", file: "ChangesPane" },
    { id: "files", label: "Explorer", file: "FilesPane" },
    { id: "terminal", label: "Terminal", file: "TerminalPane" },
    { id: "preview", label: "Preview", file: "PreviewPane" },
    { id: "team", label: "Team", file: "TeamPane" },
  ];
  /** Every tab this chat has (panes stay mounted from this list), and the ones shown in the person's order:
   *  drag to reorder, hide with the x or the + menu, bring back from the + menu. A hidden tab the chat opens on
   *  purpose (a dev server starting Preview) still shows while it is the current one. */
  const ALL = $derived(job ? [{ id: "job" as Tab, label: "Job", file: "JobPanel" }, ...WORK] : WORK);
  const TABS = $derived(layout.tabsInOrder(ALL, (t) => t.id, tab.panel.tab));
  const current = $derived(TABS.find((t) => t.id === (tab.panel.tab as Tab)) ?? TABS[0]);
  const hiddenTabs = $derived(layout.hiddenTabs(ALL, (t) => t.id).filter((t) => t.id !== tab.panel.tab));
  function hideTab(id: Tab) {
    const rest = TABS.filter((t) => t.id !== id && !layout.state.panelHidden.includes(t.id));
    if (!rest.length) return;
    if (!layout.hideTab(id, ALL.map((t) => t.id))) return;
    if (current.id === id) tab.setPanel({ tab: rest[0].id as PanelTab });
  }
  function showTab(id: Tab) {
    layout.showTab(id);
    tab.setPanel({ tab: id as PanelTab });
  }
  const tabsDefault = $derived(JSON.stringify(layout.state.panelTabs) === JSON.stringify(PANEL_TABS) && !layout.state.panelHidden.length);
  const addMenu = $derived<MenuEntry[]>([
    ...(hiddenTabs.length ? [{ kind: "label" as const, label: "Hidden tabs" }, ...hiddenTabs.map((t) => ({ label: `Show ${t.label}`, icon: Eye, testid: `tab-show-${t.id}`, onSelect: () => showTab(t.id) }))] : [{ kind: "label" as const, label: "Every tab is showing" }]),
    { kind: "separator" },
    { label: `Hide ${current.label}`, icon: EyeOff, disabled: TABS.length <= 1, testid: "tab-hide-current", onSelect: () => hideTab(current.id) },
    { label: "Reset tabs", icon: RotateCcw, disabled: tabsDefault, testid: "tab-reset", onSelect: () => { layout.restore({ ...layout.state, panelTabs: [...PANEL_TABS], panelHidden: [] }); } },
  ]);

  // Lazy: xterm and CodeMirror load only when their tab is first shown.
  const loaders = import.meta.glob("../*/{ChangesPane,PreviewPane,TerminalPane,FilesPane,TeamPane,JobPanel}.svelte") as Record<string, () => Promise<{ default: Component<any> }>>;
  function loaderFor(file: string) {
    const key = Object.keys(loaders).find((k) => k.endsWith(`/${file}.svelte`));
    return key ? loaders[key] : null;
  }
  const loaded = $state<Record<string, Component<any> | "missing" | "loading">>({});
  function ensure(file: string) {
    if (loaded[file]) return;
    const l = loaderFor(file);
    if (!l) {
      loaded[file] = "missing";
      return;
    }
    loaded[file] = "loading";
    l().then((m) => (loaded[file] = m.default), () => (loaded[file] = "missing"));
  }

  /** Tabs mounted so far; they stay mounted (hidden) so a terminal keeps its session. */
  let mounted = $state<Tab[]>([]);
  $effect(() => {
    const id = current.id;
    ensure(current.file);
    if (!mounted.includes(id)) mounted = [...mounted, id];
  });

  const items = $derived(tab.state.items);
  const files = $derived(changedFiles(items, tab.cwd));
  const commands = $derived(agentCommands(items));
  const url = $derived(tab.devServer ? devServerUrl(tab.devServer) : undefined);
  const scope = $derived(tab.sessionId ?? tab.key);
  const team = $derived.by(() => {
    const out: ChatSubagent[] = [];
    for (const it of items) {
      if (it.kind !== "assistant") continue;
      for (const p of it.parts) {
        if (p.kind === "tool" && (p.tool.name === "Task" || p.tool.name === "Agent")) {
          const s = summarizeTool(p.tool, tab.cwd);
          out.push({ name: s.detail || "Subagent", doing: s.target, running: p.tool.endedAt === null, result: p.tool.isError ? null : p.tool.result, at: p.tool.startedAt, endedAt: p.tool.endedAt });
        }
      }
    }
    return out;
  });

  let resizing = $state(false);
  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const startX = e.clientX;
    const start = tab.panel.width;
    resizing = true;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const max = Math.max(360, Math.round(window.innerWidth * 0.6));
    const move = (m: PointerEvent) => tab.setPanel({ width: Math.round(Math.min(max, Math.max(320, start - (m.clientX - startX)))) });
    const up = () => {
      resizing = false;
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  }
  function key(e: KeyboardEvent) {
    const d = e.key === "ArrowLeft" ? 24 : e.key === "ArrowRight" ? -24 : 0;
    if (!d) return;
    e.preventDefault();
    tab.setPanel({ width: Math.min(Math.round(window.innerWidth * 0.6), Math.max(320, tab.panel.width + d)) });
  }

  function placeholderText(id: Tab): string {
    return {
      changes: "Files this chat changes show here with their diff.",
      preview: "When the agent starts a dev server, its page shows here.",
      terminal: "Terminals for this chat's folder open here.",
      files: "Browse and edit the project's files here.",
      team: "Subagents this chat starts show here.",
      job: "This chat's long-horizon job shows here.",
    }[id];
  }
</script>

<aside class="panel" class:resizing style:width="{tab.panel.width}px" aria-label="Work surfaces" data-testid="right-panel">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div class="grip" role="separator" aria-orientation="vertical" aria-label="Resize the panel" aria-valuenow={tab.panel.width} tabindex="0"
    onpointerdown={down} onkeydown={key} ondblclick={() => tab.setPanel({ width: 420 })}></div>
  <header>
    <div class="tabs" role="tablist" aria-label="Panel" use:sortable={{ axis: "x", onmove: (id, to, shown) => layout.moveTab(shown, id, to), label: (id) => ALL.find((t) => t.id === id)?.label ?? id }}>
      {#each TABS as t (t.id)}
        <button type="button" role="tab" aria-selected={t.id === current.id} class:on={t.id === current.id} data-dnd-id={t.id}
          aria-keyshortcuts="Alt+ArrowLeft Alt+ArrowRight Delete" title="{t.label}. Drag to move, Delete to hide."
          data-testid={t.id === "job" ? "job-tab" : `panel-tab-${t.id}`} onclick={() => tab.setPanel({ tab: t.id as PanelTab })}
          onkeydown={(e) => { if (e.key === "Delete" && !e.altKey && !e.ctrlKey) { e.preventDefault(); hideTab(t.id); } }}>
          {#if t.id === "files"}<span data-testid="explorer-tab">{t.label}</span>{:else}{t.label}{/if}
          {#if t.id === "job" && job?.needsYou}<span class="n need" aria-label={`${job.needsYou} need you`}>{job.needsYou}</span>{/if}
          {#if t.id === "changes" && files.length}<span class="n">{files.length}</span>{/if}
          {#if t.id === "team" && team.some((m) => m.running)}<span class="dot" aria-label="working"></span>{/if}
          {#if TABS.length > 1}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <span class="hide" data-testid="tab-hide" data-dnd-ignore aria-hidden="true" title="Hide {t.label} (bring it back from +)"
              onpointerdown={(e) => e.stopPropagation()} onclick={(e) => { e.stopPropagation(); hideTab(t.id); }}><X size={10} /></span>
          {/if}
        </button>
      {/each}
    </div>
    <Menu items={addMenu} align="end">
      {#snippet trigger(props)}
        <button {...props} type="button" class="close add" aria-label="Show or hide panel tabs" title="Show or hide tabs" data-testid="tab-add">
          <Plus size={14} />{#if hiddenTabs.length}<span class="hn" aria-hidden="true">{hiddenTabs.length}</span>{/if}
        </button>
      {/snippet}
    </Menu>
    <button type="button" class="close" aria-label="Close the panel" title="Close (Ctrl+Alt+B)" onclick={() => tab.togglePanel()}><X size={14} /></button>
  </header>
  <div class="body">
    {#each ALL as t (t.id)}
      {#if mounted.includes(t.id)}
        {@const C = loaded[t.file]}
        <div class="pane" hidden={t.id !== current.id} role="tabpanel" aria-label={t.label}>
          {#if C === "loading" || C === undefined}
            <div class="ph"><Spinner size={16} /></div>
          {:else if C === "missing"}
            <div class="ph"><p>{placeholderText(t.id)}</p></div>
          {:else if t.id === "changes"}
            <C {files} chatId={tab.key} root={tab.cwd} />
          {:else if t.id === "preview"}
            <C placement="panel" chatId={tab.key} initialUrl={url} visible={t.id === current.id && app.activeView === "chat"} />
          {:else if t.id === "terminal"}
            <C placement="panel" chatId={tab.key} cwd={tab.cwd} agentCommands={commands} visible={t.id === current.id && app.activeView === "chat"} />
          {:else if t.id === "files"}
            <C placement="panel" />
          {:else if t.id === "job"}
            {#if job}<C runId={job.run} {chatKey} {focusTask} active={t.id === current.id && app.activeView === "chat"} />{/if}
          {:else if job}
            <!-- A job chat: the team is the job's agents; a message goes to the job as a course correction. -->
            <C scope={job.run} compact />
          {:else}
            <C scope={scope} team={team.length ? teamFromChat(team) : undefined} compact chat={tab} onsay={(text: string) => tab.submit(text, [])} />
          {/if}
        </div>
      {/if}
    {/each}
  </div>
</aside>

<style>
  .panel {
    position: relative; flex: none; display: flex; flex-direction: column; min-width: 320px; max-width: 60vw; min-height: 0;
    border-left: 1px solid var(--border-subtle); background: var(--bg-1);
    animation: slide var(--dur-base) var(--ease-out);
  }
  @keyframes slide { from { opacity: 0; transform: translateX(12px); } to { opacity: 1; transform: none; } }
  .grip { position: absolute; left: -4px; top: 0; bottom: 0; width: 8px; cursor: col-resize; z-index: 4; }
  .grip:hover, .resizing .grip, .grip:focus-visible { background: linear-gradient(to right, transparent 3px, var(--accent) 3px, var(--accent) 4px, transparent 4px); outline: 0; }
  header { display: flex; align-items: center; height: var(--tabstrip-height); border-bottom: 1px solid var(--border-subtle); padding: 0 var(--s-1) 0 var(--s-2); flex: none; }
  .tabs { display: flex; gap: 2px; flex: 1; min-width: 0; overflow: hidden; }
  .tabs button {
    display: inline-flex; align-items: center; gap: var(--s-1); height: 26px; padding: 0 var(--s-3); border: 0; border-radius: var(--radius-sm);
    background: none; color: var(--text-3); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap;
  }
  .tabs button:hover { color: var(--text-1); background: var(--bg-3); }
  .tabs button.on { color: var(--text-1); background: var(--bg-3); }
  .n { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .n.need { min-width: 16px; height: 16px; padding: 0 4px; border-radius: 8px; background: var(--bg-4); color: var(--text-1); display: inline-grid; place-items: center; }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }
  .close { display: inline-grid; place-items: center; width: 26px; height: 26px; border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-3); cursor: pointer; }
  .close:hover { color: var(--text-1); background: var(--bg-3); }
  .tabs button:focus-visible, .close:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  /* A small x to hide a tab, on hover or on the open tab; the + menu brings hidden tabs back. */
  .tabs button { position: relative; }
  .hide {
    display: inline-grid; place-items: center; width: 14px; height: 14px; margin-right: -6px; border-radius: var(--radius-xs);
    color: var(--text-3); opacity: 0; transition: opacity var(--dur-instant);
  }
  .tabs button:hover .hide, .tabs button:focus-visible .hide { opacity: 1; }
  .tabs button.on .hide { opacity: 0.6; }
  .hide:hover { background: var(--bg-4); color: var(--text-1); }
  .add { position: relative; margin-right: 2px; }
  .hn { position: absolute; top: 2px; right: 1px; min-width: 12px; height: 12px; padding: 0 2px; border-radius: 6px; background: var(--bg-4); color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-11); line-height: 12px; transform: scale(0.85); }
  .body { position: relative; flex: 1; min-height: 0; }
  .pane { position: absolute; inset: 0; display: flex; flex-direction: column; min-height: 0; overflow: auto; }
  .pane[hidden] { display: none; }
  .ph { flex: 1; display: grid; place-items: center; padding: var(--s-6); text-align: center; color: var(--text-3); font-size: var(--fs-12); }
  .ph p { margin: 0; max-width: 240px; line-height: var(--lh-prose); }
</style>
