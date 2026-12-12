// A real kernel run on a fixture OUTSIDE this checkout (plan unit P13.4). Creates a throwaway git repository at run
// time with its own `git init`, a tiny node project and a plan of two small obligations whose oracles are red on the
// base commit, runs the command line with the real Claude provider, then checks the outcome from four independent
// sources (the exit code, the ledger, the replayed final state and the fixture's own git history):
//
//   node ide/app/scripts/live-kernel-run.mjs [--scratch <dir>] [--bin <longhaul.exe | stand-in.mjs>] [--timeout-min 20]
//        [--max-cost 1.00] [--plan-shape object|array] [--run-id <id>] [--out <json>]
//   node ide/app/scripts/live-kernel-run.mjs --selftest
//
// It runs `longhaul run --repo <fixture> --plan <plan.json> --provider claude --data-dir <temp>` and requires:
//   1. the fixture path is NOT inside this checkout (the repository root two folders above this script), and it is its own git repo;
//   2. the run exits 0;
//   3. `longhaul verify-ledger --data-dir <temp> --run <id>` exits 0;
//   4. `longhaul replay` shows every obligation Discharged, and a cost above zero (and below --max-cost) is recorded;
//   5. in the fixture: one longhaul/<run> branch with exactly one commit per retire (two), each commit turning exactly one
//      more oracle green, no commit touching a pinned check file, main unmoved, a clean working tree, and both oracles
//      green on the branch tip (checked in a throwaway clone, not in the fixture).
// Real Claude calls cost money: the plan routes every role to haiku at low effort with small caps (CONTRACT rule 7).
//
// Exit codes: 0 ok (or selftest ok), 1 a check failed, 2 could not run (usage, missing prerequisite).
//
// ASSUMPTIONS (the CLI is not built when this was written; adapt here, not in the check, if the CLI differs):
//   * plan.json is { goal, caps, routing, drafts: [ObligationDraft...] } with the field names of
//     crates/longhaul-core/src/model.rs and api.rs (`--plan-shape array` writes the bare drafts array instead);
//   * the run branch is `longhaul/<run id>` and `<run id>` is what `--run` takes (override with --run-id);
//   * `replay` prints each obligation's title near its status word and a cost somewhere in its output or the run output.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const here = path.dirname(fileURLToPath(import.meta.url));
const longhaulRoot = path.resolve(here, "..", "..");
const repoRoot = path.resolve(longhaulRoot, "..");
const DEFAULT_SCRATCH = process.env.LONGHAUL_E2E_SCRATCH ?? path.join(os.tmpdir(), "longhaul-live");
const FORBIDDEN_ROOTS = [repoRoot];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ------------------------------------------------------------------------------------------------ arguments
const OPTIONS = {
  selftest: { type: "boolean" }, help: { type: "boolean" }, scratch: { type: "string" }, bin: { type: "string" }, "timeout-min": { type: "string" },
  "max-cost": { type: "string" }, "plan-shape": { type: "string" }, "run-id": { type: "string" }, out: { type: "string" },
};
const USAGE = "usage: node live-kernel-run.mjs [--scratch <dir>] [--bin <longhaul.exe or stand-in.mjs>] [--timeout-min 20] [--max-cost 1.00] [--plan-shape object|array] [--run-id <id>] [--out <json>] | --selftest";
function usageError(msg) { console.error(`live-kernel-run: ${msg}\n${USAGE}`); process.exit(2); }

function readConfig(argv) {
  let v;
  try { v = parseArgs({ args: argv, options: OPTIONS, strict: true, allowPositionals: false }).values; } catch (e) { usageError(e.message); }
  const num = (k, d, min, max) => { if (v[k] === undefined) return d; const n = Number(v[k]); if (!Number.isFinite(n) || n < min || n > max) usageError(`--${k} must be a number from ${min} to ${max}`); return n; };
  const planShape = v["plan-shape"] ?? "object";
  if (!["object", "array"].includes(planShape)) usageError("--plan-shape must be object or array");
  return {
    selftest: !!v.selftest, help: !!v.help, scratch: path.resolve(v.scratch ?? DEFAULT_SCRATCH),
    bin: path.resolve(v.bin ?? path.join(longhaulRoot, "target", "debug", "longhaul.exe")), binGiven: v.bin !== undefined,
    timeoutMin: num("timeout-min", 20, 1, 240), maxCost: num("max-cost", 1.0, 0.001, 100), planShape, runId: v["run-id"] ?? null,
    out: path.resolve(v.out ?? path.join(longhaulRoot, "reports", "live-kernel-run.json")),
  };
}

