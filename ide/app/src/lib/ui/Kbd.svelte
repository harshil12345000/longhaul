<!-- Keyboard hint. `keys` is "Ctrl+K" or "Ctrl+Shift+Space"; each key gets its own cap. -->
<script lang="ts">
  import { keyLabel } from "./keys";
  interface Props {
    keys: string;
    /** Flash as pressed, for example when the shortcut just fired. */
    pressed?: boolean;
    size?: "sm" | "md";
  }
  let { keys, pressed = false, size = "md" }: Props = $props();
  const parts = $derived(keys.split("+").filter(Boolean).map(keyLabel));
</script>

<span class="kbd-group {size}" aria-label={keys}>
  {#each parts as p, i (i)}<kbd class:pressed>{p}</kbd>{/each}
</span>

<style>
  .kbd-group { display: inline-flex; gap: 2px; align-items: center; flex: none; }
  kbd {
    font-family: var(--font-mono);
    font-size: var(--fs-11);
    line-height: 1;
    min-width: 18px;
    height: 18px;
    padding: 0 var(--s-1);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-2);
    background: var(--bg-3);
    border: 1px solid var(--border-subtle);
    border-bottom-width: 2px;
    border-radius: var(--radius-xs);
    transition: background var(--dur-instant) var(--ease-out);
  }
  .sm kbd { min-width: 16px; height: 16px; font-size: 10px; }
  kbd.pressed { background: var(--accent-wash); color: var(--text-1); border-color: var(--accent); }
</style>
