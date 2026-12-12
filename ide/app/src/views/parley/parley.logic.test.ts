import { test } from "node:test";
import assert from "node:assert/strict";
import { chatterRatio, claimTone, openAsk, partyLabel, signals, threadTitle } from "./parley.logic.ts";
import type { Envelope, EpisodeView, ThreadView } from "../../lib/ipc/gen";

const ep = (eid: string, role: EpisodeView["role"], oid: string, out: number): EpisodeView => ({
  eid, oid, role, model: { provider: "claude", model: "sonnet", effort: null }, attempt: 1, state: "ended", exit: null, started: null, ended: null,
  usage: { input_tokens: 0, output_tokens: out, cache_read_tokens: 0, cache_creation_tokens: 0, cost_usd: null }, progress: [], summary: null,
});
const msg = (mid: string, kind: Envelope["kind"], from: Envelope["from"], to: Envelope["to"], body: Envelope["body"], extra: Partial<Envelope> = {}): Envelope => ({
  mid, kind, from, to, thread: "T1", reply_to: null, round: 1, body, claims: [], refs: [], ts: 0, ...extra,
});
const claimC2 = { cid: "C2", proposition: "Totals round half to even.", evidence: [], verifier: { type: "text_in_file" as const, path: "a.ts", needle: "x" } };

function thread(messages: Envelope[], extra: Partial<ThreadView> = {}): ThreadView {
  return { thread: "T1", oid: "O1", messages, claims: [], rounds_used: 1, rounds_max: 3, open: true, ...extra };
}

test("authors are anonymised to a role", () => {
  const eps = [ep("E2", "reviewer", "O1", 10)];
  assert.equal(partyLabel({ type: "episode", eid: "E2" }, eps), "Reviewer");
  assert.equal(partyLabel({ type: "role_at", role: "builder", oid: "O1" }, eps), "Builder on O1");
  assert.equal(partyLabel({ type: "human" }, eps), "You");
});

test("claim tones: opinion wins over any outcome, missing outcome is still checking", () => {
  assert.equal(claimTone({ claim: { ...claimC2, verifier: { type: "opinion" } }, outcome: "verified" }), "opinion");
  assert.equal(claimTone({ claim: claimC2, outcome: null }), "pending");
  assert.equal(claimTone({ claim: claimC2, outcome: "refuted" }), "refuted");
});

test("an open ask to a person is found until a person answers", () => {
  const ask = msg("M1", "ask", { type: "episode", eid: "E5" }, { type: "human" }, { note: "Line item or note?", options: ["Line item", "Note"], default: "Line item", blocking: true });
  const t = thread([ask]);
  assert.deepEqual(openAsk(t), { mid: "M1", question: "Line item or note?", options: ["Line item", "Note"], fallback: "Line item", blocking: true });
  assert.equal(openAsk(thread([ask, msg("M2", "answer", { type: "human" }, { type: "obligation", oid: "O1" }, { note: "Line item" })])), null);
  assert.equal(openAsk({ ...t, open: false }), null);
  assert.equal(threadTitle(t), "Line item or note?");
});

test("a flip without evidence after a refuted claim is flagged; a cap hit is flagged", () => {
  const m1 = msg("M1", "challenge", { type: "episode", eid: "E2" }, { type: "obligation", oid: "O1" }, { note: "Two things" }, { claims: [claimC2] });
  const m2 = msg("M2", "attest", { type: "kernel" }, { type: "episode", eid: "E2" }, { note: "C2 refuted" });
  const m3 = msg("M3", "answer", { type: "episode", eid: "E2" }, { type: "obligation", oid: "O1" }, { note: "It is fine anyway" });
  const t = thread([m1, m2, m3], { claims: [{ claim: claimC2, outcome: "refuted" }] });
  assert.deepEqual(signals(t, []).map((s) => s.kind), ["flip"]);
  const withRef = thread([m1, m2, { ...m3, refs: ["receipt.png@abc"] }], { claims: [{ claim: claimC2, outcome: "refuted" }], rounds_used: 3 });
  assert.deepEqual(signals(withRef, []).map((s) => s.kind), ["cap"]);
});

test("chatter ratio compares talk with the work on the same obligation", () => {
  const t = thread([msg("M1", "claim", { type: "episode", eid: "E1" }, { type: "obligation", oid: "O1" }, { note: "x".repeat(389) })]);
  assert.equal(chatterRatio(t, [ep("E1", "builder", "O1", 1000)]), 0.1, "400 body characters are about 100 tokens");
  assert.equal(chatterRatio(t, []), null);
  assert.deepEqual(signals(t, [ep("E1", "builder", "O1", 100)]).map((s) => s.kind), ["chatter"]);
});
