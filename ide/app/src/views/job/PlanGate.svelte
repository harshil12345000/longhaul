<!-- The plan gate: every obligation with its check and admission state, inline edits, the printed worst case,
     and one primary action that stays disabled until every check is admitted (DESIGN 19.1 C-1 and C-5). -->
<script lang="ts">
  import type { ObligationDraft, ObligationView, RunView } from "../../lib/ipc/gen";
  import { kernel } from "../../lib/ipc/api";
  import { Button, Input, Spinner, Textarea, toast } from "../../lib/ui";
  import { ADMISSION_WORDS, admissionState, checkDetail, checkWords, fmtTokens, planReady, worstCase } from "./job.logic";
  import { advanced } from "./advanced.svelte";
  import Trash from "@lucide/svelte/icons/trash-2";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";

  let { view }: { view: RunView } = $props();
  const run = $derived(view.summary.run);
  const gate = $derived(planReady(view.obligations));
  const bound = $derived(worstCase(view.bound, view.config?.caps ?? null));

  /** Local edits keyed by obligation id. Cleared when saved. */
  let edits = $state<Record<string, { title?: string; spec?: string; cmd?: string }>>({});
  const dirty = $derived(Object.keys(edits).length > 0);
  let busy = $state<"" | "save">("");
  let editing = $state<Record<string, boolean>>({});

  function val(o: ObligationView, k: "title" | "spec" | "cmd"): string {
    const e = edits[o.obligation.id]?.[k];
    if (e !== undefined) return e;
    if (k === "cmd") return o.obligation.oracle.kind.type === "command" ? o.obligation.oracle.kind.cmd : "";
    return o.obligation[k];
  }
  function edit(id: string, k: "title" | "spec" | "cmd", v: string) {
    edits = { ...edits, [id]: { ...edits[id], [k]: v } };
  }

  function draft(o: ObligationView): ObligationDraft {
    const ob = o.obligation;
    const e = edits[ob.id] ?? {};
    const kind = ob.oracle.kind.type === "command" ? { ...ob.oracle.kind, cmd: (e.cmd ?? ob.oracle.kind.cmd).trim() } : ob.oracle.kind;
    return {
      key: ob.id, parent: ob.parent, title: (e.title ?? ob.title).trim(), spec: (e.spec ?? ob.spec).trim(), deps: ob.deps, risk: ob.risk, role: ob.role,
      oracle: kind, tier: ob.oracle.tier, pinned_paths: ob.oracle.pinned.map((p) => p.path), held_out: ob.oracle.held_out, weight: ob.weight,
    };
  }

  async function submit(list: ObligationView[]) {
    const drafts = list.map(draft);
    const ids = new Set(drafts.map((d) => d.key));
    for (const d of drafts) d.deps = d.deps.filter((x) => ids.has(x));
    await kernel.command({ type: "submit_plan", run, drafts });
  }

  async function save() {
    busy = "save";
    try {
      await submit(view.obligations);
      edits = {};
      toast({ kind: "success", title: "Plan updated", description: "Changed checks are admitted again before you can approve." });
    } catch (e) {
      toast({ kind: "danger", title: "The plan was not saved", description: e instanceof Error ? e.message : String(e) });
    } finally {
      busy = "";
    }
  }

  async function drop(id: string) {
    try {
      await submit(view.obligations.filter((o) => o.obligation.id !== id));
      const { [id]: _, ...rest } = edits;
      edits = rest;
      toast({ title: `Dropped ${id}`, description: "It is no longer part of this plan." });
    } catch (e) {
      toast({ kind: "danger", title: "Could not drop it", description: e instanceof Error ? e.message : String(e) });
    }
  }

  const status = $derived(
    dirty ? "Save your changes. Changed checks are tested again."
    : gate.pending ? `Testing ${gate.pending} ${gate.pending === 1 ? "check" : "checks"}.`
    : gate.refused ? `${gate.refused} ${gate.refused === 1 ? "check does" : "checks do"} not work yet. Rewrite or remove ${gate.refused === 1 ? "it" : "them"}.`
    : view.obligations.length ? "Every check works. Approve the plan to start." : "",
  );
</script>

