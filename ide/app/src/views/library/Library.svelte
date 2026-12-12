<!-- Library: the skills, plugins, connectors and agents your agents can use in this project. Read from the
     folders and config files (read only); a toggle writes only the project's settings file, after asking. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import { Button, Dialog, EmptyState, Input, Skeleton, Spinner, Tabs } from "../../lib/ui";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import LibraryIcon from "@lucide/svelte/icons/library";
  import { files } from "../files/files.svelte";
  import { KIND_WORD, changeLine, checkedWords, counts, displayPath, groupByScope } from "./library.logic";
  import type { LibItem, TabId } from "./library.logic";
  import { library } from "./store.svelte";
  import ItemRow from "./ItemRow.svelte";
  import NewSkillDialog from "./NewSkillDialog.svelte";

  const project = $derived(app.projectName || library.lib?.project || "this project");
  const n = $derived(counts(library.lib));
  const root = $derived(app.cwd || "<project>");
  const tabs = $derived([
    { id: "skills", label: "Skills", count: n.skills, testid: "library-skills" },
    { id: "plugins", label: "Plugins", count: n.plugins, testid: "library-plugins" },
    { id: "connectors", label: "Connectors", count: n.connectors, testid: "library-connectors" },
    { id: "agents", label: "Agents", count: n.agents, testid: "library-agents" },
  ]);
  const groups = $derived(groupByScope(library.shown));
  const empty = $derived(!!library.lib && library.total === 0);
  const BLURB: Record<TabId, string> = {
    skills: "Instructions agents load when a task matches. Yours live in ~/.claude/skills, this project's in .claude/skills.",
    plugins: "Installed Claude Code plugins. Each can bring skills, commands, agents and hooks.",
    connectors: "MCP servers that give agents tools such as a browser, GitHub or your database.",
    agents: "Subagents the main agent can hand work to, defined in .claude/agents.",
  };

  let newOpen = $state(false);
  let confirmOpen = $state(false);
  let target = $state.raw<LibItem | null>(null);
  let now = $state(Date.now());
  const checkedLine = $derived(library.checking ? "" : checkedWords(library.lib?.checkedMs, now));

  onMount(() => {
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });
  // On open, and when another project opens while the page is shown.
  $effect(() => {
    void app.cwd;
    untrack(() => void library.load());
  });

  function askToggle(it: LibItem) {
    target = it;
    confirmOpen = true;
  }
  function confirm() {
    const it = target;
    confirmOpen = false;
    if (it) void library.setEnabled(it, !it.enabled);
  }
  function open(it: LibItem) {
    app.open("files");
    void files.openFile(it.path);
  }
</script>

