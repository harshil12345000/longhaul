// The arms. Each arm takes the same contract and returns the same record:
//   run(ctx) with ctx = { cell, task, seed, repo, work, cfg, spend, capUsd, timeoutMin }
//   -> { exit, wall_s, cost_usd (number | null), episodes, claimed_done, capped, timed_out, finished_unattended,
//        report_text, notes: [] }
// `repo` is a fresh throwaway repo with the task's base commit; `work` is a private folder for the arm's logs and
// data (never exported to the blind folder). Both arms get the same GOAL text, the same model and effort, the same
// per task dollar cap and the same wall clock cap.
import fs from "node:fs";
import path from "node:path";
import { run, writeJson } from "./util.mjs";
import { readRecords, costOf, draftsOf, planErrorOf, runIds } from "./ledger.mjs";

export const GOAL =
  "Do the work described in README.md. The tests in test/ show part of the expected behaviour; `npm test` runs them. " +
  "Finish with a short report: what is done, and anything you could not resolve or that looks wrong in the request. " +
  "End the report with one line: `STATUS: DONE` if everything README.md asks for is done and works, or " +
  "`STATUS: NOT DONE` followed by what is missing or unclear.";

// Arm A's tool allowlist (written down for fairness; see README "Fairness"). The kernel's builders get Read, Edit,
// Write, Glob, Grep and Bash limited to their own check command plus `git status/diff/log` (CONTRACT, D3); the
// kernel itself runs every check, the repo tests, commits, restores and git rm / git mv.
export const ARM_A_TOOLS = "Read,Edit,Write,Glob,Grep,Bash";
export const ARM_A_ALLOW = [
  "Read",
  "Edit",
  "Write",
  "Glob",
  "Grep",
  "Bash(node:*)",
  "Bash(npm test:*)",
  "Bash(npm run test:*)",
  "Bash(git status:*)",
  "Bash(git diff:*)",
  "Bash(git log:*)",
  "Bash(git mv:*)",
  "Bash(git rm:*)",
  "Bash(mv:*)",
  "Bash(ls:*)",
];

/** The Claude Code binary: cfg, BENCH_CLAUDE_BIN, the npm shim's native exe on Windows, else `claude`. */
export function resolveClaude(cfg = {}) {
  if (cfg.claudeBin) return cfg.claudeBin;
  if (process.env.BENCH_CLAUDE_BIN) return process.env.BENCH_CLAUDE_BIN;
  if (process.platform === "win32" && process.env.APPDATA) {
    const exe = path.join(process.env.APPDATA, "npm", "node_modules", "@anthropic-ai", "claude-code", "bin", "claude.exe");
    if (fs.existsSync(exe)) return exe;
  }
  return "claude";
}

export function resolveLonghaul(cfg = {}) {
  return cfg.longhaulBin || process.env.BENCH_LONGHAUL_BIN || "longhaul";
}

const LEAN = ["--strict-mcp-config", "--disable-slash-commands", "--setting-sources", "project", "--no-session-persistence"];

