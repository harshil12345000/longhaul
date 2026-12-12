<!-- Checkbox with its label. Native input, so forms and keyboard work as usual. -->
<script module lang="ts">
  export interface CheckboxProps {
    checked?: boolean;
    label: string;
    /** Quiet line under the label. */
    hint?: string;
    disabled?: boolean;
    onchange?: (checked: boolean) => void;
    "data-testid"?: string;
  }
</script>

<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  let { checked = $bindable(false), label, hint, disabled = false, onchange, "data-testid": testid }: CheckboxProps = $props();
</script>

<label class="cb" class:disabled>
  <span class="box">
    <input type="checkbox" bind:checked {disabled} data-testid={testid} onchange={() => onchange?.(checked)} />
    <span class="mark" aria-hidden="true"><Check size={12} strokeWidth={3} /></span>
  </span>
  <span class="text">
    <span>{label}</span>
    {#if hint}<span class="hint">{hint}</span>{/if}
  </span>
</label>

<style>
  .cb { display: inline-flex; align-items: flex-start; gap: var(--s-3); cursor: pointer; min-height: var(--row-height); padding-top: var(--s-1); }
  .cb.disabled { cursor: default; color: var(--text-disabled); }
  .box { position: relative; width: 16px; height: 16px; flex: none; margin-top: 1px; }
  input {
    appearance: none;
    margin: 0;
    width: 16px;
    height: 16px;
    border: 1px solid var(--border-control);
    border-radius: var(--radius-xs);
    background: var(--bg-1);
    cursor: inherit;
    transition: background var(--dur-instant) var(--ease-out);
  }
  input:hover:not(:disabled) { border-color: var(--text-3); }
  input:checked { background: var(--accent); border-color: var(--accent); }
  input:disabled { border-color: var(--border-subtle); background: var(--bg-2); }
  .mark { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; color: var(--accent-ink); opacity: 0; pointer-events: none; }
  input:checked + .mark { opacity: 1; }
  .text { display: flex; flex-direction: column; gap: 1px; }
  .hint { font-size: var(--fs-12); color: var(--text-3); }
</style>