<div class="page">
  <header class="head">
    <div class="intro">
      <h1>Library</h1>
      <p>The skills, plugins, connectors and agents your agents can use in {project}. Turn one off for this project, or open it to read what it does.</p>
    </div>
    {#if library.lib && !library.error && !library.unavailable && !empty}
      <Button variant="primary" onclick={() => (newOpen = true)} data-testid="library-new-skill">
        {#snippet icon()}<Plus size={15} />{/snippet}
        New skill
      </Button>
    {/if}
  </header>

  {#if library.unavailable}
    <div class="state">
      <EmptyState title="The library is not connected yet" body="This build of Longhaul cannot list your skills, plugins, connectors and agents yet, so nothing is shown and nothing is made up. When it lands, it reads these places, read only:" data-testid="library-empty">
        {#snippet icon()}<LibraryIcon size={32} strokeWidth={1.5} aria-hidden="true" />{/snippet}
        <ul class="folders">
          <li><span class="mono">~/.claude/skills</span> and <span class="mono">{root}/.claude/skills</span></li>
          <li><span class="mono">~/.claude/plugins</span></li>
          <li><span class="mono">~/.claude.json</span> and <span class="mono">{root}/.mcp.json</span></li>
          <li><span class="mono">~/.claude/agents</span> and <span class="mono">{root}/.claude/agents</span></li>
        </ul>
      </EmptyState>
    </div>
  {:else if library.error}
    <div class="state">
      <EmptyState tone="error" title="The library did not load" body="Longhaul could not read your skills, plugins and connectors. Nothing was changed." data-testid="library-error">
        <p class="reason" data-testid="library-error-reason"><span class="rl">Reason:</span> {library.error}</p>
        {#snippet actions()}<Button variant="primary" onclick={() => library.load(true)} data-testid="library-retry">
          {#snippet icon()}<RefreshCw size={14} />{/snippet}
          Retry
        </Button>{/snippet}
      </EmptyState>
    </div>
  {:else if empty}
    <div class="state">
      <EmptyState title="Nothing installed yet" body="Skills, plugins, connectors and agents from Claude Code show up here: from your home folder (~/.claude) and from this project's .claude folder. Start with a skill: a short set of instructions agents load when they need it." data-testid="library-empty">
        {#snippet icon()}<LibraryIcon size={32} strokeWidth={1.5} aria-hidden="true" />{/snippet}
        {#snippet actions()}<Button variant="primary" onclick={() => (newOpen = true)} data-testid="library-new-skill">New skill</Button>{/snippet}
      </EmptyState>
    </div>
  {:else}
    <div class="bar">
      <div class="tabs" data-testid="library-tabs">
        <Tabs items={tabs} label="Library sections" variant="pills" value={library.tab} onchange={(id) => library.setTab(id as TabId)} />
      </div>
      <div class="search">
        <Input size="sm" bind:value={library.query} placeholder="Search {library.tab}" aria-label="Search {library.tab}" data-testid="library-search">
          {#snippet icon()}<Search size={14} />{/snippet}
        </Input>
      </div>
    </div>
    {#if !library.lib}
      <div class="loading" aria-busy="true" data-testid="library-skeleton">
        <p class="lnote">Reading your skills, plugins and agents…</p>
        <Skeleton lines={8} delay={0} label="Loading the library" />
      </div>
    {:else}
    <div class="scroll" role="tabpanel" aria-label={library.tab} data-testid="library-panel-{library.tab}">
      <p class="blurb">{BLURB[library.tab]}</p>
      {#if library.tab === "connectors" && library.lib.connectors.length}
        <div class="check" data-testid="library-connector-check">
          {#if library.checking}
            <Spinner size={13} label="Checking connectors" />
            <span data-testid="library-checking">Checking {library.lib.connectors.length} servers… This starts each one and can take up to 30 seconds. The list works meanwhile.</span>
          {:else}
            <span class="cw">{checkedLine}</span>
            <Button size="sm" variant="ghost" onclick={() => library.checkConnectors(true)} data-testid="library-check">
              {#snippet icon()}<RefreshCw size={13} />{/snippet}
              Check states
            </Button>
          {/if}
        </div>
      {/if}
      {#each library.lib.notes ?? [] as note (note)}<p class="note" data-testid="library-note">{note}</p>{/each}
      {#if library.shown.length === 0}
        <p class="none">{library.query ? `No ${library.tab} match "${library.query}".` : `No ${library.tab} yet.`}</p>
      {/if}
      {#each groups as g (g.scope)}
        <section>
          <h2>{g.label} <span class="n">{g.items.length}</span></h2>
          <ul>
            {#each g.items as it (it.kind + it.id)}
              <ItemRow item={it} root={library.lib.root} home={library.lib.home} busy={library.pending.has(it.id)} checking={library.checkingOne.has(it.id) || (library.checking && it.status === "unknown")} ontoggle={askToggle} onopen={open} oncheck={(x) => library.checkOne(x)} />
            {/each}
          </ul>
        </section>
      {/each}
    </div>
    {/if}
  {/if}
</div>

<NewSkillDialog bind:open={newOpen} />

<Dialog bind:open={confirmOpen} title={target ? `Turn ${target.enabled ? "off" : "on"} ${target.name} for ${project}?` : ""} size="sm" data-testid="library-confirm">
  {#if target && library.lib}
    <p class="cbody">
      {target.enabled
        ? `Agents in ${project} stop using this ${KIND_WORD[target.kind]} from their next turn. Your other projects keep it.`
        : `Agents in ${project} can use this ${KIND_WORD[target.kind]} again from their next turn.`}
    </p>
    <p class="cfile">Only for you, only in this project. Longhaul changes one line in <span class="mono">{displayPath(library.lib.settingsPath, library.lib.root, library.lib.home)}</span>:</p>
    <pre class="code">{changeLine(target, !target.enabled)}</pre>
  {/if}
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (confirmOpen = false)}>Cancel</Button>
    <Button variant="primary" onclick={confirm} data-testid="library-confirm-yes">{target?.enabled ? "Turn off" : "Turn on"}</Button>
  {/snippet}
</Dialog>

<style>
  .page { container: library / inline-size; display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; background: var(--bg-1); }
  .head { display: flex; align-items: flex-end; justify-content: space-between; gap: var(--s-5); padding: var(--s-6) var(--s-6) var(--s-4); flex: none; }
  .intro { min-width: 0; max-width: 66ch; }
  h1 { margin: 0 0 var(--s-1); font-size: var(--fs-20); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); color: var(--text-1); line-height: var(--lh-tight); }
  .intro p { margin: 0; font-size: var(--fs-13); color: var(--text-2); line-height: var(--lh-ui); }
  .bar { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); padding: 0 var(--s-6) var(--s-3); border-bottom: 1px solid var(--border-subtle); flex: none; flex-wrap: wrap; }
  .tabs { min-width: 0; }
  .search { width: 220px; }
  .scroll { flex: 1; min-height: 0; overflow: auto; padding: var(--s-4) var(--s-6) var(--s-8); }
  .blurb { margin: 0 0 var(--s-5); font-size: var(--fs-12); color: var(--text-3); max-width: 80ch; }
  section { margin: 0 0 var(--s-6); max-width: 1040px; }
  h2 { margin: 0 0 var(--s-2); padding: 0 var(--s-4); font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); }
  .n { font-family: var(--font-mono); font-weight: var(--w-regular); color: var(--text-3); margin-left: var(--s-1); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 1px; }
  .none { margin: var(--s-4); color: var(--text-3); }
  .state { flex: 1; min-height: 0; display: grid; place-items: center; padding: var(--s-6); overflow: auto; }
  .loading { flex: 1; padding: var(--s-5) var(--s-6); max-width: 1040px; }
  .lnote { margin: 0 0 var(--s-4); font-size: var(--fs-12); color: var(--text-2); }
  .check { display: flex; align-items: center; gap: var(--s-3); margin: 0 0 var(--s-4); padding: var(--s-2) var(--s-4); max-width: 1040px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); font-size: var(--fs-12); color: var(--text-2); min-height: 36px; }
  .cw { flex: 1; min-width: 0; }
  .note { margin: 0 0 var(--s-3); font-size: var(--fs-12); color: var(--text-2); max-width: 80ch; }
  .reason { margin: var(--s-2) 0 0; font-size: var(--fs-12); color: var(--text-2); overflow-wrap: anywhere; text-align: left; max-width: 60ch; }
  .rl { color: var(--text-1); font-weight: var(--w-medium); }
  .folders { list-style: none; margin: var(--s-2) 0 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-2); font-size: var(--fs-12); color: var(--text-2); text-align: left; overflow-wrap: anywhere; }
  .cbody { margin: 0 0 var(--s-4); color: var(--text-1); line-height: var(--lh-ui); }
  .cfile { margin: 0 0 var(--s-2); font-size: var(--fs-12); color: var(--text-2); }
  .mono { font-family: var(--font-mono); }
  .code { margin: 0; padding: var(--s-3) var(--s-4); border-radius: var(--radius-sm); background: var(--bg-3); font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); white-space: pre-wrap; overflow-wrap: anywhere; }
  @container library (max-width: 760px) {
    .head, .bar { padding-left: var(--s-5); padding-right: var(--s-5); }
    .scroll { padding: var(--s-4) var(--s-4) var(--s-8); }
    .search { width: 170px; }
  }
</style>
