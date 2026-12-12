<!-- Tools for this chat (load MCP servers and skills only when needed or called). A button in the composer bar
     opens a small popover with everything the owner has (from the Library scan: names and status only, never a
     path, launch command or secret): MCP servers with a size estimate and "Add to this chat", skills with "Use"
     (a skill chip for the next message), agents with "Use", and plugins. An added server applies on the next
     message: the chat restarts with the same session and only that server. After a reply that says a tool is
     missing, an "Add <server>?" pill offers the one server it names. -->
<script lang="ts">
  import Wrench from "@lucide/svelte/icons/wrench";
  import X from "@lucide/svelte/icons/x";
  import type { ChatTab } from "./chat.svelte";
  import { ondemand } from "./vitals/ondemand.svelte";
  import { missingServerOffer, toolRows, type ToolFilter, type ToolRow } from "./vitals/ondemand.logic";

  let { tab, disabled = false }: { tab: ChatTab | null; disabled?: boolean } = $props();

  const LIMIT = 80;
  let query = $state("");
  let filter = $state<ToolFilter>("all");
  let pop = $state<HTMLElement | null>(null);
  let trigger = $state<HTMLButtonElement | null>(null);

  const open = $derived(!!tab && ondemand.openFor === tab.key);
  const mode = $derived(tab?.startup ?? "smart");
  const added = $derived(tab ? ondemand.of(tab.key).added : []);
  const inv = $derived(ondemand.inventory);
  const rows = $derived(tab ? toolRows(inv, { mode, added, counts: ondemand.counts, query, filter }) : []);
  const FILTERS: Array<{ id: ToolFilter; label: string; n: number }> = $derived([
    { id: "all", label: "All", n: inv.servers.length + inv.skills.length + inv.agents.length + inv.plugins.length },
    { id: "servers", label: "Servers", n: inv.servers.length },
    { id: "skills", label: "Skills", n: inv.skills.length },
    { id: "agents", label: "Agents", n: inv.agents.length },
    { id: "plugins", label: "Plugins", n: inv.plugins.length },
  ]);
  const NOTE = { smart: "Smart startup: servers start when you add them, skills load when called.", full: "Everything loads with this chat.", slim: "Slim startup: your own tools are off in this chat." } as const;

  /** The last reply's text, for "Add <server>?". */
  const lastReply = $derived.by(() => {
    const items = tab?.state.items ?? [];
    for (let i = items.length - 1; i >= 0; i--) {
      const it = items[i];
      if (it.kind === "user") return "";
      if (it.kind === "assistant") return it.parts.filter((p) => p.kind === "text").map((p) => (p as { text: string }).text).join(" ");
    }
    return "";
  });
  const offer = $derived(tab && !tab.state.running ? missingServerOffer(lastReply, inv, added, mode) : null);
  const short = (name: string) => name.replace(/^claude\.ai\s+/i, "").replace(/^plugin:[^:]+:/i, "");

  function toggle() {
    if (!tab) return;
    // The full server list is checked on demand, when Tools opens (never at the first paint).
    if (!open) void ondemand.ensureServers(tab.cwd);
    ondemand.openFor = open ? null : tab.key;
  }
  function close() {
    ondemand.openFor = null;
    trigger?.focus();
  }

  function act(r: ToolRow) {
    if (!tab) return;
    if (r.kind === "server") {
      if (r.action === "add") ondemand.addServer(tab.key, r.name);
      else if (r.action === "remove") ondemand.removeServer(tab.key, r.name);
    } else if (r.kind === "skill") {
      ondemand.addChip(tab.key, r.name);
      close();
    } else if (r.kind === "agent") {
      const lead = `Use the ${r.name} agent: `;
      if (!tab.draft.startsWith(lead)) tab.draft = lead + tab.draft;
      close();
    }
  }
  const LABEL = { add: "Add to this chat", remove: "Remove", use: "Use" } as const;
  const TESTID = { add: "tools-add", remove: "tools-remove", use: "tools-use" } as const;

  $effect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      const t = e.target as Node;
      if (pop && !pop.contains(t) && trigger && !trigger.contains(t)) ondemand.openFor = null;
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        close();
      }
    };
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("keydown", onKey, true);
    requestAnimationFrame(() => pop?.querySelector<HTMLInputElement>("input")?.focus());
    return () => {
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
    };
  });
