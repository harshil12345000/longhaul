<!-- "What is a job?" as a small collapsible card for the chat's empty state. Open until the person closes it
     once; after that it stays collapsed (prefs.jobCardCollapsed) and opens again with a click. -->
<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import { prefs } from "../state/prefs.svelte";
  import JobDiagram from "./JobDiagram.svelte";
  import { JOB_NOTE } from "./tour.logic";

  // Open at first only when the window is tall enough to show it whole above the composer; a short window starts
  // with the one line, which still says what a job is.
  const tall = typeof window === "undefined" || window.innerHeight >= 860;
  let open = $state(!prefs.jobCardCollapsed && tall);

  function toggle() {
    open = !open;
    if (!open) prefs.setJobCardCollapsed(true);
  }
</script>

<section class="jc" class:open data-testid="job-explainer">
  <button type="button" class="head" aria-expanded={open} aria-controls="job-explainer-body" onclick={toggle} data-testid="job-explainer-toggle">
    <span class="t">What is a job?</span>
    <span class="s">{open ? "Hide" : "Big work done while you are away, kept only when its check passes"}</span>
    <ChevronDown size={14} aria-hidden="true" />
  </button>
  {#if open}
    <div class="body" id="job-explainer-body">
      <JobDiagram />
      <p class="note">{JOB_NOTE}</p>
    </div>
  {/if}
</section>

<style>
  .jc { width: min(440px, 100%); margin: var(--s-4) auto 0; border-radius: var(--radius-md); border: 1px solid var(--border-subtle); background: var(--bg-2); text-align: left; }
  .head {
    display: flex; align-items: center; gap: var(--s-2); width: 100%; min-width: 0; padding: var(--s-2) var(--s-3);
    border: 0; border-radius: var(--radius-md); background: none; color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer; text-align: left;
  }
  .head:hover { background: var(--bg-3); }
  .head:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .t { flex: none; font-weight: var(--w-strong); }
  .s { flex: 1; min-width: 0; color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .open .s { text-align: right; }
  .head :global(svg) { flex: none; color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }
  .open .head :global(svg) { transform: rotate(180deg); }
  .body { padding: var(--s-1) var(--s-3) var(--s-3); }
  .note { margin: var(--s-3) 0 0; font-size: var(--fs-11); color: var(--text-3); }
  @media (prefers-reduced-motion: reduce) { .head :global(svg) { transition: none; } }
</style>
