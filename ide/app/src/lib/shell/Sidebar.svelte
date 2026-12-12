<!-- The sidebar: the active view's slot, or the project overview when it has none. Jobs and changed files show
     only beside a job (the #runs deep link); Home, Memory, Library and Style get the project alone.
     Its own top edge holds the hide button (next to the sidebar, not at the right of the window), and
     its foot holds "Take the tour". -->
<script lang="ts">
  import { app } from "../state/app.svelte";
  import { sidebar } from "./slots.svelte";
  import Resizer from "./Resizer.svelte";
  import ProjectOverview from "./ProjectOverview.svelte";
  import SidebarToggle from "./SidebarToggle.svelte";
  import { tour } from "../tour/tourState.svelte";
  import CircleHelp from "@lucide/svelte/icons/circle-help";

  const slot = $derived(sidebar.slots[app.activeView]);
</script>

<aside class="sidebar" data-testid="sidebar" style:width="{app.sidebarWidth}px" aria-label={slot?.title ?? "Project"}>
  <header>
    <div class="lead">
      <SidebarToggle />
      <h2>{slot?.title ?? "Project"}</h2>
    </div>
    {#if slot?.actions}<div class="actions">{@render slot.actions()}</div>{/if}
  </header>
  <div class="content">
    {#if slot}
      {@render slot.content()}
    {:else}
      <ProjectOverview full={app.activeView === "runs"} />
    {/if}
  </div>
  <footer>
    <button type="button" class="tourbtn" data-testid="tour-restart" onclick={() => tour.start(0)}>
      <CircleHelp size={14} aria-hidden="true" />
      Take the tour
    </button>
  </footer>
  <Resizer axis="x" value={app.sidebarWidth} min={200} max={360} reset={248} label="Resize sidebar"
    onchange={(v) => (app.sidebarWidth = v)} ondone={() => app.saveLayout()} />
</aside>

<style>
  .sidebar {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: none;
    height: 100%;
    min-height: 0;
    background: var(--bg-1);
    border-right: 1px solid var(--border-subtle);
  }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); height: var(--tabstrip-height); padding: 0 var(--s-3) 0 var(--s-2); flex: none; }
  .lead { display: flex; align-items: center; gap: var(--s-1); min-width: 0; }
  h2 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .actions { display: flex; gap: var(--s-1); }
  .content { flex: 1; min-height: 0; overflow: auto; }
  footer { flex: none; padding: var(--s-1) var(--s-2) var(--s-2); }
  .tourbtn {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    height: 24px;
    padding: 0 var(--s-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-3);
    font-size: var(--fs-12);
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out);
  }
  .tourbtn:hover { background: var(--bg-3); color: var(--text-1); }
  .tourbtn:focus-visible { outline: none; box-shadow: var(--focus-ring); }
</style>