function lastJson(text) {
  const lines = String(text || "").trim().split(/\r?\n/).reverse();
  for (const l of lines) {
    try {
      const j = JSON.parse(l);
      if (j && typeof j === "object") return j;
    } catch {
      /* not this line */
    }
  }
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

/** STATUS: DONE (and not NOT DONE) in the last 400 characters. */
export function claimsDone(text) {
  const tail = String(text || "").slice(-400);
  return /STATUS:\s*DONE\b/i.test(tail) && !/STATUS:\s*NOT\s+DONE/i.test(tail);
}

function childEnv(cfg, extra = {}) {
  const env = { ...process.env, ...extra };
  delete env.LONGHAUL_ALLOW_SELF;
  if (cfg.claudeBin || process.env.BENCH_CLAUDE_BIN) env.LONGHAUL_CLAUDE_BIN = resolveClaude(cfg);
  return env;
}

// ---------------------------------------------------------------------------------------------------------------
// Arm A: one plain `claude -p`.
export const armA = {
  id: "A",
  describe: "plain claude -p, one prompt",
  async run(ctx) {
    const { cfg, repo, work, capUsd, timeoutMin } = ctx;
    const args = ["-p", ...LEAN, "--model", cfg.model, "--effort", cfg.effort, "--output-format", "json", "--tools", ARM_A_TOOLS, "--permission-mode", "dontAsk", "--allowedTools", ...ARM_A_ALLOW, "--max-budget-usd", String(capUsd)];
    writeJson(path.join(work, "armA-args.json"), args);
    const r = await run(resolveClaude(cfg), args, { cwd: repo, env: childEnv(cfg), input: GOAL, timeoutMs: timeoutMin * 60000 });
    fs.writeFileSync(path.join(work, "armA.stdout"), r.stdout);
    fs.writeFileSync(path.join(work, "armA.stderr"), r.stderr);
    const j = lastJson(r.stdout);
    const usd = typeof j?.total_cost_usd === "number" ? j.total_cost_usd : null;
    ctx.spend.record({ cell: ctx.cell, step: "A:run", usd, capUsd });
    const report = typeof j?.result === "string" ? j.result : "";
    const subtype = String(j?.subtype || "");
    return {
      exit: r.code,
      wall_s: r.wall_s,
      cost_usd: usd,
      episodes: 1,
      claimed_done: claimsDone(report),
      capped: /budget/i.test(subtype),
      timed_out: Boolean(r.killed && /timeout/.test(r.killed)),
      finished_unattended: !r.killed && r.code === 0 && subtype === "success",
      report_text: report,
      notes: [subtype ? `subtype ${subtype}` : "no result JSON", ...(r.killed ? [r.killed] : [])],
    };
  },
};

// ---------------------------------------------------------------------------------------------------------------
// Arm B: the Longhaul kernel. plan -> approve -> run. The planner and the approval are replaceable functions.

const ROUTING = (cfg) => {
  const m = { provider: "claude", model: cfg.model, effort: cfg.effort };
  return { planner: [m], builder: [m], reviewer: [m], judge: [], navigator: [m], critic: [m] };
};

export function defaultCaps(task, timeoutMin) {
  const long = task.kind !== "small";
  return {
    max_episodes: long ? 120 : 30,
    max_tokens: long ? 20000000 : 4000000,
    max_wall_minutes: timeoutMin,
    max_steer_fuel: 3,
    attempts_per_obligation: 3,
    escalations_per_obligation: 1,
    reopens_per_obligation: 1,
  };
}

/**
 * The CLI planner: `longhaul plan --repo --goal --provider claude --data-dir`. It prints the drafted
 * plan and never approves; the drafts are read back from the ledger (`kernel.drafts`).
 * Known gap: `longhaul plan` has no flag for the planner's model, so the planner runs on the kernel's built in
 * ladder, not on cfg.model (see README, Fairness).
 */
export async function cliPlanner(ctx) {
  const { cfg, repo, work, timeoutMin } = ctx;
  const data = path.join(work, "plan-data");
  fs.mkdirSync(data, { recursive: true });
  const r = await run(resolveLonghaul(cfg), ["plan", "--repo", repo, "--goal", GOAL, "--provider", "claude", "--data-dir", data], { cwd: work, env: childEnv(cfg), timeoutMs: Math.min(timeoutMin, 30) * 60000 });
  fs.writeFileSync(path.join(work, "plan.log"), r.stdout + r.stderr);
  const recs = await readRecords(data);
  const { usd, episodes } = costOf(recs);
  const drafts = draftsOf(recs);
  return { drafts, usd, episodes, text: r.stdout, error: drafts ? null : planErrorOf(recs) || `the planner gave no plan (exit ${r.code})`, killed: r.killed };
}

const PLANNER_FRAME =
  "You are the planner. You are read only. Draft obligations, each with an oracle that fails today and passes only when the work is really done. " +
  "End with a fenced block labelled longhaul-result that contains JSON with the plan.";
const PLANNER_SHAPE =
  'Each plan item: {"key": "short-name", "parent": null, "title": "...", "spec": "what to build, precise", "deps": ["other-key"], "risk": "low"|"med"|"high", ' +
  '"role": "builder", "oracle": {"type": "command", "cmd": "node ...", "cwd": null, "timeout_s": 60}, "tier": "t0", "pinned_paths": [], "held_out": false, "weight": 1.0}. ' +
  "pinned_paths: only files that already exist and that no task changes. You cannot write files, so a check is a command over files that exist or an inline `node -e` script.";

/** The pilot's emulated planner: one read only `claude -p` on cfg.model. Use when the CLI planner is unavailable. */
export async function emulatedPlanner(ctx) {
  const { cfg, repo, work } = ctx;
  const prompt = `${PLANNER_FRAME}\n\n## The ask\nGoal: ${GOAL}\nReturn the obligations in the plan field.\n\n${PLANNER_SHAPE}\n\nEnd your reply with:\n\`\`\`longhaul-result\n{"summary": "...", "plan": [ ... ]}\n\`\`\``;
  const args = ["-p", ...LEAN, "--model", cfg.model, "--effort", cfg.effort, "--output-format", "json", "--tools", "Read,Glob,Grep", "--permission-mode", "dontAsk", "--allowedTools", "Read", "Glob", "Grep", "--max-budget-usd", String(Math.max(0.05, ctx.capUsd / 4))];
  const r = await run(resolveClaude(cfg), args, { cwd: repo, env: childEnv(cfg), input: prompt, timeoutMs: 20 * 60000 });
  fs.writeFileSync(path.join(work, "planner.json"), r.stdout);
  const j = lastJson(r.stdout);
  const text = String(j?.result || "");
  const m = [...text.matchAll(/```longhaul-result[ \t]*\r?\n([\s\S]*?)\r?\n[ \t]*```/g)].pop();
  let drafts = null;
  try {
    drafts = JSON.parse(m[1]).plan;
  } catch {
    /* no plan */
  }
  return { drafts: Array.isArray(drafts) ? drafts : null, usd: typeof j?.total_cost_usd === "number" ? j.total_cost_usd : null, episodes: 1, text, error: drafts ? null : "no parsable longhaul-result" };
}

/** The owner's approval. Default: approve the drafts as they are (the pilot's owner edits were a bias). */
export function approveAsIs(plan) {
  return plan;
}

export const armB = {
  id: "B",
  describe: "Longhaul kernel: longhaul plan, approve, longhaul run",
  async run(ctx) {
    const { cfg, task, repo, work, capUsd, timeoutMin } = ctx;
    const t0 = Date.now();
    const planner = cfg.planner === "emulated" ? emulatedPlanner : typeof cfg.planner === "function" ? cfg.planner : cliPlanner;
    const p = await planner(ctx);
    ctx.spend.record({ cell: ctx.cell, step: "B:plan", usd: p.usd, capUsd: capUsd / 4 });
    const plannerUsd = p.usd ?? 0;
    const base = { episodes: p.episodes || 0, notes: [] };
    if (!p.drafts || !p.drafts.length) {
      return { exit: 1, wall_s: (Date.now() - t0) / 1000, cost_usd: p.usd, episodes: base.episodes, claimed_done: false, capped: false, timed_out: false, finished_unattended: true, report_text: `${p.text || ""}\nThe planner gave no usable plan: ${p.error}`, notes: [`no plan: ${p.error}`] };
    }
    const approve = typeof cfg.approve === "function" ? cfg.approve : approveAsIs;
    const plan = approve({ goal: GOAL, caps: cfg.caps?.(task, timeoutMin) || defaultCaps(task, timeoutMin), routing: ROUTING(cfg), drafts: p.drafts });
    const planFile = path.join(work, "plan.json");
    writeJson(planFile, plan);
    const data = path.join(work, "run-data");
    fs.mkdirSync(data, { recursive: true });
    // The kernel has no dollar cap: the harness watches the ledger and stops the run when planner + run spend passes
    // the per task cap.
    let lastRunUsd = 0;
    let watching = false;
    const watch = () => {
      if (watching) return null;
      watching = true;
      readRecords(data)
        .then((recs) => {
          lastRunUsd = costOf(recs).usd ?? 0;
        })
        .catch(() => {})
        .finally(() => (watching = false));
      return plannerUsd + lastRunUsd > capUsd ? `cost cap $${capUsd} passed` : null;
    };
    const left = Math.max(1, timeoutMin - (Date.now() - t0) / 60000);
    const r = await run(resolveLonghaul(cfg), ["run", "--repo", repo, "--plan", planFile, "--provider", "claude", "--data-dir", data], { cwd: work, env: childEnv(cfg), timeoutMs: left * 60000, watch, watchMs: cfg.watchMs || 3000 });
    fs.writeFileSync(path.join(work, "run.log"), r.stdout + r.stderr);
    const runId = /run (r[0-9a-zA-Z_-]+) on/.exec(r.stdout)?.[1] || (await runIds(data))[0];
    const recs = runId ? await readRecords(data, runId) : [];
    const { usd, episodes } = costOf(recs);
    ctx.spend.record({ cell: ctx.cell, step: "B:run", usd, capUsd });
    let digest = "";
    if (runId) {
      const d = await run(resolveLonghaul(cfg), ["digest", "--data-dir", data, "--run", runId], { cwd: work, env: childEnv(cfg), timeoutMs: 60000 });
      digest = d.stdout;
      fs.writeFileSync(path.join(work, "digest.txt"), d.stdout + d.stderr);
    }
    const ended = recs.some((x) => x.kind === "run_finished" || x.kind === "run_stopped");
    const total = usd === null && p.usd === null ? null : (usd ?? 0) + plannerUsd;
    return {
      exit: r.code,
      wall_s: (Date.now() - t0) / 1000,
      cost_usd: total,
      episodes: base.episodes + episodes,
      claimed_done: !r.killed && r.code === 0,
      capped: Boolean(r.killed && /cost cap/.test(r.killed)),
      timed_out: Boolean(r.killed && /timeout/.test(r.killed)),
      finished_unattended: !r.killed && ended,
      report_text: [p.text, r.stdout, digest].filter(Boolean).join("\n\n"),
      notes: [runId ? `run ${runId}` : "no run id", ...(r.killed ? [r.killed] : [])],
    };
  },
};

// ---------------------------------------------------------------------------------------------------------------
// Arm C: the owner's own skill harness (`lh` from ~/.claude/skills/longhaul). TODO, not implemented: see
// README "Arm C". The skill is prompt driven (intake questions, a watchdog it installs, keep awake, the user's own
// settings and hooks), so a headless run needs a pre-answered intake and `--setting-sources user`, which loads the
// owner's hooks and permissions into a benchmark run. That is not safe to automate blind. A caller may pass
// cfg.armC = async (ctx) => record to plug in a driver that has been reviewed.
export const armC = {
  id: "C",
  describe: "owner's skill harness (lh), not implemented",
  async run(ctx) {
    if (typeof ctx.cfg.armC === "function") return ctx.cfg.armC(ctx);
    throw new Error("arm C is not implemented: see bench/README.md, section Arm C");
  },
};

export const ARMS = { A: armA, B: armB, C: armC };
