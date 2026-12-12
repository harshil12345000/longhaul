<!-- One milestone of the chat's job in the transcript: Kept (Prove it: the stored failing output, then the passing
     one; Rewind), Thrown away (the plain reason and the failing output), Needs you (answer buttons), a course
     correction the person sent, and the morning card (one sentence, Keep, Open a PR, Throw it away). -->
<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleHelp from "@lucide/svelte/icons/circle-help";
  import Navigation from "@lucide/svelte/icons/navigation";
  import Sunrise from "@lucide/svelte/icons/sunrise";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import { Button, toast } from "../../lib/ui";
  import { prefs } from "../../lib/state/prefs.svelte";
  import type { Job } from "../../lib/state/jobs.svelte";
  import type { RunDigest } from "../../lib/ipc/gen";
  import EndBar from "../files/EndBar.svelte";
  import { costWords, morningSentence, type JobCard } from "./lh.logic";
  import { jobs } from "../../lib/state/jobs.svelte";
  import { rejectedClaims } from "../../lib/state/jobs.logic";
  import { hhmm } from "../job/job.logic";
  import type { ChatTab } from "./chat.svelte";

  let { tab, job, card, digest, files, onrewind }: {
    tab: ChatTab; job: Job; card: Exclude<JobCard, { kind: "plan" }>; digest: RunDigest | null; files: string[];
    onrewind: (c: Extract<JobCard, { kind: "kept" }>) => void;
  } = $props();

  let proving = $state(false);
  let answering = $state<string | null>(null);
  let kept = $state(false);
  const when = $derived(card.at > 1e12 ? hhmm(card.at) : "");
  const caught = $derived(card.kind === "morning" ? rejectedClaims(jobs.records(job.run)) : 0);

  async function answer(c: Extract<JobCard, { kind: "needs" }>, option: string | null) {
    answering = option ?? "accept";
    await tab.answerCard(c.card, option ? { type: "pick", option } : { type: "accept" });
    answering = null;
  }
  function keep() {
    kept = true;
    toast({ kind: "success", title: "Kept", description: `The work stays on ${job.branch}. Merge it when you are ready.` });
  }
</script>

