// Team (was Parley): who is on the team, what each is doing, and what they say to each other, in plain words.
// Erasable TypeScript only (tested with `node --experimental-strip-types --test team.logic.test.ts`).
import type { EpisodeView, MsgKind, Party, RunView, SteerEntry, ThreadView } from "../../lib/ipc/gen";
import { claimTone, note, openAsk, signals, type AskInfo, type ClaimTone, type Signal } from "./parley.logic.ts";

export type AgentKind = "main" | "subagent" | "planner" | "builder" | "reviewer" | "judge" | "navigator" | "critic" | "researcher" | "longhaul" | "you";
export type AgentStatus = "working" | "waiting" | "idle" | "done";

export interface TeamAgent { id: string; kind: AgentKind; name: string; status: AgentStatus; action: string; }
export interface TeamFact { id: string; text: string; tone: ClaimTone; how: string; }
export interface TeamMessage {
  id: string; thread: string; from: string; to: string; kind: MsgKind; text: string; facts: TeamFact[]; refs: string[]; ts: number;
}
export interface TeamTopic { thread: string; about: string; open: boolean; round: string; warnings: Signal[]; }
export interface Team {
  agents: TeamAgent[];
  messages: TeamMessage[];
  topics: TeamTopic[];
  corrections: SteerEntry[];
  /** An open question for the person, with the thread it belongs to. */
  ask: (AskInfo & { thread: string }) | null;
}

export const BADGE: Record<MsgKind, string> = {
  ask: "Question", answer: "Answer", handoff: "Task", challenge: "Challenge", claim: "Fact", attest: "Checked", steer: "Course correction",
};

const NAMES: Record<string, string> = {
  planner: "Planner", builder: "Builder", reviewer: "Reviewer", judge: "AI judges", navigator: "Navigator", critic: "Critic", researcher: "Researcher",
};
const IDLE: Record<string, string> = {
  planner: "Wrote the plan", builder: "Waiting for the next task", reviewer: "Waiting for a change to review", judge: "Waiting for a screen to judge",
  navigator: "Watching for trouble", critic: "Waiting for a proposal", researcher: "Waiting for a question",
};

export function emptyTeam(): Team {
  return { agents: [], messages: [], topics: [], corrections: [], ask: null };
}

function partyId(p: Party, view: RunView): string {
  switch (p.type) {
    case "episode": return view.episodes.find((e) => e.eid === p.eid)?.role ?? "builder";
    case "role_at": return p.role;
    case "obligation": return view.obligations.find((o) => o.obligation.id === p.oid)?.obligation.role ?? "builder";
    case "human": return "you";
    case "kernel": return "longhaul";
  }
}

function agentFor(role: string, eps: EpisodeView[]): TeamAgent {
  const mine = eps.filter((e) => e.role === role);
  const live = mine.find((e) => e.state !== "ended");
  const last = mine[mine.length - 1];
  let status: AgentStatus = "idle";
  let action = IDLE[role] ?? "Idle";
  if (live) {
    status = live.state === "queued" ? "waiting" : "working";
    action = live.state === "queued" ? "About to start" : live.progress[live.progress.length - 1] ?? "Starting";
  } else if (role === "planner" || (last && last.summary && role !== "builder")) {
    status = "done";
    action = role === "planner" ? IDLE.planner : (last?.summary ?? action);
  }
  return { id: role, kind: role as AgentKind, name: NAMES[role] ?? role, status, action };
}

