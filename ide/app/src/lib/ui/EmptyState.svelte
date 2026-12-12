<!-- Designed empty and error states: the mark at 48 px in text-3 (or an icon), one line on what is missing,
     one line on what to do, one primary action. No illustrations. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  export interface EmptyStateProps {
    title: string;
    body?: string;
    tone?: "neutral" | "error";
    /** Replaces the wheel mark, for example a Lucide icon at 32 px. */
    icon?: Snippet;
    /** Buttons. Put one primary action first. */
    actions?: Snippet;
    /** Extra content under the actions, for example key hints. */
    children?: Snippet;
    compact?: boolean;
    "data-testid"?: string;
  }
</script>

<script lang="ts">
  import WheelMark from "./WheelMark.svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  let { title, body, tone = "neutral", icon, actions, children, compact = false, "data-testid": testid }: EmptyStateProps = $props();
</script>

<div class="empty" class:compact class:error={tone === "error"} data-testid={testid} role={tone === "error" ? "alert" : undefined}>
  <div class="mark">
    {#if icon}{@render icon()}
    {:else if tone === "error"}<CircleAlert size={compact ? 24 : 32} strokeWidth={1.5} aria-hidden="true" />
    {:else}<WheelMark size={compact ? 32 : 48} />{/if}
  </div>
  <h2>{title}</h2>
  {#if body}<p>{body}</p>{/if}
  {#if actions}<div class="actions">{@render actions()}</div>{/if}
  {#if children}<div class="extra">{@render children()}</div>{/if}
</div>

<style>
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    max-width: 420px;
    margin: auto;
    padding: var(--s-8) var(--s-6);
  }
  .compact { padding: var(--s-6) var(--s-4); }
  .mark { color: var(--text-3); margin-bottom: var(--s-5); display: flex; }
  .error .mark { color: var(--danger); }
  h2 { margin: 0; font-size: var(--fs-16); font-weight: var(--w-strong); color: var(--text-1); letter-spacing: var(--tracking-display); }
  .compact h2 { font-size: var(--fs-14); }
  p { margin: var(--s-2) 0 0; color: var(--text-2); line-height: var(--lh-prose); text-wrap: pretty; }
  .actions { display: flex; flex-wrap: wrap; justify-content: center; gap: var(--s-3); margin-top: var(--s-6); }
  .extra { margin-top: var(--s-5); color: var(--text-3); font-size: var(--fs-12); }
</style>
