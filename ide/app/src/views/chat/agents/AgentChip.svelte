<!-- Sidebar chip under a chat row that has subagents: "10 agents · 5 done · 3 working" with a blue pulsing dot
     while any works (green when all finished, amber when one waits or failed). Click opens that chat with the
     right panel on the Team tab. Renders nothing for a chat without subagents.
     Give it an open chat (`tab`), or a past chat (`project` and `session`). -->
<script lang="ts">
  import type { SessionInfo } from "../../../lib/ipc/gen";
  import type { Project } from "../../../lib/state/projects.svelte";
  import { chats, type ChatTab } from "../chat.svelte";
  import { breakdown, chipLine, chipTone } from "./agents.logic";
  import { agents } from "./agents.svelte";

  let { tab, project, session }: { tab?: ChatTab; project?: Project; session?: SessionInfo } = $props();

  const stats = $derived(tab ? agents.statsOfTab(tab) : agents.statsOfSession(session?.session_id ?? null));
  const tone = $derived(chipTone(stats));
  $effect(() => {
    if (tab) agents.note(tab, stats);
  });

  async function open() {
    if (tab) {
      await chats.activate(tab.key);
      tab.openPanel("team");
      return;
    }
    if (!project || !session) return;
    // Read the id before the await: opening the chat re-renders the sidebar and this chip's props can go away.
    const id = session.session_id;
    await chats.openSession(project, session);
    chats.tabs.find((t) => t.sessionId === id || t.resumeId === id)?.openPanel("team");
  }
</script>

{#if stats.total}
  <li class="chiprow">
    <button type="button" class="chip {tone}" data-testid="agent-chip" title={`${breakdown(stats)}. Opens the Team tab.`} onclick={open}>
      {#if tone !== "idle"}<span class="dot" aria-hidden="true"></span>{:else}<span class="dot calm" aria-hidden="true"></span>{/if}
      <span class="words">{chipLine(stats)}</span>
    </button>
  </li>
{/if}

<style>
  /* Lines up with the chat title above it (row padding, glyph margin and width, gap). */
  .chiprow { list-style: none; padding: 0 var(--s-2) 2px calc(var(--s-2) + var(--s-3) + 12px + var(--s-2) - var(--s-2)); margin-top: -3px; }
  .chip {
    display: inline-flex; align-items: center; gap: var(--s-2); max-width: 100%; height: 20px; padding: 0 var(--s-2);
    border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-3); font: inherit; font-size: var(--fs-11); cursor: pointer;
  }
  .chip:hover { background: var(--bg-3); color: var(--text-1); }
  .chip:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .chip.live { color: var(--text-2); }
  .words { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .dot { position: relative; flex: none; width: 6px; height: 6px; border-radius: 50%; background: var(--info); }
  .live .dot::after { content: ""; position: absolute; inset: -3px; border-radius: 50%; border: 1.5px solid var(--info); opacity: 0; animation: ping 1.8s var(--ease-out) infinite; }
  .attention .dot { background: var(--warn); }
  .dot.calm { background: var(--success); opacity: 0.8; }
  @keyframes ping { 0% { transform: scale(0.6); opacity: 0.7; } 80%, 100% { transform: scale(1.5); opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .live .dot::after { animation: none; } }
</style>
