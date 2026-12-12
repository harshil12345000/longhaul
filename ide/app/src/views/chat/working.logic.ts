// What the working indicator says while a turn runs: a playful verb that turns over every few seconds, chosen by
// what Claude is doing (reading, editing, running a command, thinking...), never the same twice in a row, and
// the current turn's thinking and tool chatter for the collapsed "Thinking" section. Erasable TypeScript.
import type { ChatState, Item, ToolCall } from "./chat.logic.ts";
import { activeToolWords, lastRunningTool, toolKind } from "./chat.logic.ts";

export type Phase =
  | "starting" | "thinking" | "writing" | "reading" | "editing" | "running" | "web" | "delegating"
  | "waiting" | "retrying" | "stopping";

const THINK = [
  "Combobulating…", "Mulling it over…", "Tinkering…", "Reading the room…", "Pondering…", "Connecting the dots…",
  "Untangling…", "Noodling…", "Puzzling it out…", "Weighing options…", "Turning it over…", "Percolating…",
];

/** The verbs of each phase. Phases with one entry do not rotate (they say exactly what is going on). */
export const VERBS: Record<Phase, string[]> = {
  starting: ["Spinning up…", "Warming up…", "Getting oriented…", "Reading the room…"],
  thinking: THINK,
  writing: ["Putting it into words…", "Writing it up…", "Finding the words…", "Shaping the answer…"],
  reading: ["Reading closely…", "Leafing through…", "Getting the lay of the land…", "Following the thread…", "Skimming the code…"],
  editing: ["Tinkering…", "Rewiring…", "Smoothing the edges…", "Making the change…", "Tightening screws…"],
  running: ["Wiring things up…", "Kicking the tires…", "Watching the output…", "Checking the gauges…", "Running it…"],
  web: ["Looking it up…", "Asking around…", "Scouting…"],
  delegating: ["Briefing a helper…", "Splitting the work…", "Rallying help…"],
  waiting: ["Waiting for you"],
  retrying: ["Claude is busy, trying again"],
  stopping: ["Stopping"],
};

/** Phases that rotate and shimmer. The others are plain, still words. */
export function rotates(p: Phase): boolean {
  return VERBS[p].length > 1;
}

function sinceLastUser(items: Item[]): Item[] {
  let i = items.length - 1;
  while (i >= 0 && items[i].kind !== "user") i--;
  return items.slice(i + 1);
}

/** What Claude is doing right now, from the transcript. */
export function phaseOf(s: ChatState): Phase {
  if (s.interrupting) return "stopping";
  if (s.pending > 0) return "waiting";
  if (s.retry) return "retrying";
  const tool = lastRunningTool(s);
  if (tool) {
    switch (toolKind(tool.name)) {
      case "read": case "grep": case "glob": return "reading";
      case "edit": case "write": case "todo": return "editing";
      case "bash": return "running";
      case "web": return "web";
      case "task": return "delegating";
    }
    return "thinking";
  }
  const turn = sinceLastUser(s.items);
  const last = [...turn].reverse().find((i) => i.kind === "assistant");
  if (!last || last.kind !== "assistant" || !last.parts.length) return s.status === "thinking" ? "thinking" : "starting";
  const p = last.parts[last.parts.length - 1];
  if (p.kind === "thinking" && p.endedAt === null) return "thinking";
  if (p.kind === "text" && last.streaming) return "writing";
  return "thinking";
}

/** A verb for the phase that is never `prev` (unless the phase has only one). `rand` returns [0, 1). */
export function pickVerb(phase: Phase, prev: string | null, rand: () => number = Math.random): string {
  const pool = VERBS[phase];
  if (pool.length === 1) return pool[0];
  const choices = pool.filter((v) => v !== prev);
  return choices[Math.min(choices.length - 1, Math.floor(rand() * choices.length))];
}

/** Milliseconds until the next verb: 2.2 to 3 seconds. */
export function verbDelay(rand: () => number = Math.random): number {
  return 2200 + Math.round(rand() * 800);
}

export interface TurnLog {
  /** Thinking blocks of the current turn, in order. */
  thinking: Array<{ text: string; startedAt: number; endedAt: number | null }>;
  /** Tool calls of the current turn, one plain line each. */
  tools: Array<{ id: string; words: string; done: boolean; error: boolean }>;
}

/** Everything verbose the current turn said: its thinking and its tool calls. */
export function turnLog(items: Item[], cwd: string): TurnLog {
  const out: TurnLog = { thinking: [], tools: [] };
  for (const it of sinceLastUser(items)) {
    if (it.kind !== "assistant") continue;
    for (const p of it.parts) {
      if (p.kind === "thinking" && p.text.trim()) out.thinking.push({ text: p.text, startedAt: p.startedAt, endedAt: p.endedAt });
      else if (p.kind === "tool") out.tools.push({ id: p.tool.id, words: toolLine(p.tool, cwd), done: p.tool.endedAt !== null, error: p.tool.isError });
    }
  }
  return out;
}

function toolLine(t: ToolCall, cwd: string): string {
  const w = activeToolWords(t, cwd);
  return w || t.name;
}

/** The plain detail under the verb: "Reading src/a.rs", or null when the verb says it all. */
export function detailOf(s: ChatState): string | null {
  const tool = lastRunningTool(s);
  return tool ? activeToolWords(tool, s.cwd) : null;
}

/** "12 s", "1 min 4 s": the elapsed time on the Thinking row. */
export function elapsedWords(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  if (s < 60) return `${s} s`;
  const m = Math.floor(s / 60);
  return s % 60 ? `${m} min ${s % 60} s` : `${m} min`;
}

/** The index of the last user message while a turn runs (rows after it belong to the live turn), else -1. */
export function liveFrom(s: ChatState): number {
  if (!s.running) return -1;
  for (let i = s.items.length - 1; i >= 0; i--) if (s.items[i].kind === "user") return i;
  return -1;
}
