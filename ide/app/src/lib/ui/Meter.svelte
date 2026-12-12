<!-- Horizontal meter for fuel and quota. Solid when observed, hatched when estimated.
     Tone shifts to warn at 80% and danger at 95% unless `tone` is fixed. -->
<script module lang="ts">
  export interface MeterProps {
    /** 0..1 */
    value: number;
    label: string;
    estimated?: boolean;
    tone?: "auto" | "accent" | "info" | "neutral";
    width?: number;
    height?: number;
    "data-testid"?: string;
  }
</script>

<script lang="ts">
  let { value, label, estimated = false, tone = "auto", width = 64, height = 4, "data-testid": testid }: MeterProps = $props();
  const v = $derived(Math.max(0, Math.min(1, value)));
  const t = $derived(tone !== "auto" ? tone : v >= 0.95 ? "danger" : v >= 0.8 ? "warn" : "neutral");
</script>

<span
  class="meter {t}"
  class:estimated
  role="meter"
  aria-label={label}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={Math.round(v * 100)}
  data-testid={testid}
  style:width="{width}px"
  style:height="{height}px"
>
  <span class="fill" style:width="{v * 100}%"></span>
</span>

<style>
  .meter { display: inline-block; position: relative; flex: none; border-radius: 2px; background: var(--bg-4); overflow: hidden; }
  .fill { position: absolute; left: 0; top: 0; bottom: 0; border-radius: 2px; background: var(--text-2); }
  .accent .fill { background: var(--accent); }
  .info .fill { background: var(--info); }
  .warn .fill { background: var(--warn); }
  .danger .fill { background: var(--danger); }
  .estimated .fill {
    background: repeating-linear-gradient(135deg, var(--text-2) 0 2px, transparent 2px 4px);
  }
  .estimated.warn .fill { background: repeating-linear-gradient(135deg, var(--warn) 0 2px, transparent 2px 4px); }
  .estimated.danger .fill { background: repeating-linear-gradient(135deg, var(--danger) 0 2px, transparent 2px 4px); }
</style>
