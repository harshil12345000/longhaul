<!-- Run and obligation status: always a glyph plus a color, never color alone.
     running: wheel tooth (steps once a second), quota: hourglass, needs_you: filled diamond,
     retired: check, parked: pause bars, failed: x, pending: hollow ring. -->
<script module lang="ts">
  export type Status = "running" | "quota" | "needs_you" | "retired" | "parked" | "failed" | "pending";
  export const STATUS_LABEL: Record<Status, string> = {
    running: "Running",
    quota: "Waiting on quota",
    needs_you: "Needs you",
    retired: "Done",
    parked: "Parked",
    failed: "Failed",
    pending: "Not started",
  };
  export interface StatusGlyphProps {
    status: Status;
    size?: number;
    /** Accessible label; defaults to the plain status name. Pass "" when a visible label sits next to it. */
    label?: string;
    /** Turn the running wheel once a second. Default true. */
    animate?: boolean;
  }
</script>

<script lang="ts">
  let { status, size = 14, label, animate = true }: StatusGlyphProps = $props();
  const name = $derived(label === undefined ? STATUS_LABEL[status] : label);
</script>

<svg
  class="glyph {status}"
  class:spin={animate && status === "running"}
  width={size}
  height={size}
  viewBox="0 0 16 16"
  role={name ? "img" : undefined}
  aria-label={name || undefined}
  aria-hidden={name ? undefined : "true"}
>
  {#if status === "running"}
    <path fill="currentColor" fill-rule="evenodd" d="M8 2.6 8 0.4 11.6 4.4 13.2 2.8 13.1 8 15.4 8 11.6 11.6 13.2 13.2 8 13.1 8 15.4 4.4 11.6 2.8 13.2 2.9 8 0.6 8 4.4 4.4 2.8 2.8Z M8 6.2a1.8 1.8 0 1 0 0 3.6a1.8 1.8 0 1 0 0-3.6Z" />
  {:else if status === "quota"}
    <path fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" d="M4 2h8M4 14h8M5 2c0 3 6 3.5 6 6s-6 3-6 6M11 2c0 3-6 3.5-6 6s6 3 6 6" />
  {:else if status === "needs_you"}
    <path fill="currentColor" d="M8 1.5 14.5 8 8 14.5 1.5 8Z" />
  {:else if status === "retired"}
    <path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M3 8.5 6.5 12 13 4.5" />
  {:else if status === "parked"}
    <path fill="currentColor" d="M4 3h3v10H4zM9 3h3v10H9z" />
  {:else if status === "failed"}
    <path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" d="M4 4l8 8M12 4l-8 8" />
  {:else}
    <circle cx="8" cy="8" r="5" fill="none" stroke="currentColor" stroke-width="1.5" />
  {/if}
</svg>

<style>
  .glyph { flex: none; display: inline-block; vertical-align: middle; }
  .running { color: var(--st-running); }
  .quota { color: var(--st-quota); }
  .needs_you { color: var(--st-needs-you); }
  .retired { color: var(--st-retired); }
  .parked { color: var(--st-parked); }
  .failed { color: var(--st-failed); }
  .pending { color: var(--text-3); }
  .spin { animation: tick 8s steps(8) infinite; }
  @keyframes tick { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
  :global([data-motion="reduce"]) .spin { animation: none; }
</style>
