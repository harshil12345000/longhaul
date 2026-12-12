<!-- Bottom dock: views with placement "dock" (the terminal) plus the live log. Resizable, Ctrl+Backtick toggles. -->
<script lang="ts">
  import { app } from "../state/app.svelte";
  import { viewState } from "./viewState.svelte";
  import { IconButton, Tabs } from "../ui";
  import type { TabItem } from "../ui";
  import Resizer from "./Resizer.svelte";
  import LiveLog from "./LiveLog.svelte";
  import { keysFor } from "./keyboard";
  import X from "@lucide/svelte/icons/x";

  const dockViews = $derived(viewState.list.filter((v) => v.placement === "dock"));
  const items: TabItem[] = $derived([...dockViews.map((v) => ({ id: v.id, label: v.title, testid: `dock-tab-${v.id}` })), { id: "log", label: "Activity", testid: "dock-tab-log" }]);
  let maxH = $state(600);
  $effect(() => {
    const update = () => (maxH = Math.round(window.innerHeight * 0.6));
    update();
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  });
  const height = $derived(Math.min(app.dockHeight, maxH));
</script>

<section class="dock" data-testid="dock" style:height="{height}px" aria-label="Dock">
  <Resizer axis="y" value={height} min={120} max={maxH} reset={240} label="Resize dock" onchange={(v) => (app.dockHeight = v)} ondone={() => app.saveLayout()} />
  <header>
    <Tabs {items} value={app.dockView} label="Dock" variant="pills" onchange={(id) => app.openDock(id)} />
    <IconButton label="Hide dock" keys={keysFor("terminal.toggle", "Ctrl+Backtick") || undefined} size="sm" onclick={() => (app.dockView = "")}><X size={14} /></IconButton>
  </header>
  <div class="body">
    {#each dockViews as v (v.id)}
      <div class="pane" hidden={app.dockView !== v.id}><v.component /></div>
    {/each}
    {#if app.dockView === "log"}<div class="pane"><LiveLog /></div>{/if}
  </div>
</section>

<style>
  .dock { position: relative; flex: none; display: flex; flex-direction: column; min-height: 0; background: var(--bg-1); border-top: 1px solid var(--border-subtle); }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); height: var(--dock-header-height); padding: 0 var(--s-2); flex: none; }
  header :global(.pills) { background: transparent; padding: 0; }
  .body { flex: 1; min-height: 0; position: relative; }
  .pane { position: absolute; inset: 0; overflow: hidden; display: flex; flex-direction: column; }
  .pane[hidden] { display: none; }
</style>
