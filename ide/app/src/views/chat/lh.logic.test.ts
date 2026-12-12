import { test } from "node:test";
import assert from "node:assert/strict";
import type { Item } from "./chat.logic.ts";
import type { Record as LedgerRecord } from "../../lib/ipc/gen/Record.ts";
import type { RunView } from "../../lib/ipc/gen/RunView.ts";
import type { RunDigest } from "../../lib/ipc/gen/RunDigest.ts";
import {
  canApprove, checkState, CHECK_WORDS, justDoIt, planEstimate, planFiles, sizing, type CheckState, type SizingInput, budgetWords, checkName, composerHint, costWords, effectivePermission, toggleLongHorizon, pickMode, isJobCard, jobCards, jobContext, jobGoal, lastPlanTurn, mergeEntries,
  morningSentence, outOfUsage, planOfTurnStrict, planStage, planSteps, sendRoute, CONTEXT_MAX_CHARS,
} from "./lh.logic.ts";

// ------------------------------------------------------------------ the send path decision table

test("send path: every combination of Long-horizon, job and keys", () => {
  const rows: Array<[boolean, boolean, boolean, boolean, string, string]> = [
    // lh,   job,   ctrl,  running, chosen,   expected
    [false, false, false, false, "auto", "chat:auto"],
    [false, false, false, true, "default", "chat:default:queue"],
    [false, false, true, true, "acceptEdits", "chat:acceptEdits:interrupt"],
    [false, false, true, false, "default", "chat:default"],
    // Long-horizon no longer forces Plan: the chosen mode runs (Auto after turning it on, or what was picked).
    [true, false, false, false, "auto", "chat:auto"],
    [true, false, false, true, "auto", "chat:auto:queue"],
    [true, false, true, true, "auto", "chat:auto:interrupt"],
    [true, false, false, false, "plan", "chat:plan"],
    [true, false, false, false, "default", "chat:default"],
    [true, true, false, false, "auto", "side:plan"],
    [true, true, false, true, "auto", "side:plan:queue"],
    [true, true, true, false, "auto", "steer"],
    [true, true, true, true, "auto", "steer"],
    [false, true, false, false, "auto", "side:plan"],
    [false, true, true, false, "default", "steer"],
  ];
  for (const [longHorizon, jobLive, ctrl, running, permission, want] of rows) {
    const r = sendRoute({ longHorizon, jobLive, ctrl, running, permission });
    const got = r.kind === "steer" ? "steer" : `${r.kind}:${r.permission}${r.queue ? ":queue" : ""}${r.kind === "chat" && r.interrupt ? ":interrupt" : ""}`;
    assert.equal(got, want, JSON.stringify({ longHorizon, jobLive, ctrl, running, permission }));
  }
});

test("Long-horizon means Auto, one way: Auto never means Long-horizon", () => {
  // Turning the chip on switches the mode to Auto, whatever it was.
  for (const m of ["default", "plan", "acceptEdits", "auto"]) assert.deepEqual(toggleLongHorizon(true, m), { longHorizon: true, permission: "auto" });
  // Turning it off leaves the mode as it is.
  assert.deepEqual(toggleLongHorizon(false, "auto"), { longHorizon: false, permission: "auto" });
  assert.deepEqual(toggleLongHorizon(false, "plan"), { longHorizon: false, permission: "plan" });
  // Picking Auto by hand never turns Long-horizon on; picking Plan or Ask first keeps it on.
  assert.deepEqual(pickMode(false, "auto"), { longHorizon: false, permission: "auto" });
  assert.deepEqual(pickMode(true, "plan"), { longHorizon: true, permission: "plan" });
  assert.deepEqual(pickMode(true, "default"), { longHorizon: true, permission: "default" });
});

test("the chat's own Claude is read only while a job writes, else runs the chosen mode", () => {
  assert.equal(effectivePermission({ longHorizon: true, jobLive: false, permission: "auto" }), "auto");
  assert.equal(effectivePermission({ longHorizon: true, jobLive: false, permission: "plan" }), "plan");
  assert.equal(effectivePermission({ longHorizon: false, jobLive: true, permission: "auto" }), "plan");
  assert.equal(effectivePermission({ longHorizon: false, jobLive: false, permission: "auto" }), "auto");
});

