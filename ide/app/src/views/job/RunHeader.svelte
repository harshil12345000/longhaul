<!-- The job header: goal, plain status, progress, one big button (Pause, Resume or Approve plan), Budget and Usage.
     Advanced adds the job id, branch, tokens, course corrections and blocked actions. -->
<script lang="ts">
  import type { RunView } from "../../lib/ipc/gen";
  import { app } from "../../lib/state/app.svelte";
  import { jobs, needsWords } from "../../lib/state/jobs.svelte";
  import { kernel } from "../../lib/ipc/api";
  import { Button, Meter, StatusGlyph, Tooltip, toast } from "../../lib/ui";
  import { RUN_GLYPH } from "../../lib/shell/runStatus";
  import { formatReset, pickSample, providerName } from "../../lib/shell/quota.logic";
  import { fmtTokens, fuelParts, planReady, progress, shortHash } from "./job.logic";
  import { runs } from "./store.svelte";
  import { advanced } from "./advanced.svelte";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import Check from "@lucide/svelte/icons/check";
  import Users from "@lucide/svelte/icons/users";

  let { view }: { view: RunView } = $props();
  const s = $derived(view.summary);
  // Recomputed whenever the job changes (no timer): reset times are coarse ("resets at 14:32").
  const nowS = $derived(view.last_seq >= 0 ? Math.floor(Date.now() / 1000) : 0);
  const fuel = $derived(fuelParts(view.fuel, view.config?.caps ?? null));
  const steps = $derived(fuel.find((f) => f.key === "episodes"));
  const p = $derived(progress(view.obligations));
  // The numbers in words come from the jobs store, so they match the rail badge, the sidebar and the digest.
  const job = $derived(jobs.byRun(view.summary.run));
  const words = $derived(job ? { done: job.done, total: job.total, waiting: job.waitingOk, needsYou: job.needsYou } : p);
  const replay = $derived(runs.isReplay);
  const planning = $derived(!replay && (s.status === "draft" || s.status === "plan_review" || s.status === "ready"));
  const gate = $derived(planReady(view.obligations));
  let busy = $state(false);

  const WORDS: Record<string, string> = {
    draft: "Writing the plan", plan_review: "Plan waiting for your OK", ready: "Ready to start", running: "Working", paused: "Paused", stopped: "Stopped", finished: "Finished",
  };

  async function primary() {
    busy = true;
    try {
      if (planning) {
        await kernel.command({ type: "approve_plan", run: s.run });
        await kernel.command({ type: "start", run: s.run });
        toast({ kind: "success", title: "The job started", description: "It keeps only the steps that pass their checks." });
      } else if (s.status === "running") await kernel.command({ type: "pause", run: s.run, reason: "Paused by you" });
      else await kernel.command({ type: "resume", run: s.run });
    } catch (e) {
      toast({ kind: "danger", title: "Nothing changed", description: e instanceof Error ? e.message : String(e) });
    } finally {
      busy = false;
    }
  }
  const showPrimary = $derived(!replay && (planning || s.status === "running" || s.status === "paused"));
</script>

