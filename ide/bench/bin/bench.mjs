#!/usr/bin/env node
// The benchmark command line. See bench/README.md.
//   node bin/bench.mjs selfcheck --root <scratch> [--tasks T1,L2] [--seeds 1,2]
//   node bin/bench.mjs run       --root <scratch> --total-cap-usd 10 [--tasks all|small|long|T1,T2] [--arms A,B]
//                                [--reps 3] [--seed 1] [--cap-usd 2] [--timeout-min 30] [--model haiku] [--effort low]
//                                [--claude-bin <path>] [--longhaul-bin <path>] [--planner cli|emulated]
//   node bin/bench.mjs blind     --root <scratch>
//   node bin/bench.mjs grade     --root <scratch>
//   node bin/bench.mjs analyze   --root <scratch>
//   node bin/bench.mjs all       (run, blind, grade, analyze with the run flags)
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs, writeJson, readJsonl } from "../lib/util.mjs";
import { assertScratchRoot } from "../lib/guard.mjs";
import { loadTasks, selfcheck } from "../lib/tasks.mjs";
import { runBench } from "../lib/runner.mjs";
import { blind } from "../lib/blind.mjs";
import { grade } from "../lib/grade.mjs";
import { analyze, verdict, bootstrapDiff, bootstrapRatio, hiddenRateOf, meanCostOf, markdownReport } from "../lib/stats.mjs";

function pickTasks(all, spec = "all") {
  if (spec === "all") return all;
  if (spec === "small" || spec === "medium" || spec === "long") return all.filter((t) => t.kind === spec);
  const ids = String(spec).split(",").map((s) => s.trim());
  const out = all.filter((t) => ids.includes(t.id));
  const missing = ids.filter((i) => !out.some((t) => t.id === i));
  if (missing.length) throw new Error(`unknown task(s): ${missing.join(", ")}`);
  return out;
}

export async function analyzeRoot(root) {
  root = assertScratchRoot(root, { create: false });
  const grades = JSON.parse(fs.readFileSync(path.join(root, "grades", "grades.json"), "utf8"));
  const key = JSON.parse(fs.readFileSync(path.join(root, "key", "blind-key.json"), "utf8"));
  const runs = grades.map((g) => ({ ...g, arm: key[g.id]?.arm })).filter((r) => r.arm);
  const arms = [...new Set(runs.map((r) => r.arm))].sort();
  const a = analyze(runs, { arms });
  const pick = (arm, kind) => runs.filter((r) => r.arm === arm && (!kind || r.kind === kind));
  const v = verdict({
    small: { A: a.perKind.small.A, B: a.perKind.small.B },
    long: { A: a.perKind.long.A, B: a.perKind.long.B },
  });
  const cis = {
    "small hidden pass rate": bootstrapDiff(pick("A", "small"), pick("B", "small"), hiddenRateOf),
    "long hidden pass rate": bootstrapDiff(pick("A", "long"), pick("B", "long"), hiddenRateOf),
    "long cost ratio": bootstrapRatio(pick("A", "long"), pick("B", "long"), meanCostOf),
    "overall cost ratio": bootstrapRatio(pick("A"), pick("B"), meanCostOf),
  };
  const md = markdownReport(a, v, cis);
  fs.writeFileSync(path.join(root, "results.md"), md);
  writeJson(path.join(root, "results.json"), { analysis: a, verdict: v, cis });
  return { md, verdict: v };
}

async function main() {
  const [cmd, ...rest] = process.argv.slice(2);
  const o = parseArgs(rest);
  const all = await loadTasks();
  if (cmd === "selfcheck") {
    const root = assertScratchRoot(o.root);
    const seeds = String(o.seeds || "1").split(",").map(Number);
    let bad = 0;
    for (const t of pickTasks(all, o.tasks)) {
      for (const seed of t.kind === "long" && t.id.startsWith("L") ? seeds : [1]) {
        const r = selfcheck(t, path.join(root, "selfcheck"), { seed });
        if (!r.ok) bad++;
        console.log(`${r.ok ? "ok  " : "FAIL"} ${t.id} seed ${seed}: hidden base ${r.base.pass}/${r.base.pass + r.base.fail}, ref ${r.ref.pass}/${r.ref.pass + r.ref.fail}, visible on ref ${r.visibleOnRef.pass}/${r.visibleOnRef.pass + r.visibleOnRef.fail}${r.problems.length ? " - " + r.problems.join("; ") : ""}`);
      }
    }
    process.exitCode = bad ? 1 : 0;
    return;
  }
  const runFlags = () => {
    if (o["total-cap-usd"] === undefined) throw new Error("--total-cap-usd is required (the global spend guard)");
    return {
      root: o.root,
      tasks: pickTasks(all, o.tasks || "all"),
      arms: String(o.arms || "A,B").split(","),
      reps: Number(o.reps || 3),
      seed: Number(o.seed || 1),
      capUsd: o["cap-usd"] === undefined ? undefined : Number(o["cap-usd"]),
      totalCapUsd: Number(o["total-cap-usd"]),
      timeoutMin: o["timeout-min"] === undefined ? undefined : Number(o["timeout-min"]),
      cfg: { model: o.model || "haiku", effort: o.effort || "low", claudeBin: o["claude-bin"], longhaulBin: o["longhaul-bin"], planner: o.planner || "cli" },
    };
  };
  if (cmd === "run" || cmd === "all") {
    const r = await runBench(runFlags());
    console.log(r.stopped ? `stopped: ${r.stopped}` : `ran ${r.ran.length} cells`);
    if (cmd === "run") return;
  }
  if (cmd === "blind" || cmd === "all") console.log(JSON.stringify(await blind({ root: o.root, tasks: all })));
  if (cmd === "grade" || cmd === "all") {
    const g = await grade({ root: o.root, tasks: all });
    console.log(`graded ${g.length} runs`);
  }
  if (cmd === "analyze" || cmd === "all") {
    const { md } = await analyzeRoot(o.root);
    console.log(md);
    return;
  }
  if (!["run", "blind", "grade"].includes(cmd)) {
    console.error("usage: node bin/bench.mjs selfcheck|run|blind|grade|analyze|all --root <scratch> ... (see README.md)");
    process.exitCode = 2;
  }
}

const isMain = process.argv[1] && path.resolve(process.argv[1]).toLowerCase() === fileURLToPath(import.meta.url).toLowerCase();
if (isMain)
  main().catch((e) => {
    console.error(`bench: ${e.message}`);
    process.exitCode = e.name === "GuardError" ? 3 : 1;
  });
export { pickTasks, readJsonl };