test("a steer never reaches the chat and a side question never writes", () => {
  const steer = sendRoute({ longHorizon: false, jobLive: true, ctrl: true, running: false, permission: "auto" });
  assert.deepEqual(steer, { kind: "steer" });
  const side = sendRoute({ longHorizon: false, jobLive: true, ctrl: false, running: false, permission: "auto" });
  assert.equal(side.kind, "side");
  assert.equal(side.kind === "side" && side.permission, "plan");
});

test("composer hint: job lock first, then the Long-horizon mode line, nothing when it is off", () => {
  assert.match(composerHint({ longHorizon: true, jobLive: true, empty: false })!, /only writer/);
  assert.equal(composerHint({ longHorizon: true, jobLive: false, empty: true, permission: "auto" }), "Long-horizon is on: working on Auto. Pick Ask first to approve each step.");
  assert.equal(composerHint({ longHorizon: true, jobLive: false, empty: false, permission: "auto" }), "Long-horizon is on: working on Auto. Pick Ask first to approve each step.");
  assert.match(composerHint({ longHorizon: true, jobLive: false, empty: false, permission: "plan" })!, /plans first/);
  assert.match(composerHint({ longHorizon: true, jobLive: false, empty: false, permission: "default" })!, /approve each step/);
  assert.equal(composerHint({ longHorizon: false, jobLive: false, empty: true, permission: "auto" }), null);
});

// ------------------------------------------------------------------ plan turns

const usage = { input_tokens: 1, output_tokens: 1, cache_read_tokens: 0, cache_creation_tokens: 0 };
const turn = (key: string, mode: string, ok = true) => ({ kind: "turn" as const, key, ok, costUsd: null, durationMs: 1, usage, error: null, interrupted: false, denials: 0, model: "m", mode });
const tool = (name: string, input: unknown) => ({ kind: "tool" as const, tool: { id: name, name, input, inputJson: "", result: null, isError: false, done: true, startedAt: 0, endedAt: 1 } });
function chatWithPlan(): Item[] {
  return [
    { kind: "user", key: "u1", text: "Send the reminder once a day", images: 0, echoed: false },
    { kind: "assistant", key: "a1", messageId: "m1", streaming: false, model: "m", parts: [{ kind: "text", text: "Looking at the scheduler." }, tool("ExitPlanMode", { plan: "1. Add a failing test\n2. Add a dedupe key per local day\n3. Run npm test" }) as never] },
    turn("t1", "plan"),
    { kind: "user", key: "u2", text: "What does the audit table hold?", images: 0, echoed: false },
    { kind: "assistant", key: "a2", messageId: "m2", streaming: false, model: "m", parts: [{ kind: "text", text: "One row per check-in." }] },
    turn("t2", "plan"),
  ];
}

test("only a real plan (ExitPlanMode) makes a plan card; a plain answer does not", () => {
  const items = chatWithPlan();
  assert.match(planOfTurnStrict(items, "t1"), /Add a failing test/);
  assert.equal(planOfTurnStrict(items, "t2"), "");
  assert.equal(lastPlanTurn(items)?.key, "t1");
  assert.equal(lastPlanTurn(items.slice(0, 2)), null);
  const auto = [...items.slice(0, 2), turn("t1", "default")];
  assert.equal(lastPlanTurn(auto), null, "only Plan turns");
});

test("plan steps come from the numbered lines", () => {
  assert.deepEqual(planSteps("Intro\n1. One\n2) Two\n- Three"), ["One", "Two", "Three"]);
  assert.deepEqual(planSteps("Just one line"), ["Just one line"]);
});

test("plan stage: nothing starts without a click; approval folds the card", () => {
  assert.equal(planStage({ longHorizon: true, hasPlan: true, runStatus: null }), "proposal");
  assert.equal(planStage({ longHorizon: false, hasPlan: true, runStatus: null }), "none");
  assert.equal(planStage({ longHorizon: true, hasPlan: false, runStatus: null }), "none");
  assert.equal(planStage({ longHorizon: true, hasPlan: true, runStatus: "draft" }), "drafting");
  assert.equal(planStage({ longHorizon: true, hasPlan: true, runStatus: "plan_review" }), "review");
  assert.equal(planStage({ longHorizon: false, hasPlan: false, runStatus: "running" }), "approved");
});

