<!-- One task: what must be true, how it is checked, right now, Prove it; advanced Details tabs (budget, what it saw, check, tries, changes, why next). -->
<script lang="ts">
  import type { EpisodeView, ExitClass, Record as LedgerRecord, RunView } from "../../lib/ipc/gen";
  import { app } from "../../lib/state/app.svelte";
  import { git, kernel } from "../../lib/ipc/api";
  import { Button, Chip, EmptyState, Skeleton, StatusGlyph, Tabs, Why, toast } from "../../lib/ui";
  import { ADMISSION_WORDS, OB_WORDS, admissionState, checkDetail, checkWords, fmtDuration, fmtTokens, obGlyph, shortHash, whyNext } from "./job.logic";
  import { advanced } from "./advanced.svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import { runs } from "./store.svelte";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import FlaskConical from "@lucide/svelte/icons/flask-conical";
  import ProveIt from "./ProveIt.svelte";

  let { view }: { view: RunView } = $props();
  const ov = $derived(view.obligations.find((o) => o.obligation.id === runs.selected) ?? null);
  const ob = $derived(ov?.obligation ?? null);
  const eps = $derived(ob ? view.episodes.filter((e) => e.oid === ob.id) : []);
  const recs = $derived(runs.recordsRun === view.summary.run ? runs.records.filter((r) => r.seq <= view.last_seq) : []);
  const candidates = $derived(whyNext(view.obligations));

  const TABS = [
    { id: "overview", label: "Budget" },
    { id: "closure", label: "What it saw" },
    { id: "oracle", label: "Check" },
    { id: "episodes", label: "Tries" },
    { id: "diff", label: "Changes" },
    { id: "why", label: "Why next", testid: "inspector-why" },
  ];

  $effect(() => {
    if (advanced.on && ["closure", "oracle", "diff"].includes(runs.inspectorTab)) void runs.loadRecords();
  });
  const live = $derived(eps.find((e) => e.state !== "ended") ?? null);
  const lastDone = $derived([...eps].reverse().find((e) => e.state === "ended" && e.summary) ?? null);
  const why = $derived(candidates.findIndex((c) => c.oid === ob?.id));
  let proving = $state(false);
  function prove() {
    proving = !proving;
  }
  const planned = $derived.by(() => {
    if (!ob) return null;
    const eid = eps.find((e) => e.state !== "ended")?.eid ?? ov?.last_episode ?? eps[eps.length - 1]?.eid;
    const r = recs.find((x) => x.event.type === "episode_planned" && x.event.eid === eid);
    return r && r.event.type === "episode_planned" ? { rec: r, ev: r.event } : null;
  });
  const handoff = $derived.by(() => {
    if (!ob) return null;
    const ended = recs.filter((r) => r.event.type === "episode_ended" && eps.some((e) => e.eid === (r.event as { eid: string }).eid));
    for (let i = ended.length - 1; i >= 0; i--) {
      const ev = ended[i].event;
      if (ev.type === "episode_ended" && ev.result?.handoff) return ev.result.handoff;
    }
    return null;
  });
  const inbox = $derived(ob ? view.threads.flatMap((t) => t.messages).filter((m) => (m.to.type === "obligation" || m.to.type === "role_at") && m.to.oid === ob.id) : []);
  const oracleRuns = $derived(ob ? recs.filter((r): r is LedgerRecord & { event: { type: "oracle_run" } } => r.event.type === "oracle_run" && r.event.oid === ob.id) : []);
  const retires = $derived(ob ? recs.filter((r) => (r.event.type === "retire_commit" || r.event.type === "retire_restore") && r.event.oid === ob.id) : []);

  function exitWords(x: ExitClass | null, e: EpisodeView): string {
    if (!x) return e.state === "queued" ? "Queued" : e.state === "checking" ? "Being checked" : e.state === "retiring" ? "Retiring" : "Running";
    switch (x.type) {
      case "clean": return "Finished";
      case "auth": return "Sign in needed, not charged";
      case "network": return "Network dropped, not charged";
      case "limit": return "Waiting on quota, not charged";
      case "cli_crash": return "The CLI crashed, not charged";
      case "timeout": return "Ran out of time";
      case "violation": return `Stopped: ${x.detail}`;
      case "cancelled": return "Cancelled";
    }
  }

  let diffText = $state<string | null>(null);
  let diffFor = $state("");
  let diffError = $state<string | null>(null);
  async function loadDiff(path: string) {
    diffFor = path;
    diffText = null;
    diffError = null;
    try {
      diffText = await git.diff(app.cwd || view.summary.repo_path, path);
    } catch (e) {
      diffError = e instanceof Error ? e.message : String(e);
    }
  }

  async function retry() {
    if (!ob) return;
    try {
      await kernel.command({ type: "retry", run: view.summary.run, oid: ob.id });
      toast({ title: `"${ob.title}" will run again`, description: "It goes back in the queue with its budget." });
    } catch (e) {
      toast({ kind: "danger", title: "Could not retry", description: e instanceof Error ? e.message : String(e) });
    }
  }
