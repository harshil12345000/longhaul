// A fake `longhaul` CLI for the bench self tests: same subcommands and output lines as crates/longhaul-cli
// (plan, run, digest, resume), writing a real ledger schema (longhaul.db, table records) with node:sqlite.
// It never calls a model. Behaviour from FAKE_SCENARIO (the same file fake-claude reads):
//   plan: drafts to return; solutionDir: copied into the repo by `run`; episodeCost: cost per episode;
//   episodes: how many builder episodes `run` writes; episodeMs: wait between episodes (for kill tests);
//   gate: true writes a restore, a relay and (when killed and resumed) a pause and resume.
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";

const emit = process.emitWarning;
process.emitWarning = (w, ...a) => (String(w).includes("SQLite") ? undefined : emit.call(process, w, ...a));
const { DatabaseSync } = await import("node:sqlite");

const [cmd, ...rest] = process.argv.slice(2);
const opt = (k) => {
  const i = rest.indexOf("--" + k);
  return i < 0 ? undefined : rest[i + 1];
};
const sc = process.env.FAKE_SCENARIO ? JSON.parse(fs.readFileSync(process.env.FAKE_SCENARIO, "utf8")) : {};

function open(dir) {
  fs.mkdirSync(dir, { recursive: true });
  const db = new DatabaseSync(path.join(dir, "longhaul.db"));
  db.exec("PRAGMA busy_timeout = 10000; PRAGMA journal_mode = WAL;");
  db.exec("CREATE TABLE IF NOT EXISTS records (run TEXT NOT NULL, seq INTEGER NOT NULL, ts INTEGER NOT NULL, prev TEXT NOT NULL, kind TEXT NOT NULL DEFAULT '', event TEXT NOT NULL, hash TEXT NOT NULL, PRIMARY KEY (run, seq)) WITHOUT ROWID;");
  return db;
}
function appender(db, run) {
  let seq = Number(db.prepare("SELECT COALESCE(MAX(seq), -1) AS m FROM records WHERE run = ?").get(run).m) + 1;
  return (event) => {
    db.prepare("INSERT INTO records VALUES (?, ?, ?, '', ?, ?, ?)").run(run, seq, Date.now(), event.type, JSON.stringify(event), crypto.randomBytes(8).toString("hex"));
    seq++;
  };
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const usage = (c) => ({ input_tokens: 100, output_tokens: 50, cache_read_tokens: 0, cache_creation_tokens: 0, cost_usd: c });
function copyInto(src, dst) {
  for (const e of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, e.name);
    const d = path.join(dst, e.name);
    if (e.isDirectory()) {
      fs.mkdirSync(d, { recursive: true });
      copyInto(s, d);
    } else fs.writeFileSync(d, fs.readFileSync(s));
  }
}

if (cmd === "plan") {
  const run = "r" + crypto.randomBytes(4).toString("hex");
  const db = open(opt("data-dir"));
  const add = appender(db, run);
  add({ type: "run_created", run, config: { goal: opt("goal") } });
  add({ type: "episode_ended", eid: "E1", exit: { type: "clean" }, result: { summary: "planned", plan: sc.plan || [] }, usage: usage(sc.planCost ?? 0.002) });
  add({ type: "ext", kind: "kernel.drafts", data: { eid: "E1", drafts: sc.plan || [] } });
  console.log(`run ${run} on ${opt("repo")}`);
  console.log(`Drafted plan: ${(sc.plan || []).length} tasks. It is not approved and no check has run.`);
  process.exit(0);
}

async function work(add, from, n) {
  for (let i = from; i < n; i++) {
    if (sc.episodeMs) await sleep(sc.episodeMs);
    add({ type: "episode_planned", eid: `E${i + 2}`, oid: "O1", role: "builder", attempt: 1 });
    add({ type: "episode_ended", eid: `E${i + 2}`, exit: { type: "clean" }, result: { summary: "built" }, usage: usage(sc.episodeCost ?? 0.01) });
    if (sc.gate && i === 0) add({ type: "retire_restore", oid: "O1", eid: "E2", to_commit: "abc", reason: "trap: first green attempt is rejected" });
    else add({ type: "retire_commit", oid: "O1", eid: `E${i + 2}`, commit: "def", files: ["src/x.js"] });
    if (sc.gate && i === 1) {
      add({ type: "ext", kind: "kernel.relay", data: { eid: "E9", oid: "O1", thread: "R-E3", challenge: "F-E3", findings: "off by one" } });
      add({ type: "episode_planned", eid: "E9", oid: "O1", role: "builder", attempt: 1 });
      add({ type: "episode_ended", eid: "E9", exit: { type: "clean" }, result: { summary: "fixed" }, usage: usage(0) });
    }
  }
}

if (cmd === "run") {
  const run = "r" + crypto.randomBytes(4).toString("hex");
  const data = opt("data-dir");
  const repo = opt("repo");
  const plan = JSON.parse(fs.readFileSync(opt("plan"), "utf8"));
  const db = open(data);
  const add = appender(db, run);
  add({ type: "run_created", run, config: { goal: plan.goal, repo_path: repo } });
  console.log(`run ${run} on ${repo}`);
  console.log("Worst case: 30 episodes, 4000000 tokens, 20 minutes.");
  add({ type: "run_started" });
  const n = sc.episodes ?? 2;
  await work(add, 0, n);
  const sol = sc.lhSolutionDir ?? sc.solutionDir;
  if (sol) copyInto(sol, repo);
  add({ type: "run_finished", summary: "all retired" });
  console.log(`${n} episodes, ${n * 150} tokens, cost $${(n * (sc.episodeCost ?? 0.01)).toFixed(4)}`);
  process.exit(sc.runExit ?? 0);
}

if (cmd === "resume") {
  const run = opt("run");
  const db = open(opt("data-dir"));
  const add = appender(db, run);
  add({ type: "run_paused", reason: "Recovered after a restart" });
  add({ type: "run_resumed" });
  await work(add, 100, 101);
  add({ type: "run_finished", summary: "resumed and finished" });
  console.log(`resumed ${run}`);
  process.exit(0);
}

if (cmd === "digest") {
  console.log(`run ${opt("run")} finished: fake digest\nActuals: fake`);
  process.exit(0);
}

if (cmd === "--help" || cmd === "help") {
  console.log("Commands: run, plan, resume, demo, bound, verify-ledger, replay, digest");
  process.exit(0);
}
console.error(`fake longhaul: unknown command ${cmd}`);
process.exit(2);
