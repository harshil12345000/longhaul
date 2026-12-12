<!-- Quiet spinner for slow work only. For fast work show nothing, then a Skeleton after 300 ms. -->
<script lang="ts">
  let { size = 14, label = "Loading" }: { size?: number; label?: string } = $props();
</script>

<span class="spinner" role="status" aria-label={label} style:width="{size}px" style:height="{size}px"></span>

<style>
  .spinner {
    display: inline-block;
    flex: none;
    border-radius: 50%;
    border: 2px solid var(--bg-4);
    border-top-color: var(--accent);
    animation: spin 800ms linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation-duration: 2.4s; } }
</style>
