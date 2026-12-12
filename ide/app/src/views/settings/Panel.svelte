<!-- A bordered surface that holds rows or a block. Optional header with a title and small actions. -->
<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title?: string;
    actions?: Snippet;
    children: Snippet;
    /** No inner padding: the content brings its own (rows do). */
    flush?: boolean;
    tone?: "neutral" | "warn";
    "data-testid"?: string;
  }
  let { title, actions, children, flush = true, tone = "neutral", "data-testid": testid }: Props = $props();
</script>

<div class="panel {tone}" data-testid={testid}>
  {#if title}
    <header>
      <h3>{title}</h3>
      {#if actions}<div class="actions">{@render actions()}</div>{/if}
    </header>
  {/if}
  <div class="inner" class:pad={!flush}>{@render children()}</div>
</div>

<style>
  .panel { background: var(--bg-2); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); box-shadow: var(--highlight-top); min-width: 0; }
  .panel.warn { border-color: color-mix(in oklch, var(--warn) 45%, var(--border-subtle)); }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); min-height: 38px; padding: 0 var(--s-3) 0 var(--s-5); border-bottom: 1px solid var(--border-subtle); }
  h3 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); }
  .actions { display: flex; align-items: center; gap: var(--s-2); }
  .inner { min-width: 0; }
  .inner.pad { padding: var(--s-4) var(--s-5); }
</style>
