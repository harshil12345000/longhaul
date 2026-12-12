<!-- Style: how this project should look and sound. Scoped (this project by default, your
     personal defaults only as an opt-in starting point, or one component or page). The Brief tab asks smart
     questions with real directions and holds the vibe, references and principles; Wording picks copy; Fine tune
     (Advanced) keeps the numeric knob line search for this project. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { Button, EmptyState, Select, Skeleton, Switch, Tabs, overlay } from "../../lib/ui";
  import CornerDownRight from "@lucide/svelte/icons/corner-down-right";
  import SidebarSlot from "../../lib/shell/SidebarSlot.svelte";
  import { app } from "../../lib/state/app.svelte";
  import { lab } from "./lab.svelte";
  import { studio } from "./brief.svelte";
  import KnobList from "./KnobList.svelte";
  import LineSearch from "./LineSearch.svelte";
  import PreviewPane from "./PreviewPane.svelte";
  import Beliefs from "./Beliefs.svelte";
  import CopyTab from "./CopyTab.svelte";
  import Directions from "./Directions.svelte";
  import Vibe from "./Vibe.svelte";
  import References from "./References.svelte";
  import Principles from "./Principles.svelte";
  import Dimensions from "./Dimensions.svelte";
  import ClaudeReads from "./ClaudeReads.svelte";

  let copyTab: CopyTab | undefined = $state();

  onMount(() => {
    studio.load();
    lab.load();
    lab.loadCopy();
  });

  const tabs = $derived([
    { id: "brief", label: "Brief", testid: "tab-brief" },
    { id: "copy", label: "Wording", testid: "tab-copy", count: lab.copy?.questions.filter((q) => !q.picked).length || undefined },
    { id: "fine", label: "Fine tune", testid: "tab-fine" },
  ]);
  const scopeKind = $derived(studio.scope.kind);
  const partId = $derived(studio.scope.kind === "part" ? studio.scope.id : "");
  const parts = $derived(studio.state?.parts ?? []);

  function setTab(id: string) {
    studio.tab = id === "copy" ? "copy" : id === "fine" ? "fine" : "brief";
    lab.tab = studio.tab === "copy" ? "copy" : "knobs";
  }

  function editable(t: EventTarget | null): boolean {
    const el = t as HTMLElement | null;
    if (!el) return false;
    if (el.isContentEditable || el.tagName === "TEXTAREA" || el.tagName === "SELECT") return true;
    if (el.tagName === "INPUT") return (el as HTMLInputElement).type !== "range";
    return false;
  }

  function onKey(e: KeyboardEvent) {
    if (app.activeView !== "taste" || overlay.open || app.paletteOpen || app.shortcutsOpen) return;
    if (e.ctrlKey || e.altKey || e.metaKey || editable(e.target)) return;
    const target = e.target as HTMLElement | null;
    if (studio.tab === "brief") {
      const q = studio.question;
      if (!q) return;
      if (/^[1-9]$/.test(e.key) && Number(e.key) <= q.directions.length) {
        e.preventDefault();
        studio.choose(q.directions[Number(e.key) - 1].id);
      } else if (e.key === "Enter" && studio.pick) {
        if (target?.closest("button") && !target.closest('[data-testid="style-direction"], [role="tablist"]')) return;
        e.preventDefault();
        studio.confirm();
      }
    } else if (studio.tab === "fine") {
      if (lab.status !== "ready" || lab.knobs.length === 0) return;
      const onRange = target?.tagName === "INPUT";
      if (/^[1-9]$/.test(e.key) && Number(e.key) <= lab.line.pos.length) {
        e.preventDefault();
        lab.choose(Number(e.key) - 1);
      } else if (e.key === "0") {
        e.preventDefault();
        lab.none();
      } else if (e.key === "Enter" && lab.pick !== null) {
        if (target?.closest("button") && !target.closest('[data-testid="line-pos"], [role="tablist"]')) return;
        e.preventDefault();
        lab.confirm();
      } else if ((e.key === "ArrowRight" || e.key === "ArrowLeft") && !onRange && !target?.closest('[role="tablist"]')) {
        e.preventDefault();
        lab.step(e.key === "ArrowRight" ? 1 : -1);
      } else if (e.key.toLowerCase() === "s") {
        e.preventDefault();
        lab.skip();
      }
    } else if (copyTab) {
      if (/^[1-9]$/.test(e.key)) {
        e.preventDefault();
        copyTab.choose(Number(e.key) - 1);
      } else if (e.key.toLowerCase() === "j") copyTab.go(1);
      else if (e.key.toLowerCase() === "k") copyTab.go(-1);
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<SidebarSlot view="taste" title="Style">
  {#if studio.tab === "fine"}
    {#if lab.status === "ready" && lab.knobs.length}<KnobList />
    {:else if lab.status === "loading"}<div class="side-pad"><Skeleton lines={8} /></div>
    {:else}<p class="side-note">{lab.status === "error" ? "Design tokens did not load." : "No design tokens yet."}</p>{/if}
  {:else if studio.status === "ready" && studio.state}
    <Dimensions />
  {:else if studio.status === "loading"}
    <div class="side-pad"><Skeleton lines={8} /></div>
  {:else}
    <p class="side-note">{studio.status === "error" ? "Style did not load." : "No style yet."}</p>
  {/if}
</SidebarSlot>

<div class="style">
  {#if studio.status === "error"}
    <EmptyState tone="error" title="Could not load your style" body="{studio.error || 'The backend did not answer.'} Nothing was changed." data-testid="taste-error">
      {#snippet actions()}<Button variant="primary" onclick={() => { studio.load(); lab.load(); lab.loadCopy(); }}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if studio.status === "loading"}
    <div class="pad"><Skeleton lines={8} /></div>
  {:else if !studio.state}
    <EmptyState title="Open a project to give it a style" body="Style is kept per project: a vibe in your words, references you like and dislike, and principles the agents follow. Nothing carries over between projects unless you choose." data-testid="taste-empty">
      {#snippet actions()}<Button variant="primary" onclick={() => app.chooseProject()}>Open a project</Button>{/snippet}
    </EmptyState>
  {:else}
    <header class="top">
      <div class="title">
        <h1>Style</h1>
        <p>How {app.projectName || "this project"} should look and sound. The agents follow it; you teach it by picking and by saying why.</p>
      </div>
      <div class="scope" data-testid="style-scope">
        <div class="seg" role="radiogroup" aria-label="Scope">
          <button type="button" role="radio" aria-checked={scopeKind === "project"} class:on={scopeKind === "project"} onclick={() => studio.setScope({ kind: "project" })}>This project</button>
          <button type="button" role="radio" aria-checked={scopeKind === "personal"} class:on={scopeKind === "personal"} onclick={() => studio.setScope({ kind: "personal" })}>My personal defaults</button>
          <button type="button" role="radio" aria-checked={scopeKind === "part"} class:on={scopeKind === "part"} onclick={() => studio.setScope({ kind: "part", id: parts[0]?.id ?? "" })} disabled={!parts.length}>One component or page</button>
        </div>
        {#if scopeKind === "part"}
          <div class="part"><Select size="sm" label="Component or page" value={partId} items={parts.map((p) => ({ value: p.id, label: p.label }))} onValueChange={(v) => studio.setScope({ kind: "part", id: v })} /></div>
        {/if}
      </div>
    </header>

    {#if scopeKind === "personal"}
      <p class="note" data-testid="style-scope-note">Your personal defaults are a starting point for new projects. They are never applied silently: a project uses them only after you turn that on there, and shows them as inherited.</p>
    {:else if scopeKind === "project"}
      <div class="note row">
        <CornerDownRight size={14} aria-hidden="true" />
        <span>{studio.state.inheritPersonal ? "This project starts from your personal defaults. Inherited items are marked, and you can override any of them." : "This project does not use your personal defaults."}</span>
        <Switch label="Start from my personal defaults" hideLabel checked={studio.state.inheritPersonal} onchange={(v) => studio.setInherit(v)} />
      </div>
    {:else}
      <p class="note">{studio.scopeLabel} follows the project's principles, marked as inherited, plus its own below.</p>
    {/if}

    <div class="bar"><Tabs items={tabs} value={studio.tab} onchange={setTab} label="Style sections" variant="pills" /></div>

    {#if studio.tab === "brief"}
      <div class="brief">
        {#if scopeKind !== "personal"}<ClaudeReads />{/if}
        <Directions />
        <div class="cols">
          <div class="col main"><Vibe /><Principles /></div>
          <div class="col side"><References /></div>
        </div>
      </div>
    {:else if studio.tab === "copy"}
      <div class="copy-wrap"><CopyTab bind:this={copyTab} /></div>
    {:else}
      <div class="fine">
        <p class="note">Fine tune moves one design token at a time (corner radius, spacing, type scale, motion) for this project only. Most of the time the Brief is the better place.</p>
        {#if lab.status === "error"}
          <EmptyState tone="error" compact title="Design tokens did not load" body={lab.error}>
            {#snippet actions()}<Button onclick={() => lab.load()}>Try again</Button>{/snippet}
          </EmptyState>
        {:else if lab.status === "loading"}
          <Skeleton lines={5} />
        {:else}
          <LineSearch />
          <div class="lower"><PreviewPane /><Beliefs /></div>
        {/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  .style {
    container: style / inline-size;
    display: flex; flex-direction: column; gap: var(--s-4);
    padding: var(--s-5) var(--s-6) var(--s-7); min-width: 0; min-height: 100%;
  }
  .style > :global(.empty) { margin: auto; }
  .top { display: flex; align-items: flex-end; justify-content: space-between; gap: var(--s-4); flex-wrap: wrap; }
  .title { min-width: 0; flex: 1 1 320px; }
  h1 { margin: 0; font-size: var(--fs-24); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); line-height: var(--lh-tight); }
  .title p { margin: var(--s-1) 0 0; color: var(--text-2); max-width: 70ch; }
  .scope { display: flex; align-items: center; gap: var(--s-2); flex-wrap: wrap; }
  .seg { display: inline-flex; padding: 2px; gap: 2px; border-radius: var(--radius-sm); background: var(--bg-0); border: 1px solid var(--border-subtle); }
  .seg button { height: 26px; padding: 0 var(--s-3); border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap; }
  .seg button:hover:not(:disabled) { color: var(--text-1); background: var(--bg-3); }
  .seg button.on { background: var(--bg-4); color: var(--text-1); font-weight: var(--w-medium); }
  .seg button:disabled { opacity: 0.5; cursor: default; }
  .seg button:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .part { width: 180px; }
  .note { margin: 0; font-size: var(--fs-12); color: var(--text-2); }
  .note.row { display: flex; align-items: center; gap: var(--s-2); }
  .note.row span { flex: 1; min-width: 0; }
  .note.row :global(svg) { color: var(--text-3); flex: none; }
  .bar { display: flex; }
  .brief, .fine { display: flex; flex-direction: column; gap: var(--s-5); min-width: 0; }
  .fine { gap: var(--s-4); }
  .cols { display: grid; grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr); gap: var(--s-6); align-items: start; }
  .col { display: flex; flex-direction: column; gap: var(--s-6); min-width: 0; }
  .lower { display: grid; grid-template-columns: minmax(0, 1fr) 248px; gap: var(--s-5); align-items: start; min-width: 0; }
  .lower > :global(.pane) { height: clamp(320px, 52vh, 560px); }
  .copy-wrap { min-width: 0; }
  .pad, .side-pad { padding: var(--s-4); }
  .side-note { margin: 0; padding: var(--s-3) var(--s-4); font-size: var(--fs-12); color: var(--text-3); }
  @container style (max-width: 860px) {
    .cols, .lower { grid-template-columns: minmax(0, 1fr); }
    .copy-wrap :global(.copy) { grid-template-columns: minmax(0, 1fr); }
  }
</style>
