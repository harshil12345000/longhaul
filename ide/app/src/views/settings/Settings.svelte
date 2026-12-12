<!-- Settings: a list of groups (in the sidebar) and one scrolling form with sticky group headers. Everything saves
     the moment it changes, with a "Saved" note and an Undo toast. Search filters the rows in place. -->
<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import SearchIcon from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import { app } from "../../lib/state/app.svelte";
  import SidebarSlot from "../../lib/shell/SidebarSlot.svelte";
  import { Button, EmptyState, IconButton, Input, Skeleton, WheelMark } from "../../lib/ui";
  import { GROUPS } from "./catalog";
  import type { GroupId } from "./catalog";
  import { messageOf, sv } from "./screen.svelte";
  import { noneReady } from "./settings.logic";
  import SettingsNav from "./SettingsNav.svelte";
  import GeneralPanel from "./GeneralPanel.svelte";
  import AppearancePanel from "./AppearancePanel.svelte";
  import ProvidersPanel from "./ProvidersPanel.svelte";
  import RunsPanel from "./RunsPanel.svelte";
  import TerminalPanel from "./TerminalPanel.svelte";
  import BrowserPanel from "./BrowserPanel.svelte";
  import EditorPanel from "./EditorPanel.svelte";
  import NotificationsPanel from "./NotificationsPanel.svelte";
  import VoicePanel from "./VoicePanel.svelte";
  import KeybindingsPanel from "./KeybindingsPanel.svelte";
  import StoragePanel from "./StoragePanel.svelte";
  import AboutPanel from "./AboutPanel.svelte";

  let scroller: HTMLDivElement | undefined = $state();
  let searchEl: HTMLInputElement | null = $state(null);
  let retrying = $state(false);
  let retryError = $state<string | null>(null);
  let lock = false;
  let frame = 0;

  const loaded = $derived(app.settings !== null);
  const nothingReady = $derived(noneReady(sv.providers));
  const reduceMotion = () => Boolean(app.settings?.appearance.reduce_motion) || matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Look for the agents once, when the settings are there.
  let looked = false;
  $effect(() => {
    if (app.settings && !looked) {
      looked = true;
      void sv.recheck();
    }
  });

  // A new search starts at the top, with the first matching group current.
  $effect(() => {
    void sv.query;
    if (scroller) scroller.scrollTop = 0;
    const first = GROUPS.find((g) => sv.result.perGroup[g.id] > 0);
    if (first) sv.active = first.id;
  });

  function goto(id: GroupId) {
    sv.active = id;
    const sc = scroller;
    const el = sc?.querySelector<HTMLElement>(`[data-section="${id}"]`);
    if (!sc || !el) return;
    if (reduceMotion()) {
      el.scrollIntoView({ block: "start", behavior: "auto" });
      return;
    }
    lock = true;
    sc.addEventListener("scrollend", () => (lock = false), { once: true });
    setTimeout(() => (lock = false), 900);
    el.scrollIntoView({ block: "start", behavior: "smooth" });
  }

  function spy() {
    const sc = scroller;
    if (!sc) return;
    const top = sc.getBoundingClientRect().top;
    const els = Array.from(sc.querySelectorAll<HTMLElement>("[data-section]"));
    if (els.length === 0) return;
    let cur = els[0].dataset.section as GroupId;
    for (const el of els) if (el.getBoundingClientRect().top - top <= 80) cur = el.dataset.section as GroupId;
    sv.active = cur;
  }
  function onScroll() {
    if (lock || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      spy();
    });
  }

  async function retry() {
    retrying = true;
    retryError = null;
    try {
      await sv.reload();
    } catch (e) {
      retryError = messageOf(e);
    } finally {
      retrying = false;
    }
  }

  function searchKey(e: KeyboardEvent) {
    if (e.key === "Escape" && sv.query) {
      e.preventDefault();
      e.stopPropagation();
      sv.query = "";
    }
  }

  // A person taking over the scroll ends a smooth jump started from the list.
  $effect(() => {
    const sc = scroller;
    if (!sc) return;
    const release = () => (lock = false);
    sc.addEventListener("wheel", release, { passive: true });
    sc.addEventListener("pointerdown", release, { passive: true });
    return () => {
      sc.removeEventListener("wheel", release);
      sc.removeEventListener("pointerdown", release);
      if (frame) cancelAnimationFrame(frame);
    };
  });
</script>

