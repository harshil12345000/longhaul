<!-- The chat view: projects tree in the sidebar, chat tabs and the context bar on top, the transcript, the
     working indicator, the job bar of a long-horizon chat and the composer. -->
<script lang="ts">
  import { untrack } from "svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import SidebarSlot from "../../lib/shell/SidebarSlot.svelte";
  import { app } from "../../lib/state/app.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import { Button, Dialog, EmptyState, IconButton, Kbd, Skeleton, StatusGlyph, toast } from "../../lib/ui";
  import JobExplainer from "../../lib/tour/JobExplainer.svelte";
  import { changedFiles, filesAfter } from "./chat.logic";
  import { outOfUsage, type JobCard } from "./lh.logic";
  import { accounts } from "../../lib/state/accounts.svelte";
  import { signInWarning } from "../../lib/state/accounts.gate.logic";
  import AccountLogin from "../settings/AccountLogin.svelte";
  import type { ProviderAccount } from "../../lib/ipc/gen";
  import { chats } from "./chat.svelte";
  import JobBar from "./JobBar.svelte";
  import Moon from "@lucide/svelte/icons/moon";
  import MessageList from "./MessageList.svelte";
  import WorkingIndicator from "./WorkingIndicator.svelte";
  import Composer from "./Composer.svelte";
  import Projects from "./Projects.svelte";
  import Vitals from "./Vitals.svelte";
  import RightPanel from "./RightPanel.svelte";
  import ForkDialog from "./ForkDialog.svelte";
  import type { ForkMode } from "./fork.logic";
  import PanelRight from "@lucide/svelte/icons/panel-right";

  let started = false;
  $effect(() => {
    if (app.ready && !started) {
      started = true;
      void chats.init();
    }
  });
  // Follow the app's folder when something else (the title bar switcher, the welcome screen) changes it.
  $effect(() => {
    const cwd = app.cwd;
    if (!chats.ready || !cwd) return;
    untrack(() => {
      const p = projects.byPath(cwd) ?? projects.add(cwd);
      if (projects.activeId !== p.id) void chats.selectProject(p.id);
    });
  });

  // A notification click, the palette or the sidebar search asks to open one chat by its key or session id, with
  // its project folder and account when known (openChat.logic.ts decides what to do).
  $effect(() => {
    const onOpen = (e: Event) => {
      const detail = (e as CustomEvent<{ id?: string; project?: string | null; account?: string | null }>).detail;
      if (!detail?.id) return;
      void chats.openRequest(detail);
    };
    window.addEventListener("longhaul:open-chat", onOpen);
    return () => window.removeEventListener("longhaul:open-chat", onOpen);
  });

  const project = $derived(projects.active);
  const tab = $derived(chats.active);
  const st = $derived(tab?.state);

  const STARTERS = [
    { text: "Explain this project", plan: false },
    { text: "Find the riskiest file", plan: false },
    { text: "Plan a small improvement for tonight", plan: true },
  ];
  function start(s: { text: string; plan: boolean }) {
    if (!tab) return;
    if (s.plan) tab.permission = "plan";
    tab.submit(s.text, []);
  }

  const changed = $derived(tab ? changedFiles(tab.state.items, tab.cwd).length : 0);

  // Rewind: files of the chat back to a user message, or the chat's job back to before a kept step. One
  // dialog for both: it lists the files first and asks.
  let rewindKey = $state<string | null>(null);
  let rewindJob = $state<Extract<JobCard, { kind: "kept" }> | null>(null);
  let rewindOpen = $state(false);
  const rewindFiles = $derived(
    rewindJob ? rewindJob.files.map((path) => ({ path, status: "M" }))
    : tab && rewindKey ? filesAfter(tab.state.items, rewindKey, tab.cwd) : [],
  );
  function askRewind(key: string) {
    rewindJob = null;
    rewindKey = key;
    rewindOpen = true;
  }
  function askJobRewind(c: Extract<JobCard, { kind: "kept" }>) {
    rewindKey = null;
    rewindJob = c;
    rewindOpen = true;
  }
  async function doRewind() {
    if (!tab) return;
    if (rewindJob) {
      const c = rewindJob;
      const ok = await tab.rewindJob(c.prevCommit, `Rewound from the chat: undo "${c.title}"`);
      rewindOpen = false;
      if (ok) toast({ kind: "success", title: "Job rewound", description: `The job's branch is back to before "${c.title}". The job does that task again.` });
      return;
    }
    if (!rewindKey) return;
    const ok = await tab.rewindFiles(rewindKey);
    rewindOpen = false;
    if (ok) toast({ kind: "success", title: "Files rewound", description: `${rewindFiles.length} ${rewindFiles.length === 1 ? "file is" : "files are"} back as they were. The conversation is unchanged.` });
  }

  // Rewind the conversation or fork it from one of your messages (a new chat; the original stays).
  let forkKey = $state<string | null>(null);
  let forkMode = $state<ForkMode>("fork");
  let forkOpen = $state(false);
  function askFork(key: string, mode: ForkMode) {
    forkKey = key;
    forkMode = mode;
    forkOpen = true;
  }

  // A Plan turn in a classic chat offers to make it a long-horizon job: turning Long-horizon on shows the plan card.
  function overnight() {
    tab?.setLongHorizon(true);
  }

  const job = $derived(tab?.job ?? null);
  const limited = $derived(tab ? outOfUsage(tab.state.rate) : false);
  const continueChoices = $derived(tab && limited ? accounts.continueChoices(accounts.current(tab.key, tab.sessionId, tab.cwd)) : []);

  // The account this chat runs on (or will start on). An added account its CLI calls signed out gets a
  // plain warning with Sign in; the backend refuses to start on it, so nothing ever falls back to another account.
  const chatAccount = $derived(tab ? accounts.get(tab.runAccount ?? accounts.current(tab.key, tab.sessionId, tab.cwd)) : null);
  const accountWarning = $derived(chatAccount && chatAccount.config_dir !== null ? signInWarning(chatAccount, accounts.signedIn(chatAccount.id)) : null);
  $effect(() => {
    const a = chatAccount;
    if (a && a.config_dir !== null) untrack(() => accounts.ensureStatus(a.id));
  });
  let signInFor = $state<ProviderAccount | null>(null);
  let signInOpen = $state(false);
  $effect(() => {
    if (!signInOpen && signInFor) {
      const id = signInFor.id;
      signInFor = null;
      void accounts.refreshStatus(id);
    }
  });