{#if card.kind === "kept"}
  <section class="m kept" data-testid="milestone-card" data-kind="kept">
    <div class="h">
      <span class="ic ok"><Check size={13} aria-hidden="true" /></span>
      <span class="t"><b>Kept:</b> {card.title}</span>
      {#if when}<span class="time">{when}</span>{/if}
    </div>
    <div class="facts" data-testid="milestone-facts">
      <span class="fact"><span class="fl">The model said done</span></span>
      <span class="fact ok"><Check size={11} aria-hidden="true" /><span class="fl">Check passed</span><code title={card.check}>{card.check}</code></span>
    </div>
    <p class="sub">Kept: {card.files.length} {card.files.length === 1 ? "file" : "files"} changed. The model could not edit this check.</p>
    <div class="acts">
      <button type="button" class="link" aria-expanded={proving} data-testid="milestone-prove" onclick={() => (proving = !proving)}><ChevronRight size={11} aria-hidden="true" class={proving ? "rot" : ""} />Prove it</button>
      <button type="button" class="link" data-testid="milestone-rewind" disabled={job.live && tab.lhBusy === "rewind"} onclick={() => onrewind(card)}><RotateCcw size={11} aria-hidden="true" />Rewind to before this</button>
      <button type="button" class="link" onclick={() => tab.openJob(card.oid)}><PanelRight size={11} aria-hidden="true" />Details</button>
    </div>
    {#if proving}
      <div class="proof" data-testid="milestone-proof">
        <p class="pl bad">Before the work, the check failed{card.proof.beforeExit !== null ? ` (exit ${card.proof.beforeExit})` : ""}:</p>
        <pre class="out">{card.proof.before ?? "The failing output was not stored for this check."}</pre>
        <p class="pl good">After it, the check passed{card.proof.afterExit !== null ? ` (exit ${card.proof.afterExit})` : ""}:</p>
        <pre class="out">{card.proof.after ?? "The passing output was not stored."}</pre>
      </div>
    {/if}
  </section>
{:else if card.kind === "thrown"}
  <section class="m thrown" data-testid="milestone-card" data-kind="thrown">
    <div class="h">
      <span class="ic warn"><Undo2 size={13} aria-hidden="true" /></span>
      <span class="t"><b>Thrown away:</b> {card.title}</span>
      {#if when}<span class="time">{when}</span>{/if}
    </div>
    <div class="facts" data-testid="milestone-facts">
      <span class="fact muted"><s class="fl">The model said done</s></span>
      <span class="fact bad"><Undo2 size={11} aria-hidden="true" /><span class="fl">Check failed:</span><span class="why">{card.reason}</span></span>
    </div>
    <p class="sub">Not kept. Your code is back at the last good step, and the job tries again.</p>
    {#if card.failing}
      <div class="acts"><button type="button" class="link" aria-expanded={proving} onclick={() => (proving = !proving)}><ChevronRight size={11} aria-hidden="true" class={proving ? "rot" : ""} />Show the failing check</button></div>
      {#if proving}<pre class="out">{card.failing}</pre>{/if}
    {/if}
  </section>
{:else if card.kind === "needs"}
  <section class="m needs" data-testid="needs-card">
    <div class="h">
      <span class="ic ask"><CircleHelp size={13} aria-hidden="true" /></span>
      <span class="t"><b>{card.waitingOk ? "Waiting for your OK:" : "Needs you:"}</b> {card.card.title}</span>
      {#if when}<span class="time">{when}</span>{/if}
    </div>
    {#if card.card.detail}<p class="sub">{card.card.detail}</p>{/if}
    <div class="acts">
      {#if card.card.options.length}
        {#each card.card.options.slice(0, 4) as o (o.id)}
          <Button size="sm" variant={o.id === card.card.options[0].id ? "primary" : "secondary"} data-testid="needs-answer" loading={answering === o.id} disabled={!!answering} onclick={() => answer(card, o.id)}>{o.label}</Button>
        {/each}
      {:else}
        <Button size="sm" variant="primary" data-testid="needs-answer" loading={answering === "accept"} disabled={!!answering} onclick={() => answer(card, null)}>{card.waitingOk ? "Looks good" : "OK"}</Button>
      {/if}
    </div>
  </section>
{:else if card.kind === "steer"}
  <section class="m steer" data-testid="steer-card">
    <div class="h">
      <span class="ic"><Navigation size={12} aria-hidden="true" /></span>
      <span class="t"><b>Course correction</b> sent to the job</span>
      {#if when}<span class="time">{when}</span>{/if}
    </div>
    <p class="quote">{card.text}</p>
    <p class="sub">The job reads it before its next step. Nothing it already kept changes.</p>
  </section>
{:else if card.kind === "morning"}
  {@const money = prefs.advanced}
  <section class="m morning" data-testid="morning-card">
    <div class="h">
      <span class="ic sun"><Sunrise size={14} aria-hidden="true" /></span>
      <span class="t"><b>{job.status === "stopped" ? "The job stopped" : "The job is done"}</b></span>
      {#if when}<span class="time">{when}</span>{/if}
    </div>
    <p class="sentence" data-testid="morning-sentence">{morningSentence(job, costWords(digest?.actuals ?? null, money))}</p>
    {#if caught > 0}<p class="sub flush" data-testid="false-done">{caught} false done caught: the model said a task was done, its check said no, and that work was not kept.</p>{/if}
    <div class="acts end">
      <Button size="sm" variant={kept ? "secondary" : "primary"} data-testid="morning-keep" disabled={kept} onclick={keep}>{kept ? "Kept" : "Keep"}</Button>
      <div class="endbar"><EndBar root={job.repoPath} branch={job.branch} paths={files} /></div>
    </div>
  </section>
{/if}

<style>
  .m { display: flex; flex-direction: column; gap: var(--s-1); margin: var(--s-2) 0; padding: var(--s-2) var(--s-3); border-radius: var(--radius-md); border: 1px solid var(--border-subtle); background: var(--bg-2); min-width: 0; }
  .m.needs { border-color: color-mix(in oklch, var(--warn) 45%, var(--border-subtle)); }
  .m.morning { gap: var(--s-2); padding: var(--s-3) var(--s-4); border-color: var(--border-strong); box-shadow: var(--highlight-top); }
  .m.steer { background: none; border-style: dashed; }
  .h { display: flex; align-items: center; gap: var(--s-2); min-width: 0; }
  .ic { display: inline-grid; place-items: center; width: 20px; height: 20px; border-radius: 50%; background: var(--bg-3); color: var(--text-2); flex: none; }
  .ic.ok { color: var(--success); background: color-mix(in oklch, var(--success) 14%, var(--bg-3)); }
  .ic.warn { color: var(--warn); background: color-mix(in oklch, var(--warn) 14%, var(--bg-3)); }
  .ic.ask { color: var(--warn); }
  .ic.sun { color: var(--accent); }
  .t { flex: 1; min-width: 0; font-size: var(--fs-13); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .t b { font-weight: var(--w-medium); }
  .time { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); flex: none; }
  .sub { margin: 0 0 0 28px; color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-prose); }
  .quote { margin: 0 0 0 28px; color: var(--text-1); font-size: var(--fs-13); line-height: var(--lh-prose); white-space: pre-wrap; overflow-wrap: anywhere; }
  .facts { display: flex; flex-wrap: wrap; gap: var(--s-2); margin-left: 28px; min-width: 0; }
  .fact { display: inline-flex; align-items: center; gap: 4px; min-width: 0; max-width: 100%; min-height: 22px; padding: 0 var(--s-2); border-radius: var(--radius-sm); background: var(--bg-3); font-size: var(--fs-12); color: var(--text-2); }
  .fact.ok { color: var(--success); }
  .fact.ok .fl, .fact.bad .fl { color: var(--text-1); }
  .fact.bad { color: var(--danger); }
  .fact.muted { background: none; border: 1px dashed var(--border-subtle); }
  .fact.muted s { color: var(--text-3); }
  .fact .fl { white-space: nowrap; flex: none; }
  .fact code { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .fact .why { color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .sub.flush { margin-left: 0; }
  .sentence { margin: 0; color: var(--text-1); font-size: var(--fs-14); line-height: var(--lh-prose); }
  .acts { display: flex; align-items: center; gap: var(--s-2); flex-wrap: wrap; margin-left: 28px; }
  .acts.end { margin-left: 0; }
  .endbar { flex: 1; min-width: 0; }
  .link { display: inline-flex; align-items: center; gap: 4px; border: 0; background: none; padding: 2px 6px; font: inherit; font-size: var(--fs-12); color: var(--text-2); cursor: pointer; border-radius: var(--radius-xs); }
  .link:hover:not(:disabled) { color: var(--text-1); background: var(--bg-3); }
  .link:disabled { color: var(--text-disabled); cursor: default; }
  .link:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .link :global(.rot) { transform: rotate(90deg); }
  .proof { display: flex; flex-direction: column; gap: var(--s-1); margin-left: 28px; }
  .pl { margin: var(--s-1) 0 0; font-size: var(--fs-12); }
  .pl.bad { color: var(--danger); }
  .pl.good { color: var(--success); }
  .out { margin: 0; padding: var(--s-2) var(--s-3); max-height: 180px; overflow: auto; border-radius: var(--radius-sm); background: var(--bg-1); border: 1px solid var(--border-subtle); font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); white-space: pre-wrap; overflow-wrap: anywhere; }
  .thrown .out { margin-left: 28px; }
</style>
