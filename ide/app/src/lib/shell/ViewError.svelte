<!-- Shown in place of a view that failed to load or crashed while rendering. The rest of the app keeps working. -->
<script lang="ts">
  import { Button, EmptyState, toast } from "../ui";
  import { retryView } from "./registry";
  import { prefs } from "../state/prefs.svelte";

  interface Props {
    /** View id or title. */
    name: string;
    error: string;
    /** Custom retry (for render crashes); default re-imports the view. */
    retry?: () => void;
  }
  let { name, error, retry }: Props = $props();
  let busy = $state(false);

  async function again() {
    if (retry) return retry();
    busy = true;
    const ok = await retryView(name);
    busy = false;
    if (!ok) toast({ kind: "danger", title: `${name} still does not open`, description: "Nothing was changed. Restart Longhaul if it keeps happening." });
  }
</script>

<div class="wrap" data-testid="view-error">
  <EmptyState tone="error" title="{name} did not open" body="Something went wrong while opening this page. Try again; nothing was changed.">
    {#snippet actions()}<Button variant="primary" loading={busy} onclick={again} data-testid="view-retry">Retry</Button>{/snippet}
    {#if prefs.advanced}<pre class="err selectable">{error}</pre>{/if}
  </EmptyState>
</div>

<style>
  .wrap { flex: 1; display: flex; padding: var(--s-6); }
  .err {
    margin: 0;
    max-width: 520px;
    max-height: 160px;
    overflow: auto;
    padding: var(--s-2) var(--s-3);
    text-align: left;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: var(--font-mono);
    font-size: var(--fs-11);
    color: var(--text-2);
    background: var(--bg-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
  }
</style>
