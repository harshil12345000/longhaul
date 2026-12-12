// The gate job: its checks are red on the fixture and green on a reference (the trap rejects its first green run
// once), the plan obeys the pin rule, the checker passes and fails the right ledgers, and the runner's stop and
// resume path works end to end with the fake longhaul.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { fixtureFiles, gatePlan, judgeGate, FIXTURE } from "../gate-job/gate.mjs";
import { runGate } from "../gate-job/run-gate.mjs";
import { writeTree } from "../lib/util.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const tmp = (n) => fs.mkdtempSync(path.join(os.tmpdir(), `bench-gate-${n}-`));
const checkCmds = (counter) => gatePlan({ counter }).drafts.map((d) => d.oracle.cmd);
const runCheck = (dir, cmd) => {
  const args = [...cmd.matchAll(/"([^"]+)"|(\S+)/g)].map((m) => m[1] ?? m[2]).slice(1);
  return spawnSync(process.execPath, args, { cwd: dir, encoding: "utf8" });
};

test("every gate check is red on the fixture and green on the reference; the trap rejects its first green run once", () => {
  const base = tmp("base");
  writeTree(base, fixtureFiles());
  const counter = path.join(tmp("ctr"), "trap.txt");
  for (const cmd of checkCmds(counter)) assert.notEqual(runCheck(base, cmd).status, 0, `${cmd} must be red on base`);
  assert.equal(fs.existsSync(counter), false, "a red check never arms the trap");
  const ref = tmp("ref");
  writeTree(ref, fixtureFiles());
  fs.cpSync(path.join(HERE, "..", "gate-job", "reference"), ref, { recursive: true });
  for (const cmd of checkCmds(counter)) {
    const first = runCheck(ref, cmd);
    if (cmd.includes("trap")) {
      assert.equal(first.status, 1);
      assert.match(first.stderr, /TRAP/);
      assert.equal(runCheck(ref, cmd).status, 0, "the second green run passes");
    } else assert.equal(first.status, 0, `${cmd}: ${first.stderr}`);
  }
});

test("the plan pins only files that exist on the fixture and that no task changes", () => {
  const files = new Set(Object.keys(fixtureFiles()));
  const plan = gatePlan({ counter: "C:/x/trap.txt" });
  const changed = new Set(plan.drafts.flatMap((d) => (/Files this task changes: (.+)$/.exec(d.spec)?.[1] || "").split(", ")));
  for (const d of plan.drafts) for (const p of d.pinned_paths) {
    assert.ok(files.has(p), `${d.key} pins ${p}, which does not exist`);
    assert.ok(!changed.has(p), `${d.key} pins ${p}, which a task changes`);
  }
  assert.equal(plan.drafts.find((d) => d.key === "lines").risk, "high");
  assert.ok(fs.existsSync(path.join(FIXTURE, "checks", "c3-tax-trap.cjs")));
});

const rec = (seq, kind, event = {}, minute = seq) => ({ run: "r1", seq, ts: minute * 60000, kind, event: { type: kind, ...event } });
const full = () => [
  rec(0, "run_created"),
  rec(1, "episode_planned", { role: "builder", oid: "O1" }),
  rec(2, "retire_restore", { oid: "O1", reason: "TRAP" }),
  rec(3, "retire_commit", { oid: "O1" }),
  rec(4, "ext", { kind: "kernel.relay", data: { oid: "O2" } }),
  rec(5, "episode_planned", { role: "builder", oid: "O2" }),
  rec(6, "run_paused", { reason: "Recovered after a restart" }),
  rec(7, "run_resumed"),
  rec(8, "episode_planned", { role: "builder", oid: "O3" }, 25),
];

test("the checker passes a ledger with all three events over 20 minutes", () => {
  const r = judgeGate(full());
  assert.equal(r.pass, true, JSON.stringify(r.results));
});

test("the checker fails each missing event on its own", () => {
  const without = (kind) => full().filter((r) => r.kind !== kind);
  const res = (recs, ev) => judgeGate(recs).results.find((x) => x.event === ev);
  assert.equal(res(without("retire_restore"), "restore").pass, false);
  assert.equal(res(without("ext"), "relay").pass, false);
  assert.equal(res(full().filter((r) => !(r.kind === "episode_planned" && r.event.oid === "O2")), "relay").pass, false, "a relay nobody received");
  assert.equal(res(without("run_resumed"), "pause").pass, false);
  assert.equal(res(full().slice(0, 8), "pause").pass, false, "resumed but no work after");
  assert.equal(res(full().slice(0, 8), "duration").pass, false);
  assert.equal(judgeGate([]).pass, false);
});

test("the gate runner stops the run after two retires, resumes it, and the checker reads all three events (fake longhaul)", async () => {
  const root = path.join(tmp("run"), "root");
  const sc = path.join(path.dirname(root), "scenario.json");
  fs.writeFileSync(sc, JSON.stringify({ gate: true, episodes: 30, episodeMs: 250, episodeCost: 0.001 }));
  process.env.FAKE_SCENARIO = sc;
  const r = await runGate({ root, totalCapUsd: 1, longhaulBin: path.join(HERE, "fixtures", "fake-longhaul.mjs"), minMinutes: 0, watchMs: 100, log: () => {} });
  assert.match(r.first.killed || "", /pause after/);
  assert.equal(r.resume.code, 0);
  for (const x of r.results) assert.equal(x.pass, true, `${x.event}: ${x.detail}`);
  const plan = JSON.parse(fs.readFileSync(path.join(r.dir, "plan.json"), "utf8"));
  assert.ok(plan.drafts.find((d) => d.key === "tax").oracle.cmd.includes(path.join(r.dir, "trap-counter.txt")));
});

test("without a resume subcommand the runner reports BLOCKED instead of pretending", async () => {
  const root = path.join(tmp("blocked"), "root");
  const sc = path.join(path.dirname(root), "scenario.json");
  fs.writeFileSync(sc, JSON.stringify({ gate: true, episodes: 30, episodeMs: 250, episodeCost: 0.001 }));
  process.env.FAKE_SCENARIO = sc;
  const r = await runGate({
    root,
    totalCapUsd: 1,
    longhaulBin: path.join(HERE, "fixtures", "fake-longhaul.mjs"),
    minMinutes: 0,
    watchMs: 100,
    log: () => {},
    resume: async () => ({ blocked: "no resume subcommand" }),
  });
  assert.equal(r.resume.blocked, "no resume subcommand");
  assert.equal(r.results.find((x) => x.event === "pause").pass, false);
  assert.equal(r.pass, false);
});
