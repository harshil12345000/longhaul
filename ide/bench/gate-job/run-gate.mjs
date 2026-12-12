#!/usr/bin/env node
// Run the Phase 1 gate job on the real kernel CLI (NOT run by the bench: it calls a real provider).
//   node gate-job/run-gate.mjs --root <scratch> --total-cap-usd 15 [--model sonnet] [--effort medium]
//        [--pause-after-retires 2] [--longhaul-bin <path>] [--claude-bin <path>] [--min-minutes 20]
// Steps: make a throwaway repo from gate-job/fixture, write the owner's plan (with the trap's counter file outside
// the repo), start `longhaul run`, stop the process after N retires (the pause), resume, then judge the ledger
// with check-gate. The resume step is a replaceable function: today `longhaul` has no resume subcommand (only the
// app reopens a kernel, which recovers the run as "Paused: Recovered after a restart"), so the default resume
// looks for one in `longhaul --help` and reports BLOCKED when it is missing. See README, Gate job.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { assertScratchRoot } from "../lib/guard.mjs";
import { initRepo } from "../lib/git.mjs";
import { parseArgs, run, writeTree, writeJson, randomId } from "../lib/util.mjs";
import { readRecords, runIds, costOf } from "../lib/ledger.mjs";
import { SpendGuard } from "../lib/spend.mjs";
import { resolveLonghaul } from "../lib/arms.mjs";
import { fixtureFiles, gatePlan } from "./gate.mjs";
import { checkGate } from "./check-gate.mjs";

const env = (o) => {
  const e = { ...process.env };
  delete e.LONGHAUL_ALLOW_SELF;
  if (o.claudeBin) e.LONGHAUL_CLAUDE_BIN = o.claudeBin;
  return e;
};

/** Default resume: `longhaul resume --data-dir <d> --run <id>` when the CLI has it. */
export async function cliResume({ bin, dataDir, runId, o, watch }) {
  const help = await run(bin, ["--help"], { env: env(o), timeoutMs: 30000 });
  if (!/\bresume\b/i.test(help.stdout + help.stderr)) return { blocked: "the longhaul CLI has no `resume` subcommand, so a stopped run cannot be resumed headless (missing: `longhaul resume --data-dir --run`, which would open the kernel, let recovery pause the run, send Resume and wait)" };
  const r = await run(bin, ["resume", "--data-dir", dataDir, "--run", runId], { env: env(o), timeoutMs: (o.timeoutMin || 120) * 60000, watch, watchMs: o.watchMs || 3000 });
  return { code: r.code, log: r.stdout + r.stderr, killed: r.killed };
}

export async function runGate(o) {
  const root = assertScratchRoot(o.root);
  const log = o.log || console.log;
  const spend = new SpendGuard(root, o.totalCapUsd);
  const cap = Number(o.capUsd ?? o.totalCapUsd);
  const why = spend.refusal(cap);
  if (why) return { stopped: why };
  const dir = path.join(root, `gate-${randomId(4)}`);
  const repo = path.join(dir, "repo");
  const dataDir = path.join(dir, "data");
  fs.mkdirSync(repo, { recursive: true });
  writeTree(repo, { ".gitattributes": "* text=auto eol=lf\n", ...fixtureFiles() });
  initRepo(repo);
  const counter = path.join(dir, "trap-counter.txt");
  const planFile = path.join(dir, "plan.json");
  writeJson(planFile, gatePlan({ counter, model: o.model, effort: o.effort, maxWallMinutes: o.timeoutMin || 120 }));
  const bin = resolveLonghaul(o);
  let retires = 0;
  let usd = 0;
  let reading = false;
  let paused = false;
  const pauseAfter = Number(o.pauseAfterRetires ?? 2);
  const watch = (allowPause) => () => {
    if (!reading) {
      reading = true;
      readRecords(dataDir)
        .then((recs) => {
          retires = recs.filter((r) => r.kind === "retire_commit").length;
          usd = costOf(recs).usd ?? 0;
        })
        .catch(() => {})
        .finally(() => (reading = false));
    }
    if (usd > cap) return `cost cap $${cap} passed`;
    if (allowPause && !paused && retires >= pauseAfter) {
      paused = true;
      return `pause after ${retires} retires`;
    }
    return null;
  };
  log(`gate job in ${dir}`);
  const r1 = await run(bin, ["run", "--repo", repo, "--plan", planFile, "--provider", "claude", "--data-dir", dataDir], { env: env(o), timeoutMs: (o.timeoutMin || 120) * 60000, watch: watch(true), watchMs: o.watchMs || 3000 });
  fs.writeFileSync(path.join(dir, "run-1.log"), r1.stdout + r1.stderr);
  const runId = /run (r[0-9a-zA-Z_-]+) on/.exec(r1.stdout)?.[1] || (await runIds(dataDir))[0];
  let resume = null;
  if (r1.killed && /pause/.test(r1.killed)) {
    log(`stopped the process (${r1.killed}); resuming`);
    const fn = typeof o.resume === "function" ? o.resume : cliResume;
    resume = await fn({ bin, dataDir, runId, o, watch: watch(false) });
    if (resume.log) fs.writeFileSync(path.join(dir, "run-2.log"), resume.log);
  }
  const recs = runId ? await readRecords(dataDir, runId) : [];
  spend.record({ cell: path.basename(dir), step: "gate", usd: costOf(recs).usd, capUsd: cap });
  const verdict = runId ? await checkGate({ dataDir, run: runId, minMinutes: o.minMinutes ?? 20 }) : { pass: false, results: [] };
  return { dir, runId, first: { code: r1.code, killed: r1.killed }, resume, ...verdict };
}

const isMain = process.argv[1] && path.resolve(process.argv[1]).toLowerCase() === fileURLToPath(import.meta.url).toLowerCase();
if (isMain) {
  const a = parseArgs(process.argv.slice(2));
  if (!a.root || a["total-cap-usd"] === undefined) {
    console.error("usage: node gate-job/run-gate.mjs --root <scratch> --total-cap-usd <usd> [--model sonnet] [--effort medium] [--pause-after-retires 2]");
    process.exit(2);
  }
  runGate({ root: a.root, totalCapUsd: Number(a["total-cap-usd"]), model: a.model || "sonnet", effort: a.effort || "medium", pauseAfterRetires: a["pause-after-retires"], longhaulBin: a["longhaul-bin"], claudeBin: a["claude-bin"], minMinutes: a["min-minutes"] === undefined ? 20 : Number(a["min-minutes"]) })
    .then((r) => {
      if (r.stopped) {
        console.log(`STOP: ${r.stopped}`);
        process.exitCode = 1;
        return;
      }
      if (r.resume?.blocked) console.log(`BLOCKED resume: ${r.resume.blocked}`);
      for (const x of r.results) console.log(`${x.pass ? "PASS" : "FAIL"} ${x.event}: ${x.detail}`);
      console.log(r.pass ? "GATE PASS" : "GATE FAIL");
      process.exitCode = r.pass ? 0 : 1;
    })
    .catch((e) => {
      console.error(`run-gate: ${e.message}`);
      process.exitCode = e.name === "GuardError" ? 3 : 1;
    });
}
