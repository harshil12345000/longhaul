<!-- The plan card in a long-horizon chat.
     Proposal (a Plan turn, no job yet): the plan, one plain line on its size and two offers, "Just do it" (the chat
     builds it now) and "Run as a checked job"; which one leads follows the sizing rule (lh.logic.ts `sizing`), with an
     "I'll be away" toggle as one of its signs. Long-horizon on by default means plan first, with the offer.
     Review (a draft job): the checks first, each "Not run yet" (the exact command with Show advanced detail), then
     the tasks, budget, branch and Safety card. "Test the checks" runs each one on the current code (nothing starts);
     each turns green, amber or red. An amber or red check offers Fix the check, Skip this task or Run anyway.
     "Approve and start" is enabled only when every check is green or waived. Approved: one line. -->
<script lang="ts">
  import Moon from "@lucide/svelte/icons/moon";
  import Check from "@lucide/svelte/icons/check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import { Button, Spinner } from "../../lib/ui";
  import { jobs, type Job } from "../../lib/state/jobs.svelte";
  import { prefs } from "../../lib/state/prefs.svelte";
  import type { RunDigest, RunView } from "../../lib/ipc/gen";
  import { checkDetail, checkWords, worstCase } from "../job/job.logic";
  import SafetyCard from "../job/SafetyCard.svelte";
  import PlanGate from "../job/PlanGate.svelte";
  import {
    budgetWords, canApprove, checkName, checkState, CHECK_WORDS, isBlocking, planEstimate, planFiles, planOfTurnStrict, planSteps, sizing,
    type CheckState, type PlanStage,
  } from "./lh.logic";
  import { chats, type ChatTab } from "./chat.svelte";

  let { tab, job, stage, turnKey, view, digest }: {
    tab: ChatTab; job: Job | null; stage: PlanStage; turnKey: string | null; view: RunView | null; digest: RunDigest | null;
  } = $props();

  const plan = $derived(turnKey ? planOfTurnStrict(tab.state.items, turnKey) : "");
  const steps = $derived(planSteps(plan, 12));
  const size = $derived(sizing({ tasks: steps.length, files: planFiles(plan), estimateMin: planEstimate(plan), away: tab.away, hasTests: chats.hasTests(tab.cwd) }));

  const obs = $derived(view?.obligations ?? []);
  const budget = $derived(budgetWords(view ? worstCase(view.bound, view.config?.caps ?? null) : null));
  const records = $derived(job ? jobs.records(job.run) : []);
  const rows = $derived(obs.map((o) => {
    const ob = o.obligation;
    const rec = records.find((r) => r.event.type === "oracle_run" && r.event.oid === ob.id && r.event.phase === "admission");
    const exit = rec && rec.event.type === "oracle_run" ? rec.event.exit_code : undefined;
    const state: CheckState = checkState({ admission: ob.oracle.admission, exit, testing: !!(job && tab.testing[job.run]) });
    const out = digest?.proofs.find((p) => p.oid === ob.id)?.base_output ?? (rec && rec.event.type === "oracle_run" ? rec.event.output : null);
    return { ob, state, out, skipped: ob.status === "parked", waived: tab.waived.has(ob.id) };
  }));
  const untested = $derived(rows.some((r) => !r.skipped && r.state === "not_run"));
  const ready = $derived(canApprove(rows));
  const blocked = $derived(rows.filter((r) => !r.skipped && isBlocking(r.state) && !r.waived));
  let proving = $state<Record<string, boolean>>({});
  let fixing = $state(false);
  const status = $derived(
    untested ? "Nothing runs until you press Test the checks. That only runs the checks; no work starts."
    : rows.some((r) => r.state === "testing") ? "Running each check on your current code…"
    : blocked.length ? `${blocked.length} ${blocked.length === 1 ? "check needs" : "checks need"} you before the job can start.`
    : ready ? "Every check fails today, as it should. Approve to start the job." : "",
  );
</script>

