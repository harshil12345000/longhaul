<!-- Small label with an optional glyph. 20 px, 12% wash plus colored text.
     verified: green check, refuted: red strike through, provisional: dashed, status: pass `status`. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  import type { Status } from "./StatusGlyph.svelte";
  export interface ChipProps {
    tone?: "neutral" | "accent" | "success" | "warn" | "danger" | "info" | "verified" | "refuted" | "provisional" | "opinion";
    /** Shows the status glyph and color. */
    status?: Status;
    mono?: boolean;
    title?: string;
    icon?: Snippet;
    children: Snippet;
    "data-testid"?: string;
  }
</script>

<script lang="ts">
  import StatusGlyph from "./StatusGlyph.svelte";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";
  let { tone = "neutral", status, mono = false, title, icon, children, "data-testid": testid }: ChipProps = $props();
  const STATUS_TONE: Record<Status, string> = {
    running: "accent", quota: "info", needs_you: "warn", retired: "success", parked: "neutral", failed: "danger", pending: "neutral",
  };
  const t = $derived(status ? STATUS_TONE[status] : tone);
</script>

<span class="chip {t}" class:mono {title} data-testid={testid}>
  {#if status}<StatusGlyph {status} size={11} label="" />
  {:else if tone === "verified"}<Check size={11} strokeWidth={3} aria-hidden="true" />
  {:else if tone === "refuted"}<X size={11} strokeWidth={3} aria-hidden="true" />
  {:else if icon}{@render icon()}{/if}
  <span class="t">{@render children()}</span>
</span>

<style>
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    height: 20px;
    max-width: 100%;
    padding: 0 var(--s-2);
    border-radius: var(--radius-xs);
    font-size: var(--fs-12);
    font-weight: var(--w-medium);
    white-space: nowrap;
    border: 1px solid transparent;
    flex: none;
  }
  .t { overflow: hidden; text-overflow: ellipsis; }
  .mono { font-family: var(--font-mono); font-weight: 400; font-size: var(--fs-11); }
  .neutral { background: var(--bg-3); color: var(--text-2); }
  .accent { background: var(--accent-wash); color: var(--accent-text); }
  .success, .verified { background: color-mix(in oklch, var(--success) 12%, transparent); color: color-mix(in oklch, var(--success) 80%, var(--text-1)); }
  .warn { background: color-mix(in oklch, var(--warn) 12%, transparent); color: color-mix(in oklch, var(--warn) 80%, var(--text-1)); }
  .danger { background: color-mix(in oklch, var(--danger) 12%, transparent); color: color-mix(in oklch, var(--danger) 80%, var(--text-1)); }
  .info { background: color-mix(in oklch, var(--info) 12%, transparent); color: color-mix(in oklch, var(--info) 80%, var(--text-1)); }
  .refuted { background: color-mix(in oklch, var(--danger) 12%, transparent); color: color-mix(in oklch, var(--danger) 80%, var(--text-1)); }
  .refuted .t { text-decoration: line-through; }
  .provisional { background: transparent; color: var(--text-2); border: 1px dashed var(--border-control); }
  .opinion { background: transparent; color: var(--text-3); border: 1px dashed var(--border-strong); }
</style>