<div class="settings" data-testid="settings">
  {#if loaded}
    {#if app.sidebarOpen}
      <SidebarSlot view="settings" title="Settings"><SettingsNav onpick={goto} /></SidebarSlot>
    {/if}
    <div class="frame">
      {#if !app.sidebarOpen}
        <aside class="inline-nav" aria-label="Settings"><SettingsNav onpick={goto} /></aside>
      {/if}
      <div class="pane">
        <header class="toolbar">
         <div class="bar">
          <div class="search">
            <Input
              bind:value={sv.query}
              bind:ref={searchEl}
              aria-label="Search settings"
              placeholder="Search settings"
              autocomplete="off"
              spellcheck={false}
              data-testid="settings-search"
              onkeydown={searchKey}
            >
              {#snippet icon()}<SearchIcon size={14} aria-hidden="true" />{/snippet}
              {#snippet trailing()}
                {#if sv.query}<IconButton label="Clear search" size="sm" onclick={() => { sv.query = ""; searchEl?.focus(); }}><X size={13} /></IconButton>{/if}
              {/snippet}
            </Input>
          </div>
          <div class="status" role="status" aria-live="polite">
            {#if sv.savedVisible}<span class="saved" data-testid="settings-saved"><Check size={14} strokeWidth={2.25} aria-hidden="true" />{sv.savedLabel}</span>{/if}
          </div>
         </div>
        </header>
        <div class="scroll" bind:this={scroller} onscroll={onScroll} tabindex="-1">
          <div class="col">
            {#if nothingReady && !sv.searching}
              <section class="banner" data-testid="settings-empty" aria-labelledby="empty-title">
                <WheelMark size={28} />
                <div class="words">
                  <h2 id="empty-title">No agent is ready yet</h2>
                  <p>Longhaul needs Claude Code or Codex to do any work. Set one up under Providers, then press Recheck.</p>
                </div>
                <div class="acts">
                  <Button variant="primary" size="sm" onclick={() => goto("providers")}>Set up an agent</Button>
                  <Button size="sm" loading={sv.checking} onclick={() => sv.recheck()}>Recheck</Button>
                </div>
              </section>
            {/if}
            {#if sv.searching && sv.result.total === 0}
              <EmptyState compact title="Nothing matches that" body="Try one short word, like theme, font, shell or quota." data-testid="settings-no-results">
                {#snippet actions()}<Button size="sm" onclick={() => (sv.query = "")}>Clear the search</Button>{/snippet}
              </EmptyState>
            {/if}
            <GeneralPanel />
            <AppearancePanel />
            <ProvidersPanel />
            <RunsPanel />
            <TerminalPanel />
            <BrowserPanel />
            <EditorPanel />
            <NotificationsPanel />
            <VoicePanel />
            <KeybindingsPanel />
            <StoragePanel />
            <AboutPanel />
            <div class="tail" aria-hidden="true"></div>
          </div>
        </div>
      </div>
    </div>
  {:else if !app.ready}
    <div class="loading"><Skeleton lines={5} /></div>
  {:else}
    <EmptyState
      tone="error"
      title="Settings did not load"
      body={`Longhaul could not read your settings, so nothing here can be changed. Nothing was lost.${retryError ?? app.bootError ? ` ${retryError ?? app.bootError}` : ""}`}
      data-testid="settings-error"
    >
      {#snippet actions()}<Button variant="primary" loading={retrying} onclick={retry}>Try again</Button>{/snippet}
    </EmptyState>
  {/if}
</div>

<style>
  .settings { flex: 1; min-height: 0; min-width: 0; display: flex; flex-direction: column; }
  .frame { flex: 1; min-height: 0; display: flex; }
  .inline-nav { flex: none; width: 200px; overflow: auto; border-right: 1px solid var(--border-subtle); background: var(--bg-1); padding-top: var(--s-2); }
  .pane { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .toolbar { flex: none; height: 48px; background: var(--bg-1); border-bottom: 1px solid var(--border-subtle); }
  .bar { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); max-width: 700px; height: 100%; margin: 0 auto; padding: 0 var(--s-6); }
  .search { width: min(100%, 340px); }
  .status { min-width: 72px; display: flex; justify-content: flex-end; }
  .saved { display: inline-flex; align-items: center; gap: var(--s-2); color: var(--success); font-size: var(--fs-12); font-weight: var(--w-medium); animation: in var(--dur-base) var(--ease-out); }
  @keyframes in { from { opacity: 0; transform: translateY(2px); } }
  .scroll { flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; user-select: text; }
  .scroll:focus-visible { box-shadow: none; }
  .col { max-width: 700px; margin: 0 auto; padding: var(--s-5) var(--s-6) 0; }
  .tail { height: max(0px, calc(100vh - 460px)); }
  .banner { display: flex; align-items: center; flex-wrap: wrap; gap: var(--s-4) var(--s-5); margin-bottom: var(--s-7); padding: var(--s-5); background: var(--bg-2); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); box-shadow: var(--highlight-top); color: var(--text-3); }
  .words { flex: 1 1 240px; min-width: 0; }
  .words h2 { margin: 0; font-size: var(--fs-14); font-weight: var(--w-strong); color: var(--text-1); letter-spacing: var(--tracking-display); }
  .words p { margin: var(--s-1) 0 0; color: var(--text-2); line-height: var(--lh-prose); text-wrap: pretty; }
  .acts { display: flex; gap: var(--s-2); }
  .loading { padding: var(--s-8); max-width: 560px; }
</style>
