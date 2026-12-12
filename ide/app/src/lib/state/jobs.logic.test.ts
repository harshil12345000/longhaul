import { test } from "node:test";
import assert from "node:assert/strict";
import { cardCounts, chatOf, groupJobs, jobLine, jobOf, leftWords, ledgerFacts, link, rekey, totals, unlink } from "./jobs.logic.ts";
import type { RunSummary } from "../ipc/gen/RunSummary.ts";
import type { RunView } from "../ipc/gen/RunView.ts";
import type { ReviewCard } from "../ipc/gen/ReviewCard.ts";
import type { Record as LedgerRecord } from "../ipc/gen/Record.ts";
import type { ObStatus } from "../ipc/gen/ObStatus.ts";

const summary = (run: string, status: RunSummary["status"], updated = 1000): RunSummary => ({
  run, goal: `Goal of ${run}`, status, repo_path: "C:\\dev\\Tideline\\", branch: `longhaul/${run}`, base_commit: "a", head_commit: "b", created: 1, started: 2, updated,
});

const card = (id: string, type: "provisional" | "question" | "taste_line" | "copy_pick"): ReviewCard => ({
  id, title: id, detail: "", options: [], priority: 0.5, created: 1,
  kind: type === "provisional" ? { type, oid: "O1" } : type === "question" ? { type, oid: null } : type === "taste_line" ? { type, knob: "k" } : { type, key: "k" },
} as ReviewCard);

const ob = (id: string, status: ObStatus) => ({ obligation: { id, status } }) as unknown as RunView["obligations"][number];

function view(s: RunSummary, statuses: ObStatus[], cards: ReviewCard[]): RunView {
  return {
    summary: s, config: { caps: { max_tokens: 1000 } } as RunView["config"], obligations: statuses.map((st, i) => ob(`O${i + 1}`, st)),
    episodes: [], threads: [], cards, knobs: [], steering: [], fuel: { episodes_left: 1, tokens_left: 380, steer_fuel: 1, wall_ms_left: null }, bound: null, violations: 0, last_seq: 9,
  };
}

let seq = 0;
const rec = (event: LedgerRecord["event"]): LedgerRecord => ({ seq: ++seq, ts: 1, prev: "", hash: "", event });

const records: LedgerRecord[] = [
  rec({ type: "oracle_run", oid: "O1", oracle: "K1", phase: "admission", exit_code: 1, output: "1 failed", duration_ms: 1 }),
  rec({ type: "oracle_run", oid: "O1", oracle: "K1", phase: "candidate", exit_code: 0, output: "ok", duration_ms: 1 }),
  rec({ type: "retire_commit", oid: "O1", eid: "E1", commit: "c1", files: ["a.ts", "b.ts"] }),
  rec({ type: "oracle_run", oid: "O2", oracle: "K2", phase: "candidate", exit_code: 1, output: "1 failed", duration_ms: 1 }),
  rec({ type: "retire_restore", oid: "O2", eid: "E2", to_commit: "c1", reason: "check failed" }),
  rec({ type: "retire_commit", oid: "O2", eid: "E3", commit: "c2", files: ["b.ts", "c.ts"] }),
];

test("questions and style picks need you; landed changes wait for your OK", () => {
  assert.deepEqual(cardCounts([card("a", "provisional"), card("b", "question"), card("c", "taste_line"), card("d", "copy_pick")]), { needsYou: 3, waitingOk: 1 });
});

test("the ledger gives kept, thrown away, distinct files and checks (admission runs are not checks of the work)", () => {
  assert.deepEqual(ledgerFacts(records), { kept: 2, thrown: 1, files: 3, checksPassed: 1, checksRun: 2 });
});

test("one job: progress words, needs you, landed equals done, budget left", () => {
  const s = summary("night-run-12", "running");
  const j = jobOf(s, view(s, ["discharged", "accepted", "active", "parked", "open", "provisional"], [card("q", "question"), card("p", "provisional")]), records);
  assert.equal(j.progressWords, "2 of 6 tasks");
  assert.equal(j.status, "needs_you");
  assert.equal(j.needsYou, 1);
  assert.equal(j.waitingOk, 1);
  assert.equal(j.landed, 2);
  assert.equal(j.filesChanged, 3);
  assert.equal(j.thrown, 1);
  assert.equal(j.budgetLeft, 0.38);
  assert.equal(j.project, "c:/dev/tideline");
  assert.equal(jobLine(j), "2 of 6 tasks · 1 needs you");
});

