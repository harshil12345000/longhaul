<!-- The status bar mark for dictation: shows while the microphone is open (and while the last words are
     written), so the person always knows when Longhaul can hear them. Click stops listening. -->
<script lang="ts">
  import Mic from "@lucide/svelte/icons/mic";
  import { voice } from "./voice.svelte";

  const on = $derived(voice.phase === "listening" || voice.phase === "transcribing" || voice.phase === "preparing");
  const words = $derived(voice.phase === "listening" ? "Listening" : voice.phase === "preparing" ? "Opening microphone" : "Writing");
</script>

{#if on}
  <button
    type="button"
    class="vs"
    class:live={voice.phase === "listening"}
    data-testid="voice-status"
    data-phase={voice.phase}
    title={voice.phase === "listening" ? "The microphone is on. Click to stop." : words}
    aria-label={voice.phase === "listening" ? "Microphone on. Stop listening" : words}
    onclick={() => voice.phase === "listening" && voice.stop("user")}
  >
    <span class="dot" aria-hidden="true"></span><Mic size={12} aria-hidden="true" />{words}
  </button>
{/if}

<style>
  .vs {
    display: inline-flex; align-items: center; gap: var(--s-1); padding: 0 var(--s-2); border: 0; border-radius: var(--radius-xs);
    background: transparent; color: var(--text-2); font: inherit; font-variation-settings: inherit; cursor: default; white-space: nowrap;
  }
  .vs.live { color: var(--danger); cursor: pointer; }
  .vs.live:hover { background: var(--bg-3); }
  .vs:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; opacity: 0.5; }
  .live .dot { opacity: 1; animation: pulse 1.6s var(--ease-out) infinite; }
  @keyframes pulse { 50% { opacity: 0.35; } }
  @media (prefers-reduced-motion: reduce) { .live .dot { animation: none; } }
  :global(html[data-motion="reduce"]) .live .dot { animation: none; }
</style>
