<!-- Modal dialog: focus trap, Escape closes, focus returns to the trigger. One primary action in `footer`. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  export interface DialogProps {
    open?: boolean;
    title: string;
    description?: string;
    /** Hide the title visually (still the accessible name). */
    hideTitle?: boolean;
    size?: "sm" | "md" | "lg";
    /** Top offset, for example "14vh" for the command palette. Centered when omitted. */
    top?: string;
    children: Snippet;
    footer?: Snippet;
    onclose?: () => void;
    "data-testid"?: string;
  }
</script>

<script lang="ts">
  import { Dialog } from "bits-ui";
  import X from "@lucide/svelte/icons/x";
  import { overlay } from "./overlay.svelte";
  let {
    open = $bindable(false),
    title,
    description,
    hideTitle = false,
    size = "md",
    top,
    children,
    footer,
    onclose,
    "data-testid": testid,
  }: DialogProps = $props();
  $effect(() => {
    if (open) return overlay.hold();
  });
</script>

<Dialog.Root bind:open onOpenChange={(o) => !o && onclose?.()}>
  <Dialog.Portal>
    <Dialog.Overlay class="rt-dialog-overlay" />
    <Dialog.Content class="rt-dialog {size} {top ? 'top' : ''}" style={top ? `--dialog-top:${top}` : undefined} data-testid={testid}>
      {#if hideTitle}
        <Dialog.Title class="rt-sr-only">{title}</Dialog.Title>
      {:else}
        <header class="rt-dialog-head">
          <Dialog.Title class="rt-dialog-title">{title}</Dialog.Title>
          <Dialog.Close class="rt-dialog-x" aria-label="Close"><X size={16} /></Dialog.Close>
        </header>
      {/if}
      {#if description}<Dialog.Description class="rt-dialog-desc">{description}</Dialog.Description>{/if}
      <div class="rt-dialog-body">{@render children()}</div>
      {#if footer}<footer class="rt-dialog-foot">{@render footer()}</footer>{/if}
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  :global(.rt-dialog-overlay) {
    position: fixed;
    inset: 0;
    z-index: 40;
    background: oklch(0.1 0.005 75 / 0.55);
    animation: rt-fade var(--dur-base) var(--ease-out);
  }
  :global([data-theme="light"] .rt-dialog-overlay) { background: oklch(0.3 0.01 75 / 0.25); }
  :global(.rt-dialog) {
    position: fixed;
    z-index: 41;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    width: min(calc(100vw - 48px), 520px);
    max-height: calc(100vh - 64px);
    display: flex;
    flex-direction: column;
    background: var(--bg-2);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    outline: none;
    animation: rt-rise var(--dur-base) var(--ease-out);
  }
  :global(.rt-dialog.top) { top: var(--dialog-top); transform: translateX(-50%); animation-name: rt-rise-top; }
  :global(.rt-dialog.sm) { width: min(calc(100vw - 48px), 400px); }
  :global(.rt-dialog.lg) { width: min(calc(100vw - 48px), 720px); }
  :global(.rt-dialog-head) { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); padding: var(--s-5) var(--s-5) 0; }
  :global(.rt-dialog-title) { margin: 0; font-size: var(--fs-16); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); }
  :global(.rt-dialog-x) {
    display: inline-flex; align-items: center; justify-content: center; width: 24px; height: 24px; padding: 0;
    border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-2); cursor: pointer;
  }
  :global(.rt-dialog-x:hover) { background: var(--bg-4); color: var(--text-1); }
  :global(.rt-dialog-desc) { margin: var(--s-2) var(--s-5) 0; color: var(--text-2); }
  :global(.rt-dialog-body) { padding: var(--s-5); overflow: auto; min-height: 0; }
  :global(.rt-dialog-foot) { display: flex; justify-content: flex-end; gap: var(--s-3); padding: var(--s-4) var(--s-5); border-top: 1px solid var(--border-subtle); }
  :global(.rt-sr-only) { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  @keyframes -global-rt-fade { from { opacity: 0; } }
  @keyframes -global-rt-rise { from { opacity: 0; transform: translate(-50%, calc(-50% + 4px)); } }
  @keyframes -global-rt-rise-top { from { opacity: 0; transform: translate(-50%, 4px); } }
</style>
