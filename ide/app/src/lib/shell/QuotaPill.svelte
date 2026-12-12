<!-- One provider's quota in the status bar: name, "N% left", a meter of what is left (solid observed, hatched estimated)
     and when it resets. The full breakdown is in the tooltip. -->
<script lang="ts">
  import type { ProviderState } from "../ipc/gen";
  import { Meter, StatusGlyph, Tooltip } from "../ui";
  import { formatReset, pickSample, providerName, usageTooltip } from "./quota.logic";

  /** `others` are listed in the tooltip, so one pill still tells the whole story. */
  let { p, now, others = [] }: { p: ProviderState; now: number; others?: ProviderState[] } = $props();
  const s = $derived(pickSample(p.quota));
  const pct = $derived(s?.utilization != null ? Math.round(Math.max(0, Math.min(1, 1 - s.utilization)) * 100) : null);
  const est = $derived(s?.source === "estimated");
  const reset = $derived(formatReset(s?.resets_at ?? null, now));
  const paused = $derived(p.health.type === "paused");
  const lines = (x: ProviderState) =>
    x.quota.length ? x.quota.map((q) => usageTooltip(x.provider, q, now)) : [`${providerName(x.provider)}: ${x.health.type === "missing" ? "not installed" : x.health.type === "needs_login" ? "not signed in" : "no usage reported yet"}.`];
  const detail = $derived([...lines(p), ...others.flatMap(lines)].join("\n"));
</script>

<Tooltip text={detail} side="top">
  {#snippet trigger(props)}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (focusable so keyboard users can open the tooltip) -->
    <span {...props} class="pill" tabindex="0" role="group" aria-label={detail} data-testid="quota-pill-{p.provider}">
      {#if p.health.type === "missing"}
        <span class="name">{providerName(p.provider)}</span><span class="muted">not found</span>
      {:else if p.health.type === "needs_login"}
        <StatusGlyph status="needs_you" size={10} label="" /><span class="name">{providerName(p.provider)}</span><span class="muted">sign in needed</span>
      {:else}
        {#if paused}<StatusGlyph status="quota" size={11} label="" />{/if}
        <span class="name">{providerName(p.provider)}</span>
        {#if pct !== null}
          <Meter value={pct / 100} tone="neutral" estimated={est} width={36} label="{providerName(p.provider)} usage left" />
          <span class="num">{est ? "~" : ""}{pct}% left</span>
        {/if}
        {#if paused}<span class="muted">waiting for usage to reset</span>{:else if reset.text}<span class="muted reset">{reset.text}</span>{/if}
      {/if}
    </span>
  {/snippet}
</Tooltip>

<style>
  .pill { display: inline-flex; align-items: center; gap: var(--s-2); height: 100%; padding: 0 var(--s-2); border-radius: var(--radius-xs); white-space: nowrap; cursor: default; }
  .pill:hover { background: var(--bg-3); }
  .name { color: var(--text-2); }
  .num { font-family: var(--font-mono); color: var(--text-1); }
  .muted { color: var(--text-3); }
  @container status (max-width: 1180px) { .reset { display: none; } }
</style>
