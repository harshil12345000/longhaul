<!-- One setting: its name and a sentence on the left, its control on the right. The words come from the catalog,
     so search and screen always agree. Rows that do not match the search are not rendered. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { entry } from "./catalog";
  import { sv } from "./screen.svelte";

  interface Props {
    /** Catalog id, for example "appearance.theme". */
    id: string;
    children: Snippet;
    /** The control wants room (a path, an address): it grows and drops under the text when the row is narrow. */
    wide?: boolean;
    /** Replaces the catalog description, for a line that depends on state. */
    desc?: string;
    /** Extra content under the control row, full width (a message, a list). */
    below?: Snippet;
    "data-testid"?: string;
  }
  let { id, children, wide = false, desc, below, "data-testid": testid }: Props = $props();
  const e = $derived(entry(id));
  const uid = $props.id();
  const text = $derived(desc ?? e.desc);
</script>

{#if sv.visible(id)}
  <div class="row" class:wide data-setting={id} data-testid={testid} role="group" aria-labelledby="{uid}-l">
    <div class="line">
      <div class="text">
        <span class="label" id="{uid}-l">{e.label}</span>
        {#if text}<span class="desc">{text}</span>{/if}
      </div>
      <div class="control">{@render children()}</div>
    </div>
    {#if below}<div class="below">{@render below()}</div>{/if}
  </div>
{/if}

<style>
  .row { padding: var(--s-4) var(--s-5); border-top: 1px solid var(--border-subtle); min-width: 0; }
  .row:first-child { border-top: 0; }
  .line { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--s-3) var(--s-6); }
  .text { display: flex; flex-direction: column; gap: 2px; flex: 1 1 240px; min-width: 0; }
  .label { color: var(--text-1); font-weight: var(--w-medium); }
  .desc { color: var(--text-3); font-size: var(--fs-12); line-height: var(--lh-ui); text-wrap: pretty; max-width: 58ch; }
  .control { display: flex; align-items: center; justify-content: flex-end; gap: var(--s-2); flex: 0 1 auto; min-width: 0; }
  .wide .control { flex: 1 1 280px; max-width: 360px; }
  .wide .control > :global(*) { flex: 1; }
  .below { margin-top: var(--s-3); }
</style>
