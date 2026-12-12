<!-- Trust ledger v1: how often each agent's work held up, computed from the same job records as every other
     count (jobs store). Hidden while there is no finished work. Read only. Collapsed by default. -->
<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import { trustLedger } from "./review.logic";
  import { jobs } from "../../lib/state/jobs.svelte";
  import { openJob } from "../../lib/shell/projectActions";

  const ROLE: Record<string, string> = {
    planner: "Planner", builder: "Builder", reviewer: "Reviewer", judge: "AI reviewer", navigator: "Navigator", critic: "Critic", researcher: "Researcher", agent: "Agent",
  };
  const projectJobs = $derived(jobs.forProject(app.cwd));
  const rows = $derived(trustLedger(projectJobs.flatMap((j) => jobs.records(j.run))));
  const evidenceJob = $derived(projectJobs.find((j) => j.kept > 0) ?? null);
</script>

{#if rows.length}
<details class="trust" data-testid="trust-ledger">
  <summary>How often each agent's work held up <span class="sub">from this job's history</span></summary>
  {#if rows.length === 0}
    <p class="none">No finished work in this job yet. Once agents hand in work, you see here how often it passed its checks.</p>
  {:else}
    <table>
      <caption class="sr">Work handed in and checks passed, per agent</caption>
      <thead><tr><th scope="col">Agent</th><th scope="col" class="n">Work handed in</th><th scope="col" class="n">Passed its checks</th><th scope="col" class="n">Pass rate</th><th scope="col"><span class="sr">Evidence</span></th></tr></thead>
      <tbody>
        {#each rows as r (r.role)}
          <tr>
            <th scope="row">{ROLE[r.role] ?? r.role}</th>
            <td class="n">{r.claims}</td>
            <td class="n">{r.passed}</td>
            <td class="n">{#if r.rate === null}–{:else}<span class="bar" aria-hidden="true"><i style:width="{Math.round(r.rate * 100)}%"></i></span>{Math.round(r.rate * 100)}%{/if}</td>
            <td>{#if evidenceJob}<button type="button" class="ev" onclick={() => evidenceJob && openJob(evidenceJob.run)}>See the evidence</button>{/if}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</details>
{/if}

<style>
  .trust { border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-1); min-width: 0; }
  summary { padding: var(--s-2) var(--s-4); font-size: var(--fs-13); font-weight: var(--w-medium); color: var(--text-1); cursor: pointer; border-radius: var(--radius-md); }
  summary:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .sub { font-weight: var(--w-regular); font-size: var(--fs-12); color: var(--text-3); margin-left: var(--s-2); }
  .none { margin: 0; padding: 0 var(--s-4) var(--s-3); font-size: var(--fs-12); color: var(--text-3); }
  table { width: 100%; border-collapse: collapse; font-size: var(--fs-12); }
  th, td { padding: var(--s-2) var(--s-4); text-align: left; border-top: 1px solid var(--border-subtle); }
  thead th { font-weight: var(--w-medium); color: var(--text-3); }
  tbody th { font-weight: var(--w-medium); color: var(--text-1); }
  td { color: var(--text-2); }
  .n { text-align: right; font-family: var(--font-mono); white-space: nowrap; }
  .bar { display: inline-block; width: 48px; height: 4px; margin-right: var(--s-2); vertical-align: middle; border-radius: 2px; background: var(--bg-4); overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--success); }
  .ev { border: 0; background: none; padding: 0; color: var(--text-2); font: inherit; text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
  .ev:hover { color: var(--text-1); }
  .ev:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
</style>