test("the job context carries the plan and stays within 2k tokens", () => {
  const items = chatWithPlan();
  const c = jobContext(items, "t1");
  assert.match(c, /^The plan from the chat:\n1\. Add a failing test/);
  assert.match(c, /You: Send the reminder once a day/);
  assert.doesNotMatch(c, /audit table/, "only what came before the plan turn");
  const long: Item[] = [];
  for (let i = 0; i < 200; i++) long.push({ kind: "user", key: `u${i}`, text: `message ${i} ${"x".repeat(300)}`, images: 0, echoed: false });
  const withPlan = [...long, ...items.slice(1, 3)];
  const big = jobContext(withPlan, "t1");
  assert.ok(big.length <= CONTEXT_MAX_CHARS, `length ${big.length}`);
  assert.match(big, /message 199/, "the newest lines are kept");
  assert.doesNotMatch(big, /message 0 /);
  assert.equal(jobGoal(items, "x"), "Send the reminder once a day");
});

// ------------------------------------------------------------------ job cards

const rec = (seq: number, ts: number, event: LedgerRecord["event"]): LedgerRecord => ({ seq, ts, prev: "", hash: `h${seq}`, event });
function view(over: Partial<RunView> = {}): RunView {
  return {
    summary: { run: "r1", goal: "g", status: "running", repo_path: "C:/p", branch: "longhaul/r1", base_commit: "base0", head_commit: "base0", created: 100, started: 200, updated: 900 },
    config: null, episodes: [], threads: [], knobs: [], steering: [], fuel: null, bound: null, violations: 0, last_seq: 9,
    obligations: [
      { obligation: { id: "O1", title: "Pause cancels sends", oracle: { kind: { type: "command", cmd: "npm test -- pause" } } } } as never,
      { obligation: { id: "O2", title: "Audit row" } } as never,
    ],
    cards: [],
    ...over,
  };
}
const records: LedgerRecord[] = [
  rec(1, 110, { type: "oracle_run", oid: "O1", oracle: "K1", phase: "admission", exit_code: 1, output: "1 failed: still sends", duration_ms: 1 }),
  rec(2, 300, { type: "episode_progress", eid: "E1", label: "Reading", detail: null }),
  rec(3, 400, { type: "oracle_run", oid: "O1", oracle: "K1", phase: "candidate", exit_code: 0, output: "4 passed", duration_ms: 1 }),
  rec(4, 410, { type: "retire_commit", oid: "O1", eid: "E1", commit: "c1", files: ["a.ts"] }),
  rec(5, 500, { type: "oracle_run", oid: "O2", oracle: "K2", phase: "candidate", exit_code: 1, output: "audit row missing", duration_ms: 1 }),
  rec(6, 510, { type: "retire_restore", oid: "O2", eid: "E2", to_commit: "c1", reason: "The check still failed" }),
  rec(7, 520, { type: "budget_charged", oid: null, charge: {} as never, budget_left: null, fuel_left: {} as never }),
];

test("cards: plan first, then one per kept or thrown step, needs you and steers by time; noise is left out", () => {
  const cards = jobCards({
    run: "r1", view: view({ cards: [{ id: "C1", kind: { type: "question", oid: "O2" }, title: "Name the unit?", detail: "", options: [], priority: 1, created: 450 }] }),
    records, digest: null, steers: [{ text: "Keep the old API", at: 405 }], planAt: 150, created: 100, ended: false,
  });
  assert.deepEqual(cards.map((c) => c.kind), ["plan", "steer", "kept", "needs", "thrown"]);
  const kept = cards.find((c) => c.kind === "kept");
  assert.ok(kept && kept.kind === "kept");
  assert.equal(kept.title, "Pause cancels sends");
  assert.equal(kept.prevCommit, "base0", "rewind goes to the commit before the step");
  assert.equal(kept.check, "npm test -- pause", "the check is named in plain words");
  assert.deepEqual(kept.proof, { before: "1 failed: still sends", beforeExit: 1, after: "4 passed", afterExit: 0 });
  const thrown = cards.find((c) => c.kind === "thrown");
  assert.ok(thrown && thrown.kind === "thrown");
  assert.equal(thrown.failing, "audit row missing");
  assert.equal(thrown.check, "its check", "no check known: plain fallback");
  assert.ok(cards.every(isJobCard));
});

