<!-- Loading placeholder lines. Appears only after `delay` ms (300 by default) so fast loads never flash. -->
<script lang="ts">
  interface Props {
    lines?: number;
    /** Width of the last line, as a percentage. */
    lastWidth?: number;
    height?: number;
    delay?: number;
    label?: string;
  }
  let { lines = 3, lastWidth = 60, height = 10, delay = 300, label = "Loading" }: Props = $props();
</script>

<div class="sk" role="status" aria-label={label} style:animation-delay="{delay}ms">
  {#each Array(lines) as _, i (i)}
    <span class="line" style:height="{height}px" style:width={i === lines - 1 && lines > 1 ? `${lastWidth}%` : "100%"}></span>
  {/each}
</div>

<style>
  .sk { display: flex; flex-direction: column; gap: var(--s-3); opacity: 0; animation: appear 1ms forwards; }
  .line { display: block; border-radius: var(--radius-xs); background: var(--bg-3); }
  @keyframes appear { to { opacity: 1; } }
</style>