// ------------------------------------------------------------------------------------------------ the path rule
function canon(p) {
  let abs = path.resolve(p);
  // resolve symlinks and 8.3 names of the nearest existing ancestor so a link cannot smuggle a path inside
  let head = abs; const tail = [];
  while (!fs.existsSync(head) && path.dirname(head) !== head) { tail.unshift(path.basename(head)); head = path.dirname(head); }
  try { head = fs.realpathSync.native(head); } catch { /* keep as is */ }
  abs = path.join(head, ...tail);
  return process.platform === "win32" ? abs.toLowerCase() : abs;
}
/** Throws unless `p` is outside every forbidden root. */
export function assertOutsideCheckout(p, roots = FORBIDDEN_ROOTS) {
  const c = canon(p);
  for (const r of roots) {
    const root = canon(r);
    const rel = path.relative(root, c);
    if (rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel))) throw new Error(`refusing to use ${p}: it is inside ${r}, the checkout this build runs in`);
  }
}

// ------------------------------------------------------------------------------------------------ git helpers
const GIT_ENV = (ceiling) => ({ ...process.env, GIT_CEILING_DIRECTORIES: ceiling, GIT_TERMINAL_PROMPT: "0", GIT_OPTIONAL_LOCKS: "0" });
function git(dir, args, { check = true, ceiling = path.dirname(dir) } = {}) {
  const r = spawnSync("git", args, { cwd: dir, encoding: "utf8", env: GIT_ENV(ceiling), windowsHide: true, maxBuffer: 16 * 1024 * 1024 });
  const out = (r.stdout ?? "").trim();
  if (check && r.status !== 0) throw new Error(`git ${args.join(" ")} failed in ${dir} (exit ${r.status}): ${(r.stderr ?? "").trim()}`);
  return { code: r.status, out, err: (r.stderr ?? "").trim() };
}
function rmTree(dir) {
  try { fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 }); } catch (e) { console.error(`could not delete ${dir}: ${e.message}`); }
}

// ------------------------------------------------------------------------------------------------ the fixture
const CHECK_A = `"use strict";
// Oracle for the greeting helper. Red on the base commit: greet.js does not exist yet.
const assert = require("node:assert/strict");
const { greet } = require("./greet.js");
assert.equal(typeof greet, "function", "greet.js must export a function named greet");
assert.equal(greet("Ada"), "Hello, Ada!");
assert.equal(greet("  Grace Hopper  "), "Hello, Grace Hopper!");
assert.equal(greet(""), "Hello, friend!");
assert.equal(greet("   "), "Hello, friend!");
assert.equal(greet(), "Hello, friend!");
assert.equal(greet(42), "Hello, friend!");
console.log("check-a ok");
`;
const CHECK_B = `"use strict";
// Oracle for the slug helper. Red on the base commit: slug.js does not exist yet.
const assert = require("node:assert/strict");
const { slugify } = require("./slug.js");
assert.equal(typeof slugify, "function", "slug.js must export a function named slugify");
assert.equal(slugify("Hello, World!"), "hello-world");
assert.equal(slugify("  Many   spaces  "), "many-spaces");
assert.equal(slugify("--Already--slugged--"), "already-slugged");
assert.equal(slugify("A_B c"), "a-b-c");
assert.equal(slugify("Longhaul v1.2"), "longhaul-v1-2");
assert.equal(slugify("!!!"), "");
assert.equal(slugify(""), "");
console.log("check-b ok");
`;
const FIXTURE_FILES = {
  "package.json": JSON.stringify({ name: "longhaul-live-fixture", version: "1.0.0", private: true, description: "Throwaway project for a Longhaul live run", scripts: { test: "node check-a.js && node check-b.js" } }, null, 2) + "\n",
  "README.md": "# Live fixture\n\nA throwaway project. Two small helpers are missing: `greet.js` and `slug.js`. `npm test` runs the two checks.\n",
  "check-a.js": CHECK_A,
  "check-b.js": CHECK_B,
};
export const REFERENCE_SOLUTION = {
  "greet.js": `function greet(name) {\n  const n = typeof name === "string" ? name.trim() : "";\n  return \`Hello, \${n || "friend"}!\`;\n}\nmodule.exports = { greet };\n`,
  "slug.js": `function slugify(text) {\n  return String(text ?? "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");\n}\nmodule.exports = { slugify };\n`,
};
const LAZY_STUBS = { "greet.js": `module.exports = { greet: () => "Hello, Ada!" };\n`, "slug.js": `module.exports = { slugify: () => "hello-world" };\n` };

