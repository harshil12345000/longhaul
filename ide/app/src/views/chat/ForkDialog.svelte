<!-- Confirm dialog for "Rewind conversation to here" and "Fork from here". States exactly what happens;
     for a rewind it offers "Also put the files back" and lists those files (chat_rewind_files with confirm false)
     before anything changes. -->
<script lang="ts">
  import { Button, Checkbox, Dialog } from "../../lib/ui";
  import { chat } from "../../lib/ipc/api";
  import type { RewindFile } from "../../lib/ipc/gen";
  import { chats, plain, type ChatTab } from "./chat.svelte";
  import { forkWords, type ForkMode } from "./fork.logic";

  let { open = $bindable(false), tab, userKey, mode }: { open?: boolean; tab: ChatTab | null; userKey: string | null; mode: ForkMode } = $props();

  let filesBack = $state(false);
  let busy = $state(false);
  let preview = $state<{ state: "idle" | "loading" | "ready" | "error"; files: RewindFile[]; error: string }>({ state: "idle", files: [], error: "" });

  const item = $derived(tab && userKey ? tab.state.items.find((x) => x.key === userKey) : null);
  const text = $derived(item && item.kind === "user" ? item.text : "");
  const turnId = $derived(tab && userKey ? tab.checkpoints[userKey] ?? null : null);
  const words = $derived(forkWords(mode, mode === "rewind" && filesBack, preview.state === "ready" ? preview.files.length : null));

  // Fresh choices each time the dialog opens.
  $effect(() => {
    if (open) {
      filesBack = false;
      busy = false;
      preview = { state: "idle", files: [], error: "" };
    }
  });

  async function loadPreview(): Promise<void> {
    if (!tab?.chatId || !turnId) return;
    preview = { state: "loading", files: [], error: "" };
    try {
      const r = await chat.rewindFiles(tab.chatId, turnId, false);
      preview = { state: "ready", files: r.files, error: "" };
    } catch (e) {
      preview = { state: "error", files: [], error: plain(e, "The list of files could not be read.") };
    }
  }

  async function confirm(): Promise<void> {
    if (!tab || !userKey || busy) return;
    busy = true;
    const ok = await chats.fork(tab, userKey, mode, mode === "rewind" && filesBack);
    busy = false;
    if (ok) open = false;
  }

  const CHANGE: Record<string, string> = { modified: "Changed", added: "Added, will be removed", deleted: "Deleted, will come back" };
</script>

<Dialog bind:open title={words.title} description={words.body} size="md" data-testid="fork-dialog">
  {#if text}
    <blockquote class="quote" data-testid="fork-quote" title={text}>{text}</blockquote>
  {/if}
  {#if mode === "rewind"}
    <div class="files">
      <Checkbox
        bind:checked={filesBack}
        disabled={!turnId}
        label="Also put the files back"
        hint={turnId ? "Files changed since this message go back to how they were before it." : "Not available for this message: it was sent before this chat was opened, or the chat restarted since."}
        onchange={(on) => on && void loadPreview()}
        data-testid="fork-files"
      />
      {#if filesBack}
        <div class="list" aria-live="polite">
          {#if preview.state === "loading"}<p class="quiet">Looking at the files…</p>
          {:else if preview.state === "error"}<p class="err" role="alert">{preview.error}</p>
          {:else if preview.state === "ready" && !preview.files.length}<p class="quiet">No files changed since this message.</p>
          {:else if preview.state === "ready"}
            <ul data-testid="fork-file-list">
              {#each preview.files as f (f.path)}<li><span class="path" title={f.path}>{f.path}</span><span class="ch {f.change}">{CHANGE[f.change] ?? f.change}</span></li>{/each}
            </ul>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" data-testid="fork-confirm" loading={busy} disabled={mode === "rewind" && filesBack && preview.state !== "ready"} onclick={confirm}>{words.confirm}</Button>
  {/snippet}
</Dialog>

<style>
  .quote {
    margin: 0; padding: var(--s-2) var(--s-3); border-left: 2px solid var(--border-strong); background: var(--bg-3); border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
    color: var(--text-1); font-size: var(--fs-13); line-height: var(--lh-prose); white-space: pre-wrap; overflow-wrap: anywhere;
    display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden;
  }
  .files { margin-top: var(--s-4); }
  .list { margin: var(--s-2) 0 0 calc(16px + var(--s-3)); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-1); max-height: 200px; overflow: auto; }
  li { display: flex; gap: var(--s-3); align-items: baseline; min-width: 0; font-size: var(--fs-12); }
  .path { font-family: var(--font-mono); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; flex: 1; }
  .ch { color: var(--text-3); white-space: nowrap; flex: none; }
  .ch.added { color: var(--warn); }
  .quiet { margin: 0; color: var(--text-3); font-size: var(--fs-12); }
  .err { margin: 0; color: var(--danger); font-size: var(--fs-12); }
</style>
