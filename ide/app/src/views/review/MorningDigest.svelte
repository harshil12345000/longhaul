<!-- Morning digest: one sentence whose numbers are links, at most three figures, two actions and
     the list of what landed, each opening its diff. Every number comes from the jobs store, so it matches
     the rail badge, the sidebar, Home and the job header. -->
<script lang="ts">
  import { Button, Chip, Dialog, IconButton } from "../../lib/ui";
  import X from "@lucide/svelte/icons/x";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import { app } from "../../lib/state/app.svelte";
  import { jobs, needsWords } from "../../lib/state/jobs.svelte";
  import { totals as sumJobs } from "../../lib/state/jobs.logic";
  import { providerName } from "../../lib/shell/quota.logic";
  import { queue } from "./queue.svelte";
  import { awayWords, digestFromRecords, groupOf, plural, type Landed } from "./review.logic";
  import ChangesPane, { type ChangedFile } from "../files/ChangesPane.svelte";

  const since = $derived(queue.since);
  const projectJobs = $derived(jobs.forProject(app.cwd));
  const t = $derived(sumJobs(projectJobs));
  const waitingOk = $derived(queue.list.filter((e) => e.phase === "open" && groupOf(e.card) === "ok").length);
  /** What landed, from the same records as the counts; diffs from the backend digest when it sent them. */
  const landed = $derived.by((): Landed[] => {
    const byTitle = new Map((queue.digest?.landed ?? []).map((l) => [l.title, l]));
    return projectJobs.flatMap((j) => digestFromRecords(jobs.records(j.run), 0, 0).landed).map((l) => {
      const b = byTitle.get(l.title);
      return b ? { ...l, added: b.added, removed: b.removed, diff: b.diff, checks: Math.max(l.checks, b.checks) } : l;
    });
  });
  const minutes = $derived(Math.max(1, Math.ceil(((t.needsYou + waitingOk) * 50) / 60)));
  const show = $derived(t.jobs > 0 || !!queue.digest);
  let listOpen = $state(false);
  let diffOpen = $state(false);
  let diffTitle = $state("");
  let diffFiles = $state.raw<ChangedFile[]>([]);

  function filesOf(items: Landed[]): ChangedFile[] {
    const out: ChangedFile[] = [];
    const seen = new Set<string>();
    for (const l of items) {
      // the backend sends one diff per landed item; attach it to the file it touches, others fall back to git
      for (const f of l.files) {
        if (seen.has(f)) continue;
        seen.add(f);
        out.push({ path: f, status: "M", diff: l.diff && l.diff.includes(`b/${f}`) ? l.diff : undefined });
      }
    }
    return out;
  }
  function openDiff(items: Landed[], title: string) {
    diffFiles = filesOf(items);
    diffTitle = title;
    diffOpen = true;
  }
  function firstNeeds() {
    const i = queue.list.findIndex((e) => e.phase === "open" && groupOf(e.card) === "needs");
    if (i >= 0) queue.go(i);
  }
</script>