/** The team of an Autopilot job, built from its run view. */
export function teamFromRun(view: RunView): Team {
  const roles = new Set<string>(["planner", "builder", "reviewer"]);
  for (const e of view.episodes) roles.add(e.role);
  if (view.steering.length) roles.add("navigator");
  const order = ["planner", "builder", "reviewer", "judge", "navigator", "critic", "researcher"];
  const agents = order.filter((r) => roles.has(r)).map((r) => agentFor(r, view.episodes));
  const askThread = view.threads.find((t) => openAsk(t));
  agents.push({ id: "longhaul", kind: "longhaul", name: "Longhaul", status: "idle", action: "Checks the facts it can before anyone relies on them" });
  agents.push({ id: "you", kind: "you", name: "You", status: askThread ? "waiting" : "idle", action: askThread ? "A question is waiting for you" : "Can say something to the team any time" });

  const messages: TeamMessage[] = [];
  const topics: TeamTopic[] = [];
  for (const t of view.threads) {
    topics.push(topic(t, view));
    const outcome = new Map(t.claims.map((c) => [c.claim.cid, c]));
    for (const m of t.messages) {
      messages.push({
        id: m.mid, thread: t.thread, from: partyId(m.from, view), to: partyId(m.to, view), kind: m.kind, text: note(m), refs: m.refs, ts: m.ts,
        facts: m.claims.map((c) => {
          const st = outcome.get(c.cid);
          return { id: c.cid, text: c.proposition, tone: st ? claimTone(st) : c.verifier.type === "opinion" ? "opinion" : "pending", how: c.evidence.map((e) => e.reference + (e.locator ? `:${e.locator}` : "")).join(", ") };
        }),
      });
    }
  }
  const ask = askThread ? { ...openAsk(askThread)!, thread: askThread.thread } : null;
  return { agents, messages, topics, corrections: view.steering, ask };
}

function topic(t: ThreadView, view: RunView): TeamTopic {
  const task = t.oid ? view.obligations.find((o) => o.obligation.id === t.oid)?.obligation.title : null;
  return { thread: t.thread, about: task ?? "The whole job", open: t.open, round: `round ${t.rounds_used} of ${t.rounds_max}`, warnings: signals(t, view.episodes) };
}

/** Messages that involve one agent, or all of them. */
export function messagesFor(team: Team, agent: string | null): TeamMessage[] {
  return agent ? team.messages.filter((m) => m.from === agent || m.to === agent) : team.messages;
}

export function agentName(team: Team, id: string): string {
  return team.agents.find((a) => a.id === id)?.name ?? NAMES[id] ?? (id === "you" ? "You" : id === "longhaul" ? "Longhaul" : id);
}

/** A subagent a chat started (a Task or Agent tool call), as the chat panel knows it. */
export interface ChatSubagent { name: string; doing: string; running: boolean; result: string | null; at: number; /** When it finished, if known. */ endedAt?: number | null; }

/** The team of a chat: the main agent, each subagent it asked, and you. Empty when the chat started no subagent. */
export function teamFromChat(subs: ChatSubagent[]): Team {
  if (!subs.length) return emptyTeam();
  const busy = subs.some((s) => s.running);
  const agents: TeamAgent[] = [
    { id: "main", kind: "main", name: "Claude", status: busy ? "waiting" : "idle", action: busy ? "Waiting for a subagent" : "Leads this chat" },
  ];
  const messages: TeamMessage[] = [];
  const topics: TeamTopic[] = [];
  subs.forEach((s, i) => {
    const id = `sub-${i + 1}`;
    topics.push({ thread: id, about: s.doing, open: s.running, round: s.running ? "working" : "finished", warnings: [] });
    agents.push({ id, kind: "subagent", name: s.name, status: s.running ? "working" : "done", action: s.doing });
    messages.push({ id: `${id}-ask`, thread: id, from: "main", to: id, kind: "handoff", text: s.doing, facts: [], refs: [], ts: s.at });
    const answer = s.result?.trim().split("\n")[0] ?? "";
    if (!s.running && answer) messages.push({ id: `${id}-answer`, thread: id, from: id, to: "main", kind: "answer", text: answer.length > 280 ? answer.slice(0, 279) + "…" : answer, facts: [], refs: [], ts: s.endedAt ?? s.at });
  });
  agents.push({ id: "you", kind: "you", name: "You", status: "idle", action: "Can say something to the team any time" });
  return { agents, messages, topics, corrections: [], ask: null };
}

/** Which messages show their time: a stamp that repeats the previous message's second is left out. */
export function showTimes(list: ReadonlyArray<{ ts: number }>): boolean[] {
  return list.map((m, i) => i === 0 || Math.floor(m.ts / 1000) !== Math.floor(list[i - 1].ts / 1000));
}
