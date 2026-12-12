<!-- Home: what Longhaul does in plain
     words, Start, "Start a long-horizon chat", Tonight (live jobs from the jobs store), recent projects and the
     provider check. Projects show a skeleton until the saved list is read, never "No recent projects". -->
<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import { addProject, openAndChat, startChatting } from "../../lib/shell/projectActions";
  import { kernel, system } from "../../lib/ipc/api";
  import type { ProviderInfo } from "../../lib/ipc/gen";
  import { viewById } from "../../lib/shell/registry";
  import { jobs, needsWords } from "../../lib/state/jobs.svelte";
  import JobRow from "../../lib/shell/JobRow.svelte";
  import { Button, Chip, IconButton, Kbd, ProjectIcon, Skeleton, StatusGlyph, WheelMark, toast } from "../../lib/ui";
  import Play from "@lucide/svelte/icons/play";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Moon from "@lucide/svelte/icons/moon";

  type HintPart = { text: string; code?: boolean };
  // The settings view owns the hint wording. Loaded lazily so Home keeps working while that file is being edited.
  let fixHint = $state<((p: ProviderInfo) => HintPart[] | null) | null>(null);
  import("../settings/settings.logic").then((m) => (fixHint = m.fixHint), () => {});
  function hintFor(p: ProviderInfo): HintPart[] | null {
    if (fixHint) return fixHint(p);
    const name = NAMES[p.kind] ?? p.kind;
    if (!p.path) return [{ text: p.kind === "codex" ? `${name} is optional. Install it and press Recheck to use it.` : `Install ${name}, then press Recheck.` }];
    if (p.logged_in === false) return [{ text: `Sign in to ${name} in a terminal, then press Recheck.` }];
    return null;
  }

  let providers = $state<ProviderInfo[] | null>(null);
  let providerError = $state<string | null>(null);
  let checking = $state(false);
  let starting = $state(false);
  let demo = $state(false);

  async function check() {
    checking = true;
    providerError = null;
    try {
      providers = await system.providers();
    } catch (e) {
      providerError = e instanceof Error ? e.message : String(e);
    } finally {
      checking = false;
    }
  }
  $effect(() => {
    check();
  });

  /** Start: with a project, go to Chats; without one, add a project first. */
  async function start() {
    starting = true;
    try {
      // Add project already lands in Chats with the composer focused.
      if (!app.cwd) await addProject();
      else startChatting();
    } finally {
      starting = false;
    }
  }

  async function watchDemo() {
    demo = true;
    try {
      app.activeRun = await kernel.replayOpen("demo");
      go("runs");
    } catch {
      toast({ kind: "danger", title: "The demo is not available yet", description: "Try again in a moment, after Longhaul has connected." });
    } finally {
      demo = false;
    }
  }

  function go(id: string) {
    if (viewById(id)) app.open(id);
  }

  /**
   * "Start a long-horizon chat": a new chat with Long-horizon on. The chat listens for
   * `longhaul:long-horizon-chat` and turns the toggle on for the new chat (turning it on starts nothing).
   */
  async function startLongHorizon() {
    starting = true;
    try {
      if (!app.cwd && !(await addProject())) return;
      startChatting();
      window.dispatchEvent(new CustomEvent("longhaul:long-horizon-chat"));
    } finally {
      starting = false;
    }
  }

  // Tonight: jobs that are working or wait for you, across projects. Done jobs stay in the sidebar Jobs filter.
  const tonight = $derived(jobs.all.filter((j) => j.live || j.status === "plan").slice(0, 3));

  const NAMES: Record<string, string> = { claude: "Claude Code", codex: "Codex" };
  // Same state words as Settings > Providers. Codex is optional: missing is neutral, not an error.
  function health(p: ProviderInfo): { glyph: "retired" | "needs_you" | "failed" | "pending"; words: string; tone: "ok" | "warn" | "bad" | "neutral" } {
    if (!p.path) return p.kind === "codex" ? { glyph: "pending", words: "Optional", tone: "neutral" } : { glyph: "failed", words: "Not installed", tone: "bad" };
    if (p.logged_in === false) return { glyph: "needs_you", words: "Not signed in", tone: "warn" };
    return { glyph: "retired", words: "Ready", tone: "ok" };
  }
  const recents = $derived(projects.list.filter((p) => p.id !== projects.activeId).slice(0, 5));
  const projectsReady = $derived(app.ready && projects.loaded);
</script>