test("a job without its view yet still has a status from the summary", () => {
  assert.equal(jobOf(summary("p", "plan_review"), null, null).status, "plan");
  assert.equal(jobOf(summary("d", "draft"), null, null).progressWords, "Writing the plan");
  assert.equal(jobOf(summary("f", "finished"), null, null).status, "done");
  assert.equal(jobOf(summary("w", "running"), null, null).status, "working");
});

test("the same records give the same numbers on every screen: totals are sums of the jobs", () => {
  const a = summary("a", "running", 3);
  const b = summary("b", "finished", 2);
  const jobs = [jobOf(a, view(a, ["discharged", "active"], [card("q", "question"), card("q2", "copy_pick")]), records), jobOf(b, view(b, ["accepted"], []), null)];
  const t = totals(jobs);
  assert.equal(t.needsYou, 2);
  assert.equal(t.landed, 2);
  assert.equal(t.filesChanged, 3);
  assert.equal(t.working, 1);
  const g = groupJobs(jobs);
  assert.deepEqual([g.needs.map((j) => j.run), g.working.map((j) => j.run), g.done.map((j) => j.run)], [["a"], [], ["b"]]);
});

test("usage is said as what is left", () => {
  assert.equal(leftWords(0.62), "38% left");
  assert.equal(leftWords(null), "usage not known");
  assert.equal(leftWords(1.2), "0% left");
});

test("chat links: link, move to the session id, find the chat of a job, unlink", () => {
  let l = link({}, "chat-3", "night-run-13");
  l = rekey(l, "chat-3", "sess-abc");
  assert.deepEqual(l, { "sess-abc": "night-run-13" });
  assert.equal(chatOf(l, "night-run-13"), "sess-abc");
  assert.equal(chatOf(l, "other"), null);
  assert.deepEqual(unlink(l, "sess-abc"), {});
  assert.equal(link(l, "sess-abc", "night-run-13"), l, "no change keeps the same object");
});

test("rejectedClaims: a clean finish followed by a failing check counts once per episode", async () => {
  const { rejectedClaims } = await import("./jobs.logic.ts");
  const usage = { input_tokens: 0, output_tokens: 0, cache_read_tokens: 0, cache_creation_tokens: 0, cost_usd: null };
  const model = { provider: "claude" as const, model: "sonnet", effort: "medium" as const };
  let seq = 0;
  const r = (event: LedgerRecord["event"]): LedgerRecord => ({ seq: seq++, ts: seq, prev: "", hash: String(seq), event });
  const recs: LedgerRecord[] = [
    r({ type: "episode_planned", eid: "E1", oid: "O1", role: "builder", model, attempt: 1, lease_s: 1, closure: "c" }),
    r({ type: "episode_ended", eid: "E1", exit: { type: "clean" }, result: null, usage }),
    r({ type: "oracle_run", oid: "O1", oracle: "K1", phase: "candidate", exit_code: 1, output: "fail", duration_ms: 1 }),
    r({ type: "oracle_run", oid: "O1", oracle: "K1", phase: "candidate", exit_code: 1, output: "fail again", duration_ms: 1 }),
    r({ type: "episode_planned", eid: "E2", oid: "O1", role: "builder", model, attempt: 2, lease_s: 1, closure: "c" }),
    r({ type: "episode_ended", eid: "E2", exit: { type: "clean" }, result: null, usage }),
    r({ type: "oracle_run", oid: "O1", oracle: "K1", phase: "candidate", exit_code: 0, output: "pass", duration_ms: 1 }),
    r({ type: "episode_planned", eid: "E3", oid: "O2", role: "builder", model, attempt: 1, lease_s: 1, closure: "c" }),
    r({ type: "episode_ended", eid: "E3", exit: { type: "timeout" }, result: null, usage }),
    r({ type: "oracle_run", oid: "O2", oracle: "K2", phase: "candidate", exit_code: 1, output: "fail", duration_ms: 1 }),
    r({ type: "oracle_run", oid: "O3", oracle: "K3", phase: "admission", exit_code: 1, output: "red on base", duration_ms: 1 }),
  ];
  assert.equal(rejectedClaims(recs), 1, "E1 said done and failed; E2 passed; E3 timed out (never said done); admission is not a claim");
  assert.equal(rejectedClaims([]), 0);
});
