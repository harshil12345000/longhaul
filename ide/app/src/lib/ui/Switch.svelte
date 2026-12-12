<!-- On/off switch for settings that apply immediately. -->
<script module lang="ts">
  export interface SwitchProps {
    checked?: boolean;
    label: string;
    hint?: string;
    /** Hide the visible label (still the accessible name). */
    hideLabel?: boolean;
    disabled?: boolean;
    onchange?: (checked: boolean) => void;
    "data-testid"?: string;
  }
</script>

<script lang="ts">
  let { checked = $bindable(false), label, hint, hideLabel = false, disabled = false, onchange, "data-testid": testid }: SwitchProps = $props();
  function toggle() {
    if (disabled) return;
    checked = !checked;
    onchange?.(checked);
  }
</script>

<div class="sw" class:disabled>
  {#if !hideLabel}
    <span class="text">
      <span>{label}</span>
      {#if hint}<span class="hint">{hint}</span>{/if}
    </span>
  {/if}
  <button type="button" role="switch" aria-checked={checked} aria-label={label} {disabled} class="track" class:on={checked} onclick={toggle} data-testid={testid}>
    <span class="thumb"></span>
  </button>
</div>

<style>
  .sw { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); min-height: var(--row-height); }
  .sw.disabled { color: var(--text-disabled); }
  .text { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
  .hint { font-size: var(--fs-12); color: var(--text-3); }
  .track {
    position: relative;
    flex: none;
    width: 30px;
    height: 18px;
    padding: 0;
    border-radius: 9px;
    border: 1px solid var(--border-control);
    background: var(--bg-3);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-out), border-color var(--dur-fast) var(--ease-out);
  }
  .track.on { background: var(--accent); border-color: var(--accent); }
  .track:disabled { cursor: default; opacity: 0.5; }
  .thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--text-2);
    transition: transform var(--dur-fast) var(--ease-out), background var(--dur-fast) var(--ease-out);
  }
  .on .thumb { transform: translateX(12px); background: var(--accent-ink); }
</style>