<header class="head">
  <div class="row1">
    <span class="glyph"><StatusGlyph status={replay ? "parked" : RUN_GLYPH[s.status]} size={16} label="" /></span>
    <div class="title">
      <h2 title={s.goal}>{s.goal}</h2>
      <p class="sub">
        <span class="state">{replay ? "Recorded job" : WORDS[s.status]}</span>
        {#if advanced.on}<span class="mono">{s.run}</span><span class="mono">{s.branch} · {shortHash(s.head_commit)}</span>{/if}
      </p>
    </div>
    <div class="actions">
      <Button variant="ghost" onclick={() => app.open("parley")} data-testid="open-team">{#snippet icon()}<Users size={14} />{/snippet}Team</Button>
      {#if showPrimary}
        <Button
          variant="primary"
          size="lg"
          loading={busy}
          disabled={planning && !gate.ready}
          onclick={primary}
          title={planning && !gate.ready ? "Every task needs a working check first" : undefined}
          data-testid={planning ? "approve-plan" : "job-primary"}
        >
          {#snippet icon()}{#if planning}<Check size={16} />{:else if s.status === "running"}<Pause size={16} />{:else}<Play size={16} />{/if}{/snippet}
          {planning ? "Approve plan" : s.status === "running" ? "Pause" : "Resume"}
        </Button>
      {/if}
    </div>
  </div>

  {#if !planning && p.total}
    <div class="progress" role="group" aria-label="Progress">
      <div class="track" aria-hidden="true">
        <span class="done" style:width="{(p.done / p.total) * 100}%"></span>
        <span class="wait" style:width="{(p.waiting / p.total) * 100}%"></span>
      </div>
      <p>
        <b>{words.done} of {words.total}</b> tasks done and checked{#if words.waiting} · {words.waiting} waiting for your OK{/if}{#if words.needsYou} · <span class="needs">{needsWords(words.needsYou)}</span>{/if}
      </p>
    </div>
  {/if}

  <div class="stats">
    <div class="group" data-testid="fuel-meter" role="group" aria-label="Budget">
      <span class="k">Budget</span>
      {#if steps}
        <Tooltip text="The job stops before it uses more than this. You can only lower it while it runs.">
          {#snippet trigger(props)}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (focusable so the tooltip opens from the keyboard) -->
            <span {...props} class="stat" tabindex="0" role="group" aria-label="Budget used">
              <Meter value={steps.max ? steps.used / steps.max : 0} width={56} label="Steps used" />
              <span class="v">{steps.used} of {steps.max} steps</span>
            </span>
          {/snippet}
        </Tooltip>
        {#if advanced.on}
          {#each fuel.filter((f) => f.key !== "episodes") as f (f.key)}
            <span class="stat adv"><span class="k">{f.label}</span><span class="v">{f.text}</span></span>
          {/each}
        {/if}
      {:else}
        <span class="dim">Set when you approve the plan</span>
      {/if}
    </div>

    <div class="group" data-testid="quota-pills" role="group" aria-label="Usage">
      <span class="k">Usage</span>
      {#each app.providers as pr (pr.provider)}
        {@const q = pickSample(pr.quota)}
        {@const pct = q?.utilization != null ? Math.round(Math.max(0, Math.min(1, 1 - q.utilization)) * 100) : null}
        {@const est = q?.source === "estimated"}
        {@const paused = pr.health.type === "paused"}
        <Tooltip text={pr.health.type === "paused" ? pr.health.reason : `${est ? "Estimated" : "Measured"} use of your ${providerName(pr.provider)} plan${q?.resets_at ? `, ${formatReset(q.resets_at, nowS).text}` : ""}`}>
          {#snippet trigger(props)}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (focusable so the tooltip opens from the keyboard) -->
            <span {...props} class="stat" tabindex="0" role="group" aria-label="{providerName(pr.provider)} usage">
              {#if paused}<StatusGlyph status="quota" size={12} label="" />{/if}
              <span class="name">{providerName(pr.provider)}</span>
              {#if pr.health.type === "missing"}<span class="dim">not found</span>
              {:else if pr.health.type === "needs_login"}<span class="dim">sign in needed</span>
              {:else if pct !== null}
                <Meter value={pct / 100} tone="neutral" estimated={est} width={40} label="{providerName(pr.provider)} usage left" />
                <span class="v">{est ? "~" : ""}{pct}% left</span>
                {#if paused}<span class="waiting">waiting for reset</span>{/if}
              {/if}
            </span>
          {/snippet}
        </Tooltip>
      {:else}
        <span class="dim">No AI provider connected yet</span>
      {/each}
    </div>

    {#if advanced.on}
      <div class="group adv" role="group" aria-label="Details">
        <span class="stat"><span class="k">Tokens</span><span class="v">{view.fuel ? fmtTokens((view.config?.caps.max_tokens ?? 0) - view.fuel.tokens_left) : "0"}</span></span>
        {#if view.violations}<span class="stat" title="Unsafe actions Longhaul stopped"><span class="k">Blocked actions</span><span class="v">{view.violations}</span></span>{/if}
      </div>
    {/if}
  </div>
</header>

<style>
  .head { display: flex; flex-direction: column; gap: var(--s-3); padding: var(--s-4) var(--s-5); border-bottom: 1px solid var(--border-subtle); flex: none; }
  .row1 { display: flex; align-items: center; gap: var(--s-3); min-width: 0; }
  .glyph { display: flex; flex: none; align-self: flex-start; padding-top: 3px; }
  .title { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  h2 { margin: 0; font-size: var(--fs-16); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); line-height: var(--lh-tight); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub { margin: 0; display: flex; gap: var(--s-3); flex-wrap: wrap; font-size: var(--fs-12); color: var(--text-3); }
  .state { color: var(--text-2); }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); }
  .actions { display: flex; align-items: center; gap: var(--s-2); flex: none; }
  .progress { display: flex; flex-direction: column; gap: var(--s-2); }
  .track { display: flex; height: 6px; border-radius: 3px; background: var(--bg-4); overflow: hidden; }
  .track .done { background: var(--success); transition: width var(--dur-slow) var(--ease-out); }
  .track .wait { background: var(--warn); opacity: 0.7; }
  .progress p { margin: 0; font-size: var(--fs-12); color: var(--text-2); }
  .progress b { color: var(--text-1); font-weight: var(--w-medium); }
  .needs { color: var(--warn); }
  .stats { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2) var(--s-6); font-size: var(--fs-12); }
  .group { display: flex; align-items: center; gap: var(--s-1) var(--s-3); flex-wrap: wrap; min-width: 0; }
  .stat { display: inline-flex; align-items: center; gap: var(--s-2); height: 22px; padding: 0 var(--s-1); border-radius: var(--radius-xs); white-space: nowrap; }
  .stat:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .k { color: var(--text-3); }
  .name { color: var(--text-2); }
  .v { color: var(--text-1); font-variant-numeric: tabular-nums; }
  .dim { color: var(--text-3); }
  .waiting { color: var(--info); }
</style>
