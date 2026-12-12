<!-- Team (was Parley): the full page for the active Autopilot job. The same TeamPane sits in a chat's right panel. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import { Button, EmptyState, Skeleton } from "../../lib/ui";
  import { runs } from "../job/store.svelte";
  import { openAsk } from "./parley.logic";
  import TeamPane from "./TeamPane.svelte";
  import Users from "@lucide/svelte/icons/users";

  const view = $derived(app.runView && app.runView.summary.run === app.activeRun ? app.runView : null);
  const failed = $derived(app.bootError ?? (app.kernelState === "offline" ? "The engine is offline." : runs.error));
  const empty = $derived(app.ready && !failed && (view ? view.threads.length === 0 && view.steering.length === 0 && view.episodes.length === 0 : app.runs.length === 0));
  const asks = $derived(view ? view.threads.filter((t) => openAsk(t)).length : 0);

  onMount(() => {
    void runs.ensure();
  });
  $effect(() => {
    if (app.ready && app.runs.length && !view && !runs.loading && !failed) void runs.ensure();
  });
  $effect(() => {
    const n = asks;
    untrack(() => {
      if ((app.badges.parley ?? 0) !== n) app.setBadge("parley", n);
    });
  });
</script>

<div class="page">
  <header class="head">
    <h1>Team</h1>
    <p>Your agents work as a team. Here is who is doing what and what they say to each other.</p>
    {#if view}<p class="job">Job: <button class="link" onclick={() => app.open("runs")}>{view.summary.goal}</button></p>{/if}
  </header>
  {#if failed}
    <EmptyState tone="error" title="The team did not load" body="Longhaul's engine did not answer, so no messages are shown. Nothing was changed." data-testid="parley-error">
      {#snippet actions()}<Button variant="primary" onclick={() => runs.ensure()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if empty}
    <EmptyState title="No team at work yet" body="When you start an Autopilot job, its planner, builder and reviewer show up here, with everything they say to each other." data-testid="parley-empty">
      {#snippet icon()}<Users size={32} strokeWidth={1.5} aria-hidden="true" />{/snippet}
      {#snippet actions()}<Button onclick={() => runs.openDemo()}>Replay an example job</Button>{/snippet}
    </EmptyState>
  {:else if !view}
    <div class="loading"><Skeleton lines={6} /></div>
  {:else}
    {#if runs.isReplay}<div class="banner" role="status">Replaying a recorded job. Answering and sending are off.</div>{/if}
    <TeamPane scope={view.summary.run} />
  {/if}
</div>

<style>
  .page { display: flex; flex-direction: column; flex: 1; min-height: 0; background: var(--bg-1); }
  .head { padding: var(--s-4) var(--s-5) var(--s-3); border-bottom: 1px solid var(--border-subtle); flex: none; }
  h1 { margin: 0; font-size: var(--fs-20); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); }
  .head p { margin: 2px 0 0; color: var(--text-2); font-size: var(--fs-13); }
  .head .job { color: var(--text-3); font-size: var(--fs-12); margin-top: var(--s-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .link { border: 0; background: none; padding: 0; font: inherit; color: var(--text-2); text-decoration: underline; text-decoration-color: var(--border-strong); text-underline-offset: 3px; cursor: pointer; }
  .link:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .page > :global(.empty) { flex: 1; }
  .loading { padding: var(--s-6); }
  .banner { padding: var(--s-2) var(--s-5); background: var(--bg-2); border-bottom: 1px solid var(--border-subtle); font-size: var(--fs-12); color: var(--text-2); flex: none; }
</style>
