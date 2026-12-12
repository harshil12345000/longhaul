<!-- New job in three steps: Goal, Plan (editable tasks, each with a plain check), Budget and go.
     Step 1 creates the job and asks the planner for a plan; step 2 edits it; step 3 lowers the budget if wanted,
     approves the plan and starts. Closing early keeps the job as a plan to approve. -->
<script lang="ts">
  import type { Caps, ModelSpec, ObligationDraft, ObligationView, Routing } from "../../lib/ipc/gen";
  import { app } from "../../lib/state/app.svelte";
  import { kernel, system } from "../../lib/ipc/api";
  import { Button, Dialog, Input, Spinner, Textarea, toast } from "../../lib/ui";
  import { advanced } from "../job/advanced.svelte";
  import { ADMISSION_WORDS, admissionState, checkDetail, checkWords, fmtTokens, minutesUntil, planReady, worstCase } from "../job/job.logic";
  import SafetyCard from "../job/SafetyCard.svelte";
  import { runs } from "../job/store.svelte";
  import Folder from "@lucide/svelte/icons/folder";
  import Trash from "@lucide/svelte/icons/trash-2";

  const STEPS = ["Goal", "Plan", "Budget and go"];
  let step = $state(0);
  let folder = $state("");
  let goal = $state("");
  let touched = $state(false);
  let busy = $state(false);
  let jobId = $state<string | null>(null);
  let edits = $state<Record<string, { title?: string; cmd?: string }>>({});
  let maxSteps = $state("");
  let stopBy = $state("07:00");
  let planText = $state("");
  let showAdv = $state(false);
  let maxTokensK = $state("");
  let tries = $state("");
  let lastJob = $state<{ steps: number; tokens: number } | null>(null);
  let goalRef: HTMLTextAreaElement | null = $state(null);

  const d = $derived(app.settings?.runs);
  const plan = $derived(jobId && app.runView?.summary.run === jobId ? app.runView : null);
  const gate = $derived(plan ? planReady(plan.obligations) : { ready: false, pending: 0, refused: 0 });
  const dirty = $derived(Object.keys(edits).length > 0);
  const bound = $derived(plan ? worstCase(plan.bound, plan.config?.caps ?? null) : null);
  const stepsN = $derived(Math.max(1, Math.round(Number(maxSteps) || 0)));
  const tokens = $derived(bound ? Math.round((bound.tokens * Math.min(stepsN, bound.episodes)) / Math.max(1, bound.episodes)) : 0);

  let wasOpen = false;
  $effect(() => {
    const open = runs.wizardOpen;
    if (open && !wasOpen) {
      step = 0;
      folder = app.cwd;
      goal = runs.prefill?.goal ?? "";
      planText = runs.prefill?.planText ?? "";
      runs.prefill = null;
      touched = false;
      maxSteps = "";
      stopBy = "07:00";
      showAdv = false;
      jobId = null;
      edits = {};
      queueMicrotask(() => goalRef?.focus());
    }
    wasOpen = open;
  });
  $effect(() => {
    if (step === 2 && bound && !maxSteps) {
      maxSteps = String(bound.episodes);
      maxTokensK = String(Math.round(bound.tokens / 1000));
      tries = String(plan?.config?.caps.attempts_per_obligation ?? 3);
    }
  });
  // Cost anchor: what the last finished job used.
  $effect(() => {
    if (step !== 2 || lastJob) return;
    const last = app.runs.find((r) => r.status === "finished");
    if (!last) return;
    kernel.view(last.run).then((v) => {
      const caps = v.config?.caps;
      if (caps && v.fuel) lastJob = { steps: caps.max_episodes - v.fuel.episodes_left, tokens: caps.max_tokens - v.fuel.tokens_left };
    }, () => {});
  });
  const stopMinutes = $derived(minutesUntil(stopBy, new Date()));

  const goalError = $derived(goal.trim().length < 8 ? "Say what should be true when the job is done, in a sentence." : "");
  const folderError = $derived(folder ? "" : "Choose the project folder.");

  const spec = (model: string, effort: ModelSpec["effort"] = "medium"): ModelSpec => ({ provider: model.startsWith("gpt") ? "codex" : "claude", model, effort });

  async function pick() {
    try {
      const p = await system.pickFolder();
      if (p) folder = p;
    } catch {
      toast({ kind: "danger", title: "The folder picker did not open" });
    }
  }

  async function createJob() {
    touched = true;
    if (goalError || folderError) return;
    busy = true;
    const caps: Caps = {
      max_episodes: d?.max_episodes ?? 60, max_tokens: d?.max_tokens ?? 4_000_000, max_wall_minutes: d?.max_wall_minutes ?? 480,
      max_steer_fuel: d?.steer_fuel ?? 12, attempts_per_obligation: d?.attempts_per_obligation ?? 3,
      escalations_per_obligation: d?.escalations_per_obligation ?? 2, reopens_per_obligation: d?.reopens_per_obligation ?? 2,
    };
    const builder = d?.builder_model ?? "sonnet";
    const routing: Routing = {
      planner: [spec(d?.planner_model ?? "opus", "high")],
      builder: [spec(builder), ...(builder !== "opus" ? [spec("opus", "high")] : [])],
      reviewer: [spec(d?.reviewer_model ?? "opus", "high")],
      judge: (d?.judge_models ?? ["sonnet", "haiku"]).map((m) => spec(m, "low")),
      navigator: [spec("opus", "high")],
      critic: [spec("sonnet")],
    };
    try {
      const before = new Set(app.runs.map((r) => r.run));
      await kernel.command({ type: "create_run", goal: goal.trim(), repo_path: folder, caps, routing });
      await runs.refreshRuns();
      const created = app.runs.find((r) => !before.has(r.run)) ?? app.runs.find((r) => r.goal === goal.trim());
      if (!created) throw new Error("Longhaul did not report the new job.");
      if (planText.trim()) await kernel.command({ type: "steer", run: created.run, note: `Plan notes from the chat:\n${planText.trim()}` });
      await kernel.command({ type: "draft_plan", run: created.run });
      jobId = created.run;
      await runs.select(created.run);
      step = 1;
    } catch (e) {
      toast({ kind: "danger", title: "The job was not created", description: e instanceof Error ? e.message : String(e) });
    } finally {
      busy = false;
    }
  }

  function val(o: ObligationView, k: "title" | "cmd"): string {
    const e = edits[o.obligation.id]?.[k];
    if (e !== undefined) return e;
    return k === "cmd" ? (o.obligation.oracle.kind.type === "command" ? o.obligation.oracle.kind.cmd : "") : o.obligation.title;
  }
  function edit(id: string, k: "title" | "cmd", v: string) {
    edits = { ...edits, [id]: { ...edits[id], [k]: v } };
  }
  function draft(o: ObligationView): ObligationDraft {
    const ob = o.obligation;
    const e = edits[ob.id] ?? {};
    const kind = ob.oracle.kind.type === "command" ? { ...ob.oracle.kind, cmd: (e.cmd ?? ob.oracle.kind.cmd).trim() } : ob.oracle.kind;
    return { key: ob.id, parent: ob.parent, title: (e.title ?? ob.title).trim(), spec: ob.spec, deps: ob.deps, risk: ob.risk, role: ob.role, oracle: kind, tier: ob.oracle.tier, pinned_paths: ob.oracle.pinned.map((p) => p.path), held_out: ob.oracle.held_out, weight: ob.weight };
  }
  async function submit(list: ObligationView[]) {
    if (!jobId) return;
    const drafts = list.map(draft);
    const ids = new Set(drafts.map((x) => x.key));
    for (const x of drafts) x.deps = x.deps.filter((k) => ids.has(k));
    await kernel.command({ type: "submit_plan", run: jobId, drafts });
    edits = {};
  }
  async function remove(id: string) {
    if (plan) await submit(plan.obligations.filter((o) => o.obligation.id !== id));
  }
  async function planNext() {
    if (!plan) return;
    busy = true;
    try {
      if (dirty) await submit(plan.obligations);
      else step = 2;
    } catch (e) {
      toast({ kind: "danger", title: "The plan was not saved", description: e instanceof Error ? e.message : String(e) });
    } finally {
      busy = false;
    }
  }

  async function go() {
    if (!plan || !jobId) return;
    busy = true;
    try {
      const caps = plan.config?.caps;
      if (caps) {
        const next = {
          ...caps,
          max_episodes: Math.min(caps.max_episodes, stepsN),
          max_tokens: Math.min(caps.max_tokens, Math.max(1, Math.round(Number(maxTokensK) * 1000) || tokens)),
          max_wall_minutes: stopMinutes != null ? Math.min(caps.max_wall_minutes ?? stopMinutes, stopMinutes) : caps.max_wall_minutes,
          attempts_per_obligation: Math.min(caps.attempts_per_obligation, Math.max(1, Math.round(Number(tries)) || caps.attempts_per_obligation)),
        };
        if (JSON.stringify(next) !== JSON.stringify(caps)) await kernel.command({ type: "tighten_caps", run: jobId, caps: next });
      }
      await kernel.command({ type: "approve_plan", run: jobId });
      await kernel.command({ type: "start", run: jobId });
      runs.wizardOpen = false;
      toast({ kind: "success", title: "Autopilot started", description: "You can close the app view. Progress shows here and in your Inbox." });
    } catch (e) {
      toast({ kind: "danger", title: "The job did not start", description: e instanceof Error ? e.message : String(e) });
    } finally {
      busy = false;
    }
  }