</script>

<SidebarSlot view="chat" title="Projects">
  <Projects />
  {#snippet actions()}
    <IconButton label="New chat" keys="Ctrl+N" size="sm" onclick={() => chats.newChat()} disabled={!projects.list.length}>
      <Plus size={14} />
    </IconButton>
  {/snippet}
</SidebarSlot>

<div class="split">
<section class="chat" aria-label="Chat">
  <header class="head">
    <nav class="tabs" aria-label="Open chats">
      {#each chats.visible as t (t.key)}
        {@const current = t.key === tab?.key}
        <div class="tab" class:current>
          <button type="button" aria-current={current ? "true" : undefined} class="tlabel" title={t.title} onclick={() => chats.activate(t.key)}>
            {#if t.state.pending > 0}<StatusGlyph status="needs_you" size={10} label="Needs your approval" />
            {:else if t.state.running}<StatusGlyph status="running" size={10} label="Running" />
            {:else if t.unread}<span class="unread" aria-label="New reply"></span>{/if}
            <span class="tt">{t.title}</span>
          </button>
          <button type="button" class="tclose" aria-label="Close {t.title}" title="Close" onclick={() => chats.closeTab(t.key)}><X size={12} /></button>
        </div>
      {/each}
      <button type="button" class="newtab" aria-label="New chat" title="New chat (Ctrl+N)" data-testid="chat-new" disabled={!projects.list.length} onclick={() => chats.newChat()}>
        <Plus size={14} />
      </button>
    </nav>
    <div class="ctx" data-testid="context-bar" aria-label="Chat">
      {#if project}<span class="proj" title={project.path}>{project.name}</span>{/if}
      {#if app.branch && project}<span class="branch" title="Branch">{app.branch}</span>{/if}
      {#if job}<span class="lhtag" data-testid="lh-header" title="This chat started a long-horizon job on {job.branch}"><Moon size={11} aria-hidden="true" />Long-horizon</span>{/if}
      <button type="button" class="ptoggle" class:on={tab?.panel.open} aria-pressed={!!tab?.panel.open} aria-label={!tab?.panel.open && changed > 0 ? `Show or hide the panel, ${changed} ${changed === 1 ? "file" : "files"} changed` : "Show or hide the panel"} title="Panel (Ctrl+Alt+B)" data-testid="right-panel-toggle" disabled={!tab} onclick={() => tab?.togglePanel()}>
        <PanelRight size={15} />
        {#if !tab?.panel.open && changed > 0}<span class="pbadge" data-testid="panel-badge">{changed} {changed === 1 ? "file" : "files"} changed</span>{/if}
      </button>
    </div>
  </header>

  {#if st?.error}
    <div class="banner" role="alert" data-testid="chat-error">
      <span class="msg">{st.error}</span>
      <Button size="sm" onclick={() => tab?.retry()}>
        {#snippet icon()}<RotateCcw size={13} />{/snippet}
        Retry
      </Button>
    </div>
  {/if}

  {#if accountWarning && chatAccount}
    <div class="banner warn" role="status" data-testid="chat-account-warning">
      <span class="msg">{accountWarning}</span>
      <Button size="sm" variant="primary" data-testid="chat-account-signin" onclick={() => { signInFor = chatAccount; signInOpen = true; }}>Sign in</Button>
    </div>
  {/if}
  {#if signInFor}<AccountLogin account={signInFor} bind:open={signInOpen} />{/if}

  {#if tab && limited}
    <div class="banner warn" role="status" data-testid="continue-on">
      <span class="msg">This account is out of usage{tab.state.rate?.resetsAt ? ` until ${new Date(tab.state.rate.resetsAt * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}` : ""}. {continueChoices.length ? "Pick up the same conversation on another account." : "Add another account in Settings, Providers to keep going."}</span>
      {#each continueChoices.filter((a) => a.kind === "claude").slice(0, 2) as a (a.id)}
        <Button size="sm" data-testid="continue-on-account" onclick={() => tab && chats.continueOn(tab, a.id)}>Continue on {a.label}</Button>
      {/each}
    </div>
  {/if}

  <div class="body" data-testid="chat-list">
    {#if !chats.ready && app.ready}
      <div class="pad"><Skeleton lines={5} delay={300} /></div>
    {:else if !project}
      <EmptyState title="Add a project to start chatting" body="Pick a folder. Claude Code works inside it, and every chat stays with its project." data-testid="chat-empty">
        {#snippet actions()}
          <Button variant="primary" onclick={() => chats.addProject()}>
            {#snippet icon()}<FolderPlus size={15} />{/snippet}
            Add project
          </Button>
        {/snippet}
        <span class="hint"><Kbd keys="Ctrl+K" size="sm" /> for everything else</span>
      </EmptyState>
    {:else if tab?.loading}
      <div class="pad"><Skeleton lines={6} delay={300} /></div>
    {:else if tab?.loadError}
      <EmptyState tone="error" title="This chat did not load" body={tab.loadError} data-testid="chat-error">
        {#snippet actions()}<Button onclick={() => tab && tab.resumeId && tab.loadHistory(tab.resumeId)}>Try again</Button>{/snippet}
      </EmptyState>
    {:else if tab && tab.empty && chats.loadFailed && !st?.error}
      <EmptyState tone="error" title="Could not reach Claude Code" body="Past chats did not load and the backend is not answering. Nothing was changed." data-testid="chat-error">
        {#snippet actions()}<Button onclick={() => project && chats.loadSessions(project)}>Try again</Button>{/snippet}
      </EmptyState>
    {:else if tab && tab.empty}
      <EmptyState title="Chat with Claude Code in {project.name}" body="Ask a question, or give it a job. It reads and edits files here, and asks before it runs anything." data-testid="chat-empty">
        {#snippet actions()}
          <div class="starters">
            {#each STARTERS as s (s.text)}
              <button type="button" class="starter" data-testid="starter-chip" onclick={() => start(s)}>{s.text}{#if s.plan}<span class="sp">Plan mode</span>{/if}</button>
            {/each}
          </div>
        {/snippet}
        <span class="hint"><Kbd keys="Ctrl+K" size="sm" /> for everything else</span>
        {#if tab.longHorizon}<JobExplainer />{/if}
      </EmptyState>
    {:else if tab}
      {#key tab.key}<MessageList {tab} now={chats.now} onrewind={askRewind} onovernight={tab.longHorizon || job ? undefined : overnight} onjobrewind={askJobRewind} onfork={askFork} />{/key}
    {/if}
  </div>

  <!-- While a turn runs: the centered working indicator (verbs, and the turn's thinking behind one row). -->
  {#if tab}<WorkingIndicator {tab} now={chats.now} />{/if}

  {#if tab && job}<JobBar {tab} {job} />{/if}
  {#if tab && project}<Vitals {tab} now={chats.now} />{/if}
  <Composer {tab} disabledReason={project ? null : "Add a project first"} />
</section>
{#if tab?.panel.open}<RightPanel {tab} />{/if}
</div>

<Dialog
  bind:open={rewindOpen}
  title={rewindJob ? "Rewind the job to before this step?" : "Rewind files to this message?"}
  description={rewindJob ? `The job's branch goes back to before "${rewindJob.title}" and the job does it again. Later steps go back too. Your main branch is not touched.` : "The files go back to how they were before this message. The conversation stays as it is."}
  size="sm"
  data-testid="rewind-dialog"
>
  {#if rewindFiles.length}
    <ul class="rw">{#each rewindFiles as f (f.path)}<li><span class="st">{f.status}</span>{f.path}</li>{/each}</ul>
  {:else}
    <p class="rwq">No files changed after this message.</p>
  {/if}
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (rewindOpen = false)}>Cancel</Button>
    <Button variant="danger" data-testid="rewind-confirm" disabled={!rewindFiles.length} loading={tab?.lhBusy === "rewind"} onclick={doRewind}>{rewindJob ? "Rewind the job" : `Rewind ${rewindFiles.length} ${rewindFiles.length === 1 ? "file" : "files"}`}</Button>
  {/snippet}
</Dialog>

<ForkDialog bind:open={forkOpen} {tab} userKey={forkKey} mode={forkMode} />

<style>
  .split { display: flex; height: 100%; min-height: 0; min-width: 0; }
  .chat { flex: 1; display: flex; flex-direction: column; height: 100%; min-height: 0; min-width: 0; background: var(--bg-1); }
  .branch { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); max-width: 160px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ptoggle { display: inline-grid; place-items: center; width: 26px; height: 26px; border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-3); cursor: pointer; }
  .ptoggle:hover:not(:disabled), .ptoggle.on { color: var(--text-1); background: var(--bg-3); }
  .ptoggle { width: auto; min-width: 26px; gap: var(--s-1); display: inline-flex; align-items: center; justify-content: center; padding: 0 var(--s-1); }
  .pbadge { font-size: var(--fs-11); color: var(--accent); white-space: nowrap; padding-right: var(--s-1); }
  .sp { margin-left: var(--s-2); font-size: var(--fs-11); color: var(--info); }
  .rw { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-1); max-height: 240px; overflow: auto; }
  .rw li { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); display: flex; gap: var(--s-3); }
  .rw .st { color: var(--text-3); width: 12px; }
  .rwq { margin: 0; color: var(--text-2); }
  .ptoggle:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .head {
    display: flex; align-items: center; gap: var(--s-4); height: var(--tabstrip-height); flex: none;
    border-bottom: 1px solid var(--border-subtle); padding: 0 var(--s-3) 0 var(--s-2); min-width: 0;
  }
  .tabs { display: flex; align-items: center; gap: 2px; min-width: 0; flex: 1; overflow: hidden; }
  .tab { display: flex; align-items: center; min-width: 0; max-width: 200px; flex: 0 1 auto; height: 26px; border-radius: var(--radius-sm); }
  .tab:hover { background: var(--bg-3); }
  .tab.current { background: var(--bg-3); }
  .tlabel {
    display: flex; align-items: center; gap: var(--s-2); min-width: 0; height: 100%; padding: 0 var(--s-1) 0 var(--s-3);
    background: none; border: 0; color: var(--text-3); font: inherit; font-size: var(--fs-12); cursor: pointer; border-radius: var(--radius-sm);
  }
  .current .tlabel { color: var(--text-1); }
  .tt { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tclose, .newtab {
    display: inline-grid; place-items: center; width: 22px; height: 22px; flex: none; border: 0; border-radius: var(--radius-xs);
    background: none; color: var(--text-3); cursor: pointer;
  }
  .tclose { opacity: 0; margin-right: 2px; }
  .tab:hover .tclose, .tab.current .tclose, .tclose:focus-visible { opacity: 1; }
  .tclose:hover, .newtab:hover:not(:disabled) { background: var(--bg-4); color: var(--text-1); }
  .newtab:disabled { color: var(--text-disabled); cursor: default; }
  .unread { width: 6px; height: 6px; border-radius: 50%; background: var(--info); flex: none; }
  .tlabel:focus-visible, .tclose:focus-visible, .newtab:focus-visible, .starter:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .ctx {
    display: flex; align-items: center; gap: var(--s-4); flex: none; font-size: var(--fs-12); color: var(--text-3);
    font-variation-settings: "wdth" var(--wdth-dense);
  }
  .proj { color: var(--text-2); font-weight: var(--w-medium); max-width: 140px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .banner {
    display: flex; align-items: center; gap: var(--s-4); margin: var(--s-3) auto 0; width: calc(100% - 2 * var(--s-6)); max-width: 712px;
    padding: var(--s-2) var(--s-2) var(--s-2) var(--s-4); border-radius: var(--radius-md); flex: none;
    border: 1px solid color-mix(in oklch, var(--danger) 50%, var(--border-subtle)); background: color-mix(in oklch, var(--danger) 8%, var(--bg-2));
    color: var(--text-1); font-size: var(--fs-13);
  }
  .banner .msg { flex: 1; min-width: 0; }
  .banner.warn { border-color: color-mix(in oklch, var(--warn) 50%, var(--border-subtle)); background: color-mix(in oklch, var(--warn) 8%, var(--bg-2)); }
  .lhtag { display: inline-flex; align-items: center; gap: 4px; height: 20px; padding: 0 var(--s-2); border-radius: 10px; background: var(--accent-wash); color: var(--text-1); font-size: var(--fs-11); white-space: nowrap; }
  .lhtag :global(svg) { color: var(--accent); }
  .body { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .pad { padding: var(--s-8) var(--s-6); max-width: 760px; width: 100%; margin: 0 auto; }
  .hint { display: inline-flex; align-items: center; gap: var(--s-2); }
  .starters { display: flex; flex-direction: column; gap: var(--s-2); width: 100%; min-width: 280px; }
  .starter {
    text-align: left; padding: var(--s-3) var(--s-4); border-radius: var(--radius-md); border: 1px solid var(--border-subtle);
    background: var(--bg-2); color: var(--text-1); font: inherit; cursor: pointer; transition: border-color var(--dur-instant), background var(--dur-instant);
  }
  .starter:hover { border-color: var(--border-control); background: var(--bg-3); }
</style>
