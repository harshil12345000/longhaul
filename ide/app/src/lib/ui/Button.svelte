<!-- Button. One `primary` per view. Labels are verbs. `loading` keeps the width and shows a quiet 3 dot meter after 300 ms. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  export interface ButtonProps extends HTMLButtonAttributes {
    variant?: "primary" | "secondary" | "ghost" | "danger";
    size?: "sm" | "md" | "lg";
    loading?: boolean;
    /** Leading icon. */
    icon?: Snippet;
    /** Trailing content, for example a Kbd hint. */
    trailing?: Snippet;
    children?: Snippet;
  }
</script>

<script lang="ts">
  let {
    variant = "secondary",
    size = "md",
    loading = false,
    disabled = false,
    type = "button",
    icon,
    trailing,
    children,
    class: cls = "",
    ...rest
  }: ButtonProps = $props();
</script>

<button
  {type}
  class="btn {variant} {size} {cls}"
  disabled={disabled || loading}
  aria-busy={loading || undefined}
  {...rest}
>
  <span class="inner" class:hidden={loading}>
    {#if icon}<span class="icon">{@render icon()}</span>{/if}
    {#if children}<span class="label">{@render children()}</span>{/if}
    {#if trailing}<span class="trailing">{@render trailing()}</span>{/if}
  </span>
  {#if loading}<span class="dots" aria-hidden="true"><i></i><i></i><i></i></span>{/if}
</button>

<style>
  .btn {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: var(--control-height);
    padding: 0 var(--s-4);
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    font-size: var(--fs-13);
    font-weight: var(--w-medium);
    white-space: nowrap;
    cursor: pointer;
    user-select: none;
    transition: background var(--dur-instant) var(--ease-out), border-color var(--dur-instant) var(--ease-out),
      transform var(--dur-instant) var(--ease-out);
  }
  .btn:active:not(:disabled) { transform: translateY(0.5px); }
  .btn:disabled { cursor: default; }
  .inner { display: inline-flex; align-items: center; gap: var(--s-2); min-width: 0; }
  .inner.hidden { opacity: 0; }
  .label { overflow: hidden; text-overflow: ellipsis; }
  .icon { display: inline-flex; margin-left: calc(var(--s-1) * -1); }
  .trailing { display: inline-flex; margin-right: calc(var(--s-1) * -1); margin-left: var(--s-1); }
  .sm { height: calc(var(--control-height) - 4px); padding: 0 var(--s-3); font-size: var(--fs-12); }
  .lg { height: calc(var(--control-height) + 6px); padding: 0 var(--s-5); font-size: var(--fs-14); }

  .primary { background: var(--accent); color: var(--accent-ink); box-shadow: var(--highlight-top); }
  .primary:hover:not(:disabled) { background: color-mix(in oklch, var(--accent) 88%, var(--text-1)); }
  .primary:active:not(:disabled) { background: color-mix(in oklch, var(--accent) 80%, var(--bg-0)); }
  .secondary { background: var(--bg-3); color: var(--text-1); border-color: var(--border-strong); box-shadow: var(--highlight-top); }
  .secondary:hover:not(:disabled) { background: var(--bg-4); }
  .secondary:active:not(:disabled) { background: var(--bg-4); border-color: var(--border-control); }
  .ghost { background: transparent; color: var(--text-2); }
  .ghost:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .ghost:active:not(:disabled) { background: var(--bg-4); }
  .danger { background: transparent; color: var(--danger); border-color: color-mix(in oklch, var(--danger) 55%, transparent); }
  .danger:hover:not(:disabled) { background: color-mix(in oklch, var(--danger) 12%, transparent); }
  .danger:active:not(:disabled) { background: var(--danger); color: var(--bg-0); }
  .btn:disabled:not([aria-busy]) { background: var(--bg-2); color: var(--text-disabled); border-color: var(--border-subtle); box-shadow: none; }

  .dots { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; gap: 3px; opacity: 0; animation: show 1ms 300ms forwards; }
  .dots i { width: 4px; height: 4px; border-radius: 50%; background: currentColor; opacity: 0.35; animation: dot 900ms steps(1) infinite; }
  .dots i:nth-child(2) { animation-delay: 300ms; }
  .dots i:nth-child(3) { animation-delay: 600ms; }
  @keyframes show { to { opacity: 1; } }
  @keyframes dot { 0% { opacity: 1; } 33% { opacity: 0.35; } }
  @media (prefers-reduced-motion: reduce) { .dots i { animation: none; opacity: 0.7; } }
</style>