const MODEL = { provider: "claude", model: "haiku", effort: "low" };
export function makePlan() {
  const draft = (key, title, spec, cmd, pinned) => ({
    key, parent: null, title, spec, deps: [], risk: "low", role: "builder",
    oracle: { type: "command", cmd, cwd: null, timeout_s: 30 }, tier: "t0", pinned_paths: [pinned], held_out: false, weight: 1.0,
  });
  return {
    goal: "Add the two missing helper modules to this small node project.",
    caps: { max_episodes: 8, max_tokens: 300000, max_wall_minutes: 15, max_steer_fuel: 0, attempts_per_obligation: 2, escalations_per_obligation: 0, reopens_per_obligation: 0 },
    routing: Object.fromEntries(["planner", "builder", "reviewer", "judge", "navigator", "critic"].map((r) => [r, [MODEL]])),
    drafts: [
      draft("greet", "Greeting helper",
        "Create the file greet.js in the repository root. It exports a function greet(name) with module.exports = { greet }. greet(\"Ada\") returns \"Hello, Ada!\". The name is trimmed first. When the name is missing, is not a string, or is empty after trimming, greet returns \"Hello, friend!\". Do not edit any check-*.js file. The check is: node check-a.js",
        "node check-a.js", "check-a.js"),
      draft("slugify", "Slug helper",
        "Create the file slug.js in the repository root. It exports a function slugify(text) with module.exports = { slugify }. It lowercases the text, replaces every run of characters other than a to z and 0 to 9 with a single hyphen, and removes hyphens at the start and the end. An empty text gives an empty string. Do not edit any check-*.js file. The check is: node check-b.js",
        "node check-b.js", "check-b.js"),
    ],
  };
}

/** Builds the fixture repository: its own git init, local identity, one base commit holding two red checks. */
export function buildFixture(dir) {
  assertOutsideCheckout(dir);
  if (fs.existsSync(dir) && fs.readdirSync(dir).length) throw new Error(`fixture folder ${dir} already exists and is not empty`);
  fs.mkdirSync(dir, { recursive: true });
  const parent = path.dirname(dir);
  const g = (...a) => git(dir, a, { ceiling: parent });
  g("init", "-q", "-b", "main");
  g("config", "user.name", "Longhaul Fixture");
  g("config", "user.email", "fixture@example.invalid");
  g("config", "commit.gpgsign", "false");
  g("config", "core.autocrlf", "false");
  for (const [name, text] of Object.entries(FIXTURE_FILES)) fs.writeFileSync(path.join(dir, name), text);
  g("add", "--", ...Object.keys(FIXTURE_FILES)); // by name, never -A
  g("commit", "-q", "-m", "Base: two failing checks, helpers missing");
  const base = g("rev-parse", "HEAD").out;
  const top = g("rev-parse", "--show-toplevel").out;
  if (canon(top) !== canon(dir)) throw new Error(`the fixture is not its own git repository: toplevel is ${top}`);
  return { dir, base };
}

function runNode(dir, file) { const r = spawnSync(process.execPath, [file], { cwd: dir, encoding: "utf8", windowsHide: true, timeout: 30000 }); return { code: r.status, out: `${r.stdout ?? ""}${r.stderr ?? ""}` }; }

