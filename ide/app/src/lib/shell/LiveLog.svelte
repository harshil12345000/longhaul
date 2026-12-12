<!-- The dock's live log: the newest ledger records the kernel pushed, newest at the bottom. -->
<script lang="ts">
  import { app } from "../state/app.svelte";
  import { EmptyState } from "../ui";
  import ScrollText from "@lucide/svelte/icons/scroll-text";

  let list: HTMLOListElement | undefined = $state();
  let pinned = true;

  function onscroll() {
    if (!list) return;
    pinned = list.scrollHeight - list.scrollTop - list.clientHeight < 48;
  }
  $effect(() => {
    void app.records.length;
    if (list && pinned) list.scrollTop = list.scrollHeight;
  });
  const time = (ms: number) => new Date(ms).toLocaleTimeString(undefined, { hour12: false });
  const words = (t: string) => t.replace(/_/g, " ");
</script>

{#if app.records.length === 0}
  <EmptyState compact title="Nothing has happened yet" body="Every step a long-horizon job takes is written to its history and shows up here as it happens.">
    {#snippet icon()}<ScrollText size={24} strokeWidth={1.5} />{/snippet}
  </EmptyState>
{:else}
  <ol class="log selectable" bind:this={list} {onscroll} aria-label="Activity">
    {#each app.records as r (r.seq)}
      <li>
        <span class="seq">{r.seq}</span>
        <span class="t">{time(r.ts)}</span>
        <span class="ev">{words(r.event.type)}</span>
      </li>
    {/each}
  </ol>
{/if}

<style>
  .log { list-style: none; margin: 0; padding: var(--s-2) 0; overflow: auto; height: 100%; font-family: var(--font-mono); font-size: var(--fs-12); }
  li { display: flex; gap: var(--s-4); padding: 0 var(--s-4); line-height: 20px; }
  li:hover { background: var(--bg-2); }
  .seq { color: var(--text-3); min-width: 5ch; text-align: right; }
  .t { color: var(--text-3); }
  .ev { color: var(--text-1); }
</style>
