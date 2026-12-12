<!-- The icon tile of a provider: its logo (ProviderLogo) on a quiet square. Decorative: the name is always written
     next to it. -->
<script lang="ts">
  import ProviderLogo from "../../lib/ui/brand/ProviderLogo.svelte";
  import type { ProviderType } from "../../lib/state/providers.logic";

  let { type, size = 32 }: { type: ProviderType; size?: number } = $props();
  const glyph = $derived(size >= 28 ? 18 : 14);
</script>

<span class="tile {type}" style:width="{size}px" style:height="{size}px" aria-hidden="true">
  <ProviderLogo kind={type} size={glyph} />
</span>

<style>
  .tile { display: inline-flex; align-items: center; justify-content: center; flex: none; border-radius: var(--radius-sm); background: var(--bg-3); border: 1px solid var(--border-subtle); color: var(--text-1); }
  /* The one fixed brand color on this screen: the Claude mark. ProviderLogo reads --brand-claude. */
  .claude { --brand-claude: #d97757; background: color-mix(in oklch, var(--brand-claude) 12%, var(--bg-2)); border-color: color-mix(in oklch, var(--brand-claude) 30%, var(--border-subtle)); }
  .cli, .api { color: var(--text-2); }
</style>