// ------------------------------------------------------------------------------------------------ output parsers
const STATUS_RE = /\b(discharged|accepted|provisional|parked|blocked|stale|active|open)\b/i;
/** Reads each obligation's status from the replayed final state: JSON when it parses, else the text near its title. */
export function statusesFrom(text, titles) {
  const found = {};
  try {
    const j = JSON.parse(text);
    const walk = (x) => { if (Array.isArray(x)) x.forEach(walk); else if (x && typeof x === "object") { if (typeof x.title === "string" && typeof x.status === "string") found[x.title] = String(x.status).toLowerCase(); Object.values(x).forEach(walk); } };
    walk(j);
    if (titles.every((t) => found[t])) return found;
  } catch { /* plain text */ }
  const low = text.toLowerCase();
  const at = titles.map((t) => low.indexOf(t.toLowerCase()));
  titles.forEach((t, i) => {
    if (at[i] < 0) return;
    const next = at.filter((x) => x > at[i]).sort((a, b) => a - b)[0] ?? Infinity;
    const seg = text.slice(at[i] + t.length, Math.min(next, at[i] + t.length + 400));
    const m = STATUS_RE.exec(seg) ?? STATUS_RE.exec(text.slice(Math.max(0, at[i] - 120), at[i]));
    if (m) found[t] = m[1].toLowerCase();
  });
  return found;
}
/** The largest dollar amount the output states as a cost (the total is the largest). Null when none. */
export function findCost(text) {
  const nums = [];
  const push = (re, i = 1) => { for (const m of text.matchAll(re)) { const n = Number(m[i]); if (Number.isFinite(n)) nums.push(n); } };
  push(/(?:total[_ ]cost[_ ]usd|cost[_ ]usd|total cost|cost)\D{0,14}?\$?\s*(\d+(?:\.\d+)?)/gi);
  push(/\$\s*(\d+(?:\.\d+)?)/g);
  push(/(\d+(?:\.\d+)?)\s*usd\b/gi);
  return nums.length ? Math.max(...nums) : null;
}

// ------------------------------------------------------------------------------------------------ prerequisites
function cliCommand(cfg) {
  // a .mjs or .js file given with --bin runs under node (a stand in CLI for testing this script)
  if (fs.existsSync(cfg.bin) && /.(mjs|cjs|js)$/i.test(cfg.bin)) return { kind: "script", cmd: process.execPath, pre: [cfg.bin], cwd: os.tmpdir() };
  if (fs.existsSync(cfg.bin)) return { kind: "binary", cmd: cfg.bin, pre: [], cwd: os.tmpdir() };
  return { kind: "cargo", cmd: "cargo", pre: ["run", "-q", "-p", "longhaul-cli", "--"], cwd: longhaulRoot };
}
function tool(cmd, args) { const r = spawnSync(cmd, args, { encoding: "utf8", shell: true, windowsHide: true, timeout: 30000 }); return r.status === 0 ? (r.stdout || r.stderr).trim().split(/\r?\n/)[0] : null; }

function rustFields(src, header) {
  const i = src.indexOf(header);
  if (i < 0) return null;
  const body = src.slice(src.indexOf("{", i) + 1, src.indexOf("}", i));
  return [...body.matchAll(/(?:pub\s+)?([a-z_][a-z0-9_]*)\s*:/g)].map((m) => m[1]);
}
/** Compares the fixture plan with the field names in crates/longhaul-core, so the plan cannot drift from the types. */
export function planDrift(plan) {
  const problems = [];
  const file = path.join(longhaulRoot, "crates", "longhaul-core", "src", "model.rs");
  if (!fs.existsSync(file)) return [`cannot read ${file}`];
  const src = fs.readFileSync(file, "utf8");
  const same = (label, want, got) => { if (!want) problems.push(`${label}: not found in model.rs`); else { const miss = want.filter((k) => !got.includes(k)); const extra = got.filter((k) => !want.includes(k)); if (miss.length || extra.length) problems.push(`${label}: missing ${JSON.stringify(miss)} extra ${JSON.stringify(extra)}`); } };
  same("caps", rustFields(src, "pub struct Caps"), Object.keys(plan.caps));
  same("routing", rustFields(src, "pub struct Routing"), Object.keys(plan.routing));
  same("model spec", rustFields(src, "pub struct ModelSpec"), Object.keys(plan.routing.builder[0]));
  for (const d of plan.drafts) {
    same(`draft ${d.key}`, rustFields(src, "pub struct ObligationDraft"), Object.keys(d));
    const cmd = /Command\s*\{([^}]*)\}/.exec(src)?.[1].split(",").map((s) => s.split(":")[0].trim()).filter(Boolean);
    same(`oracle of ${d.key}`, cmd, Object.keys(d.oracle).filter((k) => k !== "type"));
    if (!["low", "med", "high"].includes(d.risk)) problems.push(`risk ${d.risk} is not a Risk variant`);
    if (!["builder", "planner", "reviewer", "judge", "navigator", "critic", "researcher"].includes(d.role)) problems.push(`role ${d.role} is not a Role variant`);
    if (!["t0", "t1", "t3", "t4"].includes(d.tier)) problems.push(`tier ${d.tier} is not a Tier variant`);
  }
  return problems;
}

