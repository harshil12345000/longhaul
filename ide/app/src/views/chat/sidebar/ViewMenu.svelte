<!-- The View button on a project row: one menu with Group by, Sort by and Show submenus, New section,
     Reset to defaults and View all. The current value sits on the right of each item; the chosen submenu item has a
     check. Keyboard: arrows move, Right or Enter opens a submenu, Left or Esc goes back, typing jumps to an item.
     When a Show filter hides chats the button stays visible with a count ("3 hidden"). -->
<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import ListFilter from "@lucide/svelte/icons/list-filter";
  import Layers from "@lucide/svelte/icons/layers";
  import ArrowDownUp from "@lucide/svelte/icons/arrow-down-up";
  import Eye from "@lucide/svelte/icons/eye";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Rows from "@lucide/svelte/icons/rows-3";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Check from "@lucide/svelte/icons/check";
  import { overlay } from "../../../lib/ui";
  import { layout } from "../../../lib/state/layout.svelte";
  import {
    type GroupBy, type SortKey, GROUPS, GROUP_WORDS, SHOW_KEYS, SHOW_WORDS, SORTS, SORT_WORDS, changedShow, dirWords, naturalDir,
  } from "../../../lib/state/chatView.logic";

  let {
    projectId,
    projectName,
    hidden = 0,
    allShown = false,
    canViewAll = false,
    onnewsection,
    onviewall,
  }: {
    projectId: string;
    projectName: string;
    /** Chats the Show filters hide right now. */
    hidden?: number;
    /** The list already shows every chat ("View all" turns into "Show fewer"). */
    allShown?: boolean;
    /** There are more chats than the short list shows. */
    canViewAll?: boolean;
    onnewsection: () => void;
    onviewall: () => void;
  } = $props();

  let open = $state(false);
  $effect(() => {
    if (open) return overlay.hold();
  });

  const view = $derived(layout.viewOf(projectId));
  const sort = $derived<SortKey>(layout.sortOf(projectId));
  const dirs = $derived([naturalDir(sort), naturalDir(sort) === "desc" ? "asc" : "desc"] as const);
  const changed = $derived(changedShow(view.show));
  const showValue = $derived(hidden ? `${hidden} hidden` : changed ? `${changed} changed` : "");
  /** The test ids for three of the sort items stay as they were. */
  const sortTestid: Record<SortKey, string> = { recent: "project-sort-recent", created: "view-sort-created", name: "project-sort-name", manual: "project-sort-manual" };
  const tip = $derived(hidden ? `View options for ${projectName}: ${hidden} ${hidden === 1 ? "chat" : "chats"} hidden by Show` : `View options for ${projectName}`);
</script>

