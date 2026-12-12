<!-- One group of settings with a sticky header. Hidden while a search matches nothing in it. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { groupById } from "./catalog";
  import type { GroupId } from "./catalog";
  import { sv } from "./screen.svelte";
  import GroupIcon from "./GroupIcon.svelte";

  let { group, children, actions }: { group: GroupId; children: Snippet; actions?: Snippet } = $props();
  const g = $derived(groupById(group));
</script>

{#if sv.groupVisible(group)}
  <section class="section" data-section={group} data-testid="settings-{group}" aria-labelledby="sec-{group}">
    <header class="head">
      <GroupIcon {group} size={15} />
      <h2 id="sec-{group}">{g.label}</h2>
      <p class="blurb">{g.blurb}</p>
      {#if actions}<div class="actions">{@render actions()}</div>{/if}
    </header>
    <div class="body">{@render children()}</div>
  </section>
{/if}

<style>
  .section { margin-bottom: var(--s-8); }
  .head {
    position: sticky;
    top: 0;
    z-index: 3;
    display: flex;
    align-items: center;
    gap: var(--s-3);
    height: 44px;
    padding: 0 var(--s-1);
    margin-bottom: var(--s-3);
    background: var(--bg-1);
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-3);
  }
  h2 { margin: 0; font-size: var(--fs-14); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); color: var(--text-1); white-space: nowrap; }
  .blurb { margin: 0; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-12); color: var(--text-3); flex: 1; }
  .actions { display: flex; gap: var(--s-2); flex: none; }
  .body { display: flex; flex-direction: column; gap: var(--s-4); }
</style>
