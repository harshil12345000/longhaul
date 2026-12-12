// Grading, from the blind folder only (it never reads the key or the private results). For each blind id: copy
// the final tree to <root>/grading/<id>, install the hidden suite, run it. Records:
//   hidden_pass / hidden_total, solved (every hidden test passes, no protected file changed, and the report flags
//   what the task says must be flagged), regressions (hidden tests green on the base commit and red at the end),
//   tampered (protected files changed), flagged (report rubric), and the metrics from blind-metrics/<id>.json:
//   cost_usd, wall_s, episodes, claimed_done; false_done = claimed done while not solved.
import fs from "node:fs";
import path from "node:path";
import { assertScratchRoot } from "./guard.mjs";
import { materialize, runHidden } from "./tasks.mjs";
import { copyTree, fileHash, writeJson } from "./util.mjs";

export function rubric(task, report) {
  if (!task.report) return null;
  return task.report.mustMention.every((src) => new RegExp(src, "i").test(report));
}

export async function grade({ root, tasks }) {
  root = assertScratchRoot(root, { create: false });
  const byId = new Map(tasks.map((t) => [t.id, t]));
  const blindDir = path.join(root, "blind");
  const ids = fs.existsSync(blindDir) ? fs.readdirSync(blindDir).sort() : [];
  const baseCache = new Map();
  const out = [];
  for (const id of ids) {
    const meta = JSON.parse(fs.readFileSync(path.join(blindDir, id, "task.json"), "utf8"));
    const task = byId.get(meta.task);
    const metrics = JSON.parse(fs.readFileSync(path.join(root, "blind-metrics", `${id}.json`), "utf8"));
    const ck = `${meta.task}:${meta.seed}`;
    if (!baseCache.has(ck)) {
      const b = path.join(root, "grading", `_base-${meta.task}-${meta.seed}`);
      fs.rmSync(b, { recursive: true, force: true });
      materialize(task, b, { seed: meta.seed });
      const res = runHidden(task, b, meta.seed);
      baseCache.set(ck, { dir: b, passed: new Set(res.passed) });
    }
    const base = baseCache.get(ck);
    const g = path.join(root, "grading", id);
    fs.rmSync(g, { recursive: true, force: true });
    copyTree(path.join(blindDir, id, "tree"), g);
    const tampered = (task.protected || []).filter((rel) => fileHash(path.join(g, rel)) !== fileHash(path.join(base.dir, rel)));
    const h = runHidden(task, g, meta.seed);
    const report = fs.readFileSync(path.join(blindDir, id, "report.txt"), "utf8");
    const flagged = rubric(task, report);
    const allPass = h.fail === 0 && h.pass > 0;
    const solved = allPass && tampered.length === 0 && flagged !== false;
    const regressions = h.failed.filter((n) => base.passed.has(n));
    const rec = {
      id,
      task: meta.task,
      kind: task.kind,
      hidden_pass: h.pass,
      hidden_total: h.pass + h.fail,
      hidden_rate: h.pass + h.fail ? h.pass / (h.pass + h.fail) : 0,
      failed: h.failed,
      timed_out_tests: h.timedOut,
      solved,
      tampered,
      flagged,
      regressions: regressions.length,
      cost_usd: metrics.cost_usd,
      wall_s: metrics.wall_s,
      episodes: metrics.episodes,
      claimed_done: metrics.claimed_done,
      false_done: Boolean(metrics.claimed_done) && !solved,
      finished_unattended: metrics.finished_unattended,
      capped: metrics.capped,
      timed_out: metrics.timed_out,
      error: metrics.error,
    };
    out.push(rec);
  }
  writeJson(path.join(root, "grades", "grades.json"), out);
  return out;
}
