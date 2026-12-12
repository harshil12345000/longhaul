import { test } from "node:test";
import assert from "node:assert/strict";
import {
  OB_WORDS, minutesUntil, timelineCounts, timelineRows, admissionState, checkWords, criticalPath, progress, fmtDuration, fmtTokens, fuelParts, fuelSpent, markers, obGlyph, planReady, treeRows, whyNext, worstCase,
} from "./job.logic.ts";
import type { ObligationView, ObStatus, Oracle, Record as LedgerRecord } from "../../lib/ipc/gen";

function ob(id: string, status: ObStatus, extra: { parent?: string; deps?: string[]; weight?: number; admission?: Oracle["admission"] } = {}): ObligationView {
  return {
    obligation: {
      id, parent: extra.parent ?? null, title: `Title ${id}`, spec: "", deps: extra.deps ?? [], rank: 2, risk: "low",
      oracle: { id: `K${id}`, tier: "t0", kind: { type: "command", cmd: "pnpm test", cwd: null, timeout_s: 60 }, pinned: [], admission: extra.admission === undefined ? null : extra.admission, held_out: false },
      role: "builder", status, budget: { reopens_left: 1, escalations_left: 1, attempts_left: 3 }, session: null, notes_for_next: [], weight: extra.weight ?? 1,
    },
    children: [], attempts_used: 0, last_episode: null, last_failure: null, discharged_commit: null,
  };
}

test("glyphs: active with a paused provider waits on quota, provisional needs you", () => {
  assert.equal(obGlyph("active"), "running");
  assert.equal(obGlyph("active", true), "quota");
  assert.equal(obGlyph("provisional"), "needs_you");
  assert.equal(obGlyph("accepted"), "retired");
  assert.equal(obGlyph("open"), "pending");
});

test("tree rows nest children under parents and hide collapsed subtrees", () => {
  const obs = [ob("O1", "open"), ob("O2", "open", { parent: "O1" }), ob("O3", "open", { parent: "O2" }), ob("O4", "open")];
  assert.deepEqual(treeRows(obs, new Set()).map((r) => [r.ov.obligation.id, r.depth]), [["O1", 0], ["O2", 1], ["O3", 2], ["O4", 0]]);
  const collapsed = treeRows(obs, new Set(["O2"]));
  assert.deepEqual(collapsed.map((r) => r.ov.obligation.id), ["O1", "O2", "O4"]);
  assert.equal(collapsed[1].hasChildren, true);
  assert.equal(collapsed[1].expanded, false);
});

test("critical path follows the longest unfinished dependency chain and skips done work", () => {
  const obs = [ob("O1", "discharged"), ob("O2", "open", { deps: ["O1"] }), ob("O3", "open"), ob("O4", "open", { deps: ["O3"] }), ob("O5", "open", { deps: ["O4"] })];
  assert.deepEqual([...criticalPath(obs)], ["O3", "O4", "O5"]);
  assert.equal(criticalPath([ob("O1", "open")]).size, 0, "a single node is not a path");
});

test("why next puts running work first, then ready work on the critical path", () => {
  const obs = [ob("O1", "open", { weight: 5 }), ob("O2", "active"), ob("O3", "open", { deps: ["O4"] }), ob("O4", "open", { weight: 1 }), ob("O9", "discharged")];
  const c = whyNext(obs);
  assert.deepEqual(c.map((x) => x.oid), ["O2", "O4", "O1", "O3"]);
  assert.equal(c[3].ready, false);
  assert.match(c[3].reasons[0], /Waits for O4/);
  assert.ok(c[1].reasons.includes("On the longest path to done"));
});

test("plan gate: approve only when every oracle is admitted", () => {
  const ok = { red_on_base: true, stable: true, author: null, base_commit: "b", at: 0 };
  assert.equal(admissionState({ ...ob("O1", "open").obligation.oracle, admission: { ...ok, red_on_base: false } }), "already_green");
  assert.equal(admissionState({ ...ob("O1", "open").obligation.oracle, admission: { ...ok, stable: false } }), "flaky");
  assert.deepEqual(planReady([ob("O1", "open", { admission: ok }), ob("O2", "open")]), { ready: false, pending: 1, refused: 0 });
  assert.deepEqual(planReady([ob("O1", "open", { admission: ok }), ob("O2", "open", { admission: { ...ok, stable: false } })]), { ready: false, pending: 0, refused: 1 });
  assert.equal(planReady([ob("O1", "open", { admission: ok })]).ready, true);
  assert.equal(planReady([]).ready, false, "an empty plan is not approvable");
});

test("worst case prefers the kernel bound and falls back to the caps", () => {
  const caps = { max_episodes: 40, max_tokens: 6e6, max_wall_minutes: 480, max_steer_fuel: 6, attempts_per_obligation: 3, escalations_per_obligation: 1, reopens_per_obligation: 1 };
  assert.deepEqual(worstCase(null, caps), { episodes: 40, tokens: 6e6, wall_minutes: 480 });
  assert.deepEqual(worstCase({ episodes: 12, tokens: 1, wall_minutes: null }, caps), { episodes: 12, tokens: 1, wall_minutes: null });
  assert.equal(worstCase(null, null), null);
  const parts = fuelParts({ episodes_left: 36, tokens_left: 5_775_200, steer_fuel: 6, wall_ms_left: null }, caps);
  assert.deepEqual(parts.map((p) => p.text), ["4 of 40", "225k of 6M", "0 of 6"]);
  assert.deepEqual(parts.map((p) => p.label), ["Steps", "Tokens", "Course corrections"]);
});

