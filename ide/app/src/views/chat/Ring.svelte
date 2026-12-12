<!-- A small gauge ring. `value` 0..1 is the filled part. Tone colors the arc. -->
<script lang="ts">
  let { value, tone = "neutral", size = 16, estimated = false }: { value: number; tone?: "neutral" | "accent" | "warn" | "danger" | "success"; size?: number; estimated?: boolean } = $props();
  const r = $derived(size / 2 - 2);
  const c = $derived(2 * Math.PI * r);
  const v = $derived(Math.max(0, Math.min(1, value)));
</script>

<svg class="ring {tone}" class:estimated width={size} height={size} viewBox="0 0 {size} {size}" aria-hidden="true">
  <circle class="track" cx={size / 2} cy={size / 2} {r} />
  <circle class="arc" cx={size / 2} cy={size / 2} {r} stroke-dasharray="{v * c} {c}" transform="rotate(-90 {size / 2} {size / 2})" />
</svg>

<style>
  .ring { flex: none; }
  circle { fill: none; stroke-width: 2.25; }
  .track { stroke: var(--bg-4); }
  .arc { stroke: var(--text-2); stroke-linecap: round; transition: stroke-dasharray var(--dur-slow) var(--ease-out), stroke var(--dur-base); }
  .estimated .arc { opacity: 0.7; }
  .accent .arc { stroke: var(--accent); }
  .success .arc { stroke: var(--success); }
  .warn .arc { stroke: var(--warn); }
  .danger .arc { stroke: var(--danger); }
</style>
