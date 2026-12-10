#!/usr/bin/env node
// lh.mjs: the single writer for a Longhaul run directory.
// Node 20+, no dependencies. Exit codes: 0 ok, 1 failed check, 2 usage error.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { unitDef, planHashFrom } from './plan-hash.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const TEMPLATES = path.join(HERE, '..', 'templates');

const STATUSES = ['intake', 'planning', 'plan_review', 'ready', 'running', 'wrapping_up', 'done', 'stopped', 'blocked'];
const AUTONOMY = ['local', 'push_branch', 'draft_pr', 'ready_pr', 'merge'];
const UNIT_STATUS = ['pending', 'active', 'passed', 'failed', 'parked', 'blocked'];
const DECISION_CLASSES = ['mechanical', 'taste', 'user_challenge'];
const DECISION_STATUS = ['taken', 'confirmed', 'overridden', 'accepted', 'rejected', 'deferred', 'open', 'closed'];
const OWNERS = ['builder', 'test-writer', 'designer', 'researcher', 'scribe'];
const SIZES = ['S', 'M', 'L'];
const RISKS = ['low', 'med', 'high'];

class UsageError extends Error {}
class Failure extends Error {}
const usage = (m) => new UsageError(m);
const failure = (m) => new Failure(m);

const HELP = `lh.mjs: Longhaul run directory writer

Usage: node lh.mjs <command> [args] [--run <dir>]
Run dir: --run, or env LONGHAUL_RUN, or LONGHAUL_HOME (default ~/.longhaul)/<repo>/<session>.
Env: LONGHAUL_HOME, LONGHAUL_RUN, LONGHAUL_REPO_CWD (where done_when commands run).

Commands:
  init --repo <name> --session <name> [--autonomy <level>] [--heartbeat-minutes <n>] [--claude-session-id <id>]
  status [--json]
  plan-lint [--json]     checks units.json and, if plan.md exists, that plan.md matches it
  plan-freeze            lint (plan.md required), hash plan and rubrics, set status ready
  charter-freeze [--accept-no-budget] [--force --reason <text>]
  hash-check             exit 1 if charter, plan or rubrics changed
  next [--json|--card]   next ready unit, dependency aware; --card prints the step card
  unit start|verify|fail|park|escalate <id> [--timeout <s>] [--error <text>] [--reason <text>]
  unit add-fix <parent-id> --title <t> --goal <g> --done-when <cmd> --reason <text>
               [--steps 'a|b|c'] [--owner builder] [--estimate S] [--check <cmd>]
  parent-close <id> [--timeout <s>]
  journal add --phase <p> --decision <d> --why <w> [--evidence <e>] [--result <r>]
  decision add --class mechanical|taste|user_challenge --decision <d> [--default-taken <t>]
               [--reversible true|false] [--evidence <e>] [--status taken|confirmed|overridden|accepted|rejected|deferred|open|closed]
  park add --question <q> [--default-taken <t>] [--reversible true|false] [--blocks P3,P4]
           [--not-blocked P1] [--if-nobody-answers <t>] [--suggested-answer <t>]
  park answer <id> [--answer <text>]
  budget [--add-usd <n>] [--apply]     exit 1 on breach
  stall-check [--minutes <n>] [--json]  exit 1 when alive but no progress, or same error 3 times
  msg-count [--n <k>] [--check]        record message traffic, exit 1 when over the hourly cap
  debate open <parent-id> [--builder-model m] [--debater-a m] [--debater-b m] [--allow-same-model]
  debate record <parent-id> --round <n> --from a|b (--file <f> | --text <t>)
  debate close <parent-id> (--file <verdict body> | --body <t>) [--cost-note t] [--cards a,b]
               [--truncated] [--independence weak] [--checks-unchanged true|false] [--improve-cycle '1 of 1']
  debate skip <parent-id> --reason <t>   (only for a parent with debate false: writes a mode off verdict)
  replan --reason <text> [--units-file <f>] [--plan-file <f>]
  set-status <status> [--reason <text>]
  config show | config set <key> <value>   settings in state.json (value is JSON or a plain string);
                         toolchain takes a JSON array of {tool, version, path, entry_sha256}, before the charter freeze only
  session-id <id>        record the Claude Code session id in state.json and resume.json
  inbox [--json] [--consume]   list steering notes (.md) and feedback-*.json files; --consume moves them to inbox/done
  design-sync            copy design lane status (lanes.mjs status --json) into state.design
  report-data
  stop [--reason <text>]
Exit codes: 0 ok, 1 failed check, 2 usage error.
`;

// ---------- small helpers ----------
const now = () => new Date().toISOString();
const sha256 = (data) => crypto.createHash('sha256').update(data).digest('hex');
const safeName = (s) => String(s).replace(/[^A-Za-z0-9._-]/g, '_');
const clean = (v) => String(v ?? '').replace(/[\t\r\n]+/g, ' ').trim();
const sleep = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
const home = () => process.env.LONGHAUL_HOME || path.join(os.homedir(), '.longhaul');

function parseArgs(argv) {
  const pos = [];
  const flags = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--') && a.length > 2) {
      const eq = a.indexOf('=');
      if (eq > 0) {
        flags[a.slice(2, eq)] = a.slice(eq + 1);
      } else {
        const next = argv[i + 1];
        if (next !== undefined && !next.startsWith('--')) {
          flags[a.slice(2)] = next;
          i++;
        } else {
          flags[a.slice(2)] = true;
        }
      }
    } else {
      pos.push(a);
    }
  }
  return { pos, flags };
}

function atomicWrite(file, data) {
  const tmp = `${file}.tmp-${process.pid}-${crypto.randomBytes(3).toString('hex')}`;
  fs.writeFileSync(tmp, data);
  let lastErr;
  for (let i = 0; i < 8; i++) {
    try {
      fs.renameSync(tmp, file);
      return;
    } catch (e) {
      lastErr = e;
      sleep(25 * (i + 1));
    }
  }
  try { fs.unlinkSync(tmp); } catch { /* ignore */ }
  throw lastErr;
}

function readJson(file, what) {
  try {
    return JSON.parse(fs.readFileSync(file, 'utf8'));
  } catch (e) {
    throw failure(`cannot read ${what || file}: ${e.message}`);
  }
}

function paths(dir) {
  return {
    dir,
    charter: path.join(dir, 'charter.md'),
    plan: path.join(dir, 'plan.md'),
    units: path.join(dir, 'units.json'),
    state: path.join(dir, 'state.json'),
    journal: path.join(dir, 'journal.tsv'),
    decisions: path.join(dir, 'decisions.tsv'),
    parked: path.join(dir, 'parked.json'),
    heartbeat: path.join(dir, 'heartbeat.json'),
    guard: path.join(dir, 'guard.json'),
    stop: path.join(dir, 'STOP'),
    needs: path.join(dir, 'NEEDS_HUMAN.md'),
    rubrics: path.join(dir, 'rubrics'),
    debates: path.join(dir, 'debates'),
    evidence: path.join(dir, 'evidence'),
    lock: path.join(dir, '.lock'),
  };
}

function resolveRunDir(flags, forInit) {
  if (flags.run && flags.run !== true) return path.resolve(flags.run);
  if (process.env.LONGHAUL_RUN) return path.resolve(process.env.LONGHAUL_RUN);
  if (forInit && flags.repo && flags.session) return path.join(home(), safeName(flags.repo), safeName(flags.session));
  throw usage('no run directory: set LONGHAUL_RUN, pass --run <dir>, or use init --repo --session');
}

// ---------- lock ----------
function pidAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return e.code === 'EPERM';
  }
}

function withLock(dir, fn) {
  const P = paths(dir);
  const wait = Number(process.env.LONGHAUL_LOCK_WAIT_MS || 5000);
  const staleMs = Number(process.env.LONGHAUL_LOCK_STALE_MS || 1200000);
  const deadline = Date.now() + wait;
  let stale = null;
  for (;;) {
    try {
      const fd = fs.openSync(P.lock, 'wx');
      fs.writeSync(fd, JSON.stringify({ owner: `lh:${process.pid}@${os.hostname()}`, pid: process.pid, host: os.hostname(), ts: now() }));
      fs.closeSync(fd);
      break;
    } catch (e) {
      if (e.code !== 'EEXIST') throw e;
      let info = null;
      try { info = JSON.parse(fs.readFileSync(P.lock, 'utf8')); } catch { /* unreadable */ }
      let age = Infinity;
      if (info && info.ts) age = Date.now() - Date.parse(info.ts);
      else {
        try { age = Date.now() - fs.statSync(P.lock).mtimeMs; } catch { age = 0; }
        if (age < 2000) age = 0; // another writer is mid creation
      }
      const dead = info && info.host === os.hostname() && info.pid && !pidAlive(info.pid);
      if (age > staleMs || dead) {
        stale = { previous_owner: info ? info.owner : 'unreadable', previous_ts: info ? info.ts : '', reclaimed_ts: now() };
        try { fs.unlinkSync(P.lock); } catch { /* raced, retry */ }
        continue;
      }
      if (Date.now() > deadline) throw failure(`run dir is locked by ${info ? info.owner : 'unknown'} since ${info ? info.ts : '?'}`);
      sleep(40);
    }
  }
  try {
    if (stale && fs.existsSync(P.state)) {
      try {
        const s = JSON.parse(fs.readFileSync(P.state, 'utf8'));
        s.stale_lock = stale;
        atomicWrite(P.state, JSON.stringify(s, null, 2) + '\n');
      } catch { /* state unreadable, the command itself will report it */ }
    }
    return fn();
  } finally {
    try { fs.unlinkSync(P.lock); } catch { /* ignore */ }
  }
}

// ---------- validation ----------
function validateState(s) {
  const e = [];
  if (!s || typeof s !== 'object') return ['state is not an object'];
  if (s.version !== 1) e.push('state.version must be 1');
  if (typeof s.session !== 'string') e.push('state.session must be a string');
  if (!STATUSES.includes(s.status)) e.push(`state.status must be one of ${STATUSES.join('|')}`);
  if (!AUTONOMY.includes(s.autonomy)) e.push(`state.autonomy must be one of ${AUTONOMY.join('|')}`);
  if (!s.budget || typeof s.budget !== 'object') e.push('state.budget missing');
  if (typeof s.heartbeat_minutes !== 'number' || !(s.heartbeat_minutes > 0)) e.push('state.heartbeat_minutes must be a positive number');
  if (!s.messages || typeof s.messages.count !== 'number') e.push('state.messages.count missing');
  if (!s.debate || typeof s.debate !== 'object') e.push('state.debate missing');
  return e;
}

function validateUnitsShape(u) {
  const e = [];
  if (!u || typeof u !== 'object' || !Array.isArray(u.units)) return ['units.json needs a units array'];
  const ids = new Set();
  for (const x of u.units) {
    if (!x || typeof x.id !== 'string' || !x.id) { e.push('a unit has no id'); continue; }
    if (ids.has(x.id)) e.push(`duplicate id ${x.id}`);
    ids.add(x.id);
    if (!['parent', 'sub'].includes(x.kind)) e.push(`${x.id}: kind must be parent or sub`);
    if (!UNIT_STATUS.includes(x.status)) e.push(`${x.id}: bad status ${x.status}`);
    if (!Number.isInteger(x.attempts) || x.attempts < 0) e.push(`${x.id}: attempts must be an integer >= 0`);
    if (!Number.isInteger(x.max_attempts) || x.max_attempts < 1) e.push(`${x.id}: max_attempts must be an integer >= 1`);
    if (x.depends_on !== undefined && !Array.isArray(x.depends_on)) e.push(`${x.id}: depends_on must be an array`);
    if (x.kind === 'parent' && x.children !== undefined && !Array.isArray(x.children)) e.push(`${x.id}: children must be an array`);
    if (x.status === 'passed' && !(x.verified && x.verified.exit === 0)) e.push(`${x.id}: status passed requires verified.exit 0`);
  }
  return e;
}