<div class="gate" data-testid="plan-gate">
  {#if view.summary.status === "draft"}
    <div class="drafting"><Spinner size={18} label="Writing the plan" /><p>The planner is splitting your goal into small tasks, each with a check.</p></div>
  {:else}
    <div class="intro">
      <h2>Look over the plan</h2>
      <p>Each task is done only when its check passes. Longhaul first makes sure every check fails today and gives the same answer twice, so a pass means something.</p>
    </div>
    <ol class="obs">
      {#each view.obligations as o (o.obligation.id)}
        {@const ob = o.obligation}
        {@const st = admissionState(ob.oracle)}
        <li class="ob" class:refused={st === "already_green" || st === "flaky"} data-testid="plan-obligation">
          <div class="row1">
            {#if advanced.on}<span class="id">{ob.id}</span>{/if}
            <div class="grow"><Input value={val(o, "title")} oninput={(e) => edit(ob.id, "title", (e.currentTarget as HTMLInputElement).value)} aria-label="Title of {ob.id}" size="sm" /></div>
            <button class="drop" onclick={() => drop(ob.id)} aria-label="Remove task {ob.id} from the plan" title="Remove from the plan"><Trash size={14} /></button>
          </div>
          <Textarea value={val(o, "spec")} oninput={(e) => edit(ob.id, "spec", (e.currentTarget as HTMLTextAreaElement).value)} aria-label="What must become true for {ob.id}" rows={1} autosize maxRows={4} />
          <div class="check">
            <span class="lk">{checkWords(ob.oracle)}</span>
            <span class="rubric grow">{checkDetail(ob.oracle)}</span>
            {#if ob.oracle.kind.type === "command"}
              <button class="edit" onclick={() => (editing = { ...editing, [ob.id]: !editing[ob.id] })} aria-expanded={!!editing[ob.id]}>Edit check</button>
            {/if}
          </div>
          {#if ob.oracle.kind.type === "command" && editing[ob.id]}
            <Input mono size="sm" value={val(o, "cmd")} oninput={(e) => edit(ob.id, "cmd", (e.currentTarget as HTMLInputElement).value)} aria-label="Check command for {ob.id}" />
          {/if}
          <p class="proof proof-{st}" data-testid="check-proof">{ADMISSION_WORDS[st]}</p>
          {#if advanced.on && (ob.oracle.pinned.length || ob.deps.length)}
            <p class="meta">
              {#if ob.deps.length}Needs {ob.deps.join(", ")} first. {/if}
              {#if ob.oracle.pinned.length}Protects <span class="mono">{ob.oracle.pinned.map((p) => p.path).join(", ")}</span>{/if}
            </p>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
  <footer>
    <div class="bound" data-testid="worst-case">
      <ShieldCheck size={16} aria-hidden="true" />
      {#if bound}
        <span>Budget: at most <b>{bound.episodes}</b> steps and about <b>{fmtTokens(bound.tokens)}</b> tokens of your usage{#if bound.wall_minutes}, within <b>{Math.round(bound.wall_minutes / 6) / 10} h</b>{/if}. It never grows while the job runs.</span>
      {:else}<span>The budget is shown once the plan is written.</span>{/if}
    </div>
    <div class="go">
      <span class="why" aria-live="polite">{status}</span>
      {#if dirty}<Button variant="secondary" loading={busy === "save"} onclick={save}>Save changes</Button>{/if}
    </div>
  </footer>
</div>

<style>
  .gate { display: flex; flex-direction: column; min-height: 0; flex: 1; }
  .drafting { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: var(--s-3); color: var(--text-2); }
  .drafting p { margin: 0; }
  .intro { padding: var(--s-5) var(--s-6) var(--s-3); max-width: 760px; }
  h2 { margin: 0 0 var(--s-1); font-size: var(--fs-14); font-weight: var(--w-strong); }
  .intro p { margin: 0; color: var(--text-2); line-height: var(--lh-prose); font-size: var(--fs-13); }
  .obs { list-style: none; margin: 0; padding: var(--s-2) var(--s-6) var(--s-6); display: flex; flex-direction: column; gap: var(--s-3); overflow: auto; flex: 1; min-height: 0; max-width: 860px; }
  .ob { display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-3) var(--s-4); background: var(--bg-2); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); box-shadow: var(--highlight-top); }
  .ob.refused { border-color: var(--danger); }
  .row1, .check { display: flex; align-items: center; gap: var(--s-2); min-width: 0; }
  .grow { flex: 1; min-width: 0; }
  .id { font-size: var(--fs-12); font-weight: var(--w-medium); color: var(--text-3); width: 22px; flex: none; }
  .lk { font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: var(--radius-xs); padding: 1px 6px; white-space: nowrap; flex: none; }
  .rubric { color: var(--text-2); font-size: var(--fs-12); }
  .edit { border: 0; background: none; padding: 2px 4px; font: inherit; font-size: var(--fs-12); color: var(--text-3); text-decoration: underline; text-underline-offset: 3px; cursor: pointer; flex: none; }
  .edit:hover { color: var(--text-1); }
  .edit:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .proof { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .proof-ok { color: var(--success); }
  .proof-already_green, .proof-flaky { color: var(--danger); }
  .meta { margin: 0; font-size: var(--fs-12); color: var(--text-3); overflow-wrap: anywhere; }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); }
  .drop { display: grid; place-items: center; width: 26px; height: 26px; border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-3); cursor: pointer; flex: none; }
  .drop:hover { background: var(--bg-3); color: var(--danger); }
  .drop:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  footer { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); flex-wrap: wrap; padding: var(--s-3) var(--s-6); border-top: 1px solid var(--border-subtle); background: var(--bg-1); flex: none; }
  .bound { display: flex; align-items: center; gap: var(--s-2); color: var(--text-2); font-size: var(--fs-12); }
  .bound b { font-family: var(--font-mono); font-weight: var(--w-medium); color: var(--text-1); }
  .go { display: flex; align-items: center; gap: var(--s-3); flex-wrap: wrap; justify-content: flex-end; }
  .why { color: var(--text-3); font-size: var(--fs-12); max-width: 340px; }
</style>
