<!-- Why a job is safe to leave running. Every line is backed by DESIGN 19.1: C-9 (own branch, keep only what passes,
     restore to the last good commit, discard is deleting the branch) and C-3 (allowed commands, secrets). -->
<script lang="ts">
  import { untrack } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let { branch, compact = false, ended = false }: { branch: string; compact?: boolean; ended?: boolean } = $props();
  // Starts open in the wizard, folded on a job page; the person toggles it after that.
  let open = $state(untrack(() => !compact));
</script>

<div class="safe" class:compact data-testid="safety-card">
  <button class="top" aria-expanded={open} onclick={() => (open = !open)} disabled={!compact}>
    <ShieldCheck size={15} aria-hidden="true" />
    {#if ended}<span>The work is on its own branch, <code>{branch}</code>. Your main branch was not touched.</span>{:else}<span>Safe to leave running. It works on its own branch, <code>{branch}</code>.</span>{/if}
    {#if compact}<ChevronRight size={13} class={open ? "chev open" : "chev"} aria-hidden="true" />{/if}
  </button>
  {#if open}
    <ul>
      <li>Your main branch is not touched. You merge the work when you are happy with it.</li>
      <li>Only steps that pass their check are kept. A failed step is undone back to the last good commit.</li>
      <li>Agents may run only the commands you allowed. <button class="link" onclick={() => app.open("settings")}>Allowed commands</button></li>
      <li>Secret files are off limits, and anything that looks like a secret is hidden before it is stored.</li>
      <li>Throwing the whole job away means deleting that one branch.</li>
    </ul>
  {/if}
</div>

<style>
  .safe { display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); font-size: var(--fs-12); color: var(--text-2); }
  .safe.compact { padding: var(--s-1) var(--s-3); border: 0; border-radius: 0; background: none; }
  .top { display: flex; align-items: center; gap: var(--s-2); border: 0; background: none; padding: 0; font: inherit; color: var(--text-2); text-align: left; cursor: pointer; }
  .top:disabled { cursor: default; color: var(--text-1); }
  .top :global(svg:first-child) { color: var(--success); flex: none; }
  .top:focus-visible, .link:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .top :global(.chev) { color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }
  .top :global(.chev.open) { transform: rotate(90deg); }
  code { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-1); }
  ul { margin: 0; padding: 0 0 0 22px; display: flex; flex-direction: column; gap: 3px; line-height: var(--lh-ui); }
  .link { border: 0; background: none; padding: 0; font: inherit; color: var(--text-1); text-decoration: underline; text-decoration-color: var(--border-strong); text-underline-offset: 3px; cursor: pointer; }
</style>