</script>

<Dialog bind:open={runs.wizardOpen} title="New job" description="Say what should be true at the end. Agents plan it, you approve, they do it." size="lg" data-testid="run-wizard">
  <ol class="steps" aria-label="Steps">
    {#each STEPS as label, i (label)}
      <li class:on={i === step} class:done={i < step} aria-current={i === step ? "step" : undefined}><span class="n">{i + 1}</span>{label}</li>
    {/each}
  </ol>

  {#if step === 0}
    <form class="form" onsubmit={(e) => { e.preventDefault(); createJob(); }}>
      <Textarea bind:value={goal} bind:ref={goalRef} label="Goal" rows={2} autosize maxRows={5}
        placeholder="For example: the cart badge shows the right count after undo"
        invalid={touched && !!goalError} message={touched ? goalError : ""} data-testid="wizard-goal" />
      {#if planText}
        <Textarea bind:value={planText} label="Plan notes from your chat" rows={3} autosize maxRows={6} data-testid="wizard-plan-text" />
      {/if}
      <div class="field">
        <span class="lab" id="wiz-folder">Project</span>
        <div class="folder">
          <span class="path" class:none={!folder} aria-labelledby="wiz-folder" title={folder}>{folder || "No folder chosen"}</span>
          <Button size="sm" onclick={pick}>{#snippet icon()}<Folder size={14} />{/snippet}Choose</Button>
        </div>
        {#if touched && folderError}<span class="err">{folderError}</span>{/if}
      </div>
    </form>
  {:else if step === 1}
    {#if !plan || plan.summary.status === "draft"}
      <div class="wait"><Spinner size={18} label="Writing the plan" /><p>The planner is splitting your goal into small tasks, each with a check.</p></div>
    {:else}
      <p class="lead">Each task is done only when its check passes. Edit a task or remove it. Longhaul tests every check before you can go on.</p>
      <ol class="tasks">
        {#each plan.obligations as o (o.obligation.id)}
          {@const st = admissionState(o.obligation.oracle)}
          <li class:bad={st === "already_green" || st === "flaky"}>
            <div class="r1">
              <div class="grow"><Input size="sm" value={val(o, "title")} oninput={(e) => edit(o.obligation.id, "title", (e.currentTarget as HTMLInputElement).value)} aria-label="Task" /></div>
              <button class="rm" onclick={() => remove(o.obligation.id)} aria-label="Remove this task" title="Remove this task"><Trash size={14} /></button>
            </div>
            <div class="r2">
              <span class="kind">{checkWords(o.obligation.oracle)}</span>
              <span class="grow txt">{checkDetail(o.obligation.oracle)}</span>
            </div>
            {#if o.obligation.oracle.kind.type === "command" && advanced.on}
              <Input size="sm" mono value={val(o, "cmd")} oninput={(e) => edit(o.obligation.id, "cmd", (e.currentTarget as HTMLInputElement).value)} aria-label="Check command" />
            {/if}
            <p class="proof proof-{st}">{#if st === "pending"}<Spinner size={10} />{/if}{ADMISSION_WORDS[st]}</p>
          </li>
        {/each}
      </ol>
    {/if}
  {:else}
    <div class="budget">
      <div class="two">
        <Input bind:value={maxSteps} label="At most this many steps" mono inputmode="numeric" data-testid="wizard-steps" />
        <Input bind:value={stopBy} label="Stop by" mono placeholder="07:00" invalid={stopMinutes === null} message={stopMinutes === null ? "Use a time like 07:00." : ""} data-testid="wizard-stop-by" />
      </div>
      <p class="sum" data-testid="wizard-budget">At most <b>{stepsN}</b> steps and about <b>{fmtTokens(tokens)}</b> tokens of your usage{#if stopMinutes != null}, stopping by <b>{stopBy}</b>{/if}. <span class="est">Estimated</span></p>
      {#if lastJob}<p class="lead" data-testid="wizard-last-job">Last job: {lastJob.steps} steps, about {fmtTokens(lastJob.tokens)} tokens.</p>{/if}
      <p class="lead">A step is one agent working on one task. The job stops before it goes over, and you can pause it any time.</p>
      <button class="adv" aria-expanded={showAdv} onclick={() => (showAdv = !showAdv)}>{showAdv ? "Hide" : "Show"} advanced limits</button>
      {#if showAdv}
        <div class="two">
          <Input bind:value={maxTokensK} label="Tokens, thousands" mono inputmode="numeric" />
          <Input bind:value={tries} label="Tries per task" mono inputmode="numeric" />
        </div>
      {/if}
      <SafetyCard branch={plan?.config?.branch ?? `longhaul/${jobId ?? "job"}`} />
    </div>
  {/if}

  {#snippet footer()}
    {#if step === 2 && !busy}<Button variant="ghost" onclick={() => (step = 1)}>Back</Button>{/if}
    <Button variant="ghost" onclick={() => (runs.wizardOpen = false)}>{step === 0 ? "Cancel" : "Close, approve later"}</Button>
    {#if step === 0}
      <Button variant="primary" loading={busy} onclick={createJob} data-testid="wizard-create">Write the plan</Button>
    {:else if step === 1}
      <Button variant="primary" loading={busy} disabled={!plan || (!dirty && !gate.ready)} onclick={planNext} data-testid="wizard-next">{dirty ? "Save and test checks" : "Next"}</Button>
    {:else}
      <Button variant="primary" loading={busy} onclick={go} data-testid="wizard-start">Approve and start</Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .steps { display: flex; gap: var(--s-4); list-style: none; margin: 0 0 var(--s-4); padding: 0; font-size: var(--fs-12); color: var(--text-3); }
  .steps li { display: flex; align-items: center; gap: var(--s-2); }
  .steps .n { display: grid; place-items: center; width: 18px; height: 18px; border-radius: 50%; border: 1px solid var(--border-strong); font-size: var(--fs-11); }
  .steps li.on { color: var(--text-1); font-weight: var(--w-medium); }
  .steps li.on .n { border-color: var(--accent); color: var(--text-1); }
  .steps li.done .n { background: var(--bg-4); border-color: var(--bg-4); color: var(--text-2); }
  .form, .budget { display: flex; flex-direction: column; gap: var(--s-4); }
  .field { display: flex; flex-direction: column; gap: var(--s-1); }
  .lab { font-size: var(--fs-12); font-weight: var(--w-medium); color: var(--text-2); }
  .folder { display: flex; align-items: center; gap: var(--s-2); }
  .path { flex: 1; min-width: 0; height: var(--control-height); display: flex; align-items: center; padding: 0 var(--s-3); border: 1px solid var(--border-control); border-radius: var(--radius-sm); background: var(--bg-0); font-family: var(--font-mono); font-size: var(--fs-12); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .path.none { color: var(--text-3); font-family: var(--font-ui); }
  .err { color: var(--danger); font-size: var(--fs-12); }
  .wait { display: flex; flex-direction: column; align-items: center; gap: var(--s-3); padding: var(--s-6) 0; color: var(--text-2); }
  .wait p, .lead { margin: 0; color: var(--text-2); font-size: var(--fs-13); line-height: var(--lh-prose); }
  .tasks { list-style: none; margin: var(--s-3) 0 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-2); max-height: 46vh; overflow: auto; }
  .tasks li { display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); }
  .tasks li.bad { border-color: var(--danger); }
  .r1, .r2 { display: flex; align-items: center; gap: var(--s-2); min-width: 0; }
  .grow { flex: 1; min-width: 0; }
  .txt { color: var(--text-2); font-size: var(--fs-12); }
  .kind { font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: var(--radius-xs); padding: 1px 6px; white-space: nowrap; }
  .rm { display: grid; place-items: center; width: 26px; height: 26px; border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-3); cursor: pointer; }
  .rm:hover { background: var(--bg-3); color: var(--danger); }
  .rm:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .sum { margin: 0; font-size: var(--fs-14); }
  .est { font-size: var(--fs-11); color: var(--text-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-xs); padding: 0 4px; vertical-align: 2px; }
  .two { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--s-3); }
  .proof { margin: 0; display: flex; align-items: center; gap: var(--s-1); font-size: var(--fs-12); color: var(--text-3); }
  .proof-ok { color: var(--success); }
  .proof-already_green, .proof-flaky { color: var(--danger); }
  .adv { align-self: flex-start; border: 0; background: none; padding: 2px 0; font: inherit; font-size: var(--fs-12); color: var(--text-2); text-decoration: underline; text-decoration-color: var(--border-strong); text-underline-offset: 3px; cursor: pointer; }
  .adv:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .sum b { font-weight: var(--w-strong); }
</style>
