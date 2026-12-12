<!-- Count or dot badge, for the rail and tabs. -->
<script lang="ts">
  interface Props {
    /** Omit for a dot. Counts above 99 show "99+". */
    count?: number;
    tone?: "accent" | "warn" | "danger" | "neutral";
    label?: string;
  }
  let { count, tone = "accent", label }: Props = $props();
</script>

{#if count === undefined}
  <span class="badge dot {tone}" role="img" aria-label={label ?? "new"}></span>
{:else if count > 0}
  <span class="badge {tone}" aria-label={label ?? `${count} new`}>{count > 99 ? "99+" : count}</span>
{/if}

<style>
  .badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 8px;
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: 600;
    line-height: 1;
  }
  .dot { min-width: 8px; width: 8px; height: 8px; padding: 0; }
  .accent { background: var(--accent); color: var(--accent-ink); }
  .warn { background: var(--warn); color: var(--bg-0); }
  .danger { background: var(--danger); color: var(--bg-0); }
  .neutral { background: var(--bg-4); color: var(--text-1); }
</style>
