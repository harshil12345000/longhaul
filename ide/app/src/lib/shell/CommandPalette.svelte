<!-- The command palette (Ctrl+K, Ctrl+Shift+Space). bits-ui Command for keyboard and listbox wiring;
     ranking is ours (palette.logic.ts) so it is tested. Matches are bold, not colored.
     Chats: from two characters on, past chats of every account whose title, text or project matches
     (chatSearch.svelte.ts); Enter opens the chat. -->
<script lang="ts">
  import { Command } from "bits-ui";
  import { app } from "../state/app.svelte";
  import { Dialog, Kbd, ProjectIcon, toast } from "../ui";
  import { allCommands, recent } from "./commands.svelte";
  import type { PaletteEntry } from "./commands.svelte";
  import { rank, segments } from "./palette.logic";
  import { ChatSearch, openChatHit } from "./chatSearch.svelte";
  import { projectLabel, shouldSearch, whenLabel } from "./chatSearch.logic";
  import HitText from "./HitText.svelte";
  import type { ChatHit } from "../ipc/gen";
  import Search from "@lucide/svelte/icons/search";
  import MessageSquare from "@lucide/svelte/icons/message-square";

  let query = $state("");
  const commands = $derived(app.paletteOpen ? allCommands() : []);
  const groups = $derived(rank(commands, query, recent.ids));
  const found = new ChatSearch(8);
  const searching = $derived(shouldSearch(query));
  const now = $derived(found.hits.length ? Date.now() : 0);

  $effect(() => {
    if (!app.paletteOpen) query = "";
  });
  $effect(() => {
    found.set(app.paletteOpen ? query : "");
  });
  const hitValue = (h: ChatHit) => `chat:${h.account_id}:${h.session_id}`;
  // Chat hits arrive after the commands: keep the highlighted row one that exists, so the input never points at
  // a row that is gone (aria-activedescendant).
  let selected = $state("");
  const values = $derived([...groups.flatMap((g) => g.items.map((r) => r.item.id)), ...(searching ? found.hits.map(hitValue) : [])]);
  $effect(() => {
    if (!values.includes(selected)) selected = values[0] ?? "";
  });

  async function run(c: PaletteEntry) {
    app.paletteOpen = false;
    recent.push(c.id);
    try {
      await c.run();
    } catch (e) {
      toast({ kind: "danger", title: `Could not ${c.title.charAt(0).toLowerCase()}${c.title.slice(1)}`, description: e instanceof Error ? e.message : String(e) });
    }
  }

  function openHit(h: ChatHit) {
    app.paletteOpen = false;
    openChatHit(h);
  }
</script>

