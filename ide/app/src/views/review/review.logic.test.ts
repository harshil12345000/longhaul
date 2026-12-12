import { test } from "node:test";
import assert from "node:assert/strict";
import type { ReviewCard } from "../../lib/ipc/gen/ReviewCard.ts";
import type { Record as LedgerRecord } from "../../lib/ipc/gen/Record.ts";
import {
  awayWords, batch, entries, keyAction, markSending, merge, move, nextOpen, rank, settle, sinceFromRecords, stage, verdictWords,
} from "./review.logic.ts";

const prov = (id: string, priority: number, created = 0): ReviewCard => ({
  id, kind: { type: "provisional", oid: "O1" }, title: id, detail: "", priority, created,
  options: [{ id: "after", label: "New", images: [], value: null }, { id: "before", label: "Old", images: [], value: null }],
});
const q = (id: string, priority: number): ReviewCard => ({
  id, kind: { type: "question", oid: null }, title: id, detail: "", priority, created: 0,
  options: [{ id: "code", label: "USD 12.00", images: [], value: null }, { id: "symbol", label: "$12.00", images: [], value: null }],
});

test("most informative first, then oldest", () => {
  assert.deepEqual(rank([prov("a", 0.2, 5), prov("b", 0.9), prov("c", 0.2, 1)]).map((c) => c.id), ["b", "c", "a"]);
});

test("keys map to verdicts by card kind", () => {
  assert.deepEqual(keyAction(prov("a", 1), "a", false), { type: "accept" });
  assert.deepEqual(keyAction(prov("a", 1), "R", false), { type: "reason", verdict: "reject" });
  assert.deepEqual(keyAction(prov("a", 1), "n", false), { type: "reason", verdict: "neither" });
  assert.equal(keyAction(prov("a", 1), "1", false), null, "provisional cards have no picks");
  assert.deepEqual(keyAction(q("x", 1), "2", false), { type: "pick", option: "symbol" });
  assert.equal(keyAction(q("x", 1), "3", false), null, "no third option");
  assert.equal(keyAction(q("x", 1), "a", false), null, "accept means nothing on a question");
  assert.deepEqual(keyAction(null, "j", false), { type: "move", by: 1 });
  assert.deepEqual(keyAction(prov("a", 1), "Enter", true), { type: "send" });
  assert.equal(keyAction(prov("a", 1), "a", true), null, "Ctrl+A is not accept");
});

test("staging, moving to the next open card, the batch, sending and settling", () => {
  let list = entries([prov("a", 0.9), prov("b", 0.5), q("c", 0.1)]);
  list = stage(list, "a", { type: "accept" });
  assert.equal(list[0].phase, "staged");
  assert.equal(nextOpen(list, 0), 1);
  list = stage(list, "b", { type: "reject", reason: "too tight" });
  assert.equal(nextOpen(list, 1), 2);
  list = stage(list, "c", { type: "pick", option: "code" });
  assert.equal(nextOpen(list, 2), -1);
  assert.equal(verdictWords(list[2].verdict, list[2].card), "Picked USD 12.00");
  const b = batch(list);
  assert.equal(b.length, 3);
  list = markSending(list, b.map((x) => x.id));
  assert.ok(list.every((e) => e.phase === "sending"));
  assert.equal(stage(list, "a", null)[0].phase, "sending", "a card being sent cannot be changed");
  list = settle(list, "a", true);
  list = settle(list, "b", false);
  assert.deepEqual(list.map((e) => [e.card.id, e.phase]), [["b", "staged"], ["c", "sending"]]);
});

test("undo clears a staged verdict", () => {
  const list = stage(stage(entries([prov("a", 1)]), "a", { type: "accept" }), "a", null);
  assert.equal(list[0].phase, "open");
  assert.equal(list[0].verdict, null);
});

test("merge keeps staged verdicts for cards still in the queue and adds new ones", () => {
  const list = stage(entries([prov("a", 0.5), prov("b", 0.4)]), "a", { type: "accept" });
  const m = merge(list, [prov("a", 0.5), prov("z", 0.95)]);
  assert.deepEqual(m.map((e) => [e.card.id, e.phase]), [["z", "open"], ["a", "staged"]]);
});

