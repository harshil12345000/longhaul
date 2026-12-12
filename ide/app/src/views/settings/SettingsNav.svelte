<!-- The list of groups. Lives in the shell sidebar while the sidebar is open, and beside the form when it is closed.
     With a search going, groups with no match are dimmed and the others show how many rows match. -->
<script lang="ts">
  import { GROUPS } from "./catalog";
  import type { GroupId } from "./catalog";
  import { sv } from "./screen.svelte";
  import GroupIcon from "./GroupIcon.svelte";

  let { onpick }: { onpick: (id: GroupId) => void } = $props();
</script>

<nav class="nav" aria-label="Settings groups">
  <ul role="list">
    {#each GROUPS as g (g.id)}
      {@const n = sv.result.perGroup[g.id]}
      {@const off = sv.searching && n === 0}
      <li>
        <button
          type="button"
          class="item"
          class:active={sv.active === g.id}
          class:off
          aria-current={sv.active === g.id ? "true" : undefined}
          disabled={off}
          data-testid="settings-nav-{g.id}"
          onclick={() => onpick(g.id)}
        >
          <GroupIcon group={g.id} size={15} />
          <span class="label">{g.label}</span>
          {#if sv.searching && n > 0}<span class="count">{n}</span>{/if}
        </button>
      </li>
    {/each}
  </ul>
</nav>

<style>
  .nav { padding: var(--s-2) var(--s-3) var(--s-4); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 1px; }
  .item {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--s-3);
    width: 100%;
    height: calc(var(--row-height) + 4px);
    padding: 0 var(--s-3);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-2);
    font-weight: var(--w-medium);
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out);
  }
  .item :global(svg) { flex: none; color: var(--text-3); transition: color var(--dur-instant) var(--ease-out); }
  .item:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .item.active { background: var(--bg-3); color: var(--text-1); }
  .item.active :global(svg) { color: var(--text-1); }
  .item:disabled { color: var(--text-disabled); cursor: default; }
  .item:disabled :global(svg) { color: var(--text-disabled); }
  .label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .count { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); background: var(--bg-4); border-radius: var(--radius-xs); padding: 0 var(--s-1); }
</style>
