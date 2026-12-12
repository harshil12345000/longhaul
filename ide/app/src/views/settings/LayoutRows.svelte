<!-- Settings, General, Layout: the rail in the person's order with a show switch per item (Chats and
     Settings always stay), and Reset layout for every order and hidden tab at once (with undo). -->
<script lang="ts">
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import { layout } from "../../lib/state/layout.svelte";
  import { RAIL } from "../../lib/shell/registry";
  import { sortable } from "../../lib/shell/sortable";
  import { Button, Icon, Switch } from "../../lib/ui";
  import Row from "./Row.svelte";
  import { sv } from "./screen.svelte";

  const top = RAIL.filter((r) => !r.bottom);
  const items = $derived(layout.railAll(top));
  const allIds = top.map((r) => r.id);

  function setShown(id: string, title: string, on: boolean) {
    layout.setRailHidden(id, !on, allIds);
    sv.saved(`${title} ${on ? "is back on" : "is off"} the rail`, () => layout.setRailHidden(id, on, allIds));
  }
  function reset() {
    const old = layout.reset();
    sv.saved("Layout is back to the default", () => layout.restore(old));
  }
</script>

<Row id="general.layout" data-testid="settings-layout">
  <Button variant="secondary" size="sm" data-testid="layout-reset" disabled={!layout.custom} onclick={reset}>
    {#snippet icon()}<RotateCcw size={13} />{/snippet}
    Reset layout
  </Button>
  {#snippet below()}
    <ul class="rail" aria-label="Rail order" data-testid="layout-rail" use:sortable={{ onmove: (id, to, shown) => layout.moveRail(shown, id, to), label: (id) => top.find((r) => r.id === id)?.title ?? id }}>
      {#each items as r, i (r.id)}
        {@const hidden = layout.railHidden(r.id)}
        <li class="item" class:off={hidden} data-dnd-id={r.id} data-testid="layout-rail-{r.id}">
          <span class="grip" data-dnd-handle data-testid="drag-handle" aria-hidden="true"><GripVertical size={12} /></span>
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <span class="name" tabindex="0" role="button" aria-roledescription="movable item" aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
            aria-label="{r.title}, position {i + 1} of {items.length}. Alt+Up or Alt+Down moves it.">
            <Icon name={r.icon} size={15} />
            <span>{r.title}</span>
          </span>
          {#if layout.canHideRail(r.id)}
            {#key sv.rev}
              <Switch checked={!hidden} label="Show {r.title} on the rail" hideLabel onchange={(on: boolean) => setShown(r.id, r.title, on)} data-testid="layout-rail-show-{r.id}" />
            {/key}
          {:else}
            <span class="always">Always shown</span>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="note">Settings and Home stay at the bottom of the rail. A hidden view still opens from its shortcut and from Ctrl+K.</p>
  {/snippet}
</Row>

<style>
  .rail { list-style: none; margin: 0; padding: 0; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-1); max-width: 460px; }
  .item { display: flex; align-items: center; gap: var(--s-2); height: 36px; padding: 0 var(--s-3) 0 var(--s-1); border-top: 1px solid var(--border-subtle); background: var(--bg-1); }
  .item:first-child { border-top: 0; border-radius: var(--radius-md) var(--radius-md) 0 0; }
  .item:last-child { border-radius: 0 0 var(--radius-md) var(--radius-md); }
  .grip { display: grid; place-items: center; width: 16px; height: 24px; color: var(--text-3); cursor: grab; touch-action: none; }
  .item:hover .grip { color: var(--text-1); }
  .name { flex: 1; min-width: 0; display: flex; align-items: center; gap: var(--s-2); height: 28px; padding: 0 var(--s-1); border-radius: var(--radius-sm); color: var(--text-1); font-size: var(--fs-13); cursor: grab; outline: 0; }
  .name:focus-visible { box-shadow: var(--focus-ring); }
  .name :global(svg) { color: var(--text-3); flex: none; }
  .off .name { color: var(--text-3); }
  .always { font-size: var(--fs-12); color: var(--text-3); }
  .note { margin: var(--s-2) 0 0; font-size: var(--fs-12); color: var(--text-3); line-height: var(--lh-prose); max-width: 460px; }
</style>
