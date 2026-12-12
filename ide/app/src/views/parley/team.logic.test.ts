import { test } from "node:test";
import assert from "node:assert/strict";
import { agentName, messagesFor, teamFromChat, teamFromRun, showTimes } from "./team.logic.ts";
import type { EpisodeView, RunView } from "../../lib/ipc/gen";

const ep = (eid: string, role: EpisodeView["role"], state: EpisodeView["state"], progress: string[] = []): EpisodeView => ({
  eid, oid: "O1", role, model: { provider: "claude", model: "sonnet", effort: null }, attempt: 1, state, exit: null, started: null, ended: null,
  usage: { input_tokens: 0, output_tokens: 10, cache_read_tokens: 0, cache_creation_tokens: 0, cost_usd: null }, progress, summary: null,
});

function view(): RunView {
  return {
    summary: { run: "r", goal: "g", status: "running", repo_path: "", branch: "", base_commit: "", head_commit: "", created: 0, started: null, updated: 0 },
    config: null, cards: [], knobs: [], fuel: null, bound: null, violations: 0, last_seq: 0, steering: [],
    obligations: [{ obligation: { id: "O1", parent: null, title: "Cart total is right", spec: "", deps: [], rank: 1, risk: "low", oracle: { id: "K", tier: "t0", kind: { type: "command", cmd: "x", cwd: null, timeout_s: 1 }, pinned: [], admission: null, held_out: false }, role: "builder", status: "active", budget: { reopens_left: 1, escalations_left: 1, attempts_left: 3 }, session: null, notes_for_next: [], weight: 1 }, children: [], attempts_used: 0, last_episode: null, last_failure: null, discharged_commit: null }],
    episodes: [ep("E1", "builder", "running", ["Read a.ts", "Edited a.ts"]), ep("E2", "reviewer", "ended")],
    threads: [{
      thread: "T1", oid: "O1", rounds_used: 1, rounds_max: 3, open: true,
      claims: [{ claim: { cid: "C1", proposition: "Discount before tax", evidence: [{ reference: "a.ts", locator: "L2", quote: null }], verifier: { type: "named_test", oid: "O1" } }, outcome: "verified" }],
      messages: [
        { mid: "M1", kind: "challenge", from: { type: "episode", eid: "E2" }, to: { type: "role_at", role: "builder", oid: "O1" }, thread: "T1", reply_to: null, round: 1, body: { note: "Your change breaks the total" }, claims: [{ cid: "C1", proposition: "Discount before tax", evidence: [], verifier: { type: "named_test", oid: "O1" } }], refs: [], ts: 1 },
        { mid: "M2", kind: "ask", from: { type: "episode", eid: "E1" }, to: { type: "human" }, thread: "T1", reply_to: null, round: 1, body: { note: "Line item or note?", options: ["Line item"] }, claims: [], refs: [], ts: 2 },
      ],
    }],
  };
}

test("agents get plain names, a status and their current action", () => {
  const t = teamFromRun(view());
  const b = t.agents.find((a) => a.id === "builder")!;
  assert.equal(b.status, "working");
  assert.equal(b.action, "Edited a.ts");
  assert.equal(t.agents.find((a) => a.id === "planner")!.status, "done");
  assert.equal(t.agents.find((a) => a.id === "you")!.status, "waiting", "an open question waits on you");
  assert.deepEqual(t.agents.map((a) => a.name), ["Planner", "Builder", "Reviewer", "Longhaul", "You"]);
});

test("messages read as one agent to another, with checked facts", () => {
  const t = teamFromRun(view());
  const m = t.messages[0];
  assert.equal(`${agentName(t, m.from)} to ${agentName(t, m.to)}: ${m.text}`, "Reviewer to Builder: Your change breaks the total");
  assert.equal(m.facts[0].tone, "verified");
  assert.equal(t.topics[0].about, "Cart total is right");
  assert.equal(t.ask?.question, "Line item or note?");
  assert.equal(messagesFor(t, "reviewer").length, 1);
  assert.equal(messagesFor(t, "you").length, 1);
  assert.equal(messagesFor(t, null).length, 2);
});

test("a chat without subagents has an empty team", () => {
  const t = teamFromChat([]);
  assert.equal(t.agents.length, 0);
  assert.equal(t.messages.length, 0);
});

test("a chat team lists the main agent, each subagent and you, with a handoff and an answer", () => {
  const t = teamFromChat([
    { name: "researcher", doing: "Find where the first reminder is scheduled", running: false, result: "firstDay.ts schedules it.\nMore detail.", at: 10 },
    { name: "code-reviewer", doing: "Review the scheduler change", running: true, result: null, at: 20 },
  ]);
  assert.deepEqual(t.agents.map((a) => [a.id, a.status]), [["main", "waiting"], ["sub-1", "done"], ["sub-2", "working"], ["you", "idle"]]);
  assert.equal(agentName(t, "sub-1"), "researcher");
  assert.deepEqual(t.messages.map((m) => [m.from, m.to, m.kind, m.text]), [
    ["main", "sub-1", "handoff", "Find where the first reminder is scheduled"],
    ["sub-1", "main", "answer", "firstDay.ts schedules it."],
    ["main", "sub-2", "handoff", "Review the scheduler change"],
  ]);
  assert.equal(messagesFor(t, "sub-2").length, 1);
  assert.deepEqual(t.topics.map((x) => [x.thread, x.about, x.open]), [["sub-1", "Find where the first reminder is scheduled", false], ["sub-2", "Review the scheduler change", true]]);
});

test("a chat team stamps each answer with the time the subagent finished, not the time it was asked", () => {
  const t = teamFromChat([
    { name: "researcher", doing: "Find the scheduler", running: false, result: "In scheduler.ts.", at: 1000, endedAt: 61_000 },
    { name: "reviewer", doing: "Review it", running: false, result: "Looks right.", at: 2000, endedAt: null },
  ]);
  assert.deepEqual(t.messages.map((m) => [m.id, m.ts]), [["sub-1-ask", 1000], ["sub-1-answer", 61_000], ["sub-2-ask", 2000], ["sub-2-answer", 2000]]);
});

test("showTimes hides a stamp that repeats the previous message's second", () => {
  assert.deepEqual(showTimes([{ ts: 60_000 }, { ts: 60_400 }, { ts: 61_000 }, { ts: 61_000 }]), [true, false, true, false]);
  assert.deepEqual(showTimes([]), []);
});
