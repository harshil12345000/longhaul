<!-- Where this chat works (folder and branch, full path in the tooltip) and what it used (memory, skills, agents),
     as one line of chips. Resource chips appear only when their count is not zero. -->
<script lang="ts">
  import Folder from "@lucide/svelte/icons/folder";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import Brain from "@lucide/svelte/icons/brain";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Bot from "@lucide/svelte/icons/bot";
  import { folderName } from "./vitals.logic";

  let {
    cwd, branch, memory, skills, agents, onmemory,
  }: { cwd: string; branch: string | null; memory: string[]; skills: string[]; agents: string[]; onmemory: () => void } = $props();
</script>

<div class="where" data-testid="vitals-where">
  <span class="chip" title={cwd}><Folder size={12} aria-hidden="true" /><span class="t mono">{folderName(cwd)}</span></span>
  {#if branch}<span class="chip" title="Branch {branch}"><GitBranch size={12} aria-hidden="true" /><span class="t mono">{branch}</span></span>{/if}
  {#if memory.length}
    <button type="button" class="chip btn" title={memory.join("\n")} data-testid="vitals-where-memory" onclick={onmemory}>
      <Brain size={12} aria-hidden="true" />Memory<span class="n">{memory.length}</span>
    </button>
  {/if}
  {#if skills.length}
    <span class="chip" title={skills.join("\n")}><Sparkles size={12} aria-hidden="true" />Skills<span class="n">{skills.length}</span></span>
  {/if}
  {#if agents.length}
    <span class="chip" title={agents.join("\n")}><Bot size={12} aria-hidden="true" />Agents<span class="n">{agents.length}</span></span>
  {/if}
</div>

<style>
  .where { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-1) var(--s-2); min-width: 0; }
  .chip {
    display: inline-flex; align-items: center; gap: 6px; height: 22px; max-width: 100%; min-width: 0; padding: 0 var(--s-2);
    border-radius: 11px; background: var(--bg-3); color: var(--text-2); font: inherit; font-size: var(--fs-11); border: 0;
  }
  .chip :global(svg) { flex: none; color: var(--text-3); }
  .t { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-1); }
  .mono { font-family: var(--font-mono); }
  .n { font-family: var(--font-mono); color: var(--text-1); }
  .btn { cursor: pointer; }
  .btn:hover { background: var(--bg-4); color: var(--text-1); }
  .btn:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
</style>