test("cards: the digest's stored failing output wins, and the morning card closes an ended job", () => {
  const digest: RunDigest = {
    proofs: [{ oid: "O1", title: "t", base_sha: "base0", red_on_base: true, base_exit: 1, base_output: "FAIL stored at admission", head_sha: "c1", head_exit: 0, head_output: "PASS on c1", retired_by: "E1" }],
    actuals: { episodes: 2, tokens: 1000, cost_usd: 0.04, retires: 1, restores: 1, provider_pauses: 0, quota: [], wall_ms: 1, per_provider: [], waits: [] },
    why: [], checkpoints: [], safety_claims: [],
  };
  const cards = jobCards({ run: "r1", view: view(), records, digest, steers: [], planAt: null, created: 100, ended: true });
  const kept = cards.find((c) => c.kind === "kept");
  assert.ok(kept && kept.kind === "kept");
  assert.equal(kept.proof.before, "FAIL stored at admission");
  assert.equal(kept.proof.after, "PASS on c1");
  assert.equal(cards[0].at, 100, "plan card falls back to the creation time");
  assert.equal(cards.at(-1)?.kind, "morning");
});

test("merge: restored rows come first, live rows interleave with job cards by time", () => {
  const items: Item[] = [
    { kind: "user", key: "h1", text: "old", images: 0, echoed: true },
    { kind: "user", key: "n1", text: "new", images: 0, echoed: false },
    { kind: "user", key: "n2", text: "newer", images: 0, echoed: false },
  ];
  const times: Record<string, number> = { n1: 300, n2: 600 };
  const cards = jobCards({ run: "r1", view: view(), records, digest: null, steers: [], planAt: 301, created: 100, ended: false });
  const order = mergeEntries(items, (k) => times[k] ?? 0, cards).map((e) => e.key);
  assert.deepEqual(order, ["h1", "n1", "job-r1-plan", "job-r1-4", "job-r1-6", "n2"]);
  assert.equal(mergeEntries(items, () => 0, []), items, "no job: the chat's rows as they are");
});

// ------------------------------------------------------------------ words

test("cost: tokens by default, money only with advanced detail, never a fake $0", () => {
  assert.equal(costWords({ cost_usd: 0.0412, tokens: 1_240_000 }, true), "about $0.04");
  assert.equal(costWords({ cost_usd: null, tokens: 10 }, true), "cost not reported");
  assert.equal(costWords({ cost_usd: 0.004, tokens: 10 }, true), "less than $0.01");
  assert.equal(costWords({ cost_usd: 0.04, tokens: 1_240_000 }, false), "about 1.2M tokens");
  assert.equal(costWords({ cost_usd: 0.04, tokens: 52_300 }, false), "about 52k tokens");
  assert.equal(costWords(null, true), "");
});

test("morning sentence and budget words", () => {
  assert.equal(
    morningSentence({ status: "done", landed: 3, total: 3, thrown: 1, filesChanged: 4, branch: "longhaul/r1" }, "about $0.04"),
    "Done and checked: 3 of 3 tasks landed, 1 step thrown away, 4 files changed on longhaul/r1. It used about $0.04.",
  );
  assert.match(morningSentence({ status: "stopped", landed: 1, total: 3, thrown: 0, filesChanged: 1, branch: "b" }, ""), /^Stopped: 1 of 3 tasks landed, 1 file changed on b\.$/);
  assert.equal(budgetWords({ episodes: 21, tokens: 2_700_000, wall_minutes: 480 }), "At most 21 steps and about 2.7M tokens of your usage, within 8 hours. It never grows while the job runs.");
  assert.match(budgetWords(null), /once the tasks are written/);
});

test("out of usage offers Continue on", () => {
  assert.equal(outOfUsage(null), false);
  assert.equal(outOfUsage({ status: "allowed", utilization: 0.5 }), false);
  assert.equal(outOfUsage({ status: "rejected", utilization: 0.9 }), true);
  assert.equal(outOfUsage({ status: "allowed_warning", utilization: 1 }), true);
});