</script>

{#if offer && tab}
  {@const t = tab}
  <button type="button" class="offer" data-testid="tools-offer" title="The last reply says a tool is missing. Add {offer} to this chat (from your next message)." onclick={() => ondemand.addServer(t.key, offer)}>
    Add {short(offer)}?
  </button>
{/if}
<button
  type="button"
  class="trigger"
  class:on={open}
  bind:this={trigger}
  aria-haspopup="dialog"
  aria-expanded={open}
  title="Tools: MCP servers, skills and agents for this chat"
  data-testid="tools-open"
  disabled={disabled || !tab}
  onclick={toggle}
>
  <Wrench size={13} aria-hidden="true" /><span class="tl">Tools</span>{#if added.length}<b class="n">{added.length}</b><span class="sr">added</span>{/if}
</button>

{#if open && tab}
  {@const t = tab}
  <div class="pop rt-menu" role="dialog" aria-label="Tools for this chat" bind:this={pop} data-testid="tools-popover" data-mode={mode}>
    <div class="head">
      <b>Tools</b>
      <span class="mode" data-testid="tools-mode">{mode === "smart" ? "Smart startup" : mode === "slim" ? "Slim startup" : "Everything"}</span>
      <span class="grow"></span>
      <button type="button" class="x" aria-label="Close tools" title="Close (Esc)" onclick={close}><X size={13} /></button>
    </div>
    <p class="note">{NOTE[mode]}</p>
    <input type="search" class="q" bind:value={query} placeholder="Search servers, skills, agents" aria-label="Search tools" data-testid="tools-search" />
    <div class="filters" role="radiogroup" aria-label="Show">
      {#each FILTERS as f (f.id)}
        <button type="button" role="radio" aria-checked={filter === f.id} class:on={filter === f.id} onclick={() => (filter = f.id)}>{f.label} <span class="c">{f.n}</span></button>
      {/each}
    </div>
    {#if !rows.length}
      <p class="empty">{inv.servers.length + inv.skills.length ? `Nothing matches "${query}".` : "Loading what you have..."}</p>
    {:else}
      <ul class="rows" aria-label="Tools">
        {#each rows.slice(0, LIMIT) as r (r.key)}
          <li class="row" class:loaded={r.loaded} data-kind={r.kind}>
            <span class="main">
              <span class="name" title={r.detail || r.name}>{r.name}</span>
              <span class="meta"><span class="kind">{r.kind}</span> · {r.state}{#if r.cost} · {r.cost}{/if}</span>
            </span>
            {#if r.action}
              <button type="button" class="act" class:remove={r.action === "remove"} data-testid={TESTID[r.action]} aria-label="{LABEL[r.action]}: {r.name}" onclick={() => act(r)}>{r.action === "add" ? "Add" : LABEL[r.action]}</button>
            {/if}
          </li>
        {/each}
      </ul>
      {#if rows.length > LIMIT}<p class="more">Showing {LIMIT} of {rows.length}. Search to find the rest.</p>{/if}
    {/if}
    <div class="foot">
      {#if t.startupPending}<span class="pending" data-testid="tools-pending">From your next message, same chat history</span>{:else}<span class="grow"></span>{/if}
      {#if mode !== "slim"}
        <button type="button" class="all" class:on={mode === "full"} aria-pressed={mode === "full"} data-testid="tools-load-all" title="Start this chat with every MCP server and skill description (about 98k tokens at startup)" onclick={() => ondemand.setLoadAll(t.key, mode !== "full")}>
          {mode === "full" ? "Back to smart" : "Load everything"}
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .trigger, .offer {
    display: inline-flex; align-items: center; gap: var(--s-1); height: calc(var(--control-height) - 4px); padding: 0 var(--s-2);
    border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-1); color: var(--text-2);
    font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap;
  }
  .trigger:hover:not(:disabled), .trigger.on { color: var(--text-1); border-color: var(--border-control); }
  .trigger:disabled { color: var(--text-disabled); cursor: default; }
  .trigger .n { font-family: var(--font-mono); font-size: var(--fs-11); font-weight: var(--w-medium); color: var(--text-1); background: var(--bg-3); border-radius: 7px; padding: 0 5px; }
  .offer { border-color: color-mix(in oklch, var(--accent) 55%, var(--border-subtle)); background: var(--accent-wash); color: var(--text-1); }
  .trigger:focus-visible, .offer:focus-visible, .x:focus-visible, .act:focus-visible, .filters button:focus-visible, .all:focus-visible, .q:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  @container (max-width: 520px) { .tl { display: none; } }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  .pop {
    position: absolute; left: 0; right: 0; bottom: calc(100% + var(--s-2)); z-index: 6; margin: 0;
    display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-3); max-height: min(380px, 60vh);
  }
  .head { display: flex; align-items: center; gap: var(--s-2); min-width: 0; }
  .head b { font-size: var(--fs-13); color: var(--text-1); }
  .mode { font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: 9px; padding: 1px var(--s-2); white-space: nowrap; }
  .grow { flex: 1; }
  .x { display: inline-grid; place-items: center; width: 24px; height: 24px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-2); cursor: pointer; }
  .x:hover { color: var(--text-1); background: var(--bg-3); }
  .note { margin: 0; font-size: var(--fs-12); color: var(--text-2); }
  .q { height: 28px; padding: 0 var(--s-2); border-radius: var(--radius-sm); border: 1px solid var(--border-subtle); background: var(--bg-1); color: var(--text-1); font: inherit; font-size: var(--fs-12); }
  .q::placeholder { color: var(--text-3); }
  .filters { display: flex; flex-wrap: wrap; gap: var(--s-1); }
  .filters button { height: 24px; padding: 0 var(--s-2); border: 1px solid var(--border-subtle); border-radius: 12px; background: none; color: var(--text-2); font: inherit; font-size: var(--fs-11); cursor: pointer; }
  .filters button.on { background: var(--bg-3); color: var(--text-1); border-color: var(--border-control); }
  .filters .c { font-family: var(--font-mono); color: var(--text-2); }
  .rows { list-style: none; margin: 0; padding: 0; overflow: auto; min-height: 0; flex: 1; display: flex; flex-direction: column; gap: 1px; }
  .row { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-1) var(--s-2); border-radius: var(--radius-xs); min-width: 0; }
  .row:hover { background: var(--bg-3); }
  .row.loaded .name::before { content: ""; display: inline-block; width: 6px; height: 6px; border-radius: 50%; background: var(--ok, var(--accent)); margin-right: 6px; vertical-align: middle; }
  .main { display: flex; flex-direction: column; min-width: 0; flex: 1; }
  .name { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { font-size: var(--fs-11); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kind { text-transform: capitalize; }
  .act { flex: none; height: 24px; padding: 0 var(--s-2); border-radius: var(--radius-sm); border: 1px solid var(--border-control); background: var(--bg-2); color: var(--text-1); font: inherit; font-size: var(--fs-11); cursor: pointer; }
  .act:hover { background: var(--bg-4); }
  .act.remove { color: var(--text-2); border-color: var(--border-subtle); }
  .empty, .more { margin: 0; font-size: var(--fs-12); color: var(--text-2); }
  .foot { display: flex; align-items: center; gap: var(--s-2); border-top: 1px solid var(--border-subtle); padding-top: var(--s-2); }
  .pending { flex: 1; min-width: 0; font-size: var(--fs-11); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .all { flex: none; height: 26px; padding: 0 var(--s-3); border-radius: var(--radius-sm); border: 1px solid var(--border-subtle); background: none; color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .all:hover { background: var(--bg-3); }
  .all.on { border-color: var(--border-control); background: var(--bg-3); }
</style>