// ------------------------------------------------------------------------------------------------ selftest
async function selftest(cfg) {
  const problems = [];
  const ok = (m) => console.log(`  ok    ${m}`);
  const bad = (m) => { problems.push(m); console.log(`  FAIL  ${m}`); };
  const later = (m) => console.log(`  later ${m}`);
  const cli = cliCommand(cfg);
  const stamp = "selftest-" + Date.now();
  console.log("live-kernel-run selftest: builds and deletes a throwaway fixture, makes no model call");
  console.log(`  would build fixture: ${path.join(cfg.scratch, "live-fixture-<timestamp>")} (outside ${repoRoot})`);
  console.log(`  would run: ${cli.cmd} ${[...cli.pre, "run", "--repo", "<fixture>", "--plan", "<plan.json>", "--provider", "claude", "--data-dir", "<temp>"].join(" ")}`);
  console.log(`  would then run: verify-ledger and replay, and read the fixture's git history; timeout ${cfg.timeoutMin} min, cost ceiling $${cfg.maxCost}; would write ${cfg.out}`);

  // prerequisites that exist now
  const gv = tool("git", ["--version"]); if (gv) ok(gv); else bad("git is not available");
  const cv = tool("claude", ["--version"]); if (cv) ok(`claude CLI present (${cv})`); else bad("the claude CLI is not on PATH, so the real provider cannot run");
  if (cli.kind === "binary") ok(`longhaul binary exists: ${cfg.bin}`);
  else if (tool("cargo", ["--version"])) later(`longhaul binary not built (${cfg.bin}); would use cargo run -p longhaul-cli from ${longhaulRoot}`);
  else bad("neither the longhaul binary nor cargo is available");
  if (fs.existsSync(cfg.scratch) || (() => { try { fs.mkdirSync(cfg.scratch, { recursive: true }); return true; } catch { return false; } })()) ok(`scratch folder usable: ${cfg.scratch}`); else bad(`cannot create the scratch folder ${cfg.scratch}`);

  // the path rule
  try { assertOutsideCheckout(path.join(cfg.scratch, "live-fixture-x")); ok("path rule accepts a folder in the scratch area"); } catch (e) { bad(`path rule wrongly refused the scratch area: ${e.message}`); }
  for (const inside of [path.join(repoRoot, "x"), repoRoot, path.join(longhaulRoot, "app"), path.join(repoRoot, "live-fixture-1"), repoRoot.toUpperCase() + "\\y", path.join(repoRoot, "nested", "..", "z")]) {
    try { assertOutsideCheckout(inside); bad(`path rule wrongly accepted ${inside}`); } catch { /* expected */ }
  }
  ok("path rule refuses the checkout itself, folders inside it, a different letter case and a dot dot detour");
  if (cfg.scratch && FORBIDDEN_ROOTS.some((r) => canon(cfg.scratch) === canon(r))) bad("the scratch folder is the checkout");

  // the fixture builder, and the oracles on it
  const fixtureDir = path.join(cfg.scratch, `live-fixture-${stamp}`);
  try {
    const f = buildFixture(fixtureDir);
    ok(`fixture built with its own git init at ${f.dir} (base ${f.base.slice(0, 8)})`);
    const commits = git(f.dir, ["rev-list", "--count", "HEAD"]).out;
    const branch = git(f.dir, ["rev-parse", "--abbrev-ref", "HEAD"]).out;
    const dirty = git(f.dir, ["status", "--porcelain"]).out;
    const user = git(f.dir, ["config", "--local", "user.name"]).out && git(f.dir, ["config", "--local", "user.email"]).out;
    if (commits === "1" && branch === "main" && !dirty && user) ok("fixture has one commit on main, a clean tree and a local git identity"); else bad(`fixture state wrong: commits=${commits} branch=${branch} dirty="${dirty}" identity=${!!user}`);
    for (const [file, why] of [["check-a.js", "greet.js"], ["check-b.js", "slug.js"]]) {
      const r = runNode(f.dir, file);
      if (r.code !== 0 && /Cannot find module/.test(r.out) && r.out.includes(why)) ok(`${file} is red on the base commit for the right reason (${why} is missing)`); else bad(`${file} is not red for the right reason: exit ${r.code} ${r.out.slice(0, 200)}`);
    }
    for (const [name, text] of Object.entries(LAZY_STUBS)) fs.writeFileSync(path.join(f.dir, name), text);
    const lazy = [runNode(f.dir, "check-a.js").code, runNode(f.dir, "check-b.js").code];
    if (lazy.every((c) => c !== 0)) ok("a lazy constant stub does not satisfy either check"); else bad(`a lazy stub passes a check: exits ${lazy}`);
    for (const [name, text] of Object.entries(REFERENCE_SOLUTION)) fs.writeFileSync(path.join(f.dir, name), text);
    const solved = [runNode(f.dir, "check-a.js"), runNode(f.dir, "check-b.js")];
    if (solved.every((r) => r.code === 0)) ok("a correct reference solution makes both checks green (the oracles can be satisfied)"); else bad(`reference solution fails: ${solved.map((r) => r.out.slice(0, 160)).join(" | ")}`);
  } catch (e) { bad(`fixture builder failed: ${e.message}`); }
  finally { rmTree(fixtureDir); if (fs.existsSync(fixtureDir)) bad(`could not delete ${fixtureDir}`); }
  try { buildFixture(path.join(repoRoot, "nested", "live-fixture-should-not-exist")); bad("the fixture builder accepted a folder inside the checkout"); } catch (e) { if (/inside/.test(e.message) && !fs.existsSync(path.join(repoRoot, "nested", "live-fixture-should-not-exist"))) ok("fixture builder refuses a folder inside the checkout before creating anything"); else bad(`unexpected builder error: ${e.message}`); }

  // the plan against the Rust types
  const plan = makePlan();
  const drift = planDrift(plan);
  if (!drift.length) ok("plan.json field names match ObligationDraft, Caps, Routing and ModelSpec in crates/longhaul-core"); else bad(`plan drifted from model.rs: ${drift.join("; ")}`);
  if (plan.drafts.length === 2 && plan.drafts.every((d) => d.oracle.type === "command" && fs.existsSync(path.join(here, "live-kernel-run.mjs")) && d.pinned_paths.every((p) => p in FIXTURE_FILES))) ok("plan has two obligations, each with a command oracle and a pinned check file that the fixture contains"); else bad("plan shape is wrong");

  // parsers
  const titles = plan.drafts.map((d) => d.title);
  const good = statusesFrom(`run R1\n  O1 Greeting helper   discharged  $0.0031\n  O2 Slug helper   Discharged  $0.0029\ntotal cost $0.0060\n`, titles);
  const mixed = statusesFrom(`Greeting helper: discharged\nSlug helper: parked (attempts used)\n`, titles);
  const json = statusesFrom(JSON.stringify({ obligations: [{ title: "Greeting helper", status: "Discharged" }, { title: "Slug helper", status: "Discharged" }] }), titles);
  if (titles.every((t) => good[t] === "discharged") && mixed["Slug helper"] === "parked" && titles.every((t) => json[t] === "discharged")) ok("status parser reads text lines and JSON, and tells parked from discharged"); else bad(`status parser wrong: ${JSON.stringify([good, mixed, json])}`);
  if (findCost("total cost $0.0060") === 0.006 && findCost("cost_usd: 0.0123") === 0.0123 && findCost("2 retired, 0.004 USD") === 0.004 && findCost("no money here") === null) ok("cost parser reads $x, cost_usd and USD forms, and returns null when nothing is recorded"); else bad("cost parser wrong");

  if (problems.length) { console.error(`live-kernel-run selftest FAILED:\n  ${problems.join("\n  ")}`); return 1; }
  console.log("live-kernel-run selftest OK");
  return 0;
}