test("move clamps to the list", () => {
  const list = entries([prov("a", 1), prov("b", 1)]);
  assert.equal(move(list, 1, 1), 1);
  assert.equal(move(list, 0, -1), 0);
  assert.equal(move([], 0, 1), -1);
});

test("since you left counts only what happened after the last visit", () => {
  const rec = (ts: number, event: LedgerRecord["event"]): LedgerRecord => ({ seq: ts, ts, prev: "", hash: "", event });
  const sample = (u: number) => ({ provider: "claude", window: "five_hour", utilization: u, resets_at: 0, status: "allowed", source: "observed", at: 0 }) as never;
  const records = [
    rec(5, { type: "retire_commit", oid: "O1", eid: "E1", commit: "x", files: [] }),
    rec(20, { type: "retire_commit", oid: "O2", eid: "E2", commit: "y", files: [] }),
    rec(21, { type: "status", oid: "O3", status: "parked" }),
    rec(22, { type: "quota", sample: sample(0.4) }),
    rec(23, { type: "card_created", card: prov("k", 1) }),
    rec(24, { type: "quota", sample: sample(0.55) }),
  ];
  const s = sinceFromRecords(records, 10, 10 + 3 * 3600 * 1000);
  assert.equal(s.retired, 1);
  assert.equal(s.parked, 1);
  assert.equal(s.questions, 1);
  assert.ok(Math.abs((s.quota_used ?? 0) - 0.15) < 1e-9);
  assert.equal(s.provider, "claude");
  assert.equal(awayWords(s.away_s), "3 h ago");
});

test("review time is 50 seconds a decision, rounded up to minutes", async () => {
  const { reviewTime } = await import("./review.logic.ts");
  assert.equal(reviewTime(7), "7 decisions, about 6 minutes");
  assert.equal(reviewTime(1), "1 decision, about 1 minute");
  assert.equal(reviewTime(0), "nothing to decide");
});

test("digest and trust ledger come from the records", async () => {
  const { digestFromRecords, trustLedger } = await import("./review.logic.ts");
  const rec = (ts: number, event: LedgerRecord["event"]): LedgerRecord => ({ seq: ts, ts, prev: "", hash: "", event });
  const planned = (eid: string, role: string) => ({ type: "episode_planned", eid, oid: "O1", role, model: {}, attempt: 1, lease_s: 60, closure: "" }) as never;
  const ended = (eid: string, clean: boolean) => ({ type: "episode_ended", eid, exit: clean ? { type: "clean" } : { type: "timeout" }, result: {} }) as never;
  const records = [
    rec(1, { type: "plan_admitted", obligations: [{ id: "O1", title: "Checkout flow" }] } as never),
    rec(2, planned("E1", "builder")), rec(3, planned("E2", "builder")), rec(4, planned("E3", "reviewer")),
    rec(20, ended("E1", true)), rec(21, ended("E2", true)), rec(22, ended("E3", true)), rec(23, ended("E3", false)),
    rec(24, { type: "oracle_run", oid: "O1", oracle: "t", phase: "candidate", exit_code: 0 } as never),
    rec(25, { type: "oracle_run", oid: "O1", oracle: "u", phase: "candidate", exit_code: 1 } as never),
    rec(26, { type: "retire_commit", oid: "O1", eid: "E1", commit: "abc", files: ["a.ts", "b.ts"] }),
  ];
  const d = digestFromRecords(records, 10, 2);
  assert.equal(d.landed.length, 1);
  assert.equal(d.landed[0].title, "Checkout flow");
  assert.equal(d.landed[0].checks, 1);
  assert.equal(d.files, 2);
  assert.deepEqual([d.checksPassed, d.checksRun, d.needsYou], [1, 2, 2]);
  const t = trustLedger(records);
  assert.deepEqual(t.map((r) => [r.role, r.claims, r.passed]), [["builder", 2, 1], ["reviewer", 1, 0]]);
  assert.equal(t[0].rate, 0.5);
});

test("needs you comes before waiting for your OK, each keeping its rank", async () => {
  const { grouped, groupOf } = await import("./review.logic.ts");
  const list = entries([prov("a", 0.9), q("b", 0.5), prov("c", 0.4), q("d", 0.1)]);
  assert.deepEqual(grouped(list).map((e) => e.card.id), ["b", "d", "a", "c"]);
  assert.equal(groupOf(prov("a", 1)), "ok");
});