<Dialog bind:open={app.paletteOpen} title="Command palette" hideTitle size="lg" top="14vh" data-testid="command-palette">
  <Command.Root shouldFilter={false} loop class="cmd" label="Command palette" bind:value={selected}>
    <div class="search">
      <Search size={16} aria-hidden="true" />
      <Command.Input bind:value={query} placeholder="Type a command or search chats" class="cmd-input" data-testid="palette-input" />
      <Kbd keys="Esc" size="sm" />
    </div>
    <Command.List class="cmd-list" tabindex={0}>
      <Command.Viewport>
        <Command.Empty class="cmd-empty">
          {#if searching && found.status === "searching"}
            <span data-testid="palette-chats-searching">Searching past chats…</span>
          {:else if searching && found.status === "error"}
            <span title={found.error ?? ""}>Nothing matches “{query}”. Past chats could not be searched right now.</span>
          {:else}
            Nothing matches “{query}”. Try a view name, “theme”, or words from a past chat.
          {/if}
        </Command.Empty>
        {#each groups as g (g.section)}
          <Command.Group value={g.section} class="cmd-group">
            <Command.GroupHeading class="cmd-heading">{g.section}</Command.GroupHeading>
            <Command.GroupItems>
              {#each g.items as r (r.item.id)}
                <Command.Item value={r.item.id} onSelect={() => run(r.item)} class="cmd-item" data-testid="palette-item">
                  {#if r.item.project}<ProjectIcon project={r.item.project} size={16} />{/if}
                  <span class="title">
                    {#each segments(r.item.title, r.ranges) as s, i (i)}{#if s.hit}<b>{s.text}</b>{:else}{s.text}{/if}{/each}
                  </span>
                  {#if r.item.hint}<span class="hint">{r.item.hint}</span>{/if}
                  {#if r.item.keys}<Kbd keys={r.item.keys} size="sm" />{/if}
                </Command.Item>
              {/each}
            </Command.GroupItems>
          </Command.Group>
        {/each}
        {#if searching && found.hits.length}
          <Command.Group value="Chats" class="cmd-group" data-testid="palette-chats">
            <Command.GroupHeading class="cmd-heading">Chats</Command.GroupHeading>
            <Command.GroupItems>
              {#each found.hits as h (h.account_id + h.session_id)}
                <Command.Item value={hitValue(h)} onSelect={() => openHit(h)} class="cmd-item chat-hit" data-testid="palette-chat-hit">
                  <MessageSquare size={15} class="hit-icon" aria-hidden="true" />
                  <span class="hit-body">
                    <span class="hit-top">
                      <span class="hit-title"><HitText text={h.title} query={found.answered} /></span>
                      <span class="hit-meta">{projectLabel(h.project_path)} · {whenLabel(h.when, now)}</span>
                    </span>
                    {#if h.snippet && h.snippet !== h.title}<span class="hit-snippet"><HitText text={h.snippet} query={found.answered} /></span>{/if}
                  </span>
                </Command.Item>
              {/each}
            </Command.GroupItems>
          </Command.Group>
        {/if}
      </Command.Viewport>
    </Command.List>
    <footer class="foot">
      <span><Kbd keys="ArrowUp" size="sm" /><Kbd keys="ArrowDown" size="sm" /> move</span>
      <span><Kbd keys="Enter" size="sm" /> run or open</span>
      <span><Kbd keys="Ctrl+/" size="sm" /> all shortcuts</span>
    </footer>
  </Command.Root>
</Dialog>

<style>
  :global(.rt-dialog.lg:has(.cmd)) { width: min(calc(100vw - 48px), 640px); }
  :global(.rt-dialog:has(.cmd) .rt-dialog-body) { padding: 0; display: flex; flex-direction: column; min-height: 0; }
  :global(.cmd) { display: flex; flex-direction: column; min-height: 0; max-height: min(480px, 66vh); }
  .search { display: flex; align-items: center; gap: var(--s-3); padding: 0 var(--s-4); height: 48px; border-bottom: 1px solid var(--border-subtle); color: var(--text-3); flex: none; }
  :global(.cmd-input) { flex: 1; min-width: 0; height: 100%; border: 0; outline: 0; background: transparent; color: var(--text-1); font-size: var(--fs-14); }
  :global(.cmd-input:focus-visible) { box-shadow: none; }
  :global(.cmd-input::placeholder) { color: var(--text-3); }
  :global(.cmd-list) { flex: 1; min-height: 0; overflow: auto; padding: var(--s-2); }
  :global(.cmd-group + .cmd-group) { margin-top: var(--s-2); }
  :global(.cmd-heading) { padding: var(--s-2) var(--s-3) var(--s-1); font-size: var(--fs-11); font-weight: var(--w-medium); color: var(--text-3); }
  :global(.cmd-item) {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    height: 32px;
    padding: 0 var(--s-3);
    border-radius: var(--radius-sm);
    color: var(--text-2);
    cursor: pointer;
    user-select: none;
  }
  :global(.cmd-item[data-selected]) { background: var(--bg-4); color: var(--text-1); }
  :global(.cmd-item.chat-hit) { height: auto; min-height: 32px; align-items: flex-start; padding-block: 6px; }
  :global(.cmd-item.chat-hit .hit-icon) { flex: none; margin-top: 2px; color: var(--text-3); }
  :global(.cmd-empty) { padding: var(--s-7) var(--s-4); text-align: center; color: var(--text-3); }
  .title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .title b { font-weight: var(--w-strong); color: var(--text-1); }
  .hint { max-width: 40%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .hit-body { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .hit-top { display: flex; align-items: baseline; gap: var(--s-3); min-width: 0; }
  .hit-title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-1); }
  .hit-meta { flex: none; max-width: 45%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-11); color: var(--text-3); }
  .hit-snippet { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-12); color: var(--text-2); }
  .foot { display: flex; gap: var(--s-5); padding: var(--s-2) var(--s-4); border-top: 1px solid var(--border-subtle); font-size: var(--fs-11); color: var(--text-3); flex: none; }
  .foot span { display: inline-flex; align-items: center; gap: var(--s-1); }
</style>
