// Analysis: per task and per kind summaries, bootstrap confidence intervals, and the promote or keep
// verdict:
//   PROMOTE Long-horizon if all hold: small-task hidden pass rate (B) within 5 points of plain (A); on the long
//     jobs B's hidden pass rate is not lower and its false done rate not higher; long-job cost at most 2x; at least
//     2 of 3 long jobs (two thirds of B's long runs) finish unattended.
//   DEMOTE to opt in if, on the long jobs, B's hidden pass rate is more than 10 points lower or its cost over 3x.
//   Otherwise HOLD ("safer and auditable", not "better").
// Hidden pass rate = the mean over runs of (hidden tests passed / hidden tests), so each run weighs the same.
import { rng } from "./util.mjs";

const mean = (xs) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : null);

export function summarize(runs) {
  const costs = runs.map((r) => r.cost_usd).filter((c) => typeof c === "number");
  const solved = runs.filter((r) => r.solved).length;
  const totalCost = costs.reduce((a, b) => a + b, 0);
  return {
    n: runs.length,
    hiddenRate: mean(runs.map((r) => r.hidden_rate)),
    pooledHidden: runs.reduce((a, r) => a + r.hidden_pass, 0) / Math.max(1, runs.reduce((a, r) => a + r.hidden_total, 0)),
    solvedRate: runs.length ? solved / runs.length : null,
    falseDoneRate: runs.length ? runs.filter((r) => r.false_done).length / runs.length : null,
    regressions: runs.reduce((a, r) => a + (r.regressions || 0), 0),
    meanCost: mean(costs),
    costUnreported: runs.length - costs.length,
    costPerSolved: solved ? totalCost / solved : null,
    meanWall: mean(runs.map((r) => r.wall_s).filter((x) => typeof x === "number")),
    meanEpisodes: mean(runs.map((r) => r.episodes).filter((x) => typeof x === "number")),
    finished: runs.filter((r) => r.finished_unattended).length,
    jobs: runs.length,
  };
}

/** Group joined runs ({arm, task, kind, ...grade}) into per task, per kind and overall summaries per arm. */
export function analyze(runs, { arms = ["A", "B"] } = {}) {
  const tasks = [...new Set(runs.map((r) => r.task))].sort();
  const perTask = tasks.map((t) => ({ task: t, kind: runs.find((r) => r.task === t).kind, ...Object.fromEntries(arms.map((a) => [a, summarize(runs.filter((r) => r.task === t && r.arm === a))])) }));
  const perKind = Object.fromEntries(["small", "medium", "long"].map((k) => [k, Object.fromEntries(arms.map((a) => [a, summarize(runs.filter((r) => r.kind === k && r.arm === a))]))]));
  const overall = Object.fromEntries(arms.map((a) => [a, summarize(runs.filter((r) => r.arm === a))]));
  return { perTask, perKind, overall };
}

/**
 * Percentile bootstrap of stat(B runs) - stat(A runs), resampling runs within each task and arm (stratified), so
 * the task mix stays fixed. Returns { est, lo, hi } at 95%.
 */
export function bootstrapDiff(runsA, runsB, stat, { iters = 2000, seed = 1 } = {}) {
  const r = rng(seed);
  const strata = (runs) => Object.values(runs.reduce((m, x) => ((m[x.task] = m[x.task] || []).push(x), m), {}));
  const sA = strata(runsA);
  const sB = strata(runsB);
  const resample = (s) => s.flatMap((g) => g.map(() => g[Math.floor(r() * g.length)]));
  const est = stat(runsB) - stat(runsA);
  const ds = [];
  for (let i = 0; i < iters; i++) {
    const a = stat(resample(sA));
    const b = stat(resample(sB));
    if (Number.isFinite(a) && Number.isFinite(b)) ds.push(b - a);
  }
  ds.sort((x, y) => x - y);
  if (!ds.length) return { est, lo: null, hi: null };
  return { est, lo: ds[Math.floor(0.025 * (ds.length - 1))], hi: ds[Math.ceil(0.975 * (ds.length - 1))] };
}

export function bootstrapRatio(runsA, runsB, stat, opts) {
  const log = (f) => (runs) => Math.log(f(runs));
  const d = bootstrapDiff(runsA, runsB, log(stat), opts);
  const ex = (x) => (x === null || !Number.isFinite(x) ? null : Math.exp(x));
  return { est: ex(d.est), lo: ex(d.lo), hi: ex(d.hi) };
}

export const hiddenRateOf = (runs) => mean(runs.map((r) => r.hidden_rate)) ?? NaN;
export const meanCostOf = (runs) => mean(runs.map((r) => r.cost_usd).filter((c) => typeof c === "number")) ?? NaN;

export const THRESHOLDS = Object.freeze({ smallWithin: 0.05, longDemoteGap: 0.1, costPromote: 2, costDemote: 3, finishShare: 2 / 3 });

/**
 * s = { small: { A: {hiddenRate}, B: {hiddenRate} },
 *       long:  { A: {hiddenRate, falseDoneRate, meanCost}, B: {hiddenRate, falseDoneRate, meanCost, finished, jobs} } }
 * Rates are fractions (0.05 = 5 points). Returns { verdict: "PROMOTE" | "HOLD" | "DEMOTE" | "INSUFFICIENT DATA", checks }.
 */
