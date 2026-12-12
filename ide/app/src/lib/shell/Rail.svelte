<!-- 44 px column of destinations (registry RAIL), with tooltips (name and shortcut) and badges. The active one
     uses a fill only, no stripe. Settings and Home sit at the bottom. -->
<script lang="ts">
  import { keysFor } from "./keyboard";
  import { RAIL, type RailEntry } from "./registry";
  import { viewState } from "./viewState.svelte";
  import { app } from "../state/app.svelte";
  import { layout } from "../state/layout.svelte";
  import { Badge, Icon, Tooltip } from "../ui";
  import { memory } from "../../views/memory/store.svelte";

  // The rail paints from the static list (every icon on the first frame); a view whose chunk failed or is
  // not in this build is left out once the registry has loaded.
  // Memory shows only when it has something in it (a fact, or something waiting for your OK) or while it is open;
  // otherwise it stays reachable from the command palette and /memory (memory.logic memoryUseful).
  const shown = $derived(RAIL.filter((r) => (r.id !== "memory" || memory.useful || app.activeView === "memory") && (!viewState.loaded || viewState.list.some((v) => v.id === r.id) || viewState.failed.some((f) => f.id === r.id))));
  // The person's order, without the items they hid (Settings, General, Layout).
  const top = $derived(layout.railInOrder(shown.filter((r) => !r.bottom)));
  const bottom = $derived(shown.filter((r) => r.bottom));

  const isActive = (r: RailEntry) => app.activeView === r.id;
  const shortcut = (r: RailEntry) => keysFor(`view.${r.id}`, viewState.list.find((v) => v.id === r.id)?.shortcut ?? r.shortcut ?? "") || undefined;
  function go(r: RailEntry) {
    app.open(r.id);
  }
</script>

{#snippet item(v: RailEntry)}
  <li>
    <Tooltip text={v.title} keys={shortcut(v)} side="right">
      {#snippet trigger(props)}
        <button
          {...props}
          type="button"
          class="item"
          class:active={isActive(v)}
          aria-label={v.title}
          aria-current={isActive(v) ? "page" : undefined}
          data-testid="rail-{v.id}"
          onclick={() => go(v)}
        >
          <Icon name={v.icon} size={18} />
        </button>
      {/snippet}
    </Tooltip>
    {#if app.badges[v.id]}<span class="badge" data-testid="rail-badge-{v.id === "review" ? "inbox" : v.id}"><Badge count={app.badges[v.id]} label={v.id === "review" ? `${app.badges[v.id]} ${app.badges[v.id] === 1 ? "needs" : "need"} you` : `${app.badges[v.id]} waiting in ${v.title}`} /></span>{/if}
  </li>
{/snippet}

<nav class="rail" aria-label="Views" data-testid="rail">
  <ul>
    {#each top as v (v.id)}{@render item(v)}{/each}
  </ul>
  <ul>
    {#each bottom as v (v.id)}{@render item(v)}{/each}
  </ul>
</nav>

<style>
  .rail {
    grid-area: rail;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    width: var(--rail-width);
    padding: var(--s-2) 0;
    background: var(--bg-0);
    border-right: 1px solid var(--border-subtle);
  }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; align-items: center; gap: var(--s-1); }
  .item {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    width: calc(var(--rail-width) - 12px);
    height: calc(var(--rail-width) - 12px);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out);
  }
  .item:hover { background: var(--bg-3); color: var(--text-1); }
  .item.active { background: var(--bg-3); color: var(--text-1); }
  li { position: relative; }
  .badge { position: absolute; top: 1px; right: 0; pointer-events: none; }
</style>