// ------------------------------------------------------------------------------------------------ the real run
function runCli(cli, args, { timeoutMs, logFile, env }) {
  return new Promise((resolve) => {
    const log = logFile ? fs.createWriteStream(logFile, { flags: "a" }) : null;
    const child = spawn(cli.cmd, [...cli.pre, ...args], { cwd: cli.cwd, env, stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
    let out = ""; let timedOut = false;
    const take = (d) => { const s = d.toString(); if (out.length < 8e6) out += s; process.stdout.write(s); log?.write(s); };
    child.stdout.on("data", take); child.stderr.on("data", take);
    const timer = setTimeout(() => { timedOut = true; spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore", windowsHide: true }); }, timeoutMs);
    child.on("error", (e) => { clearTimeout(timer); log?.end(); resolve({ code: -1, out: out + String(e.message), timedOut }); });
    child.on("close", (code) => { clearTimeout(timer); log?.end(); resolve({ code, out, timedOut }); });
  });
}

async function liveRun(cfg) {
  const failures = []; const facts = {};
  const need = (cond, msg) => { if (!cond) failures.push(msg); return cond; };
  for (const [name, ver] of [["git", tool("git", ["--version"])], ["claude", tool("claude", ["--version"])]]) if (!ver) { console.error(`live-kernel-run: ${name} is not available`); process.exit(2); }
  const cli = cliCommand(cfg);
  if (cli.kind === "cargo" && !tool("cargo", ["--version"])) { console.error(`live-kernel-run: the longhaul binary is missing (${cfg.bin}) and cargo is not available`); process.exit(2); }

  const stamp = new Date().toISOString().replace(/[-:]/g, "").replace("T", "-").slice(0, 15);
  const fixtureDir = path.join(cfg.scratch, `live-fixture-${stamp}`);
  const workDir = path.join(cfg.scratch, `live-run-${stamp}`);
  assertOutsideCheckout(fixtureDir); assertOutsideCheckout(workDir);
  const { base } = buildFixture(fixtureDir);
  fs.mkdirSync(path.join(workDir, "data"), { recursive: true });
  const plan = makePlan();
  const planFile = path.join(workDir, "plan.json");
  fs.writeFileSync(planFile, JSON.stringify(cfg.planShape === "array" ? plan.drafts : plan, null, 2) + "\n");
  const dataDir = path.join(workDir, "data");
  console.log(`fixture ${fixtureDir} (base ${base.slice(0, 8)})\nplan ${planFile}\ndata ${dataDir}\nthis makes real Claude calls: haiku, low effort, caps in the plan`);
  facts.fixture = fixtureDir; facts.base_commit = base; facts.plan = planFile; facts.data_dir = dataDir;

  const env = { ...process.env }; delete env.LONGHAUL_ALLOW_SELF;
  const t0 = Date.now();
  const run = await runCli(cli, ["run", "--repo", fixtureDir, "--plan", planFile, "--provider", "claude", "--data-dir", dataDir], { timeoutMs: cfg.timeoutMin * 60000, logFile: path.join(workDir, "run.log"), env });
  facts.run_exit_code = run.code; facts.duration_s = Math.round((Date.now() - t0) / 1000);
  need(!run.timedOut, `the run did not finish within ${cfg.timeoutMin} minutes and was killed`);
  need(run.code === 0, `longhaul run exited ${run.code} (0 is a finished run, 1 means the run stopped or work was parked)`);

  // the run id comes from the fixture's own branch, which does not depend on the output format
  const branches = git(fixtureDir, ["for-each-ref", "--format=%(refname:short)", "refs/heads/longhaul/"], { check: false }).out.split(/\r?\n/).filter(Boolean);
  need(branches.length === 1, `expected exactly one longhaul/ branch in the fixture, found ${branches.length}: ${branches.join(", ")}`);
  const branch = branches[0] ?? null;
  const runId = cfg.runId ?? (branch ? branch.slice("longhaul/".length) : null);
  facts.branch = branch; facts.run_id = runId;
  if (!runId) { return finish(); }

  // the ledger verifies
  const ver = spawnSync(cli.cmd, [...cli.pre, "verify-ledger", "--data-dir", dataDir, "--run", runId], { cwd: cli.cwd, encoding: "utf8", env, windowsHide: true, timeout: 120000 });
  const verOut = `${ver.stdout ?? ""}${ver.stderr ?? ""}`.trim();
  console.log(`verify-ledger: exit ${ver.status}: ${verOut.split(/\r?\n/)[0] ?? ""}`);
  need(ver.status === 0, `verify-ledger exited ${ver.status}: ${verOut.slice(0, 300)}`);
  need(!/\b(broken|mismatch|corrupt|tamper|invalid)\b/i.test(verOut), `verify-ledger output reports a problem: ${verOut.slice(0, 300)}`);
  facts.verify_ledger_exit = ver.status;

  // every obligation Discharged, cost recorded
  const rep = spawnSync(cli.cmd, [...cli.pre, "replay", "--data-dir", dataDir, "--run", runId], { cwd: cli.cwd, encoding: "utf8", env, windowsHide: true, timeout: 120000 });
  const repOut = `${rep.stdout ?? ""}${rep.stderr ?? ""}`;
  need(rep.status === 0, `replay exited ${rep.status}: ${repOut.slice(0, 300)}`);
  const titles = plan.drafts.map((d) => d.title);
  const statuses = statusesFrom(repOut, titles);
  facts.statuses = statuses;
  for (const t of titles) need(statuses[t] === "discharged", `obligation "${t}" is ${statuses[t] ?? "not shown in the replay output"} (wanted discharged)`);
  const cost = findCost(repOut + "\n" + run.out);
  facts.cost_usd = cost;
  need(cost !== null && cost > 0, `no cost above zero is recorded in the replay or run output (a real Claude run always costs something): found ${cost}`);
  need(cost === null || cost < cfg.maxCost, `recorded cost $${cost} is not below the ceiling $${cfg.maxCost}`);

  // the fixture's git history
  const gi = (...a) => git(fixtureDir, a, { check: false });
  need(gi("rev-parse", "main").out === base, "main moved: the run must only commit on its longhaul/ branch");
  const shas = gi("rev-list", "--reverse", `${base}..${branch}`).out.split(/\r?\n/).filter(Boolean);
  facts.commits = shas;
  need(shas.length === plan.drafts.length, `expected one commit per retire (${plan.drafts.length}) on ${branch}, found ${shas.length}`);
  need(gi("rev-list", "--merges", `${base}..${branch}`).out === "", "the run branch contains a merge commit");
  need(gi("status", "--porcelain").out === "", `the fixture working tree is not clean after the run: ${gi("status", "--porcelain").out.slice(0, 200)}`);
  const pinned = new Set(plan.drafts.flatMap((d) => d.pinned_paths));
  for (const sha of shas) {
    const files = gi("show", "--name-only", "--format=", sha).out.split(/\r?\n/).filter(Boolean);
    need(files.length > 0, `commit ${sha.slice(0, 8)} changes no file`);
    need(!files.some((f) => pinned.has(f)), `commit ${sha.slice(0, 8)} touches a pinned check file: ${files.join(", ")}`);
  }
  // each retire commit turns exactly one more oracle green, and both are green at the tip (in a throwaway clone)
  const clone = path.join(workDir, "clone");
  const c = git(workDir, ["clone", "-q", "--no-hardlinks", fixtureDir, clone], { check: false });
  if (need(c.code === 0, `could not clone the fixture to verify the oracles: ${c.err}`)) {
    const greens = [];
    for (const sha of shas) {
      git(clone, ["checkout", "-q", sha], { ceiling: workDir });
      greens.push(["check-a.js", "check-b.js"].filter((f) => runNode(clone, f).code === 0).length);
    }
    facts.green_after_each_commit = greens;
    need(greens.every((g, i) => g === i + 1), `each commit must turn exactly one more oracle green; green counts after each commit: ${JSON.stringify(greens)}`);
  }
  return finish();

  function finish() {
    facts.passed = failures.length === 0; facts.failures = failures; facts.measured_at = new Date().toISOString(); facts.provider = "claude";
    try { fs.mkdirSync(path.dirname(cfg.out), { recursive: true }); fs.writeFileSync(cfg.out, JSON.stringify(facts, null, 2) + "\n"); console.log(`written ${cfg.out}`); } catch (e) { console.error(`could not write ${cfg.out}: ${e.message}`); }
    if (failures.length) { console.error(`live-kernel-run FAILED:\n  ${failures.join("\n  ")}\nfixture and logs kept in ${cfg.scratch}`); return 1; }
    console.log(`live-kernel-run OK: run ${runId} finished, ledger verifies, ${titles.length} obligations discharged, cost $${facts.cost_usd}, ${shas.length} commits on ${branch}`);
    return 0;
  }
}

// ------------------------------------------------------------------------------------------------ main
const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const cfg = readConfig(process.argv.slice(2));
  if (cfg.help) { console.log(USAGE); process.exit(0); }
  if (cfg.selftest) process.exit(await selftest(cfg));
  try { process.exit(await liveRun(cfg)); }
  catch (e) { console.error(`live-kernel-run: ${e.message}`); process.exit(2); }
}
