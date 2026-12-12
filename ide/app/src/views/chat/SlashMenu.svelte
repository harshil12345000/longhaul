<!-- The composer's pop up list (taken out of Composer.svelte): the `/` menu (commands, skills, plugin commands,
     agents, each with its description and where it comes from) and the @ mention list. Keyboard handling stays in
     the composer (the input keeps focus); this list only shows and reports clicks. -->
<script module lang="ts">
  export interface MenuEntry { id: string; label: string; hint: string; tag?: string }
</script>

<script lang="ts">
  import Spinner from "../../lib/ui/Spinner.svelte";

  let { entries, index, kind, loading = false, empty = null, onpick, onhover }: {
    entries: MenuEntry[];
    index: number;
    /** `slash` for the `/` menu, `mention` for @. */
    kind: "slash" | "mention";
    /** The owner's skills are still loading (built in commands show meanwhile). */
    loading?: boolean;
    /** Text for an empty list, or null to show nothing. */
    empty?: string | null;
    onpick: (i: number) => void;
    onhover: (i: number) => void;
  } = $props();

  let list = $state<HTMLUListElement | null>(null);
  // Keep the highlighted row in view while arrowing through a long list.
  $effect(() => {
    void index;
    list?.querySelector<HTMLElement>(`#composer-opt-${index}`)?.scrollIntoView({ block: "nearest" });
  });
</script>

{#if entries.length}
  <ul
    bind:this={list}
    class="menu rt-menu"
    role="listbox"
    tabindex="0"
    id="composer-menu"
    aria-label={kind === "slash" ? "Commands and skills" : "Files"}
    data-testid={kind === "slash" ? "slash-menu" : "mention-menu"}
  >
    {#each entries as en, i (en.id)}
      <li
        role="option"
        id="composer-opt-{i}"
        aria-selected={i === index}
        class="rt-menu-item"
        class:active={i === index}
        data-testid={kind === "slash" ? "slash-item" : "mention-item"}
        data-name={en.id}
        onmousedown={(e) => { e.preventDefault(); onpick(i); }}
        onmouseenter={() => onhover(i)}
      >
        <span class="top">
          <span class="ml">{en.label}</span>
          {#if en.tag}<span class="tag">{en.tag}</span>{/if}
        </span>
        {#if en.hint}<span class="rt-menu-hint hint" title={en.hint}>{en.hint}</span>{/if}
      </li>
    {/each}
    {#if loading}
      <li class="loading" role="presentation" data-testid="slash-loading"><Spinner size={11} label="Loading your skills" /> Loading your skills…</li>
    {/if}
  </ul>
{:else if empty}
  <div class="menu rt-menu empty" data-testid={kind === "slash" ? "slash-empty" : undefined}>
    {#if loading}<Spinner size={11} label="Loading your skills" /> Loading your skills…{:else}{empty}{/if}
  </div>
{/if}

<style>
  .menu {
    position: absolute; left: 0; right: 0; bottom: calc(100% + var(--s-2)); margin: 0; padding: var(--s-1); list-style: none; z-index: 5;
    max-height: 300px; overflow: auto;
    /* As wide as the composer: names and descriptions need the room (the shared menu caps at 360px). */
    max-width: none;
  }
  .menu li { display: flex; flex-direction: column; align-items: stretch; gap: 1px; cursor: pointer; min-width: 0; }
  .menu li.active { background: var(--bg-4); }
  .top { display: flex; align-items: baseline; justify-content: space-between; gap: var(--s-3); min-width: 0; }
  .ml { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .tag { flex: none; font-size: var(--fs-11); color: var(--text-2); white-space: nowrap; }
  .hint { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .menu li.loading { flex-direction: row; align-items: center; gap: var(--s-2); padding: var(--s-2) var(--s-3); color: var(--text-2); font-size: var(--fs-12); cursor: default; }
  .menu.empty { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-3) var(--s-4); color: var(--text-2); font-size: var(--fs-12); }
</style>
