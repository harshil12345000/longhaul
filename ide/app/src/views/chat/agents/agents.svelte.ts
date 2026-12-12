// Subagents per chat for the sidebar chips and the Team tab. Live numbers come from an open chat's transcript;
// a chat that is not open shows the last numbers seen, kept in localStorage by session id. The browser demo
// (never the real app) shows a made up team on one Tideline chat and remembered numbers on a few others.
import { isTauri } from "../../../lib/ipc";
import type { ChatTab } from "../chat.svelte";
import { EMPTY_STATS, STATS_KEY, agentsFromItems, remember, sameStats, statsOf, type AgentInfo, type AgentStats } from "./agents.logic";
import { DEMO_TEAM_SESSION, demoStats, demoTeam } from "./agents.demo";

type Kept = Record<string, AgentStats & { at: number }>;

function read(): Kept {
  try {
    const v = JSON.parse(localStorage.getItem(STATS_KEY) ?? "{}");
    return v && typeof v === "object" ? (v as Kept) : {};
  } catch {
    return {};
  }
}

class AgentsStore {
  private kept = $state.raw<Kept>(read());
  private demo = isTauri ? null : { team: demoTeam(), stats: demoStats() };

  /** The subagents of an open chat (the demo team on the demo chat in the browser build). */
  agentsOf(tab: ChatTab): AgentInfo[] {
    if (this.demo && tab.sessionId === DEMO_TEAM_SESSION) return this.demo.team;
    return agentsFromItems(tab.state.items);
  }

  /** Counts for an open chat: live once its transcript is loaded, the remembered ones before that. */
  statsOfTab(tab: ChatTab): AgentStats {
    if (this.demo && tab.sessionId === DEMO_TEAM_SESSION) return statsOf(this.demo.team);
    if (!tab.state.items.length) return this.statsOfSession(tab.sessionId);
    return statsOf(agentsFromItems(tab.state.items));
  }

  /** Last known counts of a chat that is not open. */
  statsOfSession(sessionId: string | null): AgentStats {
    if (!sessionId) return EMPTY_STATS;
    return this.demo?.stats[sessionId] ?? this.kept[sessionId] ?? EMPTY_STATS;
  }

  /** Remembers an open chat's counts (called from the chip when they change). */
  note(tab: ChatTab, s: AgentStats): void {
    const id = tab.sessionId;
    if (!id || this.demo || !tab.state.items.length) return;
    const was = this.kept[id];
    if ((!was && !s.total) || sameStats(was, s)) return;
    const next = remember(read(), id, s, Date.now());
    try {
      localStorage.setItem(STATS_KEY, JSON.stringify(next));
    } catch {
      /* not remembered: the chip still shows live numbers */
    }
    this.kept = next;
  }
}

export const agents = new AgentsStore();