{#snippet value(text: string)}
  {#if text}<span class="val">{text}</span>{/if}
{/snippet}

{#snippet sub(label: string, icon: typeof Layers, current: string, testid: string, body: import("svelte").Snippet)}
  <DropdownMenu.Sub>
    <DropdownMenu.SubTrigger class="rt-menu-item vm-item" data-testid={testid} textValue={label} openDelay={60}>
      {@const I = icon}
      <I size={14} aria-hidden="true" />
      <span class="rt-menu-text"><span>{label}</span></span>
      {@render value(current)}
      <ChevronRight size={13} class="vm-chev" aria-hidden="true" />
    </DropdownMenu.SubTrigger>
    <DropdownMenu.Portal>
      <DropdownMenu.SubContent class="rt-menu vm-sub" sideOffset={2} alignOffset={-4}>
        {@render body()}
      </DropdownMenu.SubContent>
    </DropdownMenu.Portal>
  </DropdownMenu.Sub>
{/snippet}

{#snippet check(on: boolean)}
  <span class="slot" aria-hidden="true">{#if on}<Check size={14} />{/if}</span>
{/snippet}

{#snippet groupBody()}
  <DropdownMenu.RadioGroup value={view.group} onValueChange={(v) => layout.setGroup(projectId, v as GroupBy)}>
    {#each GROUPS as g (g)}
      <DropdownMenu.RadioItem class="rt-menu-item" value={g} data-testid="view-group-{g}">
        {#snippet children({ checked })}{@render check(checked)}<span class="rt-menu-text"><span>{GROUP_WORDS[g]}</span></span>{/snippet}
      </DropdownMenu.RadioItem>
    {/each}
  </DropdownMenu.RadioGroup>
{/snippet}

{#snippet sortBody()}
  <DropdownMenu.RadioGroup value={sort} onValueChange={(v) => layout.setSort(projectId, v as SortKey)}>
    {#each SORTS as s (s)}
      <DropdownMenu.RadioItem class="rt-menu-item" value={s} data-testid={sortTestid[s]} closeOnSelect={false}>
        {#snippet children({ checked })}
          {@render check(checked)}<span class="rt-menu-text"><span>{SORT_WORDS[s]}</span></span>
          {#if s === "manual"}<span class="val">drag to order</span>{/if}
        {/snippet}
      </DropdownMenu.RadioItem>
    {/each}
  </DropdownMenu.RadioGroup>
  <DropdownMenu.Separator class="rt-menu-sep" />
  {#if sort === "manual"}
    <div class="rt-menu-label vm-note">Manual order has no direction</div>
  {:else}
    <DropdownMenu.RadioGroup value={view.dir} onValueChange={(v) => layout.setDir(projectId, v === "asc" ? "asc" : "desc")}>
      {#each dirs as d (d)}
        <DropdownMenu.RadioItem class="rt-menu-item" value={d} data-testid="view-dir-{d}" closeOnSelect={false}>
          {#snippet children({ checked })}{@render check(checked)}<span class="rt-menu-text"><span>{dirWords(sort, d)}</span></span>{/snippet}
        </DropdownMenu.RadioItem>
      {/each}
    </DropdownMenu.RadioGroup>
  {/if}
{/snippet}

{#snippet showBody()}
  {#each SHOW_KEYS as k, i (k)}
    {#if i === 2 || i === 5}<DropdownMenu.Separator class="rt-menu-sep" />{/if}
    <DropdownMenu.CheckboxItem class="rt-menu-item" checked={view.show[k]} onCheckedChange={(on) => layout.setShow(projectId, k, on)} closeOnSelect={false} data-testid="view-show-{k}">
      {#snippet children({ checked })}{@render check(checked)}<span class="rt-menu-text"><span>{SHOW_WORDS[k]}</span></span>{/snippet}
    </DropdownMenu.CheckboxItem>
  {/each}
{/snippet}

<DropdownMenu.Root bind:open>
  <DropdownMenu.Trigger>
    {#snippet child({ props })}
      <button {...props} type="button" class="vbtn" class:filtered={hidden > 0} aria-label={tip} title={tip} data-testid="view-menu" data-dnd-ignore>
        <ListFilter size={14} aria-hidden="true" />
        {#if hidden}<span class="badge" data-testid="view-hidden">{hidden} hidden</span>{/if}
      </button>
    {/snippet}
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="rt-menu vm" align="start" sideOffset={4} aria-label="View options for {projectName}">
      {@render sub("Group by", Layers, GROUP_WORDS[view.group], "view-group", groupBody)}
      {@render sub("Sort by", ArrowDownUp, SORT_WORDS[sort], "view-sort", sortBody)}
      {@render sub("Show", Eye, showValue, "view-show", showBody)}
      <DropdownMenu.Separator class="rt-menu-sep" />
      <DropdownMenu.Item class="rt-menu-item" data-testid="section-new" onSelect={onnewsection}>
        <FolderPlus size={14} aria-hidden="true" /><span class="rt-menu-text"><span>New section</span></span>
      </DropdownMenu.Item>
      <DropdownMenu.Item class="rt-menu-item" data-testid="view-reset" disabled={layout.isDefaultView(projectId)} onSelect={() => layout.resetView(projectId)}>
        <RotateCcw size={14} aria-hidden="true" /><span class="rt-menu-text"><span>Reset to defaults</span></span>
      </DropdownMenu.Item>
      <DropdownMenu.Item class="rt-menu-item" data-testid="view-all" disabled={!canViewAll && !allShown} onSelect={onviewall}>
        <Rows size={14} aria-hidden="true" /><span class="rt-menu-text"><span>{allShown ? "Show fewer" : "View all"}</span></span>
      </DropdownMenu.Item>
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>

<style>
  .vbtn {
    display: inline-flex; align-items: center; justify-content: center; gap: 4px; flex: none; box-sizing: border-box; min-width: 24px; height: 24px; padding: 0 5px; margin: 0;
    border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-2); line-height: 0; cursor: pointer; font: inherit;
  }
  .vbtn :global(svg) { display: block; flex: none; }
  .vbtn:hover, .vbtn[data-state="open"] { background: var(--bg-4); color: var(--text-1); }
  .vbtn:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .vbtn.filtered { color: var(--accent-text); }
  .badge { font-family: var(--font-mono); font-size: var(--fs-11); line-height: 16px; white-space: nowrap; }
  :global(.rt-menu.vm) { min-width: 228px; }
  :global(.rt-menu.vm-sub) { min-width: 200px; }
  :global(.vm-item[data-state="open"]) { background: var(--bg-4); }
  :global(.vm-chev) { flex: none; color: var(--text-3); margin-right: -4px; }
  .val { flex: none; max-width: 120px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-12); color: var(--text-3); }
  .slot { width: 14px; flex: none; display: inline-flex; color: var(--text-1); }
  .vm-note { font-weight: var(--w-regular, 400); }
</style>
