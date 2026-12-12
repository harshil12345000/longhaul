<!-- Team: who is on the team and what they say to each other. Reusable: the full Team page mounts it for an
     Autopilot job, and the chat right panel mounts it for a chat.

     Props:
       scope  a job id (run id) or a chat id.
       team   optional data to show instead (the chat panel passes the subagents it knows about).
       onsay  optional handler for "Say something to the team" when the scope is a chat. For a job the message
              goes to the kernel as a course correction (Command steer).
       compact  hide the course corrections list (narrow panels).
       chat   the open chat, when mounted in its right panel: the pane then shows the subagents overview
              (chat/agents) and the box sends "[Message to ...] text" through the chat. -->
<script lang="ts">
  import type { RunView } from "../../lib/ipc/gen";
  import { app } from "../../lib/state/app.svelte";
  import { kernel } from "../../lib/ipc/api";
  import { Button, Chip, Input, Skeleton, toast } from "../../lib/ui";
  import { fmtClock } from "../job/job.logic";
  import { runs } from "../job/store.svelte";
  import { advanced } from "../job/advanced.svelte";
  import { TONE_WORDS } from "./parley.logic";
  import { BADGE, agentName, emptyTeam, messagesFor, showTimes, teamFromRun, type AgentKind, type Team } from "./team.logic";
  import { parley } from "./parley.svelte";
  import SteeringLog from "./SteeringLog.svelte";
  import Bot from "@lucide/svelte/icons/bot";
  import Hammer from "@lucide/svelte/icons/hammer";
  import SearchCheck from "@lucide/svelte/icons/search-check";
  import Scale from "@lucide/svelte/icons/scale";
  import Compass from "@lucide/svelte/icons/compass";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import User from "@lucide/svelte/icons/user";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Send from "@lucide/svelte/icons/send";
  import X from "@lucide/svelte/icons/x";
  import Info from "@lucide/svelte/icons/info";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import type { ChatTab } from "../chat/chat.svelte";
  import type { AgentInfo } from "../chat/agents/agents.logic";
  import { agents as agentStore } from "../chat/agents/agents.svelte";
  import AgentsOverview from "../chat/agents/AgentsOverview.svelte";
  import TeamCompose from "../chat/agents/TeamCompose.svelte";

  let { scope, team: given, onsay, compact = false, chat }: { scope: string; team?: Team; onsay?: (text: string) => void | Promise<void>; compact?: boolean; chat?: ChatTab } = $props();

  /** The chat's subagents (the right panel of a chat that is not a job). */
  const subs = $derived(chat ? agentStore.agentsOf(chat) : []);
  let showTalk = $state(false);

  /** Scrolls the chat to the subagent's card. The transcript is virtualized: when the card is not rendered,
      the chat view can listen for `longhaul:jump-tool` (see report V5-t1); until then a toast says where it is. */
  function jump(a: AgentInfo) {
    window.dispatchEvent(new CustomEvent("longhaul:jump-tool", { detail: { toolId: a.id, chat: chat?.key ?? null } }));
    const cards = [...document.querySelectorAll<HTMLElement>('[data-testid="tool-card"][data-tool="Task"], [data-testid="tool-card"][data-tool="Agent"]')];
    const el = cards.find((c) => c.textContent?.includes(a.role));
    if (el) el.scrollIntoView({ block: "center", behavior: "smooth" });
    else toast({ title: "Scroll the chat to find it", description: `It is the subagent card "${a.role}".` });
  }

  const ICON: Record<AgentKind, typeof Bot> = {
    main: Bot, subagent: Bot, planner: ListChecks, builder: Hammer, reviewer: SearchCheck, judge: Scale, navigator: Compass, critic: SearchCheck, researcher: SearchCheck, longhaul: ShieldCheck, you: User,
  };
  const STATUS: Record<string, string> = { working: "Working", waiting: "Waiting", idle: "Idle", done: "Done" };

  // A job other than the active one is fetched once; the active job follows app.runView live.
  let fetched = $state.raw<RunView | null>(null);
  const isJob = $derived(app.runs.some((r) => r.run === scope) || app.runView?.summary.run === scope);
  const jobView = $derived(app.runView?.summary.run === scope ? app.runView : fetched?.summary.run === scope ? fetched : null);
  $effect(() => {
    if (!given && isJob && app.runView?.summary.run !== scope) kernel.view(scope).then((v) => (fetched = v), () => {});
  });
  const team = $derived(given ?? (jobView ? teamFromRun(jobView) : emptyTeam()));
  const loading = $derived(!given && isJob && !jobView);
  const shown = $derived(messagesFor(team, parley.agent));
  const readonly = $derived(isJob && runs.isReplay);

  let say = $state("");
  let busy = $state(false);
  let explainer = $state(readExplainer());
  function readExplainer(): boolean {
    try { return localStorage.getItem("longhaul.team.explainer") !== "hidden"; } catch { return true; }
  }
  function hideExplainer() {
    explainer = false;
    try { localStorage.setItem("longhaul.team.explainer", "hidden"); } catch { /* not remembered */ }
  }

  async function send(text: string, done: string): Promise<boolean> {
    if (!text.trim()) return false;
    busy = true;
    try {
      if (onsay) await onsay(text.trim());
      else if (isJob) await kernel.command({ type: "steer", run: scope, note: text.trim() });
      else throw new Error("This team cannot take messages yet.");
      toast({ kind: "success", title: done });
      say = "";
      return true;
    } catch (e) {
      toast({ kind: "danger", title: "Nothing was sent", description: e instanceof Error ? e.message : String(e) });
      return false;
    } finally {
      busy = false;
    }
  }