{#if show}
  <section class="digest" data-testid="morning-digest" aria-labelledby="dg-title">
    <header>
      <h2 id="dg-title" data-testid="since-you-left">Since you left{#if since}<span class="ago">{awayWords(since.away_s)}</span>{/if}</h2>
      <IconButton label="Hide the digest" size="sm" onclick={() => (queue.sinceOpen = false)}><X size={14} /></IconButton>
    </header>
    <p class="sentence" data-testid="digest-sentence">
      While you were away:
      <button type="button" class="n" onclick={() => (listOpen = !listOpen)} aria-expanded={listOpen}>{plural(t.landed, "task")} landed and checked</button>,
      <button type="button" class="n" onclick={() => openDiff(landed, "Everything that changed")} disabled={!landed.length}>{plural(t.filesChanged, "file")} changed</button>,
      {t.checksPassed} of {t.checksRun} checks passed,
      <span class:thrown={t.thrown > 0}>{t.thrown} thrown away</span>.
      {#if t.needsYou}<button type="button" class="n warn" onclick={firstNeeds}>{needsWords(t.needsYou)}</button>{:else}Nothing blocks the agents{/if}{#if t.needsYou || waitingOk}, about {plural(minutes, "minute")} of your time{/if}.
    </p>
    <dl class="figs">
      <div><dt>Landed</dt><dd>{t.landed}</dd></div>
      <div class:warn={t.needsYou > 0}><dt>Need you</dt><dd>{t.needsYou}</dd></div>
      <div><dt>{jobs.usage ? `${providerName(jobs.usage.provider)} usage` : "Usage"}</dt><dd>{jobs.usage ? jobs.usage.words : "not known"}</dd></div>
    </dl>
    <div class="acts">
      <Button variant="secondary" onclick={() => queue.approveAll()} disabled={!waitingOk} data-testid="digest-approve-all">Approve all checked{#if waitingOk} ({waitingOk}){/if}</Button>
      <Button variant="ghost" onclick={() => openDiff(landed, "Keep, PR or throw away")} disabled={!landed.length} data-testid="digest-keep">Keep, PR or throw away</Button>
      <button type="button" class="toggle" aria-expanded={listOpen} onclick={() => (listOpen = !listOpen)}>
        <ChevronDown size={14} aria-hidden="true" style="transform: rotate({listOpen ? 180 : 0}deg)" />
        {listOpen ? "Hide" : "Show"} what landed
      </button>
    </div>
    {#if listOpen}
      <ul class="landed" data-testid="digest-landed">
        {#each landed as l (l.id)}
          <li>
            <button type="button" class="lrow" onclick={() => openDiff([l], l.title)}>
              <FileDiff size={14} aria-hidden="true" />
              <span class="lt" title={l.title}>{l.title}</span>
              <Chip tone={l.asked ? "provisional" : "success"}>{l.asked ? "Waiting for your OK" : "Landed on its own"}</Chip>
              <span class="lm">{plural(l.files.length, "file")}{#if l.added || l.removed}, <span class="add">+{l.added}</span> <span class="del">−{l.removed}</span>{/if}, {plural(l.checks, "check")} passed</span>
            </button>
          </li>
        {/each}
        {#if !landed.length}<li class="none">Nothing landed while you were away.</li>{/if}
      </ul>
    {/if}
  </section>
{/if}

<Dialog bind:open={diffOpen} title={diffTitle} description="Keep it, open a PR or undo any file. Undo works file by file and can be redone." size="lg">
  <div class="diffwrap"><ChangesPane files={diffFiles} chatId="inbox" /></div>
</Dialog>

<style>
  .digest { display: flex; flex-direction: column; gap: var(--s-3); padding: var(--s-4); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); box-shadow: var(--highlight-top); min-width: 0; }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); }
  h2 { margin: 0; font-size: var(--fs-14); font-weight: var(--w-strong); }
  .ago { margin-left: 0.35em; font-weight: var(--w-regular); color: var(--text-3); }
  .sentence { margin: 0; font-size: var(--fs-14); line-height: var(--lh-prose); color: var(--text-2); text-wrap: pretty; }
  .n { border: 0; padding: 0; background: none; font: inherit; color: var(--text-1); font-weight: var(--w-medium); text-decoration: underline; text-decoration-color: var(--border-strong); text-underline-offset: 3px; cursor: pointer; }
  .n:hover:not(:disabled) { text-decoration-color: currentColor; }
  .n:disabled { cursor: default; text-decoration: none; }
  .n:focus-visible { outline: none; box-shadow: var(--focus-ring); border-radius: var(--radius-xs); }
  .n.warn, .warn dd { color: var(--warn); }
  .thrown { color: var(--text-1); }
  .figs { display: flex; gap: var(--s-6); margin: 0; flex-wrap: wrap; }
  .figs div { display: flex; flex-direction: column-reverse; gap: 2px; }
  .figs dt { font-size: var(--fs-12); color: var(--text-3); }
  .figs dd { margin: 0; font-family: var(--font-mono); font-size: var(--fs-20); font-weight: 600; color: var(--text-1); line-height: 1.2; }
  .add { margin-left: 0.35em; color: var(--success); font-family: var(--font-mono); }
  .del { color: var(--danger); font-family: var(--font-mono); }
  .acts { display: flex; align-items: center; gap: var(--s-2); flex-wrap: wrap; }
  .toggle { display: inline-flex; align-items: center; gap: var(--s-1); margin-left: auto; border: 0; background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; padding: var(--s-1) var(--s-2); border-radius: var(--radius-xs); }
  .toggle:hover { color: var(--text-1); background: var(--bg-3); }
  .toggle:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .landed { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 1px; border-top: 1px solid var(--border-subtle); padding-top: var(--s-2); }
  .lrow { display: flex; align-items: center; gap: var(--s-2); width: 100%; min-width: 0; padding: var(--s-2); border: 0; border-radius: var(--radius-sm); background: none; color: inherit; font: inherit; font-size: var(--fs-13); text-align: left; cursor: pointer; flex-wrap: wrap; }
  .lrow:hover { background: var(--bg-3); }
  .lrow:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .lrow :global(svg) { color: var(--text-3); flex: none; }
  .lt { flex: 1 1 200px; min-width: 0; color: var(--text-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .lm { font-size: var(--fs-12); color: var(--text-3); white-space: nowrap; }
  .none { font-size: var(--fs-12); color: var(--text-3); padding: var(--s-2); }
  .diffwrap { height: min(60vh, 560px); display: flex; min-height: 0; }
</style>
