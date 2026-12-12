<!-- Single line input. `invalid` plus `message` shows the problem under the field. `mono` for code and ids. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLInputAttributes } from "svelte/elements";
  export interface InputProps extends Omit<HTMLInputAttributes, "size"> {
    value?: string;
    label?: string;
    /** Helper text, or the error text when `invalid`. */
    message?: string;
    invalid?: boolean;
    mono?: boolean;
    size?: "sm" | "md";
    /** Leading icon inside the field. */
    icon?: Snippet;
    /** Trailing content inside the field, for example a Kbd or a clear button. */
    trailing?: Snippet;
    ref?: HTMLInputElement | null;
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
    size = "md",
    icon,
    trailing,
    id,
    class: cls = "",
    ...rest
  }: InputProps = $props();
  const uid = $props.id();
  const inputId = $derived(id ?? `in-${uid}`);
</script>

<div class="field {cls}">
  {#if label}<label for={inputId}>{label}</label>{/if}
  <div class="box {size}" class:invalid class:readonly={rest.readonly}>
    {#if icon}<span class="icon">{@render icon()}</span>{/if}
    <input
      bind:this={ref}
      bind:value
      id={inputId}
      class:mono
      aria-invalid={invalid || undefined}
      aria-describedby={message ? `${inputId}-msg` : undefined}
      {...rest}
    />
    {#if trailing}<span class="trailing">{@render trailing()}</span>{/if}
  </div>
  {#if message}<p id="{inputId}-msg" class="msg" class:invalid>{message}</p>{/if}
</div>

<style>
  .field { display: flex; flex-direction: column; gap: var(--s-1); min-width: 0; }
  label { font-size: var(--fs-12); color: var(--text-2); font-weight: var(--w-medium); }
  .box {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: var(--control-height);
    padding: 0 var(--s-3);
    background: var(--bg-1);
    border: 1px solid var(--border-control);
    border-radius: var(--radius-sm);
    transition: border-color var(--dur-instant) var(--ease-out);
  }
  .box.sm { height: calc(var(--control-height) - 4px); }
  .box:hover { border-color: var(--text-3); }
  .box:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  .box.invalid { border-color: var(--danger); }
  .box.readonly { background: var(--bg-2); border-style: dashed; }
  input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--text-1);
    font-size: var(--fs-13);
  }
  input:focus-visible { box-shadow: none; }
  input::placeholder { color: var(--text-3); }
  input.mono { font-family: var(--font-mono); font-size: var(--fs-12); }
  .icon, .trailing { display: inline-flex; color: var(--text-3); flex: none; }
  .msg { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .msg.invalid { color: var(--danger); }
</style>