const PLAN_HEADINGS = ['Goal', 'Success criteria', 'Research pack', 'Dependency workflow', 'Parents', 'Out of scope', 'Replan log'];
const DASH = /[–—]/;
const FORBIDDEN_STEP = [
  [/\bgit\s+push\b[^\n;|&]*\b(main|master)\b/i, 'pushes to a default branch'],
  [/\bgit\s+push\b[^\n;|&]*(--force|--force-with-lease|\s-f\b)/i, 'force pushes'],
  [/\bgit\s+add\s+(-A|--all|\.)(\s|$)/i, 'stages everything with git add'],
  [/\bgit\s+commit\s+(-[a-z]*a[a-z]*|--all)(\s|$)/i, 'commits with -a'],
  [/\bgit\s+worktree\b/i, 'uses a git worktree'],
];

// Check plan.md against units.json. Returns { errors, warnings }.
function lintPlanMd(text, units) {
  const errors = [];
  const warnings = [];
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  let fence = false;
  const h2 = [];
  const heads = new Map();
  lines.forEach((l, i) => {
    if (/^```/.test(l)) { fence = !fence; return; }
    if (fence) return;
    let m = /^## (.+?)\s*$/.exec(l);
    if (m) h2.push(m[1]);
    m = /^(#{3,5}) ([^\s:]+):\s*\S/.exec(l);
    if (m) heads.set(m[2], { level: m[1].length, line: i + 1 });
    if (/<(?:One sentence|title|text|command|id|item|imperative step)[^<>\n]*>/i.test(l)) warnings.push(`plan.md line ${i + 1}: looks like an unfilled template placeholder`);
    if (DASH.test(l)) errors.push(`plan.md line ${i + 1}: contains an em dash or en dash (writing rules)`);
  });
  let at = -1;
  for (const h of PLAN_HEADINGS) {
    const idx = h2.indexOf(h);
    if (idx < 0) errors.push(`plan.md: missing heading "## ${h}"`);
    else if (idx < at) errors.push(`plan.md: heading "## ${h}" is out of order`);
    else at = idx;
  }
  const ids = new Set();
  for (const u of units.units || []) {
    if (!u || !u.id) continue;
    ids.add(u.id);
    const want = u.kind === 'parent' ? 3 : 5;
    const h = heads.get(u.id);
    if (!h) errors.push(`plan.md: no heading for ${u.id} (expected "${'#'.repeat(want)} ${u.id}: <title>")`);
    else if (h.level !== want) errors.push(`plan.md: heading for ${u.id} has level ${h.level}, expected ${want}`);
  }
  for (const [id, h] of heads) {
    if (!ids.has(id) && h.level !== 4 && /^[A-Za-z]+\d[A-Za-z0-9.]*$/.test(id)) {
      errors.push(`plan.md line ${h.line}: heading for ${id} has no unit in units.json`);
    }
  }
  return { errors, warnings };
}


function lintPlan(units, dir, opts = {}) {
  const errors = [];
  const warnings = [];
  if (!units || !Array.isArray(units.units)) return { errors: ['units.json needs a units array'], warnings };
  if (!units.goal || !String(units.goal).trim()) errors.push('plan: goal is missing');
  if (!Array.isArray(units.success_criteria) || units.success_criteria.length === 0) errors.push('plan: success_criteria is missing');
  if (units.units.length === 0) errors.push('plan: no units');
  const byId = new Map();
  for (const u of units.units) {
    if (!u || typeof u.id !== 'string' || !u.id) { errors.push('a unit has no id'); continue; }
    if (byId.has(u.id)) errors.push(`${u.id}: id is not unique`);
    byId.set(u.id, u);
  }
  const trivial = /^\s*(true|:|exit\s+0)\s*$/i;
  const placeholder = /\b(TODO|TBD|FIXME)\b|<[^>]+>/;
  const runnable = (cmd) => typeof cmd === 'string' && cmd.trim() && !trivial.test(cmd) && !placeholder.test(cmd);
  for (const u of units.units) {
    if (!u || !u.id) continue;
    const id = u.id;
    if (!['parent', 'sub'].includes(u.kind)) { errors.push(`${id}: kind must be parent or sub`); continue; }
    if (!u.goal || !String(u.goal).trim()) errors.push(`${id}: goal is missing`);
    if (!u.title || !String(u.title).trim()) errors.push(`${id}: title is missing`);
    for (const d of u.depends_on || []) {
      if (!byId.has(d)) errors.push(`${id}: depends_on ${d} does not exist`);
      if (d === id) errors.push(`${id}: depends on itself`);
    }
    const sc = Array.isArray(u.success_criteria) ? u.success_criteria : [];
    const withCheck = sc.filter((c) => c && typeof c === 'object' && typeof c.check === 'string' && c.check.trim() && !trivial.test(c.check));
    for (const c of sc) {
      if (c && typeof c.check === 'string' && /^rubric:/.test(c.check)) {
        const name = c.check.slice(7);
        if (dir && !fs.existsSync(path.join(dir, 'rubrics', `${name}.rubric.json`)) && name !== 'generic') warnings.push(`${id}: rubric ${name} not found yet`);
      }
    }
    if (u.kind === 'parent') {
      if (withCheck.length === 0) errors.push(`${id}: needs at least one success criterion with a check`);
      if (!runnable(u.done_when)) errors.push(`${id}: parent done_when is missing or not runnable`);
      if (!Array.isArray(u.children) || u.children.length === 0) errors.push(`${id}: parent has no children`);
      if (u.risk !== undefined && !RISKS.includes(u.risk)) errors.push(`${id}: risk must be low, med or high`);
      for (const c of u.children || []) {
        const child = byId.get(c);
        if (!child) errors.push(`${id}: child ${c} does not exist`);
        else {
          if (child.kind !== 'sub') errors.push(`${id}: child ${c} is not a sub`);
          if (child.parent !== id) errors.push(`${c}: parent field is ${child.parent ?? 'missing'}, expected ${id}`);
        }
        if ((u.depends_on || []).includes(c)) errors.push(`${id}: depends on its own child ${c}`);
      }
      if (u.debate !== undefined && typeof u.debate !== 'boolean') errors.push(`${id}: debate must be true or false`);
      if ((u.children || []).length > 10) errors.push(`${id}: a parent may have at most 10 children`);
    } else {
      if (!Array.isArray(u.steps) || u.steps.filter((x) => String(x).trim()).length === 0) errors.push(`${id}: steps are missing`);
      else if (u.estimate === 'L' && u.steps.length > 8) errors.push(`${id}: an L subtask may have at most 8 steps`);
      if (u.owner === 'builder' && !/existing/i.test(u.title || '') && !/\.i\d+$/.test(u.id)) {
        const dep = (u.depends_on || []).map((d) => byId.get(d)).filter(Boolean);
        const sibs = (byId.get(u.parent)?.children || []).map((c) => byId.get(c)).filter((c) => c && c !== u);
        if (sibs.some((c) => c.owner === 'test-writer') && !dep.some((d) => d.owner === 'test-writer')) warnings.push(`${id}: builder subtask does not depend on a test-writer subtask of the same parent`);
      }
      if (!runnable(u.done_when)) errors.push(`${id}: sub done_when is missing or not runnable`);
      if (withCheck.length === 0 && !runnable(u.done_when)) errors.push(`${id}: needs a success criterion with a check`);
      if (!SIZES.includes(u.estimate)) errors.push(`${id}: estimate must be S, M or L`);
      if (u.owner !== undefined && !OWNERS.includes(u.owner)) errors.push(`${id}: owner must be one of ${OWNERS.join('|')}`);
      const parent = byId.get(u.parent);
      if (!parent) errors.push(`${id}: parent ${u.parent ?? 'missing'} does not exist`);
      else {
        if (parent.kind !== 'parent') errors.push(`${id}: parent ${u.parent} is not a parent unit`);
        else if (!(parent.children || []).includes(id)) errors.push(`${id}: parent ${u.parent} does not list it as a child`);
      }
      if ((u.depends_on || []).includes(u.parent)) errors.push(`${id}: depends on its own parent`);
    }
  }
  // forbidden actions and writing rules in commands and steps
  let deployRes = [];
  if (dir) {
    try { deployRes = (JSON.parse(fs.readFileSync(path.join(dir, 'guard.json'), 'utf8')).deploy_patterns || []).map((p) => new RegExp(p, 'i')); } catch { /* none */ }
  }
  for (const u of units.units) {
    if (!u || !u.id) continue;
    const texts = [u.done_when, ...(u.steps || []), ...(Array.isArray(u.success_criteria) ? u.success_criteria.map((c) => c && c.check) : [])].filter((x) => typeof x === 'string');
    for (const t of texts) {
      for (const [re, what] of FORBIDDEN_STEP) if (re.test(t)) errors.push(`${u.id}: a step or command ${what}: ${t.slice(0, 60)}`);
      for (const re of deployRes) if (re.test(t)) errors.push(`${u.id}: a step or command deploys or publishes: ${t.slice(0, 60)}`);
    }
    for (const t of [u.title, u.goal, ...texts]) if (typeof t === 'string' && DASH.test(t)) errors.push(`${u.id}: contains an em dash or en dash (writing rules)`);
  }
  // plan.md must match units.json
  if (opts.planText !== undefined && opts.planText !== null) {
    const r = lintPlanMd(opts.planText, units);
    errors.push(...r.errors);
    warnings.push(...r.warnings);
  } else if (opts.requirePlan) {
    errors.push('plan.md is missing or empty');
  } else {
    warnings.push('plan.md was not checked (missing)');
  }
  // cycle detection on depends_on
  const color = new Map();
  const stack = [];
  const visit = (id) => {
    color.set(id, 1);
    stack.push(id);
    for (const d of (byId.get(id)?.depends_on) || []) {
      if (!byId.has(d)) continue;
      if (color.get(d) === 1) {
        errors.push(`dependency cycle: ${[...stack.slice(stack.indexOf(d)), d].join(' -> ')}`);
      } else if (!color.get(d)) visit(d);
    }
    stack.pop();
    color.set(id, 2);
  };
  for (const id of byId.keys()) if (!color.get(id)) visit(id);
  return { errors: [...new Set(errors)], warnings };
}

// ---------- state, units io ----------
function loadState(dir) {
  const s = readJson(paths(dir).state, 'state.json');
  const errs = validateState(s);
  if (errs.length) throw failure(`state.json invalid: ${errs.join('; ')}`);
  return s;
}
function saveState(dir, s) {
  const errs = validateState(s);
  if (errs.length) throw failure(`refusing to write invalid state: ${errs.join('; ')}`);
  atomicWrite(paths(dir).state, JSON.stringify(s, null, 2) + '\n');
}
function loadUnits(dir) {
  const u = readJson(paths(dir).units, 'units.json');
  if (!u || !Array.isArray(u.units)) throw failure('units.json needs a units array');
  return u;
}
function saveUnits(dir, u) {
  const errs = validateUnitsShape(u);
  if (errs.length) throw failure(`refusing to write invalid units.json: ${errs.join('; ')}`);
  atomicWrite(paths(dir).units, JSON.stringify(u, null, 2) + '\n');
}

function planHash(dir, units) {
  return planHashFrom(fs.readFileSync(paths(dir).plan), units);
}
function rubricHashes(dir) {
  const out = {};
  const P = paths(dir);
  if (!fs.existsSync(P.rubrics)) return out;
  for (const f of fs.readdirSync(P.rubrics).sort()) {
    const full = path.join(P.rubrics, f);
    if (fs.statSync(full).isFile()) out[f] = sha256(fs.readFileSync(full));
  }
  return out;
}
const tasteFile = (dir) => path.join(dir, 'taste', 'PROFILE.md');

// ---------- logs ----------
function journalAdd(dir, row) {
  const P = paths(dir);
  if (!fs.existsSync(P.journal)) fs.writeFileSync(P.journal, 'ts\tphase\tdecision\twhy\tevidence\tresult\n');
  const line = [now(), row.phase, row.decision, row.why, row.evidence, row.result].map(clean).join('\t') + '\n';
  fs.appendFileSync(P.journal, line);
  try {
    const s = JSON.parse(fs.readFileSync(P.state, 'utf8'));
    const rep = path.join(dir, `longhaul-${s.session}-report.md`);
    if (fs.existsSync(rep)) fs.appendFileSync(rep, `- ${now()} ${clean(row.phase)}: ${clean(row.decision)} (${clean(row.result) || 'n/a'})\n`);
    if (s.dashboard && s.dashboard.enabled) {
      fs.appendFileSync(path.join(dir, 'outbox.ndjson'), JSON.stringify({ ts: now(), type: clean(row.phase), decision: clean(row.decision), result: clean(row.result), status: s.status }) + '\n');
    }
  } catch { /* report log and outbox are best effort */ }
}
function decisionAdd(dir, d) {
  const P = paths(dir);
  if (!fs.existsSync(P.decisions)) fs.writeFileSync(P.decisions, 'ts\tclass\tdecision\tdefault_taken\treversible\tevidence\tstatus\n');
  fs.appendFileSync(P.decisions, [now(), d.class, d.decision, d.default_taken, d.reversible, d.evidence, d.status].map(clean).join('\t') + '\n');
}
function readTsv(file) {
  if (!fs.existsSync(file)) return [];
  const lines = fs.readFileSync(file, 'utf8').split('\n').filter(Boolean);
  if (lines.length === 0) return [];
  const head = lines[0].split('\t');
  return lines.slice(1).map((l) => {
    const c = l.split('\t');
    const o = {};
    head.forEach((h, i) => { o[h] = c[i] ?? ''; });
    return o;
  });
}

// ---------- unit graph ----------
const byIdMap = (units) => new Map(units.units.map((u) => [u.id, u]));
// One escalation try is allowed beyond max_attempts (see loop.md), only after `unit escalate`.
const attemptCap = (u) => u.max_attempts + (u.escalated ? 1 : 0);
const isPassed = (u) =>!!u && u.status === 'passed' && u.verified && u.verified.exit === 0;

function readiness(units, u) {
  const m = byIdMap(units);
  if (!['pending', 'active', 'failed'].includes(u.status)) return { ready: false, reason: `status is ${u.status}` };
  if (u.status === 'failed' && u.attempts >= attemptCap(u)) return { ready: false, reason: 'retry cap reached' };
  const unmet = (u.depends_on || []).filter((d) => !isPassed(m.get(d)));
  if (unmet.length) return { ready: false, reason: `waiting for ${unmet.join(', ')}` };
  if (u.kind === 'sub') {
    const p = m.get(u.parent);
    const punmet = p ? (p.depends_on || []).filter((d) => !isPassed(m.get(d))) : [];
    if (punmet.length) return { ready: false, reason: `parent ${u.parent} waits for ${punmet.join(', ')}` };
  } else {
    const open = (u.children || []).filter((c) => !isPassed(m.get(c)));
    if (open.length) return { ready: false, reason: `children not passed: ${open.join(', ')}` };
  }
  return { ready: true, reason: '' };
}

function pickNext(units) {
  const act = units.units.find((u) => u.status === 'active' && readiness(units, u).ready);
  const pick = act || units.units.find((u) => readiness(units, u).ready);
  if (!pick) return null;
  let action = pick.kind === 'parent' ? 'parent-close' : 'start';
  if (pick.status === 'active') action = pick.kind === 'parent' ? 'parent-close' : 'continue';
  if (pick.status === 'failed') action = 'retry';
  return { id: pick.id, kind: pick.kind, action, title: pick.title, attempts: pick.attempts };
}

// ---------- running checks ----------
function repoCwd() {
  return path.resolve(process.env.LONGHAUL_REPO_CWD || process.cwd());
}
function runCheck(cmd, cwd, timeoutSec) {
  const r = spawnSync(cmd, {
    shell: true, cwd, encoding: 'utf8', timeout: timeoutSec * 1000,
    maxBuffer: 50 * 1024 * 1024, windowsHide: true,
  });
  const timedOut = !!(r.error && r.error.code === 'ETIMEDOUT');
  const exit = timedOut ? 124 : typeof r.status === 'number' ? r.status : r.signal ? 128 : 1;
  let out = r.stdout || '';
  if (r.stderr) out += (out ? '\n' : '') + '--- stderr ---\n' + r.stderr;
  if (r.error && !timedOut) out += `\n[spawn error] ${r.error.message}`;
  if (timedOut) out += `\n[timed out after ${timeoutSec}s]`;
  return { exit, out, timedOut };
}
function nextEvidenceN(dir, id) {
  const P = paths(dir);
  fs.mkdirSync(P.evidence, { recursive: true });
  const re = new RegExp('^' + id.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '-(\\d+)\\.txt$');
  let max = 0;
  for (const f of fs.readdirSync(P.evidence)) {
    const m = re.exec(f);
    if (m) max = Math.max(max, Number(m[1]));
  }
  return max + 1;
}
function writeEvidence(dir, id, cmd, res) {
  const n = nextEvidenceN(dir, id);
  const rel = `evidence/${id}-${n}.txt`;
  const body = `# cmd: ${cmd}\n# exit: ${res.exit}\n# ts: ${now()}\n\n${res.out.slice(0, 1_000_000)}\n`;
  fs.writeFileSync(path.join(dir, rel), body);
  return rel;
}
const errorHash = (text) => sha256(String(text).replace(/\d+/g, '#').replace(/\s+/g, ' ').trim());
function noteFailure(u, text) {
  const h = errorHash(text);
  u.error_streak = u.last_error_hash === h ? (u.error_streak || 1) + 1 : 1;
  u.last_error_hash = h;
}
function timeoutOf(flags) {
  const t = Number(flags.timeout || process.env.LONGHAUL_VERIFY_TIMEOUT || 600);
  if (!(t > 0)) throw usage('--timeout must be a positive number of seconds');
  return t;
}

// ---------- debate helpers ----------
function frontMatter(file) {
  if (!fs.existsSync(file)) return null;
  const m = /^---\r?\n([\s\S]*?)\r?\n---/.exec(fs.readFileSync(file, 'utf8'));
  if (!m) return null;
  const o = {};
  for (const l of m[1].split(/\r?\n/)) {
    const i = l.indexOf(':');
    if (i > 0) o[l.slice(0, i).trim()] = l.slice(i + 1).trim();
  }
  return o;
}
const debateFile = (dir, id) => path.join(paths(dir).debates, `${id}.json`);
const verdictFile = (dir, id) => path.join(paths(dir).debates, `${id}-verdict.md`);

// ---------- message counter ----------
function msgRecord(state, n, cap) {
  const t = Date.now();
  const ws = state.messages.window_start ? Date.parse(state.messages.window_start) : 0;
  if (!ws || t - ws >= 3600_000) {
    state.messages.window_start = now();
    state.messages.count = 0;
  }
  const limit = cap ?? state.budget.max_messages_per_hour;
  if (limit != null && state.messages.count + n > limit) return { ok: false, count: state.messages.count, cap: limit };
  state.messages.count += n;
  return { ok: true, count: state.messages.count, cap: limit };
}

// ---------- output ----------
const out = (s = '') => process.stdout.write(s + '\n');
const need = (flags, k) => {
  if (flags[k] === undefined || flags[k] === true || flags[k] === '') throw usage(`missing --${k}`);
  return String(flags[k]);
};
const bool = (v, d = true) => (v === undefined ? d : !(String(v).toLowerCase() === 'false' || v === '0'));

// ---------- commands ----------
function resumeDefaults(sessionId) {
  return { session_id: sessionId || '', cwd: repoCwd(), claude_path: 'claude', permission_mode: 'auto', model: '', settings: '', max_budget_usd: null, prompt: '', extra_args: [], env: {} };
}

function cmdInit(flags) {
  const repo = need(flags, 'repo');
  const session = need(flags, 'session');
  const dir = resolveRunDir(flags, true);
  const P = paths(dir);
  if (fs.existsSync(P.state)) throw failure(`already initialised: ${dir}`);
  for (const d of ['rubrics', 'debates', 'lanes', 'evidence', 'inbox', 'taste']) fs.mkdirSync(path.join(dir, d), { recursive: true });
  let state;
  try { state = JSON.parse(fs.readFileSync(path.join(TEMPLATES, 'state.json'), 'utf8')); } catch { state = null; }
  if (!state) state = JSON.parse('{"version":1,"session":"","repo":"","created":"","status":"intake","autonomy":"local","autonomy_cap_reason":"","charter_sha256":"","plan_sha256":"","rubric_hashes":{},"taste_sha256":"","heartbeat_minutes":15,"budget":{"wall_clock_minutes":null,"max_usd":null,"max_units":null,"max_messages_per_hour":60},"quiet_hours":null,"morning_deadline":null,"models":{"lead":"","builder":"","reviewers":"","debaters":"sonnet","judges":""},"debate":{"enabled":true,"max_rounds":3,"max_improve_cycles":1,"mode":"relay"},"teams":{"enabled":false},"dashboard":{"enabled":false,"kind":"none"},"toolchain":[],"design":{"lanes":[],"round":0,"phase":""},"messages":{"count":0,"window_start":""},"last_green_commit":"","stale_lock":null,"session_id":""}');
  state.session = session;
  state.repo = repo;
  state.created = now();
  if (flags.autonomy) {
    if (!AUTONOMY.includes(flags.autonomy)) throw usage(`--autonomy must be one of ${AUTONOMY.join('|')}`);
    state.autonomy = flags.autonomy;
  }
  if (flags['heartbeat-minutes']) {
    const n = Number(flags['heartbeat-minutes']);
    if (!(n > 0)) throw usage('--heartbeat-minutes must be positive');
    state.heartbeat_minutes = n;
  }
  saveState(dir, state);
  atomicWrite(P.units, JSON.stringify({ version: 1, goal: '', success_criteria: [], units: [] }, null, 2) + '\n');
  atomicWrite(P.parked, '[]\n');
  fs.writeFileSync(P.journal, 'ts\tphase\tdecision\twhy\tevidence\tresult\n');
  fs.writeFileSync(P.decisions, 'ts\tclass\tdecision\tdefault_taken\treversible\tevidence\tstatus\n');
  let guard;
  try { guard = JSON.parse(fs.readFileSync(path.join(TEMPLATES, 'guard.json'), 'utf8')); } catch { guard = { version: 1, default_branches: ['main', 'master'] }; }
  guard.autonomy = state.autonomy;
  guard.repo_root = repoCwd();
  atomicWrite(P.guard, JSON.stringify(guard, null, 2) + '\n');
  const sid = flags['claude-session-id'] && flags['claude-session-id'] !== true ? String(flags['claude-session-id']) : '';
  if (sid) { state.session_id = sid; saveState(dir, state); }
  atomicWrite(path.join(dir, 'resume.json'), JSON.stringify(resumeDefaults(sid), null, 2) + '\n');
  const generic = path.join(TEMPLATES, 'rubric-generic.md');
  if (fs.existsSync(generic)) fs.copyFileSync(generic, path.join(P.rubrics, 'generic.md'));
  fs.writeFileSync(path.join(dir, `longhaul-${session}-report.md`),
    `# Longhaul report: ${session}\n\n## Report\n\n(not written yet)\n\n## Where to continue\n\n(not written yet)\n\n## Rubrics\n\n(none yet)\n\n## Logs\n\n`);
  if (!process.env.LONGHAUL_RUN && !flags.run) {
    try { fs.writeFileSync(path.join(home(), safeName(repo), 'CURRENT'), session); } catch { /* optional pointer */ }
  }
  journalAdd(dir, { phase: 'start', decision: 'init', why: `run directory created for ${repo}/${session}`, evidence: dir, result: 'ok' });
  out(dir);
}

function cmdStatus(dir, flags) {
  const s = loadState(dir);
  const P = paths(dir);
  let counts = {};
  let current = '';
  try {
    const u = loadUnits(dir);
    for (const x of u.units) counts[x.status] = (counts[x.status] || 0) + 1;
    const a = u.units.find((x) => x.status === 'active');
    current = a ? a.id : '';
  } catch { counts = { error: 1 }; }
  let parkedOpen = 0;
  try { parkedOpen = JSON.parse(fs.readFileSync(P.parked, 'utf8')).filter((q) => q.status === 'open').length; } catch { /* ignore */ }
  const info = {
    session: s.session, repo: s.repo, status: s.status, autonomy: s.autonomy, units: counts,
    current_unit: current, parked_open: parkedOpen, stop_file: fs.existsSync(P.stop),
    charter_frozen: !!s.charter_sha256, plan_frozen: !!s.plan_sha256, run_dir: dir,
  };
  if (flags.json) out(JSON.stringify(info, null, 2));
  else {
    out(`session ${info.session} (${info.repo}) status ${info.status} autonomy ${info.autonomy}`);
    out(`units: ${JSON.stringify(counts)} current: ${current || 'none'} parked open: ${parkedOpen} STOP: ${info.stop_file}`);
    out(`charter frozen: ${info.charter_frozen} plan frozen: ${info.plan_frozen}`);
    out(`run dir: ${dir}`);
  }
}

function planTextOf(dir) {
  const f = paths(dir).plan;
  try { const t = fs.readFileSync(f, 'utf8'); return t.trim() ? t : null; } catch { return null; }
}

function cmdPlanLint(dir, flags) {
  const units = loadUnits(dir);
  const { errors, warnings } = lintPlan(units, dir, { planText: planTextOf(dir) });
  if (flags.json) out(JSON.stringify({ ok: errors.length === 0, errors, warnings }, null, 2));
  else {
    for (const w of warnings) out(`warn: ${w}`);
    for (const e of errors) out(`error: ${e}`);
    out(errors.length ? `plan-lint failed: ${errors.length} error(s)` : 'plan-lint passed');
  }
  if (errors.length) throw new Failure('');
}

function cmdCharterFreeze(dir, flags) {
  return withLock(dir, () => {
    const P = paths(dir);
    if (!fs.existsSync(P.charter)) throw failure('charter.md does not exist');
    const s = loadState(dir);
    const b = s.budget || {};
    if (b.wall_clock_minutes == null && b.max_usd == null && b.max_units == null && !flags['accept-no-budget']) {
      throw failure('no budget cap is set (wall_clock_minutes, max_usd and max_units are all null): set one with config set budget.wall_clock_minutes <n>, or confirm with the user and pass --accept-no-budget');
    }
    const h = sha256(fs.readFileSync(P.charter));
    if (s.charter_sha256 && s.charter_sha256 !== h) {
      if (!flags.force || !flags.reason || flags.reason === true) throw failure('charter changed since it was frozen; refusing to re-freeze (needs --force --reason)');
      decisionAdd(dir, { class: 'user_challenge', decision: 'charter re-frozen', default_taken: '', reversible: 'false', evidence: clean(flags.reason), status: 'closed' });
    }
    s.charter_sha256 = h;
    if (s.status === 'intake') s.status = 'planning';
    if (b.wall_clock_minutes == null && b.max_usd == null && b.max_units == null) {
      decisionAdd(dir, { class: 'user_challenge', decision: 'run has no wall clock, dollar or unit cap', default_taken: 'user confirmed no cap', reversible: 'true', evidence: 'charter-freeze --accept-no-budget', status: 'confirmed' });
    }
    saveState(dir, s);
    syncGuardAutonomy(dir, s);
    journalAdd(dir, { phase: 'intake', decision: 'charter-freeze', why: 'charter frozen', evidence: h, result: 'ok' });
    out(`charter frozen ${h}`);
  });
}

function cmdPlanFreeze(dir) {
  return withLock(dir, () => {
    const P = paths(dir);
    const s = loadState(dir);
    if (!s.charter_sha256) throw failure('freeze the charter first (charter-freeze)');
    if (s.plan_sha256) throw failure('plan is already frozen; use replan');
    if (!fs.existsSync(P.plan) || fs.statSync(P.plan).size === 0) throw failure('plan.md is missing or empty');
    const units = loadUnits(dir);
    const { errors } = lintPlan(units, dir, { planText: planTextOf(dir), requirePlan: true });
    if (errors.length) throw failure(`plan-lint failed: ${errors.join('; ')}`);
    s.plan_sha256 = planHash(dir, units);
    s.rubric_hashes = rubricHashes(dir);
    if (fs.existsSync(tasteFile(dir))) s.taste_sha256 = sha256(fs.readFileSync(tasteFile(dir)));
    if (['intake', 'planning', 'plan_review'].includes(s.status)) s.status = 'ready';
    saveState(dir, s);
    journalAdd(dir, { phase: 'plan', decision: 'plan-freeze', why: 'plan lint passed, hashes recorded', evidence: s.plan_sha256, result: 'ok' });
    out(`plan frozen ${s.plan_sha256}; status ${s.status}`);
  });
}

function cmdHashCheck(dir) {
  const s = loadState(dir);
  const P = paths(dir);
  const changed = [];
  if (s.charter_sha256) {
    if (!fs.existsSync(P.charter)) changed.push('charter.md missing');
    else if (sha256(fs.readFileSync(P.charter)) !== s.charter_sha256) changed.push('charter.md changed');
  } else out('note: charter not frozen yet');
  if (s.plan_sha256) {
    try {
      if (planHash(dir, loadUnits(dir)) !== s.plan_sha256) changed.push('plan changed (plan.md or unit definitions in units.json)');
    } catch (e) { changed.push(`plan unreadable: ${e.message}`); }
    const now_ = rubricHashes(dir);
    for (const [f, h] of Object.entries(s.rubric_hashes || {})) {
      if (!(f in now_)) changed.push(`rubric ${f} missing`);
      else if (now_[f] !== h) changed.push(`rubric ${f} changed`);
    }
    for (const f of Object.keys(now_)) if (!(f in (s.rubric_hashes || {}))) changed.push(`rubric ${f} added after freeze`);
    if (s.taste_sha256) {
      if (!fs.existsSync(tasteFile(dir)) || sha256(fs.readFileSync(tasteFile(dir))) !== s.taste_sha256) changed.push('taste.md changed');
    }
  } else out('note: plan not frozen yet');
  if (changed.length) {
    for (const c of changed) out(`CHANGED: ${c}`);
    throw new Failure('');
  }
  out('hash-check ok');
}

// Model tier policy (references/roles.md): key units get the strongest model, easy ones the cheap one,
// everything else the default. A unit is key only when the planner set key: true.
function suggestModel(units, u, s) {
  const m = (s && s.models) || {};
  if (u.key === true) return m.key || 'fable';
  const parent = u.kind === 'sub' ? units.units.find((x) => x.id === u.parent) : u;
  const easyOwner = ['scribe', 'researcher', 'verifier'].includes(u.owner);
  const easySmall = u.kind === 'sub' && u.estimate === 'S' && parent && parent.risk === 'low';
  if (easyOwner || easySmall) return m.easy || 'sonnet';
  return m.builder || 'opus';
}

function cmdNext(dir, flags) {
  const units = loadUnits(dir);
  const n = pickNext(units);
  if (n) {
    let st = null;
    try { st = loadState(dir); } catch { /* no state yet */ }
    n.model = suggestModel(units, findUnit(units, n.id), st);
  }
  if (!n) {
    const allDone = units.units.length > 0 && units.units.every((u) => isPassed(u));
    const unfinished = units.units.filter((u) => !isPassed(u));
    const reason = allDone ? 'all_done' : unfinished.length ? 'waiting' : 'empty';
    if (flags.json) out(JSON.stringify({ next: null, reason, unfinished: unfinished.map((u) => `${u.id}:${u.status}`) }));
    else out(`none\t${reason}${unfinished.length ? '\t' + unfinished.map((u) => `${u.id}:${u.status}`).join(',') : ''}`);
    return;
  }
  if (flags.json) out(JSON.stringify(n));
  else if (flags.card) out(nextCard(dir, units, n));
  else out(`${n.id}\t${n.kind}\t${n.action}\t${n.title}`);
}

// The step card from references/state.md: everything a resumed lead needs to act on one unit.
function nextCard(dir, units, n) {
  const u = findUnit(units, n.id);
  let branch = '';
  try {
    const r = spawnSync('git', ['rev-parse', '--abbrev-ref', 'HEAD'], { cwd: repoCwd(), encoding: 'utf8', timeout: 5000, windowsHide: true });
    if (r.status === 0) branch = r.stdout.trim();
  } catch { /* no git */ }
  let green = '';
  try { green = loadState(dir).last_green_commit || ''; } catch { /* ignore */ }
  const who = [u.kind === 'sub' ? `parent ${u.parent}` : '', `kind ${u.kind}`, u.owner ? `owner ${u.owner}` : '', u.estimate ? `estimate ${u.estimate}` : ''].filter(Boolean).join(', ');
  return [
    `unit:        ${u.id}  (${who})  action ${n.action}`,
    `goal:        ${u.goal}`,
    `inputs:      ${(u.steps || []).length ? u.steps.join(' | ') : (u.children || []).join(', ') || 'none'}`,
    `done_when:   ${u.done_when}`,
    `model:       ${n.model || 'opus'} (suggested, see references/roles.md)`,
    'probe:     run done_when first; if it already exits 0 on this tree, record it with unit verify and move on',
    `attempt:     ${Math.min(u.attempts + 1, attemptCap(u))} of ${attemptCap(u)}`,
    'idempotency: re-running this unit on a tree where done_when passes changes nothing',
    'if stuck:    retry ladder in references/loop.md, then park with a default',
    `branch:      ${branch || 'unknown'}   last green: ${green || 'none recorded'}`,
  ].join('\n');
}

function findUnit(units, id) {
  const u = units.units.find((x) => x.id === id);
  if (!u) throw failure(`no unit ${id}`);
  return u;
}

function cmdUnit(dir, pos, flags) {
  const sub = pos[0];
  const id = pos[1];
  if (!['start', 'verify', 'fail', 'park', 'escalate', 'add-fix'].includes(sub)) throw usage('unit needs start|verify|fail|park|escalate|add-fix <id>');
  if (!id) throw usage('unit needs an id');
  if (sub === 'escalate') {
    return withLock(dir, () => {
      const units = loadUnits(dir);
      const u = findUnit(units, id);
      if (u.status !== 'failed' || u.attempts < u.max_attempts) throw failure(`${id} can only be escalated after it failed ${u.max_attempts} times (status ${u.status}, attempts ${u.attempts})`);
      if (u.escalated) throw failure(`${id} was already escalated once: park it`);
      u.escalated = true;
      saveUnits(dir, units);
      journalAdd(dir, { phase: 'escalation', decision: `escalate ${id}`, why: flags.reason && flags.reason !== true ? flags.reason : 'one extra try with a peer or a stronger model', evidence: '', result: `attempt ${u.attempts + 1} of ${attemptCap(u)}` });
      out(`${id} escalated: one more attempt allowed (${u.attempts}/${attemptCap(u)} used)`);
    });
  }
  if (sub === 'add-fix') return cmdAddFix(dir, id, flags);
  if (sub === 'start') {
    return withLock(dir, () => {
      const s = loadState(dir);
      if (!['ready', 'running'].includes(s.status)) throw failure(`cannot start a unit while run status is ${s.status} (need ready or running)`);
      if (fs.existsSync(paths(dir).stop)) throw failure('STOP file present');
      const units = loadUnits(dir);
      const u = findUnit(units, id);
      const r = readiness(units, u);
      if (!r.ready) throw failure(`${id} is not ready: ${r.reason}`);
      u.status = 'active';
      saveUnits(dir, units);
      if (s.status === 'ready') {
        s.status = 'running';
        s.started = s.started || now();
        saveState(dir, s);
      }
      journalAdd(dir, { phase: 'unit', decision: `start ${id}`, why: u.title, evidence: '', result: 'active' });
      out(`${id} active`);
    });
  }
  if (sub === 'verify') {
    const units0 = loadUnits(dir);
    const u0 = findUnit(units0, id);
    if (u0.kind === 'parent') throw failure(`${id} is a parent: use parent-close ${id}`);
    if (!u0.done_when || !String(u0.done_when).trim()) throw failure(`${id} has no done_when`);
    if (['parked', 'blocked'].includes(u0.status)) throw failure(`${id} is ${u0.status}`);
    const res = runCheck(u0.done_when, repoCwd(), timeoutOf(flags));
    return withLock(dir, () => {
      const units = loadUnits(dir);
      const u = findUnit(units, id);
      const evidence = writeEvidence(dir, id, u.done_when, res);
      u.verified = { cmd: u.done_when, exit: res.exit, output_sha256: sha256(res.out), ts: now(), evidence };
      if (res.exit === 0) {
        u.status = 'passed';
        u.error_streak = 0;
        u.last_error_hash = '';
      } else {
        u.status = 'failed';
        u.attempts += 1;
        noteFailure(u, res.out || `exit ${res.exit}`);
      }
      saveUnits(dir, units);
      journalAdd(dir, { phase: 'verify', decision: `unit ${id}`, why: u.done_when, evidence, result: res.exit === 0 ? 'pass' : `fail exit ${res.exit}` });
      out(`${id} ${res.exit === 0 ? 'passed' : 'failed'} (exit ${res.exit}) evidence ${evidence}`);
      if (res.exit !== 0) {
        out(res.out.split('\n').slice(-15).join('\n'));
        throw new Failure('');
      }
    });
  }
  if (sub === 'fail') {
    return withLock(dir, () => {
      const units = loadUnits(dir);
      const u = findUnit(units, id);
      u.status = 'failed';
      u.attempts += 1;
      noteFailure(u, flags.error && flags.error !== true ? flags.error : `manual fail ${id}`);
      u.verified = null;
      saveUnits(dir, units);
      journalAdd(dir, { phase: 'unit', decision: `fail ${id}`, why: flags.error && flags.error !== true ? flags.error : 'marked failed', evidence: '', result: `attempt ${u.attempts}/${attemptCap(u)}` });
      out(`${id} failed, attempt ${u.attempts}/${attemptCap(u)}${u.attempts >= attemptCap(u) ? (u.escalated ? ' (escalation used: park it)' : ' (retry cap reached: escalate once with unit escalate, or park it)') : ''}`);
    });
  }
  // park
  return withLock(dir, () => {
    const units = loadUnits(dir);
    const u = findUnit(units, id);
    u.status = 'parked';
    saveUnits(dir, units);
    journalAdd(dir, { phase: 'unit', decision: `park ${id}`, why: flags.reason && flags.reason !== true ? flags.reason : 'parked', evidence: '', result: 'parked' });
    out(`${id} parked`);
  });
}

// Append one line to the "## Replan log" section of plan.md text.
function appendReplanLog(text, line) {
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  const i = lines.findIndex((l) => /^## Replan log\s*$/.test(l));
  if (i < 0) return text.replace(/\n*$/, '\n') + `\n## Replan log\n${line}\n`;
  let end = lines.length;
  for (let k = i + 1; k < lines.length; k++) if (/^## /.test(lines[k])) { end = k; break; }
  const body = lines.slice(i + 1, end).filter((l) => !/^\(empty/i.test(l.trim()));
  while (body.length && !body[body.length - 1].trim()) body.pop();
  const head = lines.slice(0, i + 1);
  const tail = lines.slice(end);
  return [...head, ...body, line, ...(tail.length ? ['', ...tail] : [''])].join('\n');
}

// Add a fix subtask under a frozen plan (a small logged replan). Used after a debate or review finding.
function cmdAddFix(dir, parentId, flags) {
  const reason = need(flags, 'reason');
  const title = need(flags, 'title');
  const goal = need(flags, 'goal');
  const doneWhen = need(flags, 'done-when');
  return withLock(dir, () => {
    const P = paths(dir);
    const s = loadState(dir);
    if (!s.plan_sha256) throw failure('plan is not frozen yet; add the subtask to units.json and plan.md directly');
    const units = loadUnits(dir);
    const p = findUnit(units, parentId);
    if (p.kind !== 'parent') throw failure(`${parentId} is not a parent`);
    if (isPassed(p)) throw failure(`${parentId} already passed: reopen it with replan, not add-fix`);
    const taken = (p.children || []).map((c) => /\.i(\d+)$/.exec(c)).filter(Boolean).map((m) => Number(m[1]));
    const id = `${parentId}.i${(taken.length ? Math.max(...taken) : 0) + 1}`;
    const steps = flags.steps && flags.steps !== true
      ? String(flags.steps).split('|').map((x) => x.trim()).filter(Boolean)
      : ['Write or extend a check that fails because of the finding.', 'Make the smallest change that makes the check pass.', 'Run the style gate and the unit check.'];
    const owner = flags.owner && flags.owner !== true ? flags.owner : 'builder';
    const estimate = flags.estimate && flags.estimate !== true ? flags.estimate : 'S';
    const check = flags.check && flags.check !== true ? flags.check : doneWhen;
    const unit = {
      id, kind: 'sub', parent: parentId, title, goal, steps, depends_on: [], done_when: doneWhen, owner, estimate,
      success_criteria: [{ text: goal, check }], status: 'pending', attempts: 0, max_attempts: 3, verified: null,
    };
    const next = { ...units, units: [...units.units, unit] };
    p.children = [...(p.children || []), id];
    const block = [
      `##### ${id}: ${title}`, `Goal: ${goal}`, `Owner: ${owner}`, `Estimate: ${estimate}`, 'Depends on: none', 'Steps:',
      ...steps.map((x, i) => `${i + 1}. ${x}`), 'Success criteria:', `- ${goal} | check: ${check}`, `Done when: ${doneWhen}`,
      'Expected red before work: yes', `Added by: unit add-fix on ${now().slice(0, 10)}. Reason: ${clean(reason)}`, '',
    ];
    const lines = fs.readFileSync(P.plan, 'utf8').replace(/\r\n/g, '\n').split('\n');
    const at = lines.findIndex((l) => l.startsWith(`### ${parentId}:`));
    if (at < 0) throw failure(`plan.md has no heading "### ${parentId}:"`);
    let end = lines.length;
    for (let k = at + 1; k < lines.length; k++) if (/^##(#)? /.test(lines[k])) { end = k; break; }
    while (end > at + 1 && !lines[end - 1].trim()) end--;
    lines.splice(end, 0, '', ...block.slice(0, -1));
    const logLine = `- ${now().slice(0, 10)} add-fix ${id} under ${parentId}: ${clean(reason)}`;
    const planText = appendReplanLog(lines.join('\n'), logLine);
    const { errors } = lintPlan(next, dir, { planText, requirePlan: true });
    if (errors.length) throw failure(`plan-lint failed with the new subtask: ${errors.join('; ')}`);
    const before = s.plan_sha256;
    atomicWrite(P.plan, planText);
    saveUnits(dir, next);
    s.plan_sha256 = planHash(dir, loadUnits(dir));
    saveState(dir, s);
    decisionAdd(dir, { class: 'mechanical', decision: `fix subtask ${id} added under ${parentId}: ${reason}`, default_taken: 'none', reversible: 'true', evidence: `plan ${before.slice(0, 12)} to ${s.plan_sha256.slice(0, 12)}; undo: lh replan to drop ${id} while it is pending`, status: 'accepted' });
    journalAdd(dir, { phase: 'replan', decision: `add-fix ${id}`, why: reason, evidence: s.plan_sha256, result: 'ok' });
    out(`${id} added under ${parentId}; plan hash ${s.plan_sha256}`);
  });
}

function cmdParentClose(dir, pos, flags) {
  const id = pos[0];
  if (!id) throw usage('parent-close needs an id');
  const units0 = loadUnits(dir);
  const p0 = findUnit(units0, id);
  if (p0.kind !== 'parent') throw failure(`${id} is not a parent`);
  const m = byIdMap(units0);
  const open = (p0.children || []).filter((c) => !isPassed(m.get(c)));
  const problems = [];
  if (open.length) problems.push(`children not passed: ${open.join(', ')}`);
  if (p0.debate === true) {
    const fm = frontMatter(verdictFile(dir, id));
    if (!fm) problems.push(`debate verdict missing: debates/${id}-verdict.md`);
    else if (fm.status !== 'closed') problems.push(`debate verdict status is ${fm.status || 'unset'}, need closed`);
    else if (fm.mode === 'off') problems.push('a mode off verdict is only valid for a parent with debate false');
  } else {
    // debate false: a skip verdict (mode off, closed) is accepted, an unfinished one is not
    const fm = frontMatter(verdictFile(dir, id));
    if (fm && fm.status && fm.status !== 'closed') problems.push(`debate verdict status is ${fm.status}, need closed or no verdict`);
  }
  if (problems.length) {
    for (const p of problems) out(`cannot close ${id}: ${p}`);
    throw new Failure('');
  }
  const res = runCheck(p0.done_when, repoCwd(), timeoutOf(flags));
  return withLock(dir, () => {
    const units = loadUnits(dir);
    const p = findUnit(units, id);
    const evidence = writeEvidence(dir, id, p.done_when, res);
    p.verified = { cmd: p.done_when, exit: res.exit, output_sha256: sha256(res.out), ts: now(), evidence };
    if (res.exit === 0) {
      p.status = 'passed';
      p.error_streak = 0;
    } else {
      p.status = 'failed';
      p.attempts += 1;
      noteFailure(p, res.out || `exit ${res.exit}`);
    }
    saveUnits(dir, units);
    journalAdd(dir, { phase: 'parent-close', decision: id, why: p.done_when, evidence, result: res.exit === 0 ? 'pass' : `fail exit ${res.exit}` });
    out(`${id} ${res.exit === 0 ? 'passed' : 'failed'} (exit ${res.exit}) evidence ${evidence}`);
    if (res.exit !== 0) throw new Failure('');
  });
}

function cmdJournal(dir, pos, flags) {
  if (pos[0] !== 'add') throw usage('journal add ...');
  return withLock(dir, () => {
    journalAdd(dir, { phase: need(flags, 'phase'), decision: need(flags, 'decision'), why: need(flags, 'why'), evidence: flags.evidence === true ? '' : flags.evidence, result: flags.result === true ? '' : flags.result });
    out('journal row added');
  });
}

function cmdDecision(dir, pos, flags) {
  if (pos[0] !== 'add') throw usage('decision add ...');
  const cls = need(flags, 'class');
  if (!DECISION_CLASSES.includes(cls)) throw usage(`--class must be one of ${DECISION_CLASSES.join('|')}`);
  if (flags.status && flags.status !== true && !DECISION_STATUS.includes(flags.status)) throw usage(`--status must be one of ${DECISION_STATUS.join('|')}`);
  return withLock(dir, () => {
    decisionAdd(dir, {
      class: cls, decision: need(flags, 'decision'),
      default_taken: flags['default-taken'] === true ? '' : flags['default-taken'],
      reversible: String(bool(flags.reversible, true)),
      evidence: flags.evidence === true ? '' : flags.evidence,
      status: flags.status === true || !flags.status ? 'taken' : flags.status,
    });
    if (!bool(flags.reversible, true) && cls !== 'user_challenge') out('warn: irreversible choices should be parked (park add), not decided');
    out('decision row added');
  });
}

function cmdPark(dir, pos, flags) {
  const sub = pos[0];
  const P = paths(dir);
  if (sub === 'add') {
    return withLock(dir, () => {
      const list = JSON.parse(fs.readFileSync(P.parked, 'utf8'));
      const n = list.reduce((a, q) => Math.max(a, Number(String(q.id).replace(/\D/g, '')) || 0), 0) + 1;
      const csv = (v) => (v && v !== true ? String(v).split(',').map((x) => x.trim()).filter(Boolean) : []);
      const entry = {
        id: `Q${n}`, ts: now(), class: flags.class && flags.class !== true ? flags.class : 'user_challenge',
        question: need(flags, 'question'),
        default_taken: flags['default-taken'] === true ? '' : flags['default-taken'] || '',
        reversible: bool(flags.reversible, true),
        blocks: csv(flags.blocks), not_blocked: csv(flags['not-blocked']),
        if_nobody_answers: flags['if-nobody-answers'] === true ? '' : flags['if-nobody-answers'] || '',
        suggested_answer: flags['suggested-answer'] === true ? '' : flags['suggested-answer'] || '',
        status: 'open',
      };
      list.push(entry);
      atomicWrite(P.parked, JSON.stringify(list, null, 2) + '\n');
      if (entry.blocks.length) {
        const units = loadUnits(dir);
        for (const b of entry.blocks) {
          const u = units.units.find((x) => x.id === b);
          if (u && u.status === 'pending') u.status = 'blocked';
        }
        saveUnits(dir, units);
      }
      fs.appendFileSync(P.needs, `- ${entry.ts} ${entry.id}: ${clean(entry.question)} (default taken: ${clean(entry.default_taken) || 'none'}; blocks: ${entry.blocks.join(',') || 'nothing'})\n`);
      journalAdd(dir, { phase: 'park', decision: `${entry.id} ${entry.question}`, why: `default: ${entry.default_taken}`, evidence: '', result: 'open' });
      out(entry.id);
    });
  }
  if (sub === 'answer') {
    const id = pos[1];
    if (!id) throw usage('park answer <id>');
    return withLock(dir, () => {
      const list = JSON.parse(fs.readFileSync(P.parked, 'utf8'));
      const q = list.find((x) => x.id === id);
      if (!q) throw failure(`no parked question ${id}`);
      q.status = 'answered';
      q.answer = flags.answer && flags.answer !== true ? flags.answer : '';
      q.answered_ts = now();
      atomicWrite(P.parked, JSON.stringify(list, null, 2) + '\n');
      const stillBlocked = new Set(list.filter((x) => x.status === 'open').flatMap((x) => x.blocks || []));
      const units = loadUnits(dir);
      for (const b of q.blocks || []) {
        const u = units.units.find((x) => x.id === b);
        if (u && u.status === 'blocked' && !stillBlocked.has(b)) u.status = 'pending';
      }
      saveUnits(dir, units);
      journalAdd(dir, { phase: 'park', decision: `answer ${id}`, why: q.answer, evidence: '', result: 'answered' });
      out(`${id} answered`);
    });
  }
  throw usage('park add|answer');
}

const spentOf = (s) => (s.usage && Number.isFinite(Number(s.usage.usd)) ? Number(s.usage.usd) : s.spent_usd || 0);

function cmdBudget(dir, flags) {
  const run = () => {
    const s = loadState(dir);
    if (flags['add-usd'] && flags['add-usd'] !== true) {
      const n = Number(flags['add-usd']);
      if (!(n >= 0)) throw usage('--add-usd needs a number');
      s.usage = { ...(s.usage || {}), usd: Math.round(((spentOf(s)) + n) * 1e6) / 1e6 };
    }
    const b = s.budget;
    const breaches = [];
    const minutes = (Date.now() - Date.parse(s.started || s.created)) / 60000;
    if (b.wall_clock_minutes != null && minutes >= b.wall_clock_minutes) breaches.push(`wall clock ${minutes.toFixed(1)} of ${b.wall_clock_minutes} minutes`);
    if (b.max_usd != null && spentOf(s) >= b.max_usd) breaches.push(`spend ${spentOf(s)} of ${b.max_usd} usd`);
    let passedSubs = 0;
    try { passedSubs = loadUnits(dir).units.filter((u) => u.kind === 'sub' && isPassed(u)).length; } catch { /* no units */ }
    if (b.max_units != null && passedSubs >= b.max_units) breaches.push(`units ${passedSubs} of ${b.max_units}`);
    const ws = s.messages.window_start ? Date.parse(s.messages.window_start) : 0;
    if (b.max_messages_per_hour != null && ws && Date.now() - ws < 3600_000 && s.messages.count > b.max_messages_per_hour) breaches.push(`messages ${s.messages.count} of ${b.max_messages_per_hour} per hour`);
    if (breaches.length && flags.apply && s.status === 'running') {
      s.status = 'wrapping_up';
      journalAdd(dir, { phase: 'budget', decision: 'wrap up', why: breaches.join('; '), evidence: '', result: 'breach' });
    }
    if (flags['add-usd'] || (breaches.length && flags.apply)) saveState(dir, s);
    out(`minutes ${minutes.toFixed(1)} spent_usd ${spentOf(s)} units_passed ${passedSubs} messages ${s.messages.count}`);
    if (breaches.length) {
      for (const x of breaches) out(`BREACH: ${x}`);
      throw new Failure('');
    }
    out('budget ok');
  };
  return flags['add-usd'] || flags.apply ? withLock(dir, run) : run();
}

function cmdStallCheck(dir, flags) {
  const s = loadState(dir);
  const P = paths(dir);
  const reasons = [];
  const minutes = flags.minutes && flags.minutes !== true ? Number(flags.minutes) : s.heartbeat_minutes * 2;
  if (!(minutes > 0)) throw usage('--minutes must be positive');
  let hb = null;
  try { hb = JSON.parse(fs.readFileSync(P.heartbeat, 'utf8')); } catch { /* none */ }
  let note = 'no heartbeat yet';
  if (hb && hb.last_tool_ts) {
    const alive = (Date.now() - Date.parse(hb.last_tool_ts)) / 60000 <= minutes;
    const prog = hb.last_progress_ts ? (Date.now() - Date.parse(hb.last_progress_ts)) / 60000 : Infinity;
    note = `alive ${alive}, minutes since progress ${Number.isFinite(prog) ? prog.toFixed(1) : 'never'}`;
    if (alive && prog > minutes) reasons.push(`alive but no progress for ${Number.isFinite(prog) ? prog.toFixed(1) : 'an unknown number of'} minutes (limit ${minutes})`);
  }
  try {
    for (const u of loadUnits(dir).units) {
      if ((u.error_streak || 0) >= 3) reasons.push(`${u.id}: same error hash ${u.error_streak} times in a row`);
      if (u.status === 'failed' && u.attempts >= attemptCap(u)) reasons.push(`${u.id}: retry cap reached (${u.attempts}/${attemptCap(u)})`);
    }
  } catch { /* ignore */ }
  if (flags.json) out(JSON.stringify({ stalled: reasons.length > 0, reasons, note }));
  else {
    out(note);
    for (const r of reasons) out(`STALL: ${r}`);
    if (!reasons.length) out('stall-check ok');
  }
  if (reasons.length) throw new Failure('');
}

function cmdMsgCount(dir, flags) {
  return withLock(dir, () => {
    const s = loadState(dir);
    const n = flags.n && flags.n !== true ? Number(flags.n) : 1;
    if (!(n >= 0)) throw usage('--n must be a non-negative number');
    if (flags.check) {
      const probe = JSON.parse(JSON.stringify(s));
      const r = msgRecord(probe, n);
      out(`${r.count} of ${r.cap} this hour; sending ${n} more would ${r.ok ? 'fit' : 'exceed the cap'}`);
      if (!r.ok) throw new Failure('');
      return;
    }
    const r = msgRecord(s, n);
    if (!r.ok) {
      out(`message cap reached: ${r.count} of ${r.cap} this hour; do not send`);
      journalAdd(dir, { phase: 'messages', decision: 'cap reached', why: `${r.count} of ${r.cap}`, evidence: '', result: 'blocked' });
      saveState(dir, s);
      throw new Failure('');
    }
    saveState(dir, s);
    out(`${r.count} of ${r.cap} this hour`);
  });
}

function cmdDebate(dir, pos, flags) {
  const sub = pos[0];
  const id = pos[1];
  if (!['open', 'record', 'close', 'skip'].includes(sub) || !id) throw usage('debate open|record|close|skip <parent-id>');
  const P = paths(dir);
  fs.mkdirSync(P.debates, { recursive: true });
  const df = debateFile(dir, id);
  const flag = (k, d = '') => (flags[k] === undefined || flags[k] === true ? d : String(flags[k]));
  const readDebate = () => {
    if (!fs.existsSync(df)) throw failure(`debate for ${id} is not open`);
    return readJson(df, 'debate file');
  };
  return withLock(dir, () => {
    const s = loadState(dir);
    if (sub === 'skip') {
      const units = loadUnits(dir);
      const p = findUnit(units, id);
      if (p.kind !== 'parent') throw failure(`${id} is not a parent`);
      if (p.debate !== false) throw failure(`${id} has debate true in the frozen plan: a skip is not allowed (change it only with replan)`);
      if (fs.existsSync(verdictFile(dir, id))) throw failure(`a verdict for ${id} already exists`);
      const reason = need(flags, 'reason');
      fs.writeFileSync(verdictFile(dir, id), ['---', 'status: closed', `parent: ${id}`, 'mode: off', `closed: ${now()}`, `skip_reason: ${clean(reason)}`, 'can_override_checks: false', '---', '', 'Debate skipped: the parent has debate false in the frozen plan.', ''].join('\n'));
      journalAdd(dir, { phase: 'debate', decision: `skip ${id}`, why: reason, evidence: `debates/${id}-verdict.md`, result: 'closed' });
      out(`debate ${id} skipped (mode off verdict written)`);
      return;
    }
    if (sub === 'open') {
      const units = loadUnits(dir);
      const p = findUnit(units, id);
      if (p.kind !== 'parent') throw failure(`${id} is not a parent`);
      const m = byIdMap(units);
      const open = (p.children || []).filter((c) => !isPassed(m.get(c)));
      if (open.length) throw failure(`children not passed yet: ${open.join(', ')}`);
      if (fs.existsSync(df)) throw failure(`debate for ${id} already opened`);
      const builder = flag('builder-model', s.models.builder || '').toLowerCase();
      let a = flag('debater-a', s.models.debaters || 'sonnet');
      let b = flag('debater-b', '');
      const explicit = !!(flags['debater-a'] || flags['debater-b']);
      if (!b) b = a;
      // Key parents (risk high or key true) get one debater on the key tier model.
      if (!flags['debater-b'] && (p.risk === 'high' || p.key === true)) b = (s.models && s.models.key) || 'fable';
      if (builder && !explicit) {
        if (a.toLowerCase() === builder) a = 'opus';
        if (b.toLowerCase() === builder) b = 'opus';
      }
      let independence = 'normal';
      if (builder && (a.toLowerCase() === builder || b.toLowerCase() === builder)) {
        if (!flags['allow-same-model']) throw failure(`debaters must not use the builder's model (${builder}); if no other model exists, repeat with --allow-same-model (the verdict is then marked independence weak)`);
        independence = 'weak';
      }
      const rec = { parent: id, opened: now(), status: 'open', max_rounds: s.debate.max_rounds, independence, mode: s.debate.mode || 'relay', models: { debater_a: a, debater_b: b, builder: builder || 'unrecorded' }, rounds: {}, messages: 0 };
      atomicWrite(df, JSON.stringify(rec, null, 2) + '\n');
      s.debate.models_used = { ...(s.debate.models_used || {}), [id]: rec.models };
      saveState(dir, s);
      journalAdd(dir, { phase: 'debate-models', decision: `open ${id}`, why: `a=${a} b=${b} builder=${builder || 'unrecorded'} independence=${independence}`, evidence: '', result: 'open' });
      out(`debate ${id} open: a=${a} b=${b}, max ${rec.max_rounds} rounds, independence ${independence}`);
      return;
    }
    const d = readDebate();
    if (sub === 'record') {
      if (d.status !== 'open') throw failure('debate is closed');
      const round = Number(need(flags, 'round'));
      const from = need(flags, 'from').toLowerCase();
      if (!Number.isInteger(round) || round < 1) throw usage('--round must be an integer >= 1');
      if (!['a', 'b'].includes(from)) throw usage('--from must be a or b');
      if (round > d.max_rounds) throw failure(`round ${round} exceeds the cap of ${d.max_rounds}`);
      const done = Object.values(d.rounds).filter((r) => r.a && r.b).length;
      if (round > done + 1) throw failure(`round ${round} is not next (completed rounds: ${done})`);
      if (d.rounds[round] && d.rounds[round][from]) throw failure(`round ${round} from ${from} already recorded`);
      let text = flags.text && flags.text !== true ? String(flags.text) : '';
      if (flags.file && flags.file !== true) text = fs.readFileSync(path.resolve(flags.file), 'utf8');
      if (!text.trim()) throw usage('give --text or --file');
      if (round === 1) {
        const finding = /severity\s*:\s*(blocker|major|minor)/i.test(text) && /evidence\s*:/i.test(text) && /fix\s*:/i.test(text);
        const none = /none found/i.test(text) && /checked\s*:/i.test(text);
        if (!finding && !none) throw failure('round 1 needs findings (severity, evidence, fix) or "none found" with "checked:"');
      }
      const r = msgRecord(s, 1);
      if (!r.ok) throw failure(`message cap reached (${r.count} of ${r.cap} this hour)`);
      d.rounds[round] = { ...(d.rounds[round] || {}), [from]: now() };
      d.messages += 1;
      fs.appendFileSync(path.join(P.debates, `${id}-round${round}.md`), `## Round ${round}, debater ${from} (${now()})\n\n${text.trim()}\n\n`);
      atomicWrite(df, JSON.stringify(d, null, 2) + '\n');
      saveState(dir, s);
      out(`recorded round ${round} from ${from}`);
      return;
    }
    // close
    if (d.status !== 'open') throw failure('debate is already closed');
    const r1 = d.rounds['1'];
    if (!r1 || !r1.a || !r1.b) throw failure('both debaters must be recorded in round 1 before closing');
    const rounds = Object.values(d.rounds).filter((r) => r.a && r.b).length;
    let body = '';
    if (flags.file && flags.file !== true) body = fs.readFileSync(path.resolve(flags.file), 'utf8');
    else if (flags.body && flags.body !== true) body = String(flags.body);
    else throw usage('give --file <verdict body> or --body <text>');
    body = body.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n?/, ''); // lh writes the front matter itself
    const fm = [
      '---', 'status: closed', `parent: ${id}`, `mode: ${d.mode || 'relay'}`,
      `opened: ${d.opened}`, `closed: ${now()}`,
      `rounds_used: ${rounds}`, `messages_used: ${d.messages}`, `message_cap: ${4 * d.max_rounds}`,
      `truncated: ${flags.truncated ? 'true' : 'false'}`, `independence: ${flag('independence', d.independence || 'normal')}`,
      `models: {builder: ${d.models.builder}, debater_a: ${d.models.debater_a}, debater_b: ${d.models.debater_b}}`,
      `cards: [${flag('cards').split(',').map((x) => x.trim()).filter(Boolean).join(', ')}]`,
      `improve_cycle: ${clean(flag('improve-cycle', '0 of ' + (s.debate.max_improve_cycles ?? 1)))}`,
      `checks_unchanged: ${bool(flags['checks-unchanged'], true)}`,
      `cost_note: ${clean(flag('cost-note', 'not measured'))}`,
      'can_override_checks: false', '---', '',
    ].join('\n');
    fs.writeFileSync(verdictFile(dir, id), fm + body.trim() + '\n');
    d.status = 'closed';
    d.closed = now();
    atomicWrite(df, JSON.stringify(d, null, 2) + '\n');
    journalAdd(dir, { phase: 'debate', decision: `close ${id}`, why: `${rounds} round(s), ${d.messages} message(s)`, evidence: `debates/${id}-verdict.md`, result: 'closed' });
    out(`debate ${id} closed`);
  });
}

function cmdReplan(dir, flags) {
  const reason = need(flags, 'reason');
  return withLock(dir, () => {
    const P = paths(dir);
    const s = loadState(dir);
    if (!s.plan_sha256) throw failure('plan is not frozen yet; just edit it and run plan-freeze');
    const old = loadUnits(dir);
    let next = old;
    if (flags['units-file'] && flags['units-file'] !== true) {
      next = readJson(path.resolve(flags['units-file']), 'units file');
      const oldBy = byIdMap(old);
      for (const u of next.units || []) {
        const o = oldBy.get(u.id);
        const same = o && JSON.stringify(unitDef(o)) === JSON.stringify(unitDef(u));
        const defaults = { status: 'pending', attempts: 0, max_attempts: 3, verified: null };
        if (same) {
          u.status = o.status; u.attempts = o.attempts; u.verified = o.verified;
          if (o.error_streak !== undefined) u.error_streak = o.error_streak;
          if (o.last_error_hash !== undefined) u.last_error_hash = o.last_error_hash;
          if (o.escalated) u.escalated = true;
          if (u.max_attempts === undefined) u.max_attempts = o.max_attempts;
        } else {
          for (const [k, v] of Object.entries(defaults)) if (u[k] === undefined || k === 'status' || k === 'verified') u[k] = v;
          u.attempts = o ? o.attempts : 0;
        }
      }
      const shape = validateUnitsShape(next);
      if (shape.length) throw failure(`new units invalid: ${shape.join('; ')}`);
    }
    const newPlanFile = flags['plan-file'] && flags['plan-file'] !== true ? path.resolve(flags['plan-file']) : '';
    let planText = newPlanFile ? fs.readFileSync(newPlanFile, 'utf8') : planTextOf(dir);
    const { errors } = lintPlan(next, dir, { planText, requirePlan: true });
    if (errors.length) throw failure(`plan-lint failed on the new plan: ${errors.join('; ')}`);
    const before = new Set(old.units.map((u) => u.id));
    const after = new Set(next.units.map((u) => u.id));
    const added = [...after].filter((x) => !before.has(x));
    const removed = [...before].filter((x) => !after.has(x));
    const oldBy = byIdMap(old);
    const changed = next.units.filter((u) => oldBy.has(u.id) && JSON.stringify(unitDef(oldBy.get(u.id))) !== JSON.stringify(unitDef(u))).map((u) => u.id);
    const removedPassed = removed.filter((x) => isPassed(oldBy.get(x)));
    if (removedPassed.length) throw failure(`cannot remove units that already passed: ${removedPassed.join(', ')} (a changed unit goes back to pending and must pass again)`);
    planText = appendReplanLog(planText,`- ${now().slice(0, 10)} replan: ${clean(reason)} (added [${added.join(',')}] removed [${removed.join(',')}] changed [${changed.join(',')}])`);
    atomicWrite(P.plan, planText);
    if (next !== old) saveUnits(dir, next);
    const before_hash = s.plan_sha256;
    s.plan_sha256 = planHash(dir, loadUnits(dir));
    s.rubric_hashes = rubricHashes(dir);
    if (fs.existsSync(tasteFile(dir))) s.taste_sha256 = sha256(fs.readFileSync(tasteFile(dir)));
    saveState(dir, s);
    const summary = `added [${added.join(',')}] removed [${removed.join(',')}] changed [${changed.join(',')}]`;
    decisionAdd(dir, { class: 'user_challenge', decision: `scope change: ${reason}`, default_taken: summary, reversible: 'true', evidence: `plan ${before_hash.slice(0, 12)} to ${s.plan_sha256.slice(0, 12)}`, status: 'closed' });
    journalAdd(dir, { phase: 'replan', decision: reason, why: summary, evidence: s.plan_sha256, result: 'ok' });
    out(`replanned: ${summary}; plan hash ${s.plan_sha256}`);
  });
}

function cmdSetStatus(dir, pos, flags) {
  const st = pos[0];
  if (!STATUSES.includes(st)) throw usage(`status must be one of ${STATUSES.join('|')}`);
  return withLock(dir, () => {
    const s = loadState(dir);
    if (st === 'done') {
      const units = loadUnits(dir);
      const open = units.units.filter((u) => !isPassed(u) && u.status !== 'parked');
      if (units.units.length === 0 || open.length) throw failure(`cannot finish: units not passed or parked: ${open.map((u) => u.id).join(', ') || 'no units'}`);
    }
    s.status = st;
    saveState(dir, s);
    journalAdd(dir, { phase: 'status', decision: `set ${st}`, why: flags.reason && flags.reason !== true ? flags.reason : '', evidence: '', result: 'ok' });
    out(`status ${st}`);
  });
}

// ---------- config, session id, inbox, design sync ----------
const CONFIG_KEYS = {
  autonomy: 'enum', autonomy_cap_reason: 'string', heartbeat_minutes: 'positive',
  'budget.wall_clock_minutes': 'cap', 'budget.max_usd': 'cap', 'budget.max_units': 'cap', 'budget.max_messages_per_hour': 'cap',
  quiet_hours: 'nullable', morning_deadline: 'nullable',
  'models.lead': 'string', 'models.builder': 'string', 'models.reviewers': 'string', 'models.debaters': 'string', 'models.judges': 'string', 'models.easy': 'string', 'models.key': 'string',
  'debate.enabled': 'boolean', 'debate.max_rounds': 'positive', 'debate.max_improve_cycles': 'count', 'debate.mode': 'debate_mode',
  'teams.enabled': 'boolean', 'dashboard.enabled': 'boolean', 'dashboard.kind': 'string', 'dashboard.endpoint': 'string',
  toolchain: 'toolchain',
};

function parseValue(raw) {
  try { return JSON.parse(raw); } catch { return raw; }
}

// mode 'assign': guard.json follows state (before the charter freeze). mode 'min': the stricter of the two wins.
function syncGuardAutonomy(dir, s, mode = 'min') {
  const P = paths(dir);
  try {
    const g = JSON.parse(fs.readFileSync(P.guard, 'utf8'));
    const gi = AUTONOMY.indexOf(g.autonomy);
    const keep = mode === 'min' && gi >= 0 && gi < AUTONOMY.indexOf(s.autonomy) ? g.autonomy : s.autonomy;
    if (g.autonomy !== keep) {
      g.autonomy = keep;
      atomicWrite(P.guard, JSON.stringify(g, null, 2) + '\n');
    }
  } catch { /* guard.json missing or unreadable: the hook falls back to local */ }
}

function cmdConfig(dir, pos, flags) {
  const sub = pos[0];
  if (sub === 'show') {
    const s = loadState(dir);
    const view = {};
    for (const k of Object.keys(CONFIG_KEYS)) view[k] = k.split('.').reduce((o, p) => (o == null ? o : o[p]), s);
    out(JSON.stringify(view, null, 2));
    return;
  }
  if (sub !== 'set' || !pos[1] || pos[2] === undefined) throw usage('config show | config set <key> <value>');
  const key = pos[1];
  const kind = CONFIG_KEYS[key];
  if (!kind) throw usage(`unknown key ${key}; allowed: ${Object.keys(CONFIG_KEYS).join(', ')}`);
  const raw = pos.slice(2).join(' ');
  const val = parseValue(raw);
  return withLock(dir, () => {
    const s = loadState(dir);
    const frozen = !!s.charter_sha256;
    const cur = key.split('.').reduce((o, p) => (o == null ? o : o[p]), s);
    let v = val;
    if (kind === 'enum') {
      if (!AUTONOMY.includes(v)) throw usage(`autonomy must be one of ${AUTONOMY.join('|')}`);
      if (frozen && AUTONOMY.indexOf(v) > AUTONOMY.indexOf(cur)) throw failure('the charter is frozen: autonomy can be lowered, never raised (the user must start a new run to raise it)');
    } else if (kind === 'positive') {
      if (typeof v !== 'number' || !(v > 0)) throw usage(`${key} must be a positive number`);
    } else if (kind === 'count') {
      if (typeof v !== 'number' || !(v >= 0)) throw usage(`${key} must be a number >= 0`);
    } else if (kind === 'cap') {
      if (v !== null && (typeof v !== 'number' || !(v >= 0))) throw usage(`${key} must be a number >= 0 or null`);
      if (frozen && (v === null ? cur !== null : cur !== null && v > cur)) throw failure('the charter is frozen: a budget cap can be lowered, never raised or removed');
    } else if (kind === 'boolean') {
      if (typeof v !== 'boolean') throw usage(`${key} must be true or false`);
    } else if (kind === 'debate_mode') {
      if (!['teams', 'relay', 'off'].includes(v)) throw usage('debate.mode must be teams, relay or off');
    } else if (kind === 'toolchain') {
      if (frozen) throw failure('the charter is frozen: tools are installed and recorded before the go, never during the run');
      if (!Array.isArray(v) || v.some((x) => !x || typeof x !== 'object' || typeof x.tool !== 'string')) throw usage('toolchain must be a JSON array of {tool, version, path, entry_sha256}');
    } else if (kind === 'nullable') {
      if (v === 'null' || v === '') v = null;
    } else {
      v = String(raw);
    }
    const parts = key.split('.');
    let o = s;
    for (let i = 0; i < parts.length - 1; i++) { o[parts[i]] = o[parts[i]] || {}; o = o[parts[i]]; }
    o[parts[parts.length - 1]] = v;
    saveState(dir, s);
    if (key === 'autonomy') syncGuardAutonomy(dir, s, frozen ? 'min' : 'assign');
    journalAdd(dir, { phase: 'config', decision: `set ${key}`, why: JSON.stringify(v), evidence: '', result: 'ok' });
    out(`${key} = ${JSON.stringify(v)}`);
  });
}

function cmdSessionId(dir, pos) {
  const sid = pos[0];
  if (!sid) throw usage('session-id <id>');
  return withLock(dir, () => {
    const s = loadState(dir);
    s.session_id = sid;
    saveState(dir, s);
    const f = path.join(dir, 'resume.json');
    let r = resumeDefaults(sid);
    try { r = { ...JSON.parse(fs.readFileSync(f, 'utf8')), session_id: sid }; } catch { /* use defaults */ }
    atomicWrite(f, JSON.stringify(r, null, 2) + '\n');
    out(`session id recorded in state.json and resume.json`);
  });
}

function cmdInbox(dir, flags) {
  const inbox = path.join(dir, 'inbox');
  fs.mkdirSync(inbox, { recursive: true });
  const items = [];
  for (const f of fs.readdirSync(inbox).sort()) {
    const full = path.join(inbox, f);
    if (!fs.statSync(full).isFile()) continue;
    if (/\.md$/i.test(f)) {
      items.push({ file: f, kind: 'note', text: fs.readFileSync(full, 'utf8').slice(0, 4000) });
    } else if (/^feedback.*\.json$/i.test(f)) {
      let n = 0;
      let note = '';
      try { const j = JSON.parse(fs.readFileSync(full, 'utf8')); n = Array.isArray(j.items) ? j.items.length : 0; } catch (e) { note = `unreadable: ${e.message}`; }
      items.push({ file: f, kind: 'feedback', items: n, note });
    }
  }
  if (flags.consume && items.length) {
    return withLock(dir, () => {
      const done = path.join(inbox, 'done');
      fs.mkdirSync(done, { recursive: true });
      const stamp = now().replace(/[-:]/g, '').slice(0, 15);
      for (const it of items) fs.renameSync(path.join(inbox, it.file), path.join(done, `${stamp}-${it.file}`));
      journalAdd(dir, { phase: 'inbox', decision: `consumed ${items.length} item(s)`, why: items.map((i) => i.file).join(', '), evidence: 'inbox/done', result: 'ok' });
      out(flags.json ? JSON.stringify({ consumed: items }, null, 2) : `consumed ${items.length} inbox item(s) into inbox/done`);
    });
  }
  if (flags.json) out(JSON.stringify({ items }, null, 2));
  else if (!items.length) out('inbox empty');
  else for (const it of items) out(it.kind === 'note' ? `note ${it.file}: ${clean(it.text).slice(0, 160)}` : `feedback ${it.file}: ${it.items} item(s)${it.note ? ' ' + it.note : ''}`);
}

function cmdDesignSync(dir) {
  const lanes = path.join(HERE, 'lanes.mjs');
  const r = spawnSync(process.execPath, [lanes, 'status', '--json', '--run', dir], { encoding: 'utf8', windowsHide: true, env: { ...process.env, LONGHAUL_RUN: dir } });
  if (r.status !== 0) throw failure(`lanes.mjs status failed: ${(r.stderr || r.stdout || '').trim().split('\n')[0] || 'no output'} (design lanes may not be initialised)`);
  let d;
  try { d = JSON.parse(r.stdout); } catch { throw failure('lanes.mjs status did not return JSON'); }
  return withLock(dir, () => {
    const s = loadState(dir);
    const ls = d.lanes || [];
    const names = ls.map((l) => l.lane);
    const round = ls.reduce((a, l) => Math.max(a, Number(l.round) || 0), 0);
    const phase = d.stop ? 'stopped' : ls.length && ls.every((l) => l.stop) ? 'finished' : 'rounds';
    s.design = { lanes: names, round, phase };
    saveState(dir, s);
    out(`design: lanes ${names.join(',') || 'none'} round ${round} phase ${phase}`);
  });
}

function cmdReportData(dir) {
  const P = paths(dir);
  const s = loadState(dir);
  let units = { units: [] };
  try { units = loadUnits(dir); } catch { /* none */ }
  let parked = [];
  try { parked = JSON.parse(fs.readFileSync(P.parked, 'utf8')); } catch { /* none */ }
  let hb = null;
  try { hb = JSON.parse(fs.readFileSync(P.heartbeat, 'utf8')); } catch { /* none */ }
  const counts = {};
  for (const u of units.units) counts[u.status] = (counts[u.status] || 0) + 1;
  const evidence = fs.existsSync(P.evidence) ? fs.readdirSync(P.evidence).sort() : [];
  out(JSON.stringify({
    generated: now(), run_dir: dir, state: s, goal: units.goal, success_criteria: units.success_criteria,
    units: units.units, counts, journal: readTsv(P.journal), decisions: readTsv(P.decisions), parked, heartbeat: hb,
    budget: { limits: s.budget, spent_usd: spentOf(s), started: s.started || s.created },
    evidence, stop_file: fs.existsSync(P.stop), needs_human: fs.existsSync(P.needs),
  }, null, 2));
}

function cmdStop(dir, flags) {
  return withLock(dir, () => {
    const reason = flags.reason && flags.reason !== true ? flags.reason : 'stop requested';
    fs.writeFileSync(paths(dir).stop, `${now()} ${clean(reason)}\n`);
    journalAdd(dir, { phase: 'stop', decision: 'STOP file created', why: reason, evidence: '', result: 'ok' });
    out('STOP created');
  });
}

// ---------- main ----------
function main(argv) {
  const { pos, flags } = parseArgs(argv);
  const cmd = pos.shift();
  if (!cmd || cmd === 'help' || flags.help || flags.h) {
    out(HELP);
    return cmd || flags.help ? 0 : 2;
  }
  if (cmd === 'init') { cmdInit(flags); return 0; }
  const known = ['status', 'plan-lint', 'plan-freeze', 'charter-freeze', 'hash-check', 'next', 'unit', 'parent-close', 'journal', 'decision', 'park', 'budget', 'stall-check', 'msg-count', 'debate', 'replan', 'set-status', 'config', 'session-id', 'inbox', 'design-sync', 'report-data', 'stop'];
  if (!known.includes(cmd)) throw usage(`unknown command: ${cmd}`);
  const dir = resolveRunDir(flags, false);
  if (!fs.existsSync(paths(dir).state)) throw failure(`not a run directory (no state.json): ${dir}`);
  switch (cmd) {
    case 'status': cmdStatus(dir, flags); break;
    case 'plan-lint': cmdPlanLint(dir, flags); break;
    case 'plan-freeze': cmdPlanFreeze(dir); break;
    case 'charter-freeze': cmdCharterFreeze(dir, flags); break;
    case 'hash-check': cmdHashCheck(dir); break;
    case 'next': cmdNext(dir, flags); break;
    case 'unit': cmdUnit(dir, pos, flags); break;
    case 'parent-close': cmdParentClose(dir, pos, flags); break;
    case 'journal': cmdJournal(dir, pos, flags); break;
    case 'decision': cmdDecision(dir, pos, flags); break;
    case 'park': cmdPark(dir, pos, flags); break;
    case 'budget': cmdBudget(dir, flags); break;
    case 'stall-check': cmdStallCheck(dir, flags); break;
    case 'msg-count': cmdMsgCount(dir, flags); break;
    case 'debate': cmdDebate(dir, pos, flags); break;
    case 'replan': cmdReplan(dir, flags); break;
    case 'set-status': cmdSetStatus(dir, pos, flags); break;
    case 'config': cmdConfig(dir, pos, flags); break;
    case 'session-id': cmdSessionId(dir, pos); break;
    case 'inbox': cmdInbox(dir, flags); break;
    case 'design-sync': cmdDesignSync(dir); break;
    case 'report-data': cmdReportData(dir); break;
    case 'stop': cmdStop(dir, flags); break;
    default: throw usage(`unknown command: ${cmd}`);
  }
  return 0;
}

try {
  process.exitCode = main(process.argv.slice(2));
} catch (e) {
  if (e instanceof UsageError) {
    process.stderr.write(`usage error: ${e.message}\n`);
    process.exitCode = 2;
  } else if (e instanceof Failure) {
    if (e.message) process.stderr.write(`failed: ${e.message}\n`);
    process.exitCode = 1;
  } else {
    process.stderr.write(`internal error: ${e && e.stack ? e.stack : e}\n`);
    process.exitCode = 1;
  }
}
