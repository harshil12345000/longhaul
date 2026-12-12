<!-- An on/off setting that saves the moment it is flipped. A refused change flips it back. -->
<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import { Switch } from "../../lib/ui";
  import { entry } from "./catalog";
  import { getPath } from "./defaults";
  import { sv } from "./screen.svelte";

  let { path, testid }: { path: string; testid?: string } = $props();
  const value = $derived(Boolean(getPath(app.settings, path)));
</script>

{#key sv.rev}
  <Switch checked={value} label={entry(path).label} hideLabel onchange={(v) => sv.set(path, v)} data-testid={testid} />
{/key}