test("check names never use internal words", () => {
  assert.equal(checkName({ type: "command", cmd: "npm test" }), "npm test");
  assert.equal(checkName({ type: "panel_rubric", rubric: "Clean at every width" }), "AI reviewers: Clean at every width");
  assert.equal(checkName({ type: "human" }), "you decide");
  assert.equal(checkName(null), "its check");
});

test("check states: nothing runs before Test the checks; then green, amber or red", () => {
  assert.equal(checkState({ admission: null, testing: false }), "not_run");
  assert.equal(checkState({ admission: null, testing: true }), "testing");
  assert.equal(checkState({ admission: { red_on_base: true, stable: true }, testing: true }), "fails_now");
  assert.equal(checkState({ admission: { red_on_base: false, stable: true }, testing: false }), "already_passes");
  assert.equal(checkState({ admission: { red_on_base: true, stable: false }, testing: false }), "flaky");
  assert.equal(checkState({ admission: null, exit: null, testing: true }), "could_not_run");
  assert.equal(CHECK_WORDS.not_run, "Not run yet");
  assert.equal(CHECK_WORDS.could_not_run, "Could not run");
});

test("Approve and start: only when every check is green or waived; skipped tasks do not count", () => {
  const r = (state: CheckState, waived = false, skipped = false) => ({ state, waived, skipped });
  assert.equal(canApprove([]), false);
  assert.equal(canApprove([r("not_run")]), false, "untested checks block");
  assert.equal(canApprove([r("testing")]), false);
  assert.equal(canApprove([r("fails_now"), r("fails_now")]), true);
  assert.equal(canApprove([r("fails_now"), r("already_passes")]), false);
  assert.equal(canApprove([r("fails_now"), r("already_passes", true)]), true, "Run anyway waives it");
  assert.equal(canApprove([r("fails_now"), r("could_not_run", false, true)]), true, "Skip this task");
  assert.equal(canApprove([r("not_run", true)]), false, "a waiver only covers a tested, blocking check");
  assert.equal(canApprove([r("could_not_run", false, true)]), false, "everything skipped: nothing to approve");
});

test("sizing rule: a checked job leads only when at least two signs hold", () => {
  const base = { tasks: 2, files: 1, estimateMin: null, away: false, hasTests: false };
  const rows: Array<[Partial<SizingInput>, "job" | "just"]> = [
    [{}, "just"],
    [{ hasTests: true }, "just"],
    [{ away: true }, "just"],
    [{ tasks: 4 }, "just"],
    [{ tasks: 4, files: 9 }, "just"],
    [{ tasks: 4, hasTests: true }, "job"],
    [{ files: 6, away: true }, "job"],
    [{ estimateMin: 45, hasTests: true }, "job"],
    [{ estimateMin: 30, hasTests: true }, "just"],
    [{ estimateMin: 31, away: true }, "job"],
    [{ away: true, hasTests: true }, "job"],
    [{ tasks: 9, files: 12, estimateMin: 120, away: true, hasTests: true }, "job"],
  ];
  for (const [over, want] of rows) assert.equal(sizing({ ...base, ...over }).primary, want, JSON.stringify(over));
  assert.equal(sizing(base).why, "Small change: just doing it is faster.");
  assert.equal(sizing({ ...base, away: true, hasTests: true }).why, "Big change: a checked job keeps it honest.");
});

test("plan reading: files, estimate, and Just do it leaves Plan mode", () => {
  assert.equal(planFiles("Edit src/reminders/scheduler.ts and src/reminders/scheduler.ts, then add tests/a.test.ts and check README.md"), 3);
  assert.equal(planFiles("No files here"), 0);
  assert.equal(planEstimate("About 45 minutes of work"), 45);
  assert.equal(planEstimate("Roughly 2 hours"), 120);
  assert.equal(planEstimate("1. Add a test"), null);
  assert.deepEqual(justDoIt("1. A", "plan"), { text: "Go ahead with this plan now:\n\n1. A", permission: "default" });
  assert.equal(justDoIt("x", "auto").permission, "auto");
});
