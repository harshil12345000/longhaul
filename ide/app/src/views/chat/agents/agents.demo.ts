// Demo only (the browser build, never the real app): a made up team of ten subagents on the Tideline chat
// "The reminder is sent twice on the first day", and remembered counts for a few
// past chats so the sidebar chips show in screenshots. No real people or data.
import type { AgentInfo, AgentStats } from "./agents.logic.ts";
import { handleOf, statsOf } from "./agents.logic.ts";

/** Session ids of the mock chat history (lib/ipc/mock/chat.ts builds them the same way). */
const sid = (n: number) => `5b1e2c4a-0d1f-4e55-9a1c-${n.toString(16).padStart(12, "0")}`;
export const DEMO_TEAM_SESSION = sid(2);

const M = 60e3;

function agent(n: number, name: string, role: string, state: AgentInfo["state"], now: string, o: Partial<AgentInfo> & { ago: number; took?: number }): AgentInfo {
  const at = Date.now() - o.ago * M;
  const endedAt = state === "working" || state === "waiting" ? null : at + (o.took ?? 3) * M;
  const result = o.result ?? (state === "done" ? now : null);
  return {
    id: `demo-agent-${n}`, name, handle: handleOf(name), role, model: o.model ?? "sonnet", state, now,
    startedAt: at, endedAt, tokens: o.tokens ?? null, costUsd: o.costUsd ?? null, waitingOn: o.waitingOn ?? null,
    prompt: o.prompt ?? role, result,
    notes: o.notes ?? [
      { from: "Claude", text: o.prompt ?? role, at },
      ...(result ? [{ from: name, text: result, at: endedAt ?? at }] : []),
    ],
  };
}

export function demoTeam(): AgentInfo[] {
  return [
    agent(1, "Planner", "Split the first day reminder fix into tasks", "done", "Four tasks: find the second send, add a dedupe key, add tests, review", { ago: 26, took: 2, model: "opus", tokens: 8_400, costUsd: 0.21 }),
    agent(2, "Researcher", "Find where the first reminder gets scheduled", "done", "src/reminders/firstDay.ts schedules a send when the habit is made, and the scheduler adds the chosen time too", { ago: 24, took: 4, tokens: 21_300, costUsd: 0.09 }),
    agent(3, "Scheduler builder", "Send one reminder per habit per local day", "working", "Editing src/reminders/scheduler.ts: key each reminder by habit id plus local date", {
      ago: 9, tokens: 14_800, costUsd: 0.06,
      notes: [
        { from: "Claude", text: "Change nextReminder() so a habit never gets two reminders on the same local day. Keep the change small.", at: Date.now() - 9 * M },
        { from: "Scheduler builder", text: "Read src/reminders/scheduler.ts and firstDay.ts. Adding a dedupe key of habit id plus local date.", at: Date.now() - 6 * M },
        { from: "Scheduler builder", text: "Editing src/reminders/scheduler.ts now.", at: Date.now() - 1 * M },
      ],
    }),
    agent(4, "Test runner", "Run the reminder tests after each change", "working", "Running npm test -- tests/reminders (2 of 3 files)", { ago: 4, model: "haiku", tokens: 3_100, costUsd: 0.01 }),
    agent(5, "Privacy reviewer", "Check habit names never reach the logs", "working", "Scanning src/reminders and src/api for habit names in log lines", { ago: 7, tokens: 9_900, costUsd: 0.04 }),
    agent(6, "Code reviewer", "Review the scheduler change", "waiting", "Waiting for the scheduler diff before it can review", { ago: 5, model: "opus", waitingOn: "Scheduler builder", tokens: 1_200, costUsd: 0.03 }),
    agent(7, "Test writer", "Add failing cases for a second send", "done", "Added 3 cases: a habit made in the morning, one made after its reminder time, one made during quiet hours", { ago: 20, took: 6, tokens: 17_600, costUsd: 0.07 }),
    agent(8, "Docs writer", "Note the dedupe rule in the quiet hours decision", "done", "Added the rule to docs/decisions/quiet-hours.md: one reminder per habit per local day", { ago: 15, took: 3, model: "haiku", tokens: 4_200, costUsd: 0.01 }),
    agent(9, "Settings auditor", "Check every test user has a time zone", "done", "38 of 40 made up users have a zone; the 2 without fall back to UTC on purpose", { ago: 18, took: 5, tokens: 12_000, costUsd: 0.05 }),
    agent(10, "Judge runner", "Run the AI judges on the reminder text", "failed", "Stopped: the judges need the dev server running first", {
      ago: 12, took: 1, tokens: 2_600, costUsd: 0.01, result: "Could not start: the AI judges need the dev server running first (npm run dev).",
    }),
  ];
}

/** Remembered counts the sidebar shows for chats that are not open (demo only). */
export function demoStats(): Record<string, AgentStats> {
  return {
    [DEMO_TEAM_SESSION]: statsOf(demoTeam()),
    [sid(5)]: { total: 3, working: 0, waiting: 0, done: 2, failed: 1 },
    [sid(4)]: { total: 6, working: 0, waiting: 0, done: 6, failed: 0 },
    [sid(21)]: { total: 4, working: 0, waiting: 0, done: 4, failed: 0 },
  };
}