</script>

{#if chat && !isJob}
<!-- A chat's subagents: the overview first, their handoffs and answers folded below, the box at the bottom. -->
<div class="team compact chatmode">
  {#if subs.length}
    <AgentsOverview agents={subs} onjump={jump} />
    {#if team.messages.length}
      <button type="button" class="talkt" aria-expanded={showTalk} onclick={() => (showTalk = !showTalk)} data-testid="team-talk-toggle">
        <ChevronRight size={12} class={showTalk ? "chev rot" : "chev"} aria-hidden="true" />
        Tasks and answers <span class="tn">({team.messages.length})</span>
      </button>
      {#if showTalk}{@render conversation()}{/if}
    {/if}
  {:else}
    <div class="none chatnone" data-testid="team-empty">
      <p><b>No subagents in this chat yet.</b></p>
      <p>When the agent hands part of the work to a subagent, it shows up here with what it is doing, how long it has run and what it found.</p>
    </div>
  {/if}
  <div class="dock">
    <TeamCompose agents={subs} {busy} onsend={(t) => send(t, chat?.state.running ? "Queued: it goes to the team after this step" : "Sent to the team")} />
  </div>
</div>
{:else}
<div class="team" class:compact>
  <aside class="people" data-testid="thread-list" aria-label="Agents">
    <h2>Agents</h2>
    {#if loading}<Skeleton lines={4} />{/if}
    <ul>
      <li>
        <button class="agent" class:on={parley.agent === null} onclick={() => (parley.agent = null)} data-testid="agent-all">
          <span class="ic all">{team.agents.length}</span>
          <span class="who"><span class="nm">Everyone</span><span class="act">All conversations</span></span>
        </button>
      </li>
      {#each team.agents as a (a.id)}
        {@const Ico = ICON[a.kind] ?? Bot}
        <li>
          <button class="agent" class:on={parley.agent === a.id} onclick={() => (parley.agent = parley.agent === a.id ? null : a.id)} data-testid="agent-row" title={a.action}>
            <span class="ic {a.status}"><Ico size={14} aria-hidden="true" /></span>
            <span class="who">
              <span class="nm">{a.name} <span class="st {a.status}">{STATUS[a.status]}</span></span>
              <span class="act">{a.action}</span>
            </span>
          </button>
        </li>
      {/each}
    </ul>
  </aside>

  <section class="talk" aria-label="Conversation">
    <!-- Only for a job: a chat's subagents are plain Claude subagents, so none of this is true for them. -->
    {#if explainer && isJob && !given}
      <div class="explain" role="note" data-testid="team-explainer">
        <Info size={14} aria-hidden="true" />
        <p><b>How agents talk.</b> Every message has a type: a question, an answer, a task or a challenge. A fact an agent states carries a mark: Verified when Longhaul confirmed it against a file or a check, Refuted when that failed, Checking while it runs. Facts it cannot check say so. Rely on the verified ones.</p>
        <button class="x" onclick={hideExplainer} aria-label="Hide this note"><X size={13} /></button>
      </div>
    {/if}

    {@render conversation()}

    {#if team.ask && !readonly}
      {@const ask = team.ask}
      <div class="ask" data-testid="ask-card">
        <p><b>{ask.blocking ? "Waiting on you." : "A question for you."}</b> {ask.question}</p>
        <div class="opts">
          {#each ask.options as o (o)}
            <Button size="sm" variant={o === ask.fallback ? "primary" : "secondary"} disabled={busy} onclick={() => send(`Answer to ${ask.thread}: ${o}`, "Answer sent")} data-testid="ask-option">{o}</Button>
          {/each}
        </div>
        {#if ask.fallback}<p class="quiet">If nobody answers, they go with "{ask.fallback}".</p>{/if}
      </div>
    {/if}

    {#if !readonly && (isJob || onsay)}
      <form class="say" onsubmit={(e) => { e.preventDefault(); send(say, "Sent to the team"); }}>
        <div class="grow"><Input bind:value={say} placeholder="Say something to the team" aria-label="Say something to the team" data-testid="team-say" /></div>
        <Button type="submit" disabled={busy || !say.trim()}>{#snippet icon()}<Send size={14} />{/snippet}Send</Button>
      </form>
    {/if}

    {#if !compact && isJob}
      <div class="log"><SteeringLog entries={team.corrections} titleOf={(oid) => jobView?.obligations.find((o) => o.obligation.id === oid)?.obligation.title ?? oid} /></div>
    {/if}
  </section>
</div>
{/if}

{#snippet conversation()}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (a scrolling log must take focus so keys can scroll it) -->
    <div class="msgs" data-testid="thread-detail" role="log" aria-label="Messages between agents" tabindex="0">
      {#each team.topics as tp (tp.thread)}
        {@const ms = shown.filter((m) => m.thread === tp.thread)}
        {@const stamps = showTimes(ms)}
        {#if ms.length}
          <div class="topic">
            <span class="about">About: {tp.about}</span>
            <span class="meta">{tp.open ? "open" : "closed"}{advanced.on ? ` · ${tp.round} · ${tp.thread}` : ""}</span>
          </div>
          {#each tp.warnings as w (w.kind)}
            <p class="warn"><TriangleAlert size={12} aria-hidden="true" />{w.text}</p>
          {/each}
          {#each ms as m, mi (m.id)}
            {@const Ico = ICON[(team.agents.find((a) => a.id === m.from)?.kind ?? m.from) as AgentKind] ?? Bot}
            <article class="msg" class:sys={m.from === "longhaul"} class:me={m.from === "you"}>
              <span class="av"><Ico size={13} aria-hidden="true" /></span>
              <div class="body">
                <div class="line">
                  <span class="names"><b>{agentName(team, m.from)}</b> to {agentName(team, m.to)}</span>
                  <span class="badge {m.kind}">{BADGE[m.kind]}</span>
                  {#if stamps[mi]}<span class="time">{fmtClock(m.ts)}</span>{/if}
                </div>
                {#if m.text}<p class="text">{m.text}</p>{/if}
                {#if m.facts.length}
                  <ul class="facts" aria-label="Facts to confirm">
                    {#each m.facts as f (f.id)}
                      <li class="fact {f.tone}" title={f.how ? `Evidence: ${f.how}` : undefined}>
                        <Chip tone={f.tone === "pending" ? "neutral" : f.tone === "unverifiable" ? "provisional" : f.tone}>{TONE_WORDS[f.tone]}</Chip>
                        <span class="ft">{f.text}</span>
                      </li>
                    {/each}
                  </ul>
                {/if}
                {#if advanced.on && m.refs.length}<p class="refs">{m.refs.join(" · ")}</p>{/if}
              </div>
            </article>
          {/each}
        {/if}
      {:else}
        {#if !loading}
          <div class="none">
            <p><b>{isJob ? "The agents have not needed to talk yet." : "No subagents in this chat yet."}</b></p>
            <p>{isJob ? "When a reviewer challenges a change or an agent asks you something, it shows up here." : "When the agent starts a subagent, it shows up here with what it is doing."}</p>
          </div>
        {/if}
      {/each}
    </div>
{/snippet}

<style>
  .team { container: team / inline-size; display: grid; grid-template-columns: 240px minmax(0, 1fr); flex: 1; min-height: 0; height: 100%; }
  .people { border-right: 1px solid var(--border-subtle); padding: var(--s-3) var(--s-2); overflow: auto; min-height: 0; }
  h2 { margin: 0 0 var(--s-2); padding: 0 var(--s-2); font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 1px; }
  .agent { display: grid; grid-template-columns: 26px minmax(0, 1fr); gap: var(--s-2); width: 100%; padding: var(--s-2); border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-1); font: inherit; text-align: left; cursor: pointer; }
  .agent:hover { background: var(--bg-3); }
  .agent.on { background: var(--bg-4); }
  .agent:focus-visible, .x:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .ic { display: grid; place-items: center; width: 26px; height: 26px; border-radius: 50%; background: var(--bg-3); color: var(--text-2); font-size: var(--fs-11); position: relative; }
  .ic.working { color: var(--text-1); box-shadow: inset 0 0 0 1.5px var(--accent); }
  .ic.waiting { box-shadow: inset 0 0 0 1.5px var(--warn); }
  .who { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
  .nm { font-size: var(--fs-13); font-weight: var(--w-medium); display: flex; gap: var(--s-2); align-items: baseline; }
  .st { font-size: var(--fs-11); font-weight: var(--w-regular); color: var(--text-3); }
  .st.working { color: var(--text-1); }
  .st.waiting { color: var(--warn); }
  .act { font-size: var(--fs-12); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .talk { display: flex; flex-direction: column; min-height: 0; min-width: 0; }
  .explain { display: flex; align-items: flex-start; gap: var(--s-2); margin: var(--s-3) var(--s-4) 0; padding: var(--s-2) var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-prose); }
  .explain :global(svg) { color: var(--info); flex: none; margin-top: 3px; }
  .explain p { margin: 0; flex: 1; }
  .explain b { color: var(--text-1); font-weight: var(--w-medium); }
  .x { display: grid; place-items: center; width: 20px; height: 20px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-3); cursor: pointer; flex: none; }
  .x:hover { background: var(--bg-3); }
  .msgs { flex: 1; min-height: 120px; overflow: auto; padding: var(--s-2) var(--s-4) var(--s-3); display: flex; flex-direction: column; gap: var(--s-2); }
  .topic { display: flex; align-items: baseline; justify-content: space-between; gap: var(--s-3); margin-top: var(--s-3); padding-bottom: var(--s-1); border-bottom: 1px solid var(--border-subtle); font-size: var(--fs-12); }
  .about { color: var(--text-2); font-weight: var(--w-medium); }
  .meta { color: var(--text-3); white-space: nowrap; }
  .warn { display: flex; align-items: center; gap: var(--s-2); margin: 0; font-size: var(--fs-12); color: var(--text-2); }
  .warn :global(svg) { color: var(--warn); flex: none; }
  .msg { display: grid; grid-template-columns: 24px minmax(0, 1fr); gap: var(--s-3); padding: var(--s-2) 0; }
  .av { display: grid; place-items: center; width: 24px; height: 24px; border-radius: 50%; background: var(--bg-3); color: var(--text-2); }
  .msg.sys .av { background: transparent; border: 1px dashed var(--border-strong); }
  .body { display: flex; flex-direction: column; gap: var(--s-1); min-width: 0; }
  .line { display: flex; align-items: baseline; gap: var(--s-2); flex-wrap: wrap; font-size: var(--fs-12); color: var(--text-3); }
  .names b { color: var(--text-1); font-weight: var(--w-medium); }
  .badge { font-size: var(--fs-11); padding: 0 6px; border-radius: var(--radius-xs); background: var(--bg-3); color: var(--text-2); }
  .badge.challenge { color: var(--text-1); font-weight: var(--w-medium); }
  .badge.ask { color: var(--info); font-weight: var(--w-medium); }
  .msgs:focus-visible { outline: none; box-shadow: inset var(--focus-ring); }
  .time { margin-left: auto; font-family: var(--font-mono); font-size: var(--fs-11); }
  .text { margin: 0; line-height: var(--lh-prose); color: var(--text-1); overflow-wrap: anywhere; }
  .msg.sys .text { color: var(--text-2); }
  .facts { display: flex; flex-direction: column; gap: var(--s-1); }
  .fact { display: flex; align-items: baseline; gap: var(--s-2); font-size: var(--fs-12); }
  .ft { color: var(--text-1); }
  .fact.refuted .ft { text-decoration: line-through; color: var(--text-3); }
  .fact.opinion .ft { color: var(--text-2); }
  .refs { margin: 0; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); overflow-wrap: anywhere; }
  .none { padding: var(--s-6) var(--s-2); color: var(--text-2); font-size: var(--fs-13); }
  .none p { margin: 0 0 var(--s-1); }
  .ask { display: flex; flex-direction: column; gap: var(--s-2); margin: 0 var(--s-4) var(--s-2); padding: var(--s-3); border: 1px solid var(--border-strong); border-radius: var(--radius-md); background: var(--bg-2); }
  .ask p { margin: 0; line-height: var(--lh-prose); }
  .ask b { font-weight: var(--w-strong); }
  .opts { display: flex; gap: var(--s-2); flex-wrap: wrap; }
  .quiet { color: var(--text-3); font-size: var(--fs-12); }
  .say { display: flex; gap: var(--s-2); padding: var(--s-2) var(--s-4) var(--s-3); flex: none; }
  .grow { flex: 1; min-width: 0; }
  .log { flex: 0 0 auto; max-height: 30%; min-height: 110px; display: flex; flex-direction: column; }
  .log > :global(section) { flex: 1; }
  @media (max-width: 1000px) { .team:not(.compact) { grid-template-columns: 200px minmax(0, 1fr); } }
  /* The chat's right panel: agents on top in as many rows as they need (never clipped), the talk below; the pane scrolls. */
  .team.compact { display: flex; flex-direction: column; height: auto; min-height: 100%; }
  .compact .people { flex: none; border-right: 0; border-bottom: 1px solid var(--border-subtle); overflow: visible; padding: var(--s-2); }
  .compact .people ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); gap: 2px; }
  .compact .talk { flex: 1; }
  .compact .msgs { flex: none; overflow: visible; min-height: 0; }
  .compact .explain { margin-top: var(--s-2); }
  /* A chat's subagents (chat/agents): overview, folded handoffs, the box docked at the bottom of the pane. */
  .chatmode { gap: 0; }
  .chatmode .msgs { padding-top: 0; }
  .talkt {
    display: flex; align-items: center; gap: var(--s-2); margin: var(--s-1) var(--s-2) 0; height: 26px; padding: 0 var(--s-3); border: 0; border-radius: var(--radius-sm);
    background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); font-weight: var(--w-medium); cursor: pointer; text-align: left;
  }
  .talkt:hover { background: var(--bg-3); color: var(--text-1); }
  .talkt:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .talkt :global(.chev) { color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }
  .talkt :global(.chev.rot) { transform: rotate(90deg); }
  .tn { color: var(--text-3); font-weight: var(--w-regular); font-family: var(--font-mono); font-size: var(--fs-11); }
  .chatnone { padding: var(--s-6) var(--s-5); line-height: var(--lh-prose); max-width: 44ch; }
  .dock { position: sticky; bottom: 0; margin-top: auto; background: var(--bg-1); border-top: 1px solid var(--border-subtle); }
</style>
