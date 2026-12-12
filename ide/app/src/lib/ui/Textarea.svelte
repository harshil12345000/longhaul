<!-- Multi line input. `autosize` grows with the content up to `maxRows`. -->
<script module lang="ts">
  import type { HTMLTextareaAttributes } from "svelte/elements";
  export interface TextareaProps extends HTMLTextareaAttributes {
    value?: string;
    label?: string;
    message?: string;
    invalid?: boolean;
    mono?: boolean;
    autosize?: boolean;
    maxRows?: number;
    ref?: HTMLTextAreaElement | null;
  }
</script>

<script lang="ts">
  let {
    value = $bindable(""),
    ref = $bindable(null),
    label,
    message,
    invalid = false,
    mono = false,
    autosize = false,
    maxRows = 12,
    rows = 3,
    id,
    class: cls = "",
    ...rest
  }: TextareaProps = $props();
  const uid = $props.id();
  const areaId = $derived(id ?? `ta-${uid}`);

  $effect(() => {
    if (!autosize || !ref) return;
    void value;
    const el = ref;
    el.style.height = "auto";
    const line = parseFloat(getComputedStyle(el).lineHeight) || 18;
    el.style.height = `${Math.min(el.scrollHeight + 2, line * maxRows + 16)}px`;
  });
</script>

<div class="field {cls}">
  {#if label}<label for={areaId}>{label}</label>{/if}
  <textarea
    bind:this={ref}
    bind:value
    id={areaId}
    {rows}
    class:mono
    class:invalid
    aria-invalid={invalid || undefined}
    aria-describedby={message ? `${areaId}-msg` : undefined}
    {...rest}
  ></textarea>
  {#if message}<p id="{areaId}-msg" class="msg" class:invalid>{message}</p>{/if}
</div>

<style>
  .field { display: flex; flex-direction: column; gap: var(--s-1); min-width: 0; }
  label { font-size: var(--fs-12); color: var(--text-2); font-weight: var(--w-medium); }
  textarea {
    resize: vertical;
    padding: var(--s-2) var(--s-3);
    background: var(--bg-1);
    color: var(--text-1);
    border: 1px solid var(--border-control);
    border-radius: var(--radius-sm);
    line-height: var(--lh-ui);
    outline: 0;
  }
  textarea:hover { border-color: var(--text-3); }
  textarea:focus-visible { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  textarea.invalid { border-color: var(--danger); }
  textarea.mono { font-family: var(--font-mono); font-size: var(--fs-12); line-height: var(--lh-code); }
  textarea::placeholder { color: var(--text-3); }
  .msg { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .msg.invalid { color: var(--danger); }
</style>