<section class="card" class:folded={stage === "approved"} data-testid="plan-card" data-stage={stage} aria-label="Plan for a long-horizon job">
  <header>
    <Moon size={14} aria-hidden="true" class="moon" />
    <h3>{stage === "approved" ? "Plan approved" : stage === "proposal" ? "Plan ready" : "Plan for a checked job"}</h3>
    {#if job}<code class="branch" title="The job works on its own branch">{job.branch}</code>{/if}
  </header>

  {#if stage === "proposal"}
    <ol class="steps">{#each steps as s, i (i)}<li>{s}</li>{/each}</ol>
    <p class="why" data-testid="plan-size">{size.why}</p>
    <div class="actions">
      <button type="button" class="away" role="switch" aria-checked={tab.away} data-testid="plan-away" onclick={() => (tab.away = !tab.away)}>
        <span class="knob" aria-hidden="true"></span>I'll be away
      </button>
      <span class="grow"></span>
      {#if size.primary === "job"}
        <Button variant="ghost" size="sm" data-testid="plan-just-do-it" onclick={() => turnKey && tab.justDoIt(turnKey)}>Just do it</Button>
        <Button variant="primary" size="sm" data-testid="plan-run-job" loading={tab.lhBusy === "prepare"} onclick={() => turnKey && tab.prepareJob(turnKey)}>Run as a checked job</Button>
      {:else}
        <Button variant="ghost" size="sm" data-testid="plan-run-job" loading={tab.lhBusy === "prepare"} onclick={() => turnKey && tab.prepareJob(turnKey)}>Run as a checked job</Button>
        <Button variant="primary" size="sm" data-testid="plan-just-do-it" onclick={() => turnKey && tab.justDoIt(turnKey)}>Just do it</Button>
      {/if}
    </div>
    <p class="note">Just do it: Claude makes the change here, now. A checked job writes a check for each step that fails today, keeps only work that makes it pass, and keeps going after you leave.</p>
  {:else if stage === "drafting"}
    <div class="drafting"><Spinner size={16} label="Writing tasks and checks" /><span>Splitting the plan into small tasks, each with a check…</span></div>
  {:else if stage === "review"}
    <p class="lead" data-testid="plan-checks-lead">Done means these checks pass. Longhaul runs each one on your current code first to prove it fails.</p>
    <ol class="tasks">
      {#each rows as r (r.ob.id)}
        <li class="task" data-testid="plan-task" data-state={r.skipped ? "skipped" : r.state}>
          <div class="t1">
            <span class="lk">{checkWords(r.ob.oracle)}</span>
            <span class="plain" title={r.ob.spec}>{r.ob.oracle.kind.type === "command" ? r.ob.spec || r.ob.title : checkDetail(r.ob.oracle)}</span>
            {#if r.skipped}<span class="adm">Skipped</span>
            {:else}
              <span class="adm st-{r.state}" data-testid="check-proof">
                {#if r.state === "fails_now"}<Check size={12} aria-hidden="true" />{:else if r.state === "testing"}<Spinner size={10} label="" />{:else if r.state !== "not_run"}<CircleAlert size={12} aria-hidden="true" />{/if}
                {CHECK_WORDS[r.state]}{#if r.waived && isBlocking(r.state)} · waived{/if}
              </span>
            {/if}
            {#if r.out && r.state !== "not_run" && r.state !== "testing"}
              <button type="button" class="link" aria-expanded={!!proving[r.ob.id]} onclick={() => (proving = { ...proving, [r.ob.id]: !proving[r.ob.id] })}><ChevronRight size={11} aria-hidden="true" class={proving[r.ob.id] ? "rot" : ""} />Prove it</button>
            {/if}
          </div>
          {#if prefs.advanced}<code class="cd" title={checkName(r.ob.oracle.kind)}>{checkName(r.ob.oracle.kind)}</code>{/if}
          {#if proving[r.ob.id] && r.out}<pre class="out" data-testid="plan-proof">{r.out}</pre>{/if}
          {#if !r.skipped && isBlocking(r.state) && !r.waived}
            <div class="fix" data-testid="check-needs">
              <span>{r.state === "could_not_run" ? "This check did not run, so it cannot prove anything." : "This check would call the task done without any work."}</span>
              <Button size="sm" variant="primary" onclick={() => (fixing = !fixing)} aria-expanded={fixing}>Fix the check</Button>
              <Button size="sm" onclick={() => tab.skipTask(r.ob.id)}>Skip this task</Button>
              <Button size="sm" variant="ghost" onclick={() => tab.waive(r.ob.id)}>Run anyway</Button>
            </div>
          {/if}
        </li>
      {/each}
    </ol>
    <div class="tl">
      <span class="tlh">Tasks</span>
      <ol class="steps small">{#each obs as o (o.obligation.id)}<li>{o.obligation.title}</li>{/each}</ol>
      <p class="note">The model's own task list is notes it ticks itself. Here a task counts only when its check passes, and the model cannot edit the check.</p>
    </div>
    <p class="budget">{budget}</p>
    {#if job}<SafetyCard branch={job.branch} compact />{/if}
    {#if fixing && view}<div class="gate"><PlanGate {view} /></div>{/if}
    <div class="actions">
      <span class="aside" aria-live="polite">{status}</span>
      <span class="grow"></span>
      <Button variant="ghost" size="sm" onclick={() => (fixing = !fixing)} aria-expanded={fixing}>{fixing ? "Done editing" : "Edit tasks"}</Button>
      <Button variant="ghost" size="sm" data-testid="plan-discard" loading={tab.lhBusy === "discard"} onclick={() => tab.discardPlan()}>Not now</Button>
      <Button variant={untested ? "primary" : "secondary"} size="sm" data-testid="plan-test-checks" disabled={!obs.length || !!tab.lhBusy || rows.some((r) => r.state === "testing")} loading={tab.lhBusy === "test"} onclick={() => tab.testChecks()}>Test the checks</Button>
      <Button variant="primary" size="sm" data-testid="plan-approve" disabled={!ready || !!tab.lhBusy} loading={tab.lhBusy === "approve"} onclick={() => tab.approveAndStart()}>Approve and start</Button>
    </div>
  {:else if stage === "approved" && job}
    <div class="actions">
      <span class="aside">{obs.length || job.total} tasks, each with a check that failed before the work began. The job keeps going after you leave.</span>
      <span class="grow"></span>
      <Button variant="ghost" size="sm" onclick={() => tab.openJob()}>{#snippet icon()}<PanelRight size={13} />{/snippet}Open job</Button>
    </div>
  {/if}
</section>

<style>
  .card {
    display: flex; flex-direction: column; gap: var(--s-3); margin: var(--s-3) 0 var(--s-4); padding: var(--s-3) var(--s-4);
    border: 1px solid var(--border-strong); border-radius: var(--radius-lg); background: var(--bg-2); box-shadow: var(--highlight-top);
  }
  .card.folded { gap: var(--s-2); padding: var(--s-2) var(--s-3) var(--s-2) var(--s-4); border-color: var(--border-subtle); }
  header { display: flex; align-items: center; gap: var(--s-2); min-width: 0; }
  header :global(.moon) { color: var(--accent); flex: none; }
  h3 { margin: 0; font-size: var(--fs-13); font-weight: var(--w-strong); color: var(--text-1); white-space: nowrap; }
  .branch { margin-left: auto; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .steps { margin: 0; padding-left: var(--s-6); display: flex; flex-direction: column; gap: var(--s-1); color: var(--text-1); font-size: var(--fs-13); line-height: var(--lh-prose); }
  .why { margin: 0; color: var(--text-1); font-size: var(--fs-13); font-weight: var(--w-medium); }
  .lead { margin: 0; color: var(--text-1); font-size: var(--fs-13); font-weight: var(--w-medium); }
  .tl { display: flex; flex-direction: column; gap: var(--s-1); }
  .tlh { font-size: var(--fs-12); color: var(--text-2); font-weight: var(--w-medium); }
  .steps.small { font-size: var(--fs-12); color: var(--text-2); }
  .note, .budget { margin: 0; color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-prose); }
  .actions { display: flex; align-items: center; gap: var(--s-2); flex-wrap: wrap; }
  .grow { flex: 1; }
  .aside { color: var(--text-3); font-size: var(--fs-12); }
  .away { display: inline-flex; align-items: center; gap: var(--s-2); height: 26px; padding: 0 var(--s-2) 0 var(--s-1); border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .away:hover { color: var(--text-1); background: var(--bg-3); }
  .away:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .knob { position: relative; width: 24px; height: 14px; border-radius: 7px; background: var(--bg-4); border: 1px solid var(--border-strong); flex: none; }
  .knob::after { content: ""; position: absolute; top: 1px; left: 1px; width: 10px; height: 10px; border-radius: 50%; background: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }
  .away[aria-checked="true"] { color: var(--text-1); }
  .away[aria-checked="true"] .knob { background: var(--accent-wash); border-color: var(--accent); }
  .away[aria-checked="true"] .knob::after { transform: translateX(10px); background: var(--accent); }
  .drafting { display: flex; align-items: center; gap: var(--s-3); color: var(--text-2); font-size: var(--fs-13); padding: var(--s-2) 0; }
  .tasks { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; border-top: 1px solid var(--border-subtle); }
  .task { display: flex; flex-direction: column; gap: 2px; padding: var(--s-2) 0; border-bottom: 1px solid var(--border-subtle); min-width: 0; }
  .t1 { display: flex; align-items: center; gap: var(--s-2); min-width: 0; }
  .plain { flex: 1; min-width: 0; color: var(--text-1); font-size: var(--fs-13); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .adm { display: inline-flex; align-items: center; gap: 4px; font-size: var(--fs-12); white-space: nowrap; color: var(--text-3); flex: none; }
  .st-fails_now { color: var(--success); }
  .st-already_passes, .st-flaky { color: color-mix(in oklch, var(--warn) 70%, var(--text-1)); }
  .st-could_not_run { color: var(--danger); }
  .lk { font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: var(--radius-xs); padding: 1px 6px; white-space: nowrap; flex: none; }
  .cd { display: block; min-width: 0; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .link { display: inline-flex; align-items: center; gap: 2px; border: 0; background: none; padding: 2px 4px; font: inherit; font-size: var(--fs-12); color: var(--text-2); cursor: pointer; border-radius: var(--radius-xs); flex: none; }
  .link:hover { color: var(--text-1); background: var(--bg-3); }
  .link:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .link :global(.rot) { transform: rotate(90deg); }
  .out { margin: var(--s-1) 0 0; padding: var(--s-2) var(--s-3); max-height: 180px; overflow: auto; border-radius: var(--radius-sm); background: var(--bg-1); border: 1px solid var(--border-subtle); font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); white-space: pre-wrap; overflow-wrap: anywhere; }
  .fix { display: flex; align-items: center; gap: var(--s-2); flex-wrap: wrap; margin-top: var(--s-1); font-size: var(--fs-12); color: var(--text-1); }
  .fix span { flex: 1 1 200px; }
  .gate { display: flex; flex-direction: column; max-height: 420px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); overflow: hidden; background: var(--bg-1); }
</style>
