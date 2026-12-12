<!-- The Expand view of one job (deep link #runs, ?run=<id>#runs, or #runs?run=<id> once the shell routes it): the
     same JobPanel as the chat's Job tab, full width, with the job header and the plan gate, and a way back to the
     chat that owns the job. There is no job list here (the Jobs filter in the sidebar is the overview) and no
     new job wizard (a job starts from the plan card in a chat). -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import { jobs } from "../../lib/state/jobs.svelte";
  import { viewById } from "../../lib/shell/registry";
  import { Button, EmptyState, Skeleton, Switch } from "../../lib/ui";
  import { advanced } from "../job/advanced.svelte";
  import { runs } from "../job/store.svelte";
  import JobPanel from "../job/JobPanel.svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import MessageSquare from "@lucide/svelte/icons/message-square";

  /** The run named in the address: `?run=` before the hash, or after it (`#runs?run=`). */
  function runFromUrl(): string | null {
    const q = new URLSearchParams(location.search).get("run");
    if (q) return q;
    const h = location.hash.indexOf("?");
    return h >= 0 ? new URLSearchParams(location.hash.slice(h + 1)).get("run") : null;
  }

  onMount(() => {
    const r = runFromUrl();
    if (r) app.activeRun = r;
  });

  // The job to show: the active run if it is a job of this session, else the live one, else the newest.
  const runId = $derived.by(() => {
    if (app.activeRun) return app.activeRun;
    return (app.runs.find((r) => r.status === "running") ?? app.runs.find((r) => r.status === "paused") ?? app.runs[0])?.run ?? null;
  });
  const chat = $derived(runId ? jobs.chatForJob(runId) : null);
  const failed = $derived(app.bootError ?? (app.kernelState === "offline" ? "The engine is offline." : null));
  const empty = $derived(app.ready && !failed && !runId);
  const visible = $derived(app.activeView === "runs");

  async function backToChat() {
    if (!viewById("chat")) return;
    app.open("chat");
    if (!chat) return;
    // The chat view may mount in this tick: ask for the chat once it listens.
    await tick();
    setTimeout(() => window.dispatchEvent(new CustomEvent("longhaul:open-chat", { detail: { id: chat } })), 0);
  }

  async function retry() {
    runs.error = null;
    if (app.bootError) await app.boot(app.cwd || undefined);
  }
</script>

<div class="runs">
  <div class="bar">
    <button type="button" class="back" onclick={backToChat} data-testid="back-to-chat">
      {#if chat}<ArrowLeft size={14} aria-hidden="true" />Back to the chat{:else}<MessageSquare size={14} aria-hidden="true" />Go to chats{/if}
    </button>
    {#if !advanced.fromPrefs && runId && !failed}<Switch label="Advanced" bind:checked={advanced.local} hint="Show tries, cost and the task graph" />{/if}
  </div>
  {#if failed}
    <EmptyState tone="error" title="The job did not load" body="Longhaul's engine did not answer, so no job is shown. Nothing was changed." data-testid="runs-error">
      {#snippet actions()}<Button variant="primary" onclick={retry}>Try again</Button>{/snippet}
      <p class="detail">{failed}</p>
    </EmptyState>
  {:else if empty}
    <EmptyState title="No job to show" body="A long-horizon job starts in a chat: turn on Long-horizon, ask for a plan and approve it. Its tasks and checks then show in the chat's Job tab and here." data-testid="runs-empty">
      {#snippet actions()}<Button variant="primary" onclick={backToChat}>{#snippet icon()}<MessageSquare size={14} />{/snippet}Go to chats</Button>{/snippet}
    </EmptyState>
  {:else if !runId}
    <div class="loading" aria-busy="true"><Skeleton lines={6} /></div>
  {:else}
    {#key runId}<JobPanel {runId} chatKey={chat ?? ""} full active={visible} />{/key}
  {/if}
</div>

<style>
  .runs { display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; background: var(--bg-1); }
  .runs > :global(.empty) { flex: 1; }
  .bar { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); min-height: 40px; padding: var(--s-1) var(--s-4); border-bottom: 1px solid var(--border-subtle); flex: none; }
  .back { display: inline-flex; align-items: center; gap: var(--s-2); height: 28px; padding: 0 var(--s-2); margin-left: calc(-1 * var(--s-2)); border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-2); font: inherit; font-size: var(--fs-13); cursor: pointer; }
  .back:hover { background: var(--bg-3); color: var(--text-1); }
  .back:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .detail { margin: 0; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .loading { padding: var(--s-6); flex: 1; }
</style>
