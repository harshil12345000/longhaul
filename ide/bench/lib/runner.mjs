// The runner: builds a seeded schedule (blocks of task x repeat in random order, arms in random order inside each
// block), makes a fresh throwaway repo per cell under the scratch root, runs the arm, and appends one record per
// cell to <root>/private/results.jsonl. Resume: a cell with a record is skipped; a cell that was started but has no
// record (the process died) is moved aside to <root>/work/<cell>.interrupted-<n> and run again from scratch. Its
// spend stays counted.
import fs from "node:fs";
import path from "node:path";
import { assertScratchRoot, inside } from "./guard.mjs";
import { materialize } from "./tasks.mjs";
import { SpendGuard } from "./spend.mjs";
import { ARMS } from "./arms.mjs";
import { rng, shuffle, appendJsonl, readJsonl, writeJson } from "./util.mjs";

export function buildSchedule({ tasks, arms, reps, seed }) {
  const rand = rng(seed);
  const blocks = [];
  for (let rep = 1; rep <= reps; rep++) for (const t of tasks) blocks.push({ task: t.id, rep, seed: seed * 1000 + rep });
  const out = [];
  for (const b of shuffle(blocks, rand)) for (const arm of shuffle(arms, rand)) out.push({ ...b, arm });
  // cell ids are opaque on purpose: arm labels never appear in a path
  const idRand = rng(seed ^ 0x5bd1e995);
  return out.map((c, i) => ({ ...c, cell: `c${String(i + 1).padStart(3, "0")}-${Math.floor(idRand() * 0xffffff).toString(16).padStart(6, "0")}` }));
}

/**
 * opts: { root, tasks: [task], arms: ["A","B"], reps, seed, capUsd (per task, or task.capUsd), totalCapUsd,
 *         timeoutMin (or task.timeoutMin), cfg: { model, effort, claudeBin, longhaulBin, planner, ... }, log }
 */
export async function runBench(opts) {
  const root = assertScratchRoot(opts.root);
  const log = opts.log || ((s) => console.log(s));
  const priv = path.join(root, "private");
  const resultsFile = path.join(priv, "results.jsonl");
  const schedFile = path.join(priv, "schedule.json");
  let schedule;
  if (fs.existsSync(schedFile)) {
    schedule = JSON.parse(fs.readFileSync(schedFile, "utf8"));
    log(`resuming the schedule in ${schedFile} (${schedule.length} cells)`);
  } else {
    schedule = buildSchedule({ tasks: opts.tasks, arms: opts.arms, reps: opts.reps, seed: opts.seed });
    writeJson(schedFile, schedule);
  }
  writeJson(path.join(priv, "config.json"), { ...opts.cfg, planner: typeof opts.cfg.planner === "function" ? "custom" : opts.cfg.planner || "cli", arms: opts.arms, reps: opts.reps, seed: opts.seed, totalCapUsd: opts.totalCapUsd, at: new Date().toISOString() });
  const spend = new SpendGuard(root, opts.totalCapUsd);
  const done = new Set(readJsonl(resultsFile).map((r) => r.cell));
  const byId = new Map(opts.tasks.map((t) => [t.id, t]));
  const ran = [];
  for (const c of schedule) {
    if (done.has(c.cell)) continue;
    const task = byId.get(c.task);
    if (!task) {
      log(`skip ${c.cell}: task ${c.task} not loaded`);
      continue;
    }
    const capUsd = Number(opts.capUsd ?? task.capUsd ?? (task.kind === "long" ? 20 : task.kind === "medium" ? 6 : 2));
    const timeoutMin = Number(opts.timeoutMin ?? task.timeoutMin ?? 30);
    const why = spend.refusal(capUsd);
    if (why) {
      log(`STOP: ${why}`);
      return { stopped: why, ran };
    }
    const cellDir = inside(root, path.join(root, "work", c.cell));
    if (fs.existsSync(cellDir)) {
      let n = 1;
      while (fs.existsSync(`${cellDir}.interrupted-${n}`)) n++;
      fs.renameSync(cellDir, `${cellDir}.interrupted-${n}`);
      log(`${c.cell} was interrupted before; moved aside and run again`);
    }
    const repo = path.join(cellDir, "repo");
    const work = path.join(cellDir, "arm");
    fs.mkdirSync(work, { recursive: true });
    const base = materialize(task, repo, { git: true, seed: c.seed });
    log(`${c.cell}: ${c.task} rep ${c.rep} (cap $${capUsd}, ${timeoutMin} min)`);
    const arm = ARMS[c.arm];
    let res;
    try {
      res = await arm.run({ cell: c.cell, task, seed: c.seed, repo, work, cfg: opts.cfg, spend, capUsd, timeoutMin });
    } catch (e) {
      res = { exit: null, wall_s: 0, cost_usd: null, episodes: 0, claimed_done: false, capped: false, timed_out: false, finished_unattended: false, report_text: "", notes: [`arm error: ${e.message}`], error: e.message };
    }
    fs.writeFileSync(path.join(work, "report.txt"), res.report_text || "");
    const rec = { cell: c.cell, task: c.task, kind: task.kind, rep: c.rep, seed: c.seed, arm: c.arm, base, repo, cap_usd: capUsd, timeout_min: timeoutMin, ...res, report_text: undefined, report_file: path.join(work, "report.txt"), at: new Date().toISOString() };
    appendJsonl(resultsFile, rec);
    ran.push(rec);
  }
  return { stopped: null, ran };
}