</script>

<section class="insp" aria-label="Task" data-testid="inspector">
  <button class="back" onclick={() => (runs.selected = null)} data-testid="inspector-back">← Back to what happened</button>
  {#if !ob}
    <EmptyState compact title="Nothing to inspect yet" body="Tasks appear here once you approve the plan." />
  {:else}
    <header>
      <div class="h1">
        <StatusGlyph status={obGlyph(ob.status)} size={14} label="" />
        {#if advanced.on}<span class="id">{ob.id}</span>{/if}
        <h2 title={ob.title}>{ob.title}</h2>
      </div>
      <p class="state st-{obGlyph(ob.status)}">{OB_WORDS[ob.status]}</p>
    </header>
    <div class="simple">
      <section>
        <h3>What must be true</h3>
        <p class="spec">{ob.spec}</p>
      </section>
      <section>
        <h3>How it is checked</h3>
        <p><span class="kind">{checkWords(ob.oracle)}</span> {checkDetail(ob.oracle)}</p>
      </section>
      <section>
        <h3>Right now</h3>
        {#if live}
          <p>{live.state === "queued" ? "An agent is about to start." : `An agent is working: ${live.progress[live.progress.length - 1] ?? "starting"}.`}</p>
        {:else if ob.status === "provisional"}
          <p>It passed its check. Waiting for your OK in the Inbox.</p>
          <div class="act"><Button size="sm" onclick={() => app.open("review")}>Open Inbox</Button></div>
        {:else if ob.status === "parked"}
          {@const q = view.steering.flatMap((x) => x.proposal.ops).find((op) => op.type === "park" && op.oid === ob.id)}
          <p class="needs">{q && q.type === "park" ? q.question : "The agents need an answer from you."}</p>
          <div class="act"><Button size="sm" onclick={() => app.open("review")}>Answer in Inbox</Button></div>
        {:else if lastDone}
          <p>{lastDone.summary}</p>
        {:else}
          <p class="quiet">Nobody has worked on this task yet.</p>
        {/if}
        {#if why >= 0}
          <span class="whyw"><Why label={candidates[why].running ? "Why this task?" : why === 0 ? "Why this task next?" : `Why number ${why + 1}?`} reason="{candidates[why].reasons.join('. ')}." advanced="Rank {why + 1} of {candidates.length}, priority {ob.weight}" /></span>
        {/if}
      </section>
      {#if ob.status === "discharged" || ob.status === "accepted" || ob.status === "provisional"}
        <section>
          <div class="act"><Button size="sm" aria-expanded={proving} onclick={prove} data-testid="prove-it">{#snippet icon()}<FlaskConical size={13} />{/snippet}{proving ? "Hide the proof" : "Prove it"}</Button></div>
          {#if proving}<ProveIt {view} oid={ob.id} />{/if}
        </section>
      {/if}
      {#if !advanced.on}
        <button class="details" onclick={() => (advanced.local = true)} data-testid="inspector-details">
          <ChevronRight size={14} aria-hidden="true" />Details <span class="quiet">tries left, cost, what the agent saw, the check's history</span>
        </button>
      {/if}
    </div>
    {#if advanced.on}
    <h3 class="dh">Details</h3>
    <Tabs items={TABS} label="Task details" bind:value={runs.inspectorTab}>
      {#snippet panel(id)}
        <div class="pane">
          {#if id === "overview"}
            <dl>
              <dt>Tries left</dt><dd>{ob.budget.attempts_left} tries, {ob.budget.escalations_left} with a stronger model, {ob.budget.reopens_left} after you say no</dd>
              <dt>Cost so far</dt><dd class="mono">{fmtTokens(eps.reduce((n, e) => n + e.usage.input_tokens + e.usage.output_tokens + e.usage.cache_read_tokens, 0))} tokens{eps.some((e) => e.usage.cost_usd != null) ? ` · $${eps.reduce((n, e) => n + (e.usage.cost_usd ?? 0), 0).toFixed(2)}` : ""}</dd>
              <dt>Task id</dt><dd class="mono">{ob.id} · {ob.role} · risk {ob.risk}</dd>
              <dt>Priority</dt><dd class="mono">{ob.weight}</dd>
              {#if ob.deps.length}<dt>Needs first</dt><dd class="chips">{#each ob.deps as d (d)}<button class="ref" onclick={() => (runs.selected = d)}>{d}</button>{/each}</dd>{/if}
              {#if ov?.children.length}<dt>Parts</dt><dd class="chips">{#each ov.children as c (c)}<button class="ref" onclick={() => (runs.selected = c)}>{c}</button>{/each}</dd>{/if}
              {#if ov?.discharged_commit}<dt>Saved in commit</dt><dd class="mono">{shortHash(ov.discharged_commit)}</dd>{/if}
              {#if ov?.last_failure}<dt>Last failure</dt><dd class="fail">{ov.last_failure}</dd>{/if}
            </dl>
            {#if ob.notes_for_next.length}
              <h3>Notes for the next attempt</h3>
              <ul class="notes">{#each ob.notes_for_next as n, i (i)}<li>{n}</li>{/each}</ul>
            {/if}
            {#if ["parked", "stale", "blocked"].includes(ob.status)}
              <div class="act"><Button size="sm" disabled={runs.isReplay} onclick={retry}>{#snippet icon()}<RotateCcw size={14} />{/snippet}Try again</Button></div>
            {/if}
          {:else if id === "closure"}
            {#if !planned}
              {#if runs.recordsRun !== view.summary.run}<Skeleton lines={4} />
              {:else}<p class="quiet">No episode has worked on {ob.id} yet, so nothing was compiled for it.</p>{/if}
            {:else}
              <dl>
                <dt>Episode</dt><dd class="mono">{planned.ev.eid} · {planned.ev.role} · attempt {planned.ev.attempt}</dd>
                <dt>Model</dt><dd class="mono">{planned.ev.model.provider} {planned.ev.model.model}{planned.ev.model.effort ? ` · ${planned.ev.model.effort}` : ""}</dd>
                <dt>Lease</dt><dd class="mono">{fmtDuration(planned.ev.lease_s * 1000)}</dd>
                <dt>Closure</dt><dd class="mono hash" title={planned.ev.closure}>{planned.ev.closure.slice(0, 16)}</dd>
              </dl>
              <h3>What it was given</h3>
              <ol class="layers">
                <li><span class="lk">Goal</span>{ob.spec}</li>
                <li><span class="lk">Check</span>{#if ob.oracle.held_out}Held out. Builders never see this check.{:else if ob.oracle.kind.type === "command"}<code>{ob.oracle.kind.cmd}</code>{:else if ob.oracle.kind.type === "panel_rubric"}{ob.oracle.kind.rubric}{:else}{ob.oracle.kind.prompt}{/if}</li>
                {#if ob.notes_for_next.length}<li><span class="lk">Notes</span>{ob.notes_for_next.join(" ")}</li>{/if}
                {#if handoff}<li><span class="lk">Passed on</span>Done: {handoff.done.join(", ") || "nothing"}. Next: {handoff.next_step}</li>{/if}
                {#each inbox as m (m.mid)}<li><span class="lk">Message</span>{(m.body as { note?: string })?.note ?? m.kind}</li>{/each}
              </ol>
            {/if}
          {:else if id === "oracle"}
            {@const st = admissionState(ob.oracle)}
            <dl>
              <dt>Check</dt>
              <dd>{#if ob.oracle.kind.type === "command"}<code>{ob.oracle.kind.cmd}</code>{:else if ob.oracle.kind.type === "panel_rubric"}Judged by a panel at {ob.oracle.kind.viewports.join(", ")} px: {ob.oracle.kind.rubric}{:else}You decide: {ob.oracle.kind.prompt}{/if}</dd>
              <dt>Kind</dt><dd>{checkWords(ob.oracle)} <span class="mono quiet">{ob.oracle.tier.toUpperCase()}{ob.oracle.held_out ? " · hidden" : ""}</span></dd>
              <dt>Status</dt>
              <dd class="adm">
                <Chip tone={st === "ok" ? "verified" : st === "pending" ? "neutral" : "refuted"}>{ADMISSION_WORDS[st]}</Chip>
                {#if ob.oracle.admission}
                  <span class="quiet">{ob.oracle.admission.stable ? "Same answer twice" : "Different answers"} · base <span class="mono">{shortHash(ob.oracle.admission.base_commit)}</span>{ob.oracle.admission.author ? ` · written by ${ob.oracle.admission.author}` : ""}</span>
                {/if}
              </dd>
            </dl>
            <h3>Protected files <span class="quiet">a change that touches one is thrown away</span></h3>
            {#if ob.oracle.pinned.length}
              <ul class="files">{#each ob.oracle.pinned as f (f.path)}<li><span class="path" title={f.path}>{f.path}</span><span class="mono quiet">{f.sha256.slice(0, 8)}</span></li>{/each}</ul>
            {:else}<p class="quiet">None.</p>{/if}
            <h3>Check results</h3>
            {#if oracleRuns.length}
              <ul class="runs">
                {#each oracleRuns as r (r.seq)}
                  {@const ev = r.event}
                  {#if ev.type === "oracle_run"}
                    <li>
                      <StatusGlyph status={ev.exit_code === 0 ? "retired" : "failed"} size={12} label={ev.exit_code === 0 ? "Passed" : "Failed"} />
                      <span class="phase">{ev.phase}</span>
                      <span class="out" title={ev.output}>{ev.output}</span>
                      <span class="mono quiet">{fmtDuration(ev.duration_ms)}</span>
                    </li>
                  {/if}
                {/each}
              </ul>
            {:else}<p class="quiet">The check has not run on a candidate yet.</p>{/if}
          {:else if id === "episodes"}
            {#if eps.length}
              <ol class="eps">
                {#each [...eps].reverse() as e (e.eid)}
                  <li>
                    <div class="eh">
                      <StatusGlyph status={e.state !== "ended" ? "running" : e.exit?.type === "clean" ? "retired" : "failed"} size={12} label="" />
                      <span class="mono">{e.eid}</span>
                      <span>{e.role}, attempt {e.attempt}</span>
                      <span class="quiet">{exitWords(e.exit, e)}</span>
                    </div>
                    <div class="em mono">
                      {e.model.provider} {e.model.model}{e.model.effort ? ` · ${e.model.effort}` : ""}
                      {#if e.started && e.ended} · {fmtDuration(e.ended - e.started)}{/if}
                      · {fmtTokens(e.usage.input_tokens + e.usage.cache_read_tokens)} in · {fmtTokens(e.usage.output_tokens)} out{e.usage.cost_usd != null ? ` · $${e.usage.cost_usd.toFixed(2)}` : ""}
                    </div>
                    {#if e.summary}<p class="es">{e.summary}</p>{/if}
                    {#if e.progress.length}<ul class="prog">{#each e.progress as p, i (i)}<li>{p}</li>{/each}</ul>{/if}
                  </li>
                {/each}
              </ol>
            {:else}<p class="quiet">No episode has worked on {ob.id} yet.</p>{/if}
          {:else if id === "diff"}
            {#if retires.length}
              <ul class="retires">
                {#each retires as r (r.seq)}
                  {@const ev = r.event}
                  {#if ev.type === "retire_commit"}
                    <li>
                      <div class="eh"><StatusGlyph status="retired" size={12} label="" /><span>Saved in</span><span class="mono">{shortHash(ev.commit)}</span><span class="quiet">by {ev.eid}</span></div>
                      <ul class="files">
                        {#each ev.files as f (f)}<li><button class="path link" class:on={diffFor === f} onclick={() => loadDiff(f)} title="Show the diff of {f}">{f}</button></li>{/each}
                      </ul>
                    </li>
                  {:else if ev.type === "retire_restore"}
                    <li><div class="eh"><StatusGlyph status="failed" size={12} label="" /><span>Thrown away</span><span class="quiet">{ev.reason}</span></div></li>
                  {/if}
                {/each}
              </ul>
              {#if diffFor}
                <div class="diff" aria-label="Diff of {diffFor}">
                  {#if diffError}<p class="fail">The diff did not load. {diffError}</p>
                  {:else if diffText === null}<Skeleton lines={5} />
                  {:else if !diffText}<p class="quiet">No difference against the working tree.</p>
                  {:else}<pre>{#each diffText.split("\n") as line, i (i)}<span class:add={line.startsWith("+") && !line.startsWith("+++")} class:del={line.startsWith("-") && !line.startsWith("---")} class:hunk={line.startsWith("@@")}>{line}
</span>{/each}</pre>{/if}
                </div>
              {/if}
            {:else if runs.recordsRun !== view.summary.run}<Skeleton lines={3} />
            {:else}<p class="quiet">No change has been kept for {ob.id} yet.</p>{/if}
          {:else if id === "why"}
            <p class="quiet">Longhaul picks running work first, then tasks whose needs are met, then the longest path to done, then priority.</p>
            <ol class="why">
              {#each candidates as c, i (c.oid)}
                <li class:me={c.oid === ob.id}>
                  <span class="rank mono">{i + 1}</span>
                  <div>
                    <button class="ref" onclick={() => (runs.selected = c.oid)}>{c.oid}</button> <span class="wt">{c.title}</span>
                    <p class="reasons">{c.reasons.join(" · ")}</p>
                  </div>
                </li>
              {:else}
                <li class="quiet">Nothing is waiting. Every obligation is done, parked or waiting for your review.</li>
              {/each}
            </ol>
          {/if}
        </div>
      {/snippet}
    </Tabs>
    {/if}
  {/if}
</section>

<style>
  .insp { display: flex; flex-direction: column; min-height: 0; min-width: 0; height: 100%; background: var(--bg-1); overflow: auto; }
  .simple { display: flex; flex-direction: column; gap: var(--s-4); padding: var(--s-2) var(--s-4) var(--s-4); font-size: var(--fs-13); }
  .simple section { display: flex; flex-direction: column; gap: var(--s-1); }
  .simple h3 { margin: 0; }
  .simple p { margin: 0; line-height: var(--lh-prose); }
  .kind { font-weight: var(--w-medium); }
  .needs { color: var(--warn); }
  .st-running { color: var(--text-1) !important; }
  .st-needs_you { color: var(--warn) !important; }
  .st-retired { color: var(--success) !important; }
  .why-link, .details { align-self: flex-start; border: 0; background: none; padding: 2px 0; font: inherit; font-size: var(--fs-12); color: var(--text-2); text-decoration: underline; text-decoration-color: var(--border-strong); text-underline-offset: 3px; cursor: pointer; }
  .why-link:hover, .details:hover { color: var(--text-1); }
  .details { display: inline-flex; align-items: center; gap: var(--s-1); text-decoration: none; flex-wrap: wrap; }
  .why-link:focus-visible, .details:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .whyw { font-size: var(--fs-12); }
  .dh { margin: 0; padding: var(--s-2) var(--s-4) 0; }
  .back { align-self: flex-start; margin: var(--s-3) var(--s-4) 0; border: 0; background: none; padding: 2px 0; font: inherit; font-size: var(--fs-12); color: var(--text-3); cursor: pointer; }
  .back:hover { color: var(--text-1); }
  .back:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  header { padding: var(--s-4) var(--s-4) var(--s-2); display: flex; flex-direction: column; gap: var(--s-1); }
  .h1 { display: flex; align-items: center; gap: var(--s-2); min-width: 0; }
  .id { font-size: var(--fs-13); font-weight: var(--w-medium); color: var(--text-3); }
  .insp :global(.tabs [role="tab"]) { padding-left: var(--s-3); padding-right: var(--s-3); }
  h2 { margin: 0; font-size: var(--fs-14); font-weight: var(--w-strong); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .state { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .insp :global(.tabs) { padding: 0 var(--s-3); border-bottom: 1px solid var(--border-subtle); flex: none; }
  .insp :global(.panel) { flex: none; }
  .pane { padding: var(--s-4); display: flex; flex-direction: column; gap: var(--s-3); font-size: var(--fs-13); }
  .spec { margin: 0; line-height: var(--lh-prose); color: var(--text-1); }
  dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: var(--s-2) var(--s-4); margin: 0; }
  dt { color: var(--text-3); font-size: var(--fs-12); }
  dd { margin: 0; min-width: 0; overflow-wrap: anywhere; }
  .mono, code { font-family: var(--font-mono); font-size: var(--fs-12); }
  code { color: var(--text-1); background: var(--bg-3); padding: 1px 4px; border-radius: var(--radius-xs); }
  .hash { color: var(--text-2); }
  .quiet { color: var(--text-3); font-size: var(--fs-12); margin: 0; font-weight: var(--w-regular); }
  .fail { color: var(--danger); margin: 0; }
  h3 { margin: var(--s-2) 0 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); display: flex; gap: var(--s-2); align-items: baseline; flex-wrap: wrap; }
  ul, ol { margin: 0; padding: 0; list-style: none; }
  .chips { display: flex; gap: var(--s-1); flex-wrap: wrap; }
  .ref { font-family: var(--font-mono); font-size: var(--fs-11); padding: 1px 6px; border: 1px solid var(--border-strong); border-radius: var(--radius-xs); background: var(--bg-2); color: var(--text-1); cursor: pointer; }
  .ref:hover { border-color: var(--border-control); }
  .ref:focus-visible, .link:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .notes { display: flex; flex-direction: column; gap: var(--s-1); color: var(--text-2); }
  .notes li::before { content: "› "; color: var(--text-3); }
  .act { display: flex; }
  .layers { display: flex; flex-direction: column; gap: var(--s-2); counter-reset: l; }
  .layers li { display: grid; grid-template-columns: 76px minmax(0, 1fr); gap: var(--s-3); line-height: var(--lh-ui); color: var(--text-2); overflow-wrap: anywhere; }
  .lk { color: var(--text-3); font-size: var(--fs-12); }
  .adm { display: flex; flex-direction: column; align-items: flex-start; gap: var(--s-1); }
  .files { display: flex; flex-direction: column; gap: 2px; }
  .files li { display: flex; justify-content: space-between; gap: var(--s-3); min-width: 0; }
  .path { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .link { border: 0; background: none; padding: 1px 4px; border-radius: var(--radius-xs); cursor: pointer; text-align: left; }
  .link:hover, .link.on { background: var(--bg-3); }
  .runs { display: flex; flex-direction: column; gap: var(--s-1); }
  .runs li { display: grid; grid-template-columns: 14px 78px minmax(0, 1fr) auto; gap: var(--s-2); align-items: center; font-size: var(--fs-12); }
  .phase { color: var(--text-3); }
  .out { font-family: var(--font-mono); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .eps, .retires { display: flex; flex-direction: column; gap: var(--s-3); }
  .eps > li, .retires > li { display: flex; flex-direction: column; gap: var(--s-1); padding-bottom: var(--s-3); border-bottom: 1px solid var(--border-subtle); }
  .eh { display: flex; align-items: center; gap: var(--s-2); flex-wrap: wrap; }
  .em { color: var(--text-3); font-size: var(--fs-11); }
  .es { margin: 0; color: var(--text-1); line-height: var(--lh-prose); }
  .prog { display: flex; flex-direction: column; gap: 1px; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .prog li::before { content: "· "; }
  .diff pre { margin: 0; padding: var(--s-3); background: var(--bg-0); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); font-family: var(--font-mono); font-size: var(--fs-12); line-height: var(--lh-code); overflow: auto; max-height: 360px; user-select: text; }
  .diff span { display: block; white-space: pre; }
  .add { color: var(--success); }
  .del { color: var(--danger); }
  .hunk { color: var(--info); }
  .why { display: flex; flex-direction: column; gap: var(--s-2); }
  .why li { display: grid; grid-template-columns: 20px minmax(0, 1fr); gap: var(--s-2); padding: var(--s-2); border-radius: var(--radius-sm); }
  .why li.me { background: var(--bg-3); }
  .rank { color: var(--text-3); padding-top: 2px; }
  .wt { color: var(--text-1); }
  .reasons { margin: 2px 0 0; font-size: var(--fs-12); color: var(--text-3); }
</style>
