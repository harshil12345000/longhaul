<!-- ChangesPane: the files a chat changed, the diff of the selected one, "Open in Files" and "Undo this change".
     Size agnostic: the list sits above the diff at any width. Undo works by file name: it reverse applies this
     turn's patch (`diff` on the file, or the file's working changes when none is given) and writes the file back;
     a toast offers Redo. New files cannot be removed here yet (no delete command in the backend). -->
<script module lang="ts">
  export interface ChangedFile {
    /** Path relative to the project folder. */
    path: string;
    /** One letter as git prints it: M, A, D or U (untracked). Optional. */
    status?: string;
    /** This turn's unified diff for the file. When missing, the working changes from git are used. */
    diff?: string;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { fs, git } from "../../lib/ipc/api";
  import { app } from "../../lib/state/app.svelte";
  import { Button, Dialog, EmptyState, IconButton, toast } from "../../lib/ui";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import FileCode from "@lucide/svelte/icons/file-code";
  import { files as project } from "./files.svelte";
  import { diffStats, parseUnifiedDiff, reverseApply, splitPath } from "./files.logic";
  import FileIcon from "./FileIcon.svelte";
  import DiffView from "./DiffView.svelte";
  import EndBar from "./EndBar.svelte";

  interface Props {
    files: ChangedFile[];
    chatId?: string;
    /** Project folder; defaults to the open project. */
    root?: string;
    /** The chat's branch for the end bar. Defaults to the branch checked out in the project. */
    branch?: string | null;
    /** "Open in Files". Defaults to opening the file in the Files page. */
    onopen?: (path: string) => void;
    /** Called after a change was undone (or redone, with `redo` true). */
    onundo?: (path: string, redo: boolean) => void;
  }
  let { files, chatId, root, branch, onopen, onundo }: Props = $props();

  let selected = $state("");
  let confirm = $state<ChangedFile | null>(null);
  let confirmOpen = $state(false);
  let busy = $state(false);
  let undone = $state.raw<Record<string, string>>({});

  const base = $derived(root ?? app.cwd);
  // Branch name and git status for the end bar (shared project state, loaded once).
  $effect(() => {
    const b = base;
    if (b) untrack(() => project.ensure(b));
  });
  const current = $derived(files.find((f) => f.path === selected) ?? files[0]);
  const stats = $derived(
    Object.fromEntries(files.filter((f) => f.diff).map((f) => [f.path, parseUnifiedDiff(f.diff ?? "").map(diffStats)[0]])),
  );
  const abs = (p: string) => (base ? `${base}/${p}` : p);
  const isNew = (f: ChangedFile) => f.status === "A" || f.status === "U" || f.status === "?";

  function open(path: string) {
    if (onopen) onopen(path);
    else {
      project.openFile(path);
      app.open("files");
    }
  }

  async function undo(f: ChangedFile) {
    busy = true;
    try {
      const patch = f.diff ?? (await git.diff(base, abs(f.path), false));
      const fd = parseUnifiedDiff(patch).find((x) => x.newPath === f.path || x.oldPath === f.path) ?? parseUnifiedDiff(patch)[0];
      if (!fd) throw new Error("There is nothing to undo in this file.");
      if (fd.isNew) throw new Error("New files cannot be removed from here yet. Delete it in the Files page or the terminal.");
      const now = (await fs.read(abs(f.path))).text ?? "";
      const before = reverseApply(now, fd);
      if (before === null) throw new Error("The file changed after this turn, so the change cannot be undone automatically.");
      await fs.write(abs(f.path), before);
      undone = { ...undone, [f.path]: now };
      onundo?.(f.path, false);
      project.refreshGit();
      toast({ kind: "success", title: `Undid the change to ${splitPath(f.path).name}`, action: { label: "Redo", run: () => redo(f.path) } });
    } catch (e) {
      toast({ kind: "danger", title: "Could not undo", description: e instanceof Error ? e.message : String(e) });
    } finally {
      busy = false;
    }
  }

  async function redo(path: string) {
    const text = undone[path];
    if (text === undefined) return;
    try {
      await fs.write(abs(path), text);
      const { [path]: _, ...rest } = undone;
      undone = rest;
      onundo?.(path, true);
      project.refreshGit();
    } catch (e) {
      toast({ kind: "danger", title: "Could not redo", description: e instanceof Error ? e.message : String(e) });
    }
  }
</script>

<section class="changes" aria-label="Changes" data-testid="changes-pane" data-chat={chatId}>
  {#if !files.length}
    <EmptyState compact title="No changes yet" body="Files this chat changes show up here, with their diff." data-testid="changes-empty">
      {#snippet icon()}<FileCode size={28} strokeWidth={1.5} />{/snippet}
    </EmptyState>
  {:else}
    <header>
      <h3>{files.length} {files.length === 1 ? "file" : "files"} changed</h3>
    </header>
    <ul class="list" aria-label="Changed files">
      {#each files as f (f.path)}
        {@const p = splitPath(f.path)}
        {@const st = stats[f.path]}
        {@const gone = undone[f.path] !== undefined}
        <li class="row" class:on={current?.path === f.path} class:gone data-testid="changes-file">
          <button type="button" class="pick" aria-pressed={current?.path === f.path} title={f.path} onclick={() => (selected = f.path)}>
            <FileIcon name={p.name} size={13} />
            <span class="name">{p.name}</span>
            <span class="dir">{p.dir}</span>
            {#if gone}<span class="undone">Undone</span>
            {:else if st}<span class="st mono"><span class="add">+{st.added}</span> <span class="del">−{st.removed}</span></span>
            {:else if f.status}<span class="st mono">{f.status === "?" ? "U" : f.status}</span>{/if}
          </button>
          <IconButton label="Open {p.name} in Files" size="sm" onclick={() => open(f.path)}><FileCode size={13} /></IconButton>
          {#if gone}
            <Button size="sm" variant="ghost" onclick={() => redo(f.path)}>Redo</Button>
          {:else}
            <IconButton
              label={isNew(f) ? "New files cannot be undone here yet" : `Undo this change to ${p.name}`}
              size="sm"
              disabled={busy || isNew(f)}
              data-testid="changes-undo"
              onclick={() => {
                confirm = f;
                confirmOpen = true;
              }}><Undo2 size={13} /></IconButton>
          {/if}
        </li>
      {/each}
    </ul>
    {#if current}
      <div class="diff">
        {#key current.path + (current.diff ?? "") + (undone[current.path] ?? "")}
          {#if current.diff}
            <DiffView diff={current.diff} path={current.path} root={base} onopen={open} {chatId} />
          {:else}
            <DiffView path={current.path} root={base} onopen={open} {chatId} />
          {/if}
        {/key}
      </div>
    {/if}
    {#if base}<EndBar root={base} {branch} current={project.root === base ? (project.status?.branch ?? null) : undefined} paths={files.map((f) => f.path)} ondeleted={() => project.refreshGit()} />{/if}
  {/if}
</section>

<Dialog bind:open={confirmOpen} title="Undo the change to {confirm ? splitPath(confirm.path).name : 'this file'}?" size="sm">
  <p class="body">The file goes back to how it was before this turn. Other files stay as they are, and you can redo it right after.</p>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (confirmOpen = false)}>Cancel</Button>
    <Button variant="primary" data-testid="changes-undo-confirm" onclick={() => { confirmOpen = false; if (confirm) undo(confirm); }}>Undo change</Button>
  {/snippet}
</Dialog>

<style>
  .changes { container: changes / inline-size; flex: 1; min-height: 0; min-width: 0; height: 100%; display: flex; flex-direction: column; background: var(--bg-1); }
  header { display: flex; align-items: center; height: 32px; padding: 0 var(--s-4); flex: none; }
  h3 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); }
  .list { list-style: none; margin: 0; padding: 0 0 var(--s-2); max-height: 38%; overflow: auto; flex: none; border-bottom: 1px solid var(--border-subtle); }
  .row { display: flex; align-items: center; gap: var(--s-1); height: 28px; padding-right: var(--s-2); }
  .row:hover { background: var(--bg-3); }
  .row.on { background: var(--bg-4); }
  .pick { flex: 1; min-width: 0; display: flex; align-items: center; gap: var(--s-2); height: 100%; padding: 0 var(--s-2) 0 var(--s-4); border: 0; background: transparent; color: var(--text-1); font: inherit; text-align: left; cursor: pointer; }
  .name { flex: none; max-width: 55%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .gone .name { text-decoration: line-through; color: var(--text-3); }
  .dir { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); }
  .st { flex: none; color: var(--text-2); }
  .add { color: var(--success); }
  .del { color: var(--danger); }
  .undone { flex: none; font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: var(--radius-xs); padding: 0 var(--s-1); }
  .diff { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .body { margin: 0; color: var(--text-2); line-height: var(--lh-prose); }
  @container changes (max-width: 420px) {
    .dir { display: none; }
  }
</style>