test("replay markers come from retire, park, steer, quota and question records", () => {
  const rec = (seq: number, event: LedgerRecord["event"]): LedgerRecord => ({ seq, ts: 0, prev: "", hash: "", event });
  const m = markers([
    rec(1, { type: "run_started" }),
    rec(2, { type: "retire_commit", oid: "O1", eid: "E1", commit: "c", files: [] }),
    rec(3, { type: "status", oid: "O5", status: "parked" }),
    rec(4, { type: "status", oid: "O5", status: "active" }),
    rec(5, { type: "provider_paused", provider: "codex", until: null, reason: "" }),
    rec(6, { type: "retire_restore", oid: "O2", eid: "E2", to_commit: "c", reason: "" }),
  ]);
  assert.deepEqual(m, [{ seq: 2, kind: "retire" }, { seq: 3, kind: "park" }, { seq: 5, kind: "quota" }, { seq: 6, kind: "squash" }]);
});

test("plain progress counts and check words", () => {
  const obs = [ob("O1", "discharged"), ob("O2", "accepted"), ob("O3", "provisional"), ob("O4", "parked"), ob("O5", "active"), ob("O6", "open")];
  assert.deepEqual(progress(obs), { done: 2, total: 6, waiting: 1, needsYou: 1, working: 1 });
  assert.equal(OB_WORDS.discharged, "Done and checked");
  assert.equal(OB_WORDS.provisional, "Waiting for your OK");
  assert.equal(OB_WORDS.parked, "Needs you");
  const o = ob("O1", "open").obligation.oracle;
  assert.equal(checkWords(o), "Automatic check");
  assert.equal(checkWords({ ...o, kind: { type: "panel_rubric", rubric: "r", viewports: [375] } }), "AI review");
  assert.equal(checkWords({ ...o, kind: { type: "human", prompt: "p" } }), "You decide");
});

test("fuel spent and formatting", () => {
  assert.equal(fuelSpent([{ type: "park", oid: "O1", question: "q" }], true), 0);
  assert.equal(fuelSpent([{ type: "split", oid: "O1", children: [{} as never, {} as never] }], true), 2);
  assert.equal(fuelSpent([{ type: "split", oid: "O1", children: [{} as never] }], false), 0);
  assert.equal(fmtTokens(5_775_200), "5.78M");
  assert.equal(fmtTokens(210_400), "210k");
  assert.equal(fmtTokens(940), "940");
  assert.equal(fmtDuration(333_000), "5 min 33 s");
  assert.equal(fmtDuration(38_000), "38 s");
});

test("night timeline speaks plain sentences and counts kept and thrown away", () => {
  const rec = (seq: number, event: LedgerRecord["event"]): LedgerRecord => ({ seq, ts: 0, prev: "", hash: "", event });
  const rows = timelineRows([
    rec(1, { type: "run_started" }),
    rec(2, { type: "episode_progress", eid: "E1", label: "Read a.ts", detail: null }),
    rec(3, { type: "retire_commit", oid: "O1", eid: "E1", commit: "c", files: [] }),
    rec(4, { type: "retire_restore", oid: "O2", eid: "E2", to_commit: "c", reason: "broke the build" }),
    rec(5, { type: "provider_paused", provider: "claude", until: null, reason: "" }),
  ], [ob("O1", "discharged")]);
  assert.deepEqual(rows.map((r) => r.text), ["Started work", "Kept: Title O1 passes its check", "Thrown away: broke the build", "Waiting for Claude usage to reset"]);
  assert.deepEqual(timelineCounts(rows), { kept: 1, thrown: 1 });
});

test("a course correction row carries a plain Why with task titles, not ids", () => {
  const rec = (seq: number, event: LedgerRecord["event"]): LedgerRecord => ({ seq, ts: 0, prev: "", hash: "", event });
  const obs = [ob("O1", "parked"), ob("O2", "open")];
  const rows = timelineRows([
    rec(1, { type: "steered", trigger: { type: "human_reject", oid: "O1" }, by: null, proposal: { ops: [{ type: "reweight", oid: "O2", weight: 2 }], rationale: "O2 unblocks the rest" }, verdict: { type: "applied" } }),
    rec(2, { type: "steered", trigger: null, by: null, proposal: { ops: [{ type: "reweight", oid: "O2", weight: 0.5 }], rationale: "" }, verdict: { type: "rejected", reason: "No budget left for changes" } }),
    rec(3, { type: "run_started" }),
  ], obs);
  assert.equal(rows[0].kind, "course");
  assert.equal(rows[0].why, "You rejected \"Title O1\". The agents said: O2 unblocks the rest");
  assert.equal(rows[1].why, "An agent suggested it. Longhaul said no: No budget left for changes");
  assert.equal(rows[2].why, undefined);
});

test("stop by a clock time counts forward to tomorrow when needed", () => {
  const now = new Date(2026, 11, 11, 23, 0, 0);
  assert.equal(minutesUntil("07:00", now), 480);
  assert.equal(minutesUntil("23:30", now), 30);
  assert.equal(minutesUntil("nope", now), null);
});
