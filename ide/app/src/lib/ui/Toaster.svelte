<!-- The toast region. Mounted once by the shell. -->
<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Info from "@lucide/svelte/icons/info";
  import { dismiss, pauseToasts, resumeToasts, toasts } from "./toast.svelte";
</script>

<section class="region" aria-label="Notifications" aria-live="polite" onpointerenter={pauseToasts} onpointerleave={resumeToasts}>
  {#each toasts.items as t (t.id)}
    <div class="toast {t.kind}" role={t.kind === "danger" ? "alert" : "status"} data-testid="toast">
      <span class="ic">
        {#if t.kind === "success"}<CircleCheck size={16} aria-hidden="true" />
        {:else if t.kind === "danger"}<CircleAlert size={16} aria-hidden="true" />
        {:else}<Info size={16} aria-hidden="true" />{/if}
      </span>
      <div class="body">
        <p class="title">{t.title}</p>
        {#if t.description}<p class="desc">{t.description}</p>{/if}
      </div>
      {#if t.action}
        <button type="button" class="act" data-testid={t.testid} onclick={() => { t.action?.run(); dismiss(t.id); }}>{t.action.label}</button>
      {/if}
      <button type="button" class="x" aria-label="Dismiss" onclick={() => dismiss(t.id)}><X size={14} /></button>
    </div>
  {/each}
</section>

<style>
  .region {
    position: fixed;
    right: var(--s-5);
    bottom: calc(var(--statusbar-height) + var(--s-4));
    z-index: 70;
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    width: min(380px, calc(100vw - 32px));
    pointer-events: none;
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    gap: var(--s-3);
    padding: var(--s-3) var(--s-3) var(--s-3) var(--s-4);
    background: var(--bg-3);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-overlay);
    animation: in var(--dur-base) var(--ease-out);
  }
  @keyframes in { from { opacity: 0; transform: translateY(4px); } }
  .ic { display: flex; padding-top: 2px; color: var(--text-2); }
  .success .ic { color: var(--success); }
  .danger .ic { color: var(--danger); }
  .body { flex: 1; min-width: 0; padding-top: 1px; }
  p { margin: 0; overflow-wrap: anywhere; }
  .title { color: var(--text-1); font-weight: var(--w-medium); }
  .desc { margin-top: 2px; color: var(--text-2); font-size: var(--fs-12); }
  .act {
    flex: none; height: 24px; padding: 0 var(--s-3); border-radius: var(--radius-sm); border: 1px solid var(--border-strong);
    background: var(--bg-4); color: var(--text-1); font-weight: var(--w-medium); font-size: var(--fs-12); cursor: pointer;
  }
  .act:hover { border-color: var(--border-control); }
  .x { flex: none; display: flex; align-items: center; justify-content: center; width: 24px; height: 24px; padding: 0; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-3); cursor: pointer; }
  .x:hover { background: var(--bg-4); color: var(--text-1); }
</style>