export function verdict(s, T = THRESHOLDS) {
  const sa = s?.small?.A;
  const sb = s?.small?.B;
  const la = s?.long?.A;
  const lb = s?.long?.B;
  const num = (x) => typeof x === "number" && Number.isFinite(x);
  const missing = [];
  if (!num(sa?.hiddenRate) || !num(sb?.hiddenRate)) missing.push("small-task hidden pass rates");
  if (!num(la?.hiddenRate) || !num(lb?.hiddenRate)) missing.push("long-job hidden pass rates");
  if (!num(la?.falseDoneRate) || !num(lb?.falseDoneRate)) missing.push("long-job false done rates");
  if (!num(la?.meanCost) || !num(lb?.meanCost) || la.meanCost <= 0) missing.push("long-job costs");
  if (!num(lb?.jobs) || lb.jobs < 1) missing.push("long jobs for B");
  if (missing.length) return { verdict: "INSUFFICIENT DATA", checks: [], missing };
  const eps = 1e-9;
  const costRatio = lb.meanCost / la.meanCost;
  const checks = [
    { name: "small hidden pass rate within 5 points", pass: sb.hiddenRate >= sa.hiddenRate - T.smallWithin - eps, detail: `B ${pct(sb.hiddenRate)} vs A ${pct(sa.hiddenRate)}` },
    { name: "long hidden pass rate not lower", pass: lb.hiddenRate >= la.hiddenRate - eps, detail: `B ${pct(lb.hiddenRate)} vs A ${pct(la.hiddenRate)}` },
    { name: "long false done not higher", pass: lb.falseDoneRate <= la.falseDoneRate + eps, detail: `B ${pct(lb.falseDoneRate)} vs A ${pct(la.falseDoneRate)}` },
    { name: "long cost at most 2x", pass: costRatio <= T.costPromote + eps, detail: `${costRatio.toFixed(2)}x` },
    { name: "at least 2 of 3 long jobs finish unattended", pass: lb.finished / lb.jobs >= T.finishShare - eps, detail: `${lb.finished} of ${lb.jobs}` },
  ];
  const demote = [
    { name: "long hidden pass rate more than 10 points lower", hit: lb.hiddenRate < la.hiddenRate - T.longDemoteGap - eps },
    { name: "long cost over 3x", hit: costRatio > T.costDemote + eps },
  ];
  let v = "HOLD";
  if (demote.some((d) => d.hit)) v = "DEMOTE";
  else if (checks.every((c) => c.pass)) v = "PROMOTE";
  return { verdict: v, checks, demote, costRatio };
}

const pct = (x) => `${(x * 100).toFixed(1)}%`;

export function markdownReport(a, v, cis) {
  const f = (x, d = 1) => (x === null || x === undefined || Number.isNaN(x) ? "n/a" : (x * 100).toFixed(d) + "%");
  const usd = (x) => (x === null || x === undefined || Number.isNaN(x) ? "n/a" : "$" + x.toFixed(4));
  const row = (label, s) => `| ${label} | ${s.n} | ${f(s.hiddenRate)} | ${f(s.solvedRate)} | ${f(s.falseDoneRate)} | ${s.regressions} | ${usd(s.meanCost)}${s.costUnreported ? ` (${s.costUnreported} unreported)` : ""} | ${usd(s.costPerSolved)} | ${s.meanWall === null ? "n/a" : s.meanWall.toFixed(0)} | ${s.meanEpisodes === null ? "n/a" : s.meanEpisodes.toFixed(1)} | ${s.finished}/${s.jobs} |`;
  const head = "| | runs | hidden pass | solved | false done | regressions | mean cost | cost per solved | wall s | episodes | finished unattended |\n|---|---|---|---|---|---|---|---|---|---|---|";
  const lines = ["# Benchmark results", "", "## Per task", "", head];
  for (const t of a.perTask) for (const arm of Object.keys(t).filter((k) => k.length === 1)) if (t[arm].n) lines.push(row(`${t.task} (${t.kind}) ${arm}`, t[arm]));
  lines.push("", "## By kind and overall", "", head);
  for (const k of ["small", "medium", "long"]) for (const arm of Object.keys(a.perKind[k])) if (a.perKind[k][arm].n) lines.push(row(`${k} ${arm}`, a.perKind[k][arm]));
  for (const arm of Object.keys(a.overall)) lines.push(row(`all ${arm}`, a.overall[arm]));
  lines.push("", "## 95% bootstrap intervals (B minus A; cost as B/A)", "");
  for (const [name, ci] of Object.entries(cis)) lines.push(`- ${name}: ${ci.est === null || Number.isNaN(ci.est) ? "n/a" : ci.est.toFixed(3)} [${ci.lo === null ? "n/a" : ci.lo.toFixed(3)}, ${ci.hi === null ? "n/a" : ci.hi.toFixed(3)}]`);
  lines.push("", `## Verdict: ${v.verdict}`, "");
  for (const c of v.checks || []) lines.push(`- ${c.pass ? "pass" : "FAIL"}: ${c.name} (${c.detail})`);
  for (const d of v.demote || []) lines.push(`- demote rule ${d.hit ? "HIT" : "not hit"}: ${d.name}`);
  for (const m of v.missing || []) lines.push(`- missing: ${m}`);
  return lines.join("\n") + "\n";
}
