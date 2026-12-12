<!-- Source control: branch, a commit box, staged and unstaged files (stage and unstage by name, there is no
     "stage all"), and the recent log. Clicking a file opens its diff. -->
<script lang="ts">
  import { Button } from "../../lib/ui";
  import Plus from "@lucide/svelte/icons/plus";
  import Minus from "@lucide/svelte/icons/minus";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import { ago } from "../../lib/shell/runStatus";
  import { files } from "./files.svelte";
  import { isStaged, isUnstaged, markOf, splitPath } from "./files.logic";
  import FileIcon from "./FileIcon.svelte";

  let message = $state("");
  let busy = $state(false);
  let showLog = $state(false);

  const all = $derived(files.status?.files ?? []);
  const staged = $derived(all.filter(isStaged));
  const unstaged = $derived(all.filter(isUnstaged));
  const canCommit = $derived(staged.length > 0 && message.trim().length > 0 && !busy);
  const WORDS: Record<string, string> = { M: "modified", A: "added", D: "deleted", R: "renamed", U: "untracked", C: "conflict" };

  async function commit() {
    if (!canCommit) return;
    busy = true;
    if (await files.commit(message)) message = "";
    busy = false;
  }
</script>

{#snippet row(f: { path: string; index: string; worktree: string }, inIndex: boolean)}
  {@const p = splitPath(f.path)}
  {@const m = inIndex ? (f.index === "A" ? "A" : markOf({ ...f, worktree: " " })) : markOf(f)}
  {@const open = files.activeTab?.kind === "diff" && files.activeTab.path === f.path && files.activeTab.staged === inIndex}
  <li class="file" class:open data-mark={m}>
    <button type="button" class="open-diff" title="Show the {inIndex ? 'staged' : 'working'} changes of {f.path}" onclick={() => files.openDiff(f.path, inIndex)} data-testid="git-file">
      <FileIcon name={p.name} size={13} />
      <span class="name">{p.name}</span>
      <span class="dir">{p.dir}</span>
    </button>
    {#if inIndex}
      <button type="button" class="act" aria-label="Unstage {p.name}" title="Unstage" data-testid="git-unstage" onclick={() => files.unstage([f.path])}><Minus size={13} /></button>
    {:else}
      <button type="button" class="act" aria-label="Stage {p.name}" title="Stage" data-testid="git-stage" onclick={() => files.stage([f.path])}><Plus size={13} /></button>
    {/if}
    <span class="mark" aria-label={WORDS[m]}>{m}</span>
  </li>
{/snippet}

<section class="git" data-testid="git-panel" aria-label="Source control">
  <header>
    <h3>Changes {#if all.length}<span class="count">{all.length}</span>{/if}</h3>
    {#if files.status?.branch}
      <span class="branch" title="Branch {files.status.branch}{files.status.ahead ? `, ${files.status.ahead} commits ahead` : ''}">
        <GitBranch size={12} aria-hidden="true" />
        <span class="bname">{files.status.branch}</span>
        {#if files.status.ahead}<span class="ahead">↑{files.status.ahead}</span>{/if}
      </span>
    {/if}
    <button type="button" class="act always" aria-label="Refresh changes" title="Refresh" onclick={() => files.refreshGit()}><RotateCw size={12} /></button>
  </header>

  {#if files.gitError && /not a git repository/i.test(files.gitError)}
    <!-- A plain folder is a normal project, not a git failure. -->
    <p class="note">This folder is not a git repository.</p>
  {:else if files.gitError}
    <p class="note error" role="alert">Git did not answer: {files.gitError} <button type="button" class="link" onclick={() => files.refreshGit()}>Try again</button></p>
  {:else if files.status && !files.status.is_repo}
    <p class="note">This folder is not a git repository.</p>
  {:else if files.status}
    <div class="commit">
      <textarea
        bind:value={message}
        rows="2"
        placeholder={staged.length ? "Commit message" : "Stage files to commit them"}
        aria-label="Commit message"
        data-testid="commit-message"
        onkeydown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            commit();
          }
        }}
      ></textarea>
      <Button variant="primary" size="sm" disabled={!canCommit} loading={busy} onclick={commit} data-testid="git-commit" title="Ctrl+Enter">
        {staged.length ? `Commit ${staged.length} ${staged.length === 1 ? "file" : "files"}` : "Commit"}
      </Button>
    </div>

    {#if !all.length}
      <p class="note">No changes. The working tree matches the last commit.</p>
    {/if}
    {#if staged.length}
      <h4>Staged</h4>
      <ul data-testid="git-staged">{#each staged as f (f.path)}{@render row(f, true)}{/each}</ul>
    {/if}
    {#if unstaged.length}
      <h4>Not staged</h4>
      <ul data-testid="git-unstaged">{#each unstaged as f (f.path)}{@render row(f, false)}{/each}</ul>
    {/if}

    {#if files.log.length}
      <button type="button" class="logtoggle" aria-expanded={showLog} onclick={() => (showLog = !showLog)}>
        <span class="chev" class:open={showLog} aria-hidden="true"><ChevronRight size={12} /></span>History
      </button>
      {#if showLog}
        <ol class="log">
          {#each files.log.slice(0, 12) as c (c.hash)}
            <li title="{c.short} {c.subject}, {c.author}">
              <span class="hash">{c.short}</span>
              <span class="subject">{c.subject}</span>
              <span class="when">{ago(c.time_ms)}</span>
            </li>
          {/each}
        </ol>
      {/if}
    {/if}
  {/if}
</section>

<style>
  .git { --mark-warn: var(--warn); --mark-add: var(--success); --mark-del: var(--danger); }
  :global([data-theme="light"]) .git { --mark-warn: oklch(from var(--warn) calc(l - 0.07) c h); --mark-add: oklch(from var(--success) calc(l - 0.06) c h); --mark-del: oklch(from var(--danger) calc(l - 0.06) c h); }
  .git { display: flex; flex-direction: column; padding: var(--s-2) 0 var(--s-3); border-top: 1px solid var(--border-subtle); min-height: 0; overflow: auto; }
  header { display: flex; align-items: center; gap: var(--s-2); padding: 0 var(--s-3) 0 var(--s-4); min-height: 26px; }
  h3 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); display: flex; align-items: center; gap: var(--s-2); }
  .count { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: var(--radius-xs); padding: 0 var(--s-1); }
  .branch { display: inline-flex; align-items: center; gap: var(--s-1); min-width: 0; margin-left: auto; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); }
  .bname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ahead { color: var(--text-2); }
  .commit { display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-2) var(--s-3) var(--s-3) var(--s-4); }
  textarea {
    resize: none;
    min-height: 44px;
    padding: var(--s-2) var(--s-3);
    border: 1px solid var(--border-control);
    border-radius: var(--radius-sm);
    background: var(--bg-0);
    color: var(--text-1);
    font: inherit;
    line-height: var(--lh-ui);
    outline: none;
  }
  textarea::placeholder { color: var(--text-3); }
  textarea:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  h4 { margin: var(--s-2) 0 var(--s-1); padding: 0 var(--s-4); font-size: var(--fs-11); font-weight: var(--w-strong); color: var(--text-3); }
  ul, ol { list-style: none; margin: 0; padding: 0; }
  .file { position: relative; display: flex; align-items: center; height: 26px; padding-right: var(--s-3); }
  .file:hover, .file.open { background: var(--bg-3); }
  .file.open { background: var(--bg-4); }
  .open-diff { flex: 1; min-width: 0; display: flex; align-items: center; gap: var(--s-2); height: 100%; padding: 0 var(--s-2) 0 var(--s-4); border: 0; background: transparent; color: var(--text-1); text-align: left; cursor: pointer; }
  .name { flex: none; max-width: 60%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dir { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); }
  .act { display: inline-flex; align-items: center; justify-content: center; width: 20px; height: 20px; padding: 0; border: 0; border-radius: var(--radius-xs); background: transparent; color: var(--text-2); cursor: pointer; opacity: 0; flex: none; }
  .act.always { opacity: 1; color: var(--text-3); }
  .file:hover .act, .file:focus-within .act, .act:focus-visible { opacity: 1; }
  .act:hover { background: var(--bg-4); color: var(--text-1); }
  .mark { width: 14px; text-align: center; font-family: var(--font-mono); font-size: var(--fs-11); font-weight: 600; flex: none; }
  .file[data-mark="M"] .mark { color: var(--mark-warn); }
  .file[data-mark="A"] .mark, .file[data-mark="U"] .mark { color: var(--mark-add); }
  .file[data-mark="D"] .mark, .file[data-mark="C"] .mark { color: var(--mark-del); }
  .note { margin: var(--s-2) var(--s-4); color: var(--text-3); font-size: var(--fs-12); line-height: var(--lh-prose); }
  .note.error { color: var(--mark-del); }
  .link { border: 0; padding: 0; background: none; color: var(--text-1); text-decoration: underline; cursor: pointer; font: inherit; }
  .logtoggle { display: flex; align-items: center; gap: var(--s-1); margin-top: var(--s-3); padding: 0 var(--s-4); height: 24px; border: 0; background: transparent; color: var(--text-3); font: inherit; font-size: var(--fs-11); font-weight: var(--w-strong); cursor: pointer; text-align: left; }
  .logtoggle:hover { color: var(--text-1); }
  .chev { display: inline-flex; transition: transform var(--dur-fast) var(--ease-out); }
  .chev.open { transform: rotate(90deg); }
  .log li { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; gap: var(--s-2); align-items: baseline; padding: var(--s-1) var(--s-3) var(--s-1) var(--s-4); font-size: var(--fs-12); }
  .hash { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--accent); }
  .subject { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-2); }
  .when { color: var(--text-3); font-size: var(--fs-11); white-space: nowrap; }
</style>