<div class="page">
  <div class="col">
    <section class="hero" data-testid="welcome-hero" aria-labelledby="welcome-title">
      <div class="brand"><WheelMark size={22} detents={app.retires} /><span>longhaul</span></div>
      <h1 id="welcome-title">Your agents, working while you're away, keeping only what's verified.</h1>
      <p class="headline" data-testid="welcome-headline">Claude Code does the work and tells you it's done. Longhaul only keeps work that passed a check it couldn't edit.</p>
      <p class="lede">Chat with Claude Code and Codex in your projects. Turn on Long-horizon and the chat keeps working through the night: every step is checked before it is kept, and anything that needs you waits in your Inbox.</p>
      <div class="actions">
        <Button variant="primary" size="lg" loading={starting} onclick={start} data-testid="welcome-open">
          Start
          {#snippet trailing()}<ArrowRight size={16} />{/snippet}
        </Button>
        <Button size="lg" loading={demo} onclick={watchDemo} data-testid="welcome-demo">
          {#snippet icon()}<Play size={15} />{/snippet}
          Watch a 60 second demo
        </Button>
        <span class="hint"><Kbd keys="Ctrl+K" size="sm" /> opens everything else</span>
      </div>
    </section>

    <section class="lh" aria-labelledby="lh-title" data-testid="home-long-horizon">
      <span class="lhicon" aria-hidden="true"><Moon size={18} strokeWidth={1.75} /></span>
      <div class="lhtext">
        <h2 id="lh-title">Start a long-horizon chat</h2>
        <p>Plan the work together, approve the plan with its checks, and let it run while you are away. Only work that passes its checks is kept.</p>
      </div>
      <Button variant="secondary" loading={starting} onclick={startLongHorizon} data-testid="home-long-horizon-start">Start</Button>
    </section>

    <section class="tonight" data-testid="tonight-strip" aria-labelledby="tonight-title">
      <header>
        <h2 id="tonight-title">Tonight</h2>
        {#if jobs.totals.needsYou}<button type="button" class="needs" onclick={() => go("review")} data-testid="tonight-needs">{needsWords(jobs.totals.needsYou)}</button>{/if}
      </header>
      {#if !jobs.loaded}
        <div class="pad"><Skeleton lines={2} height={14} /></div>
      {:else if tonight.length === 0}
        <p class="none" data-testid="tonight-empty">Nothing runs tonight. Start a long-horizon chat and it keeps working while you are away.</p>
      {:else}
        <ul class="rows" role="list">
          {#each tonight as j (j.run)}<li><JobRow job={j} showProject testid="tonight-job" /></li>{/each}
        </ul>
      {/if}
    </section>

    <div class="lower">
      <section class="panel" aria-labelledby="recent-title">
        <header><h2 id="recent-title">Recent projects</h2></header>
        {#if !projectsReady}
          <div class="pad" data-testid="welcome-loading"><Skeleton lines={2} height={14} /></div>
        {:else if recents.length === 0}
          <p class="none" data-testid="welcome-empty">No recent projects. Press Start and pick a folder that holds a git repository.</p>
        {:else}
          <ul class="rows" role="list">
            {#each recents as p (p.id)}
              <li>
                <button type="button" class="recent" onclick={() => openAndChat(p.id)} title={p.path} data-testid="welcome-project">
                  <ProjectIcon project={p} size={22} />
                  <span class="rtext">
                    <span class="rname">{p.name}{#if p.demo} <Chip tone="info">Demo</Chip>{/if}</span>
                    <span class="rpath">{p.path}</span>
                  </span>
                  <ChevronRight size={14} aria-hidden="true" />
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <section class="panel" data-testid="provider-status" aria-labelledby="prov-title">
        <header>
          <h2 id="prov-title">Agents on this computer</h2>
          <IconButton label="Recheck" size="sm" onclick={check} disabled={checking} data-testid="provider-recheck"><RefreshCw size={14} /></IconButton>
        </header>
        {#if providerError}
          <div class="err" role="alert" data-testid="welcome-error">
            <p><strong>Could not check the agents.</strong> {providerError}</p>
            <Button size="sm" onclick={check}>Try again</Button>
          </div>
        {:else if !providers}
          <div class="pad"><Skeleton lines={2} height={14} /></div>
        {:else}
          <ul class="rows" role="list">
            {#each providers as p (p.kind)}
              {@const s = health(p)}
              <li class="prow">
                <StatusGlyph status={s.glyph} size={14} label="" />
                <span class="pname">{NAMES[p.kind] ?? p.kind}</span>
                {#if p.version}<span class="ver">{p.version}</span>{/if}
                <span class="pstate {s.tone}">{s.words}</span>
                {#if s.tone !== "ok"}
                  {@const hint = hintFor(p)}
                  {#if hint}
                    <span class="detail" data-testid={p.kind === "claude" ? "provider-fix-hint" : undefined}>
                      {#each hint as part, i (i)}{#if part.code}<code>{part.text}</code>{:else}{part.text}{/if}{/each}
                    </span>
                  {/if}
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    </div>
  </div>
</div>

<style>
  .page { flex: 1; overflow: auto; display: flex; justify-content: center; padding: var(--s-9) var(--s-7) var(--s-8); user-select: text; container: home / inline-size; }
  .col { width: 100%; max-width: 880px; margin-block: auto; display: flex; flex-direction: column; gap: var(--s-7); }

  .brand { display: flex; align-items: center; gap: var(--s-2); color: var(--text-2); font-weight: var(--w-strong); font-variation-settings: "wdth" 88; letter-spacing: var(--tracking-display); }
  h1 {
    margin: var(--s-5) 0 var(--s-3);
    max-width: 22ch;
    font-size: clamp(1.5rem, 3.2cqi, 2.25rem);
    font-weight: var(--w-strong);
    letter-spacing: -0.02em;
    line-height: 1.15;
    color: var(--text-1);
    text-wrap: balance;
  }
  .headline { margin: 0 0 var(--s-3); max-width: 52ch; font-size: var(--fs-16); font-weight: var(--w-medium); line-height: 1.45; color: var(--text-1); text-wrap: pretty; }
  .lede { margin: 0; max-width: 60ch; font-size: var(--fs-14); line-height: var(--lh-prose); color: var(--text-2); text-wrap: pretty; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-3); margin-top: var(--s-6); }
  .hint { display: inline-flex; align-items: center; gap: var(--s-2); margin-left: var(--s-2); font-size: var(--fs-12); color: var(--text-3); }

  .lh { display: flex; align-items: center; gap: var(--s-4); padding: var(--s-4) var(--s-5); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); box-shadow: var(--highlight-top); }
  .lhicon { display: inline-flex; color: var(--accent-text); flex: none; }
  .lhtext { flex: 1; min-width: 0; }
  .lhtext h2 { font-size: var(--fs-14); color: var(--text-1); }
  .lhtext p { margin: 2px 0 0; font-size: var(--fs-12); color: var(--text-2); line-height: var(--lh-prose); }
  .tonight header { display: flex; align-items: baseline; justify-content: space-between; gap: var(--s-3); padding: 0 var(--s-2) var(--s-1); }
  .tonight .rows { padding: 0; }
  .tonight .none { padding: var(--s-1) var(--s-2); }
  .needs { border: 0; background: none; padding: 0; font: inherit; font-size: var(--fs-12); color: color-mix(in oklch, var(--warn) 78%, var(--text-1)); cursor: pointer; }
  .needs:hover { text-decoration: underline; }
  .needs:focus-visible { outline: none; box-shadow: var(--focus-ring); border-radius: var(--radius-xs); }

  .lower { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--s-4); align-items: start; }
  .panel { border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); box-shadow: var(--highlight-top); min-width: 0; }
  .panel header { display: flex; align-items: center; justify-content: space-between; height: 36px; padding: 0 var(--s-2) 0 var(--s-4); border-bottom: 1px solid var(--border-subtle); }
  h2 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); }
  .rows { list-style: none; margin: 0; padding: var(--s-2); display: flex; flex-direction: column; gap: 1px; }
  .pad { padding: var(--s-4); }
  .prow { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-1) var(--s-3); min-height: 32px; padding: var(--s-1) var(--s-2); }
  .pname { color: var(--text-1); font-weight: var(--w-medium); }
  .ver { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .pstate { margin-left: auto; font-size: var(--fs-12); color: var(--success); }
  .pstate.warn { color: var(--warn); }
  .pstate.bad { color: var(--danger); }
  .pstate.neutral { color: var(--text-3); }
  .detail { flex-basis: 100%; padding-left: calc(14px + var(--s-3)); font-size: var(--fs-12); color: var(--text-2); line-height: var(--lh-prose); }
  .detail code { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-1); background: var(--bg-3); padding: 1px var(--s-1); border-radius: var(--radius-xs); }
  .recent { display: flex; align-items: center; gap: var(--s-3); width: 100%; min-height: 40px; padding: var(--s-1) var(--s-2); border: 0; border-radius: var(--radius-sm); background: transparent; text-align: left; cursor: pointer; color: var(--text-3); }
  .recent:hover { background: var(--bg-3); color: var(--text-1); }
  .rtext { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .rname { color: var(--text-1); font-weight: var(--w-medium); }
  .rpath { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .none { margin: 0; padding: var(--s-4); color: var(--text-3); font-size: var(--fs-12); line-height: var(--lh-prose); }
  .err { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); padding: var(--s-4); color: var(--danger); }
  .err p { margin: 0; }

  /* Narrow main area (980 px window with the sidebar open). */
  @container home (max-width: 760px) {
    .lower { grid-template-columns: 1fr; }
  }
  @media (max-height: 700px) { .page { padding-top: var(--s-6); padding-bottom: var(--s-6); } .col { gap: var(--s-5); } }
</style>
