<!-- A one of many setting that saves when a choice is made. -->
<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import { Select } from "../../lib/ui";
  import { entry } from "./catalog";
  import { getPath } from "./defaults";
  import { sv } from "./screen.svelte";
  import type { Choice } from "./settings.logic";

  let { path, items, testid, label, minWidth = 168 }: { path: string; items: Choice[]; testid?: string; label?: string; minWidth?: number } = $props();
  const value = $derived(String(getPath(app.settings, path) ?? ""));
</script>

<div class="wrap" style:--w="{minWidth}px">
  {#key sv.rev}
    <Select {items} {value} label={label ?? entry(path).label} onValueChange={(v) => sv.set(path, v)} data-testid={testid} />
  {/key}
</div>

<style>
  .wrap { display: flex; }
  .wrap :global(.rt-select) { min-width: var(--w); }
</style>
