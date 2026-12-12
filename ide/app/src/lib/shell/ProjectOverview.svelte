<!-- Default sidebar: the project, and with `full` its jobs (from the jobs store) and the files changed in the
     working tree. Pages that have nothing to do with jobs (Home, Memory, Library, Style) show the project only. -->
<script lang="ts">
  import { app } from "../state/app.svelte";
  import { projects } from "../state/projects.svelte";
  import { prefs } from "../state/prefs.svelte";
  import { Chip, ProjectIcon } from "../ui";
  import { git } from "../ipc/api";
  import type { GitStatus } from "../ipc/gen";
  import { EmptyState, Skeleton, StatusGlyph } from "../ui";
  import { ago } from "./runStatus";
  import { openJob } from "./projectActions";
  import { jobs, jobLine, JOB_WORDS, type JobStatus } from "../state/jobs.svelte";
  import FolderOpen from "@lucide/svelte/icons/folder-open";

  let { full = true }: { full?: boolean } = $props();

  let status = $state<GitStatus | null>(null);
  let gitError = $state(false);

  $effect(() => {
    const cwd = app.cwd;
    if (!full) return;
    status = null;
    gitError = false;
    if (!cwd) return;
    let live = true;
    git.status(cwd).then(
      (s) => live && (status = s),
      () => live && (gitError = true),
    );
    return () => (live = false);
  });

  // Only this project's jobs: real projects never show demo rows.
  const projectJobs = $derived(jobs.forProject(app.cwd));
  const GLYPH: Record<JobStatus, "pending" | "needs_you" | "running" | "retired" | "parked"> = { plan: "needs_you", needs_you: "needs_you", working: "running", done: "retired", stopped: "parked" };
  const letter = (f: { index: string; worktree: string }) => (f.worktree.trim() || f.index.trim() || "M");
  const fileWord: Record<string, string> = { M: "Modified", A: "Added", D: "Deleted", R: "Renamed", "?": "New, not tracked", U: "Conflict" };
</script>

<div class="overview">
  {#if !app.cwd}
    <EmptyState compact title="No project open" body="Add a project and its runs and changed files show up here.">
      {#snippet icon()}<FolderOpen size={24} strokeWidth={1.5} />{/snippet}
    </EmptyState>
  {:else}
    <header class="proj">
      <span class="name" title={app.cwd}>{#if projects.active}<ProjectIcon project={projects.active} size={18} />{/if}{projects.active?.name ?? app.projectName}{#if projects.active?.demo}<Chip tone="info">Demo</Chip>{/if}</span>
      <span class="path mono" title={app.cwd}>{app.cwd}</span>
    </header>

    {#if full}
    <section aria-labelledby="sb-runs">
      <h3 id="sb-runs">Jobs <span class="count">{projectJobs.length || ""}</span></h3>
      {#if app.kernelState === "starting"}
        <div class="pad"><Skeleton lines={3} /></div>
      {:else if app.kernelState === "offline"}
        <p class="note danger">Jobs could not be loaded. Longhaul is not answering.</p>
      {:else if projectJobs.length === 0}
        <p class="note">No jobs yet. Turn on Long-horizon in a chat and it keeps working while you are away.</p>
      {:else}
        <ul class="list" role="list">
          {#each projectJobs as j (j.run)}
            <li>
              <button type="button" class="row" class:selected={j.run === app.activeRun} onclick={() => openJob(j.run)} title={j.goal}>
                <StatusGlyph status={GLYPH[j.status]} label={JOB_WORDS[j.status]} />
                <span class="main">
                  <span class="goal">{j.goal}</span>
                  <span class="meta">{#if prefs.advanced}<span class="mono">{j.run}</span> · {/if}{jobLine(j)} · {ago(j.updated)}</span>
                </span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section aria-labelledby="sb-changes">
      <h3 id="sb-changes">Changes <span class="count">{status?.files.length || ""}</span></h3>
      {#if gitError}
        <p class="note">This folder is not a git repository, or git is not installed.</p>
      {:else if !status}
        <div class="pad"><Skeleton lines={2} /></div>
      {:else if status.files.length === 0}
        <p class="note">Working tree is clean.</p>
      {:else}
        <ul class="list" role="list">
          {#each status.files as f (f.path)}
            {@const l = letter(f)}
            <li class="file" title={f.path}>
              <span class="fname">{f.path.split("/").pop()}</span>
              <span class="dir mono">{f.path.split("/").slice(0, -1).join("/")}</span>
              <span class="letter mono l-{l === '?' ? 'new' : l}" aria-label={fileWord[l] ?? l}>{l === "?" ? "U" : l}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
    {/if}
  {/if}
</div>

<style>
  .overview { display: flex; flex-direction: column; gap: var(--s-4); padding: var(--s-4) 0; overflow: auto; flex: 1; min-height: 0; }
  .proj { display: flex; flex-direction: column; gap: 2px; padding: 0 var(--s-4); min-width: 0; }
  .name { display: flex; align-items: center; gap: var(--s-2); font-size: var(--fs-14); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); color: var(--text-1); }
  .path { font-size: var(--fs-11); color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mono { font-family: var(--font-mono); }
  h3 {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    margin: 0 0 var(--s-1);
    padding: 0 var(--s-4);
    font-size: var(--fs-12);
    font-weight: var(--w-medium);
    color: var(--text-3);
  }
  .count { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .pad { padding: var(--s-2) var(--s-4); }
  .note { margin: 0; padding: var(--s-1) var(--s-4); color: var(--text-3); font-size: var(--fs-12); line-height: var(--lh-prose); }
  .note.danger { color: var(--danger); }
  .list { list-style: none; margin: 0; padding: 0 var(--s-2); display: flex; flex-direction: column; gap: 1px; }
  .row {
    display: flex;
    align-items: flex-start;
    gap: var(--s-3);
    width: 100%;
    padding: var(--s-2) var(--s-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .row :global(svg) { margin-top: 2px; }
  .row:hover { background: var(--bg-3); }
  .row.selected { background: var(--bg-4); }
  .main { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
  .goal { color: var(--text-1); overflow: hidden; text-overflow: ellipsis; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; line-height: var(--lh-ui); }
  .meta { font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .file { display: flex; align-items: baseline; gap: var(--s-2); height: var(--row-height); padding: 0 var(--s-2); border-radius: var(--radius-sm); min-width: 0; line-height: var(--row-height); }
  .file:hover { background: var(--bg-3); }
  .fname { color: var(--text-1); white-space: nowrap; flex: none; max-width: 60%; overflow: hidden; text-overflow: ellipsis; }
  .dir { flex: 1; min-width: 0; font-size: var(--fs-11); color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; direction: rtl; text-align: left; }
  .letter { flex: none; font-size: var(--fs-11); width: 14px; text-align: center; color: var(--text-2); }
  .l-M { color: var(--warn); }
  .l-A, .l-new { color: var(--success); }
  .l-D { color: var(--danger); }
</style>
