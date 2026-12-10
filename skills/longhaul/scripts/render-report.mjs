#!/usr/bin/env node
// Longhaul render-report: builds the generated parts of the run report and the
// self contained HTML report straight from the run directory files and git.
// Node 20+, no dependencies. See --help.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import crypto from 'node:crypto';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { planHashFrom } from './plan-hash.mjs';

const HELP = `render-report.mjs: regenerate the Longhaul report (markdown generated sections + HTML)

Usage:
  node render-report.mjs [--run <RUN_DIR>] [options]
  node render-report.mjs --repo <name> --session <name> [options]

Run directory: --run, else env LONGHAUL_RUN, else <LONGHAUL_HOME or ~/.longhaul>/<repo>/<session>.
Git (optional): env LONGHAUL_REPO_CWD points at the repo. Without it git facts are skipped.

Options:
  --out-dir <dir>   write the report files here (default: the run directory)
  --no-md           skip the markdown report
  --no-html         skip the HTML report
  --no-embed        link screenshots by relative path instead of embedding them
  --check           only check the run files for problems (no files written); exit 1 on problems
  --json            print a short JSON summary to stdout
  --help            show this text

What it writes:
  longhaul-<session>-report.md    generated blocks between <!-- lh:gen:NAME:start/end --> markers.
                                  The scribe block and the Logs section are never rewritten.
                                  One timestamped line is appended to Logs when the content changed.
  longhaul-<session>-report.html  one file, inline CSS and SVG, light and dark, feedback download control.

Secrets: values of keys named like token, secret, password or key are replaced with [redacted].
Exit codes: 0 ok, 1 failed check (--check found problems), 2 usage error.
`;

const TERMINAL = new Set(['done', 'stopped', 'blocked']);
const STATUS_ORDER = ['passed', 'active', 'pending', 'failed', 'parked', 'blocked'];

// ---------- small helpers ----------

export function parseArgs(argv) {
  const a = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const t = argv[i];
    if (t.startsWith('--')) {
      const k = t.slice(2);
      const next = argv[i + 1];
      if (next !== undefined && !next.startsWith('--')) { a[k] = next; i++; } else a[k] = true;
    } else a._.push(t);
  }
  return a;
}

export function resolveRunDir(args, env = process.env) {
  if (args.run) return path.resolve(String(args.run));
  if (env.LONGHAUL_RUN) return path.resolve(env.LONGHAUL_RUN);
  if (args.repo && args.session) {
    const home = env.LONGHAUL_HOME || path.join(os.homedir(), '.longhaul');
    return path.join(home, String(args.repo), String(args.session));
  }
  return null;
}

const KEYWORDS = 'token|secret|passw(?:or)?d|credential|api[-_]?key|private[-_]?key|access[-_]?key|key';
const SECRET_KEY = new RegExp('(' + KEYWORDS.replace('|key', '') + '|(?:^|[^a-z])key(?:$|[^a-z]))', 'i');
const KV_RE = new RegExp('(["\']?)([A-Za-z0-9_.-]*?(?:' + KEYWORDS + ')[A-Za-z0-9_.-]*)\\1(\\s*[:=]\\s*)("[^"]*"|\'[^\']*\'|[^\\s,;&}\\]]+)', 'gi');

export function redactText(s) {
  if (typeof s !== 'string' || s === '') return s;
  let t = s;
  t = t.replace(/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----/g, '[redacted]');
  t = t.replace(/\b(Bearer|Basic)\s+[A-Za-z0-9._~+/=-]{8,}/g, '$1 [redacted]');
  t = t.replace(KV_RE, (m, q, name, sep) => `${q}${name}${q}${sep}[redacted]`);
  t = t.replace(/\bsk-[A-Za-z0-9_-]{16,}/g, '[redacted]');
  t = t.replace(/\bgh[pousr]_[A-Za-z0-9]{20,}/g, '[redacted]');
  t = t.replace(/\bxox[abprs]-[A-Za-z0-9-]{10,}/g, '[redacted]');
  t = t.replace(/\bAKIA[0-9A-Z]{16}\b/g, '[redacted]');
  t = t.replace(/\bAIza[0-9A-Za-z_-]{30,}/g, '[redacted]');
  t = t.replace(/\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{5,}/g, '[redacted]');
  return t;
}

export function redactDeep(v) {
  if (typeof v === 'string') return redactText(v);
  if (Array.isArray(v)) return v.map(redactDeep);
  if (v && typeof v === 'object') {
    const o = {};
    for (const [k, val] of Object.entries(v)) {
      if (SECRET_KEY.test(k) && (typeof val === 'string' || typeof val === 'number')) o[k] = '[redacted]';
      else o[k] = redactDeep(val);
    }
    return o;
  }
  return v;
}

function readText(p) { try { return fs.readFileSync(p, 'utf8').replace(/^﻿/, ''); } catch { return null; } }
function readJson(p, fallback) {
  const t = readText(p);
  if (t === null) return fallback;
  try { return redactDeep(JSON.parse(t)); } catch { return fallback; }
}
function exists(p) { try { fs.accessSync(p); return true; } catch { return false; } }
function isDir(p) { try { return fs.statSync(p).isDirectory(); } catch { return false; } }
function sha256File(p) { try { return crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex'); } catch { return null; } }
function sha256(s) { return crypto.createHash('sha256').update(s).digest('hex'); }
function listDir(p) { try { return fs.readdirSync(p); } catch { return []; } }

function readTsv(p, cols) {
  const t = readText(p);
  if (t === null) return [];
  const rows = [];
  for (const line of t.split(/\r?\n/)) {
    if (!line.trim()) continue;
    const cells = line.split('\t');
    if (cells[0] === 'ts' && rows.length === 0) continue;
    const o = {};
    cols.forEach((c, i) => { o[c] = redactText(i === cols.length - 1 ? cells.slice(i).join(' ') : (cells[i] ?? '')); });
    rows.push(o);
  }
  return rows;
}

export function esc(s) {
  return String(s ?? '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
}
function cell(s) { return String(s ?? '').replace(/\r?\n/g, ' ').replace(/\|/g, '\\|'); }
function trunc(s, n) { s = String(s ?? ''); return s.length > n ? s.slice(0, n - 1) + '…' : s; }
function short(sha) { return String(sha || '').slice(0, 8); }
function ms(ts) { const n = Date.parse(ts); return Number.isNaN(n) ? NaN : n; }
function fmtDate(ts) { const n = ms(ts); return Number.isNaN(n) ? String(ts || '') : new Date(n).toISOString().slice(0, 16).replace('T', ' '); }

// ---------- git ----------

function gitOut(cwd, args) {
  try {
    return execFileSync('git', args, { cwd, encoding: 'utf8', timeout: 20000, stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true });
  } catch { return null; }
}

export function gatherGit(cwd, unitIds, lastGreen) {
  if (!cwd) return { available: false, reason: 'LONGHAUL_REPO_CWD is not set', perUnit: {} };
  if (!isDir(cwd)) return { available: false, reason: 'repo folder not found', perUnit: {} };
  const inside = gitOut(cwd, ['rev-parse', '--is-inside-work-tree']);
  if (!inside || inside.trim() !== 'true') return { available: false, reason: 'not a git work tree', perUnit: {} };
  const branch = (gitOut(cwd, ['rev-parse', '--abbrev-ref', 'HEAD']) || '').trim();
  let def = (gitOut(cwd, ['symbolic-ref', '--short', 'refs/remotes/origin/HEAD']) || '').trim();
  if (!def) {
    for (const cand of ['main', 'master']) {
      if (gitOut(cwd, ['rev-parse', '--verify', '--quiet', cand])) { def = cand; break; }
    }
  }
  const logText = gitOut(cwd, ['log', '--all', '--no-merges', '-n', '800', '--pretty=format:%H%x09%cI%x09%s']) || '';
  const commits = logText.split(/\r?\n/).filter(Boolean).map((l) => {
    const [sha, date, ...rest] = l.split('\t');
    return { sha, date, subject: redactText(rest.join(' ')) };
  });
  const perUnit = {};
  const ids = [...unitIds].sort((a, b) => b.length - a.length);
  for (const id of ids) {
    const re = new RegExp('(^|[^A-Za-z0-9_.])' + id.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '(?![A-Za-z0-9_]|\\.[0-9])');
    const mine = commits.filter((c) => re.test(c.subject)).slice(0, 20);
    let files = 0, ins = 0, del = 0;
    const touched = new Set();
    for (const c of mine) {
      const ns = gitOut(cwd, ['show', '--numstat', '--format=', c.sha]) || '';
      for (const line of ns.split(/\r?\n/)) {
        const m = /^(\d+|-)\t(\d+|-)\t(.+)$/.exec(line);
        if (!m) continue;
        if (!touched.has(m[3])) { touched.add(m[3]); files++; }
        if (m[1] !== '-') ins += Number(m[1]);
        if (m[2] !== '-') del += Number(m[2]);
      }
      if (def && /^[0-9a-f]{7,40}$/.test(c.sha)) {
        const r = spawnSync('git', ['merge-base', '--is-ancestor', c.sha, def], { cwd, timeout: 15000, windowsHide: true });
        c.merged = r.status === 0;
      }
    }
    perUnit[id] = { commits: mine, files, ins, del, merged: mine.length > 0 && mine.every((c) => c.merged === true) };
  }
  let lastGreenOk = null;
  if (lastGreen && /^[0-9a-f]{7,40}$/.test(lastGreen)) lastGreenOk = gitOut(cwd, ['cat-file', '-t', lastGreen]) !== null;
  return { available: true, branch, defaultBranch: def, perUnit, lastGreenOk };
}

// ---------- model ----------

function parseFrontMatter(text) {
  const m = /^---\r?\n([\s\S]*?)\r?\n---\r?\n?([\s\S]*)$/.exec(text);
  if (!m) return { meta: {}, body: text };
  const meta = {};
  for (const line of m[1].split(/\r?\n/)) {
    const kv = /^([A-Za-z0-9_]+)\s*:\s*(.*)$/.exec(line);
    if (kv) meta[kv[1]] = kv[2].trim();
  }
  return { meta, body: m[2] };
}

function readDebates(dir) {
  const out = [];
  for (const f of listDir(dir)) {
    const m = /^(.+)-verdict\.md$/.exec(f);
    if (!m) continue;
    const raw = redactText(readText(path.join(dir, f)) || '');
    const { meta, body } = parseFrontMatter(raw);
    const counts = { blocker: 0, major: 0, minor: 0 };
    let accepted = 0, rejected = 0;
    for (const line of body.split(/\r?\n/)) {
      if (!/^\s*([-*]|\d+\.|\|)/.test(line)) continue;
      const sev = /\b(blocker|major|minor)\b/i.exec(line);
      if (!sev) continue;
      counts[sev[1].toLowerCase()]++;
      if (/\baccepted\b/i.test(line)) accepted++;
      else if (/\brejected\b/i.test(line)) rejected++;
    }
    const para = body.split(/\r?\n\r?\n/).map((p) => p.trim()).find((p) => p && !p.startsWith('#') && !/^[-*|]/.test(p)) || '';
    const rounds = listDir(dir).filter((x) => x.startsWith(m[1] + '-round')).length;
    out.push({ id: m[1], status: meta.status || 'unknown', models: meta.models || meta.model || '', counts, accepted, rejected, rounds, excerpt: trunc(para.replace(/\s+/g, ' '), 260) });
  }
  return out.sort((a, b) => a.id.localeCompare(b.id));
}

function weightedComposite(r) {
  const crit = Array.isArray(r.criteria) ? r.criteria : [];
  const sc = r.scores && typeof r.scores === 'object' ? r.scores : null;
  if (!sc) return null;
  let sw = 0, s = 0;
  for (const c of crit) {
    const v = Number(sc[c.id]);
    const w = Number(c.weight);
    if (Number.isFinite(v) && Number.isFinite(w) && w > 0) { s += v * w; sw += w; }
  }
  if (sw > 0) return Math.round((s / sw) * 100) / 100;
  const vals = Object.values(sc).map(Number).filter(Number.isFinite);
  return vals.length ? Math.round((vals.reduce((a, b) => a + b, 0) / vals.length) * 100) / 100 : null;
}

function readRubrics(runDir) {
  const out = [];
  const dir = path.join(runDir, 'rubrics');
  for (const f of listDir(dir)) {
    if (!/\.rubric\.json$/.test(f)) continue;
    const r = readJson(path.join(dir, f), null);
    if (!r || typeof r !== 'object') continue;
    out.push({
      name: r.name || f.replace(/\.rubric\.json$/, ''),
      file: f,
      scale: Number(r.scale) || 10,
      bar: Number.isFinite(Number(r.bar)) ? Number(r.bar) : null,
      family: r.judge_family || (r.judge && r.judge.family) || '',
      criteria: Array.isArray(r.criteria) ? r.criteria : [],
      scores: r.scores && typeof r.scores === 'object' ? r.scores : null,
      composite: Number.isFinite(Number(r.composite)) ? Number(r.composite) : weightedComposite(r),
      sha: sha256File(path.join(dir, f))
    });
  }
  const lanesDir = path.join(runDir, 'lanes');
  for (const d of listDir(lanesDir)) {
    const res = readJson(path.join(lanesDir, d, 'result.json'), null);
    if (!res || !res.best) continue;
    out.push({ name: 'lane ' + (res.lane || d), file: path.join('lanes', d, 'result.json'), scale: 10, bar: Number.isFinite(Number(res.bar)) ? Number(res.bar) : null, family: res.judge_family || '', criteria: [], scores: null, composite: Number(res.best.composite), isLane: true, stop: res.stop_reason || '' });
  }
  return out;
}

function labelImage(name) {
  const base = name.replace(/\.[^.]+$/, '');
  let viewport = '';
  const vm = /(?:^|[-_x])(\d{3,4})(?=$|[-_x])/g;
  let m;
  while ((m = vm.exec(base))) { const n = Number(m[1]); if (n >= 280 && n <= 3000) { viewport = String(n); break; } }
  const theme = /(?:^|[-_])(light|dark)(?=$|[-_])/i.exec(base);
  const unit = /^([A-Za-z]+\d+(?:\.\d+)*)/.exec(base);
  const state = /(?:^|[-_])(empty|loading|error|long|hover|focus|reduced-motion)(?=$|[-_])/i.exec(base);
  return { viewport, theme: theme ? theme[1].toLowerCase() : '', unit: unit ? unit[1] : '', state: state ? state[1].toLowerCase() : '' };
}

function readEvidence(runDir) {
  const dir = path.join(runDir, 'evidence');
  const texts = {};
  const images = [];
  for (const f of listDir(dir)) {
    const full = path.join(dir, f);
    if (/\.(png|jpe?g|webp|gif|svg)$/i.test(f)) {
      let size = 0; try { size = fs.statSync(full).size; } catch { /* ignore */ }
      images.push({ file: f, full, size, ...labelImage(f) });
    } else if (/\.(txt|log|out)$/i.test(f)) {
      texts[f] = redactText((readText(full) || '').slice(0, 20000));
    }
  }
  return { texts, images: images.sort((a, b) => a.file.localeCompare(b.file, undefined, { numeric: true })) };
}

function readFeedback(runDir) {
  const items = [];
  for (const d of [path.join(runDir, 'inbox'), path.join(runDir, 'inbox', 'done')]) {
    for (const f of listDir(d)) {
      if (!/^feedback.*\.json$/i.test(f) && !/^\d.*feedback.*\.json$/i.test(f)) continue;
      const j = readJson(path.join(d, f), null);
      if (j && Array.isArray(j.items)) for (const it of j.items) if (it && it.id && it.verdict) items.push({ kind: it.kind || 'unit', id: String(it.id), verdict: String(it.verdict), note: String(it.note || ''), ts: it.ts || '' });
    }
  }
  const latest = {};
  for (const it of items.sort((a, b) => String(a.ts).localeCompare(String(b.ts)))) latest[it.kind + ':' + it.id] = it;
  return { items, latest };
}

export function loadModel(runDir, opts = {}) {
  const env = opts.env || process.env;
  const state = readJson(path.join(runDir, 'state.json'), {});
  const unitsDoc = readJson(path.join(runDir, 'units.json'), { units: [] });
  const units = Array.isArray(unitsDoc.units) ? unitsDoc.units : [];
  const session = state.session || path.basename(runDir);
  const journal = readTsv(path.join(runDir, 'journal.tsv'), ['ts', 'phase', 'decision', 'why', 'evidence', 'result']);
  const decisions = readTsv(path.join(runDir, 'decisions.tsv'), ['ts', 'class', 'decision', 'default_taken', 'reversible', 'evidence', 'status']);
  const parkedRaw = readJson(path.join(runDir, 'parked.json'), []);
  const parked = Array.isArray(parkedRaw) ? parkedRaw : (parkedRaw && Array.isArray(parkedRaw.items) ? parkedRaw.items : []);
  const heartbeat = readJson(path.join(runDir, 'heartbeat.json'), {});
  const debates = readDebates(path.join(runDir, 'debates'));
  const rubrics = readRubrics(runDir);
  const evidence = readEvidence(runDir);
  const feedback = readFeedback(runDir);
  const git = gatherGit(opts.repoCwd !== undefined ? opts.repoCwd : env.LONGHAUL_REPO_CWD, units.map((u) => u.id), state.last_green_commit || heartbeat.last_green_commit);
  const needsHumanText = readText(path.join(runDir, 'NEEDS_HUMAN.md'));
  const model = {
    runDir, session, repo: state.repo || '', state, units, unitsDoc, journal, decisions, parked, heartbeat,
    debates, rubrics, evidence, feedback, git,
    flags: { stop: exists(path.join(runDir, 'STOP')), needsHuman: needsHumanText !== null },
    needsHumanText: needsHumanText === null ? '' : redactText(needsHumanText).slice(0, 1200),
    scribe: null,
    now: opts.now ? new Date(opts.now) : new Date()
  };
  model.byId = new Map(units.map((u) => [u.id, u]));
  model.parents = units.filter((u) => u.kind === 'parent');
  model.children = (pid) => units.filter((u) => u.kind === 'sub' && u.parent === pid);
  model.problems = checkIntegrity(model);
  return model;
}

export function checkIntegrity(m) {
  const p = [];
  for (const u of m.units) {
    if (u.status === 'passed') {
      if (!u.verified || u.verified.exit !== 0) p.push(`${u.id} is marked passed but has no verified record with exit 0`);
      if (u.kind === 'parent') {
        const kids = m.children(u.id);
        const bad = kids.filter((k) => k.status !== 'passed').map((k) => k.id);
        if (bad.length) p.push(`${u.id} is passed but children are not passed: ${bad.join(', ')}`);
        if (u.debate === true) {
          const d = m.debates.find((x) => x.id === u.id);
          if (!d || String(d.status).toLowerCase() !== 'closed') p.push(`${u.id} is passed but its debate verdict is missing or not closed`);
        }
      }
    }
    for (const d of u.depends_on || []) if (!m.byId.has(d)) p.push(`${u.id} depends on unknown unit ${d}`);
    if (u.kind === 'sub' && u.parent && !m.byId.has(u.parent)) p.push(`${u.id} names unknown parent ${u.parent}`);
  }
  const cyc = findCycle(m.units);
  if (cyc) p.push('dependency cycle: ' + cyc.join(' > '));
  const ch = sha256File(path.join(m.runDir, 'charter.md'));
  if (m.state.charter_sha256 && ch && ch !== m.state.charter_sha256) p.push('charter.md no longer matches the frozen hash');
  if (m.state.plan_sha256) {
    try {
      const raw = JSON.parse(fs.readFileSync(path.join(m.runDir, 'units.json'), 'utf8'));
      const pl = planHashFrom(fs.readFileSync(path.join(m.runDir, 'plan.md')), raw);
      if (pl !== m.state.plan_sha256) p.push('plan.md or the unit definitions no longer match the frozen plan hash');
    } catch { /* plan files unreadable: reported elsewhere */ }
  }
  return p;
}

function findCycle(units) {
  const deps = new Map(units.map((u) => [u.id, u.depends_on || []]));
  const color = new Map();
  let found = null;
  const stack = [];
  function visit(id) {
    if (found) return;
    color.set(id, 1); stack.push(id);
    for (const d of deps.get(id) || []) {
      if (!deps.has(d)) continue;
      if (color.get(d) === 1) { found = stack.slice(stack.indexOf(d)).concat(d); return; }
      if (!color.get(d)) visit(d);
      if (found) return;
    }
    stack.pop(); color.set(id, 2);
  }
  for (const id of deps.keys()) if (!color.get(id)) visit(id);
  return found;
}

// ---------- derived facts ----------

export function stateWord(m, u) {
  if (u.status !== 'passed') return u.status || 'pending';
  const fb = m.feedback.latest['unit:' + u.id];
  if (fb && fb.verdict === 'accept') return 'accepted';
  const g = m.git.perUnit && m.git.perUnit[u.id];
  if (g && g.merged) return 'merged';
  return 'built';
}

export function nextUnit(m) {
  const passed = (id) => { const x = m.byId.get(id); return x && x.status === 'passed'; };
  const depsOk = (u) => (u.depends_on || []).every(passed);
  const active = m.units.find((u) => u.status === 'active' && u.kind === 'sub') || m.units.find((u) => u.status === 'active');
  if (active) return { unit: active, why: 'active' };
  for (const u of m.units) {
    if (u.status !== 'pending') continue;
    if (!depsOk(u)) continue;
    if (u.kind === 'sub') {
      const par = m.byId.get(u.parent);
      if (par && !depsOk(par)) continue;
      return { unit: u, why: 'ready' };
    }
    const kids = m.children(u.id);
    if (kids.length === 0) return { unit: u, why: 'ready' };
    if (kids.every((k) => k.status === 'passed')) return { unit: u, why: 'close' };
  }
  return null;
}

export function continueInfo(m) {
  const lines = [];
  const st = m.state.status || 'unknown';
  const sd = path.join(path.dirname(fileURLToPath(import.meta.url)));
  if (TERMINAL.has(st)) lines.push(`Run status is ${st}. Read the report before resuming anything.`);
  if (m.flags.stop) lines.push(`A STOP file is present. Delete ${path.join(m.runDir, 'STOP')} to allow work to continue.`);
  if (m.flags.needsHuman) lines.push('NEEDS_HUMAN.md exists. Read it first.');
  const open = m.parked.filter((q) => q.status !== 'answered');
  if (open.length) lines.push(`Open parked questions: ${open.map((q) => q.id).join(', ')}. Answer with lh.mjs park answer <id>.`);
  const nx = nextUnit(m);
  let next = '';
  if (nx) {
    next = nx.why === 'close' ? `Close parent ${nx.unit.id} (${nx.unit.title || ''}) with lh.mjs parent-close ${nx.unit.id}.` : `Work unit ${nx.unit.id} (${nx.unit.title || ''}), ${nx.why}.`;
    lines.push('Next action: ' + next);
  } else if (m.units.length && m.units.every((u) => u.status === 'passed')) {
    lines.push('Next action: all units passed. Run the final review, then confirm the report.');
  } else if (m.units.length) {
    lines.push('Next action: no unit is ready. Check parked and blocked units.');
  }
  const sid = m.state.session_id || '';
  const resumeUnattended = sid ? `claude -p --resume ${sid} "Read ${path.join(m.runDir, 'state.json')} and continue the Longhaul run."` : 'No session id recorded in state.json. Start a new session and point it at the run directory.';
  const resumeInteractive = sid ? `claude --resume ${sid}` : '';
  const statusCmd = `LONGHAUL_RUN="${m.runDir}" node "${path.join(sd, 'lh.mjs')}" status`;
  return {
    lines, next, resumeUnattended, resumeInteractive, statusCmd,
    stateFile: path.join(m.runDir, 'state.json'), journalFile: path.join(m.runDir, 'journal.tsv'), planFile: path.join(m.runDir, 'plan.md'),
    lastGreen: m.state.last_green_commit || m.heartbeat.last_green_commit || ''
  };
}

export function budgetInfo(m) {
  const b = m.state.budget || {};
  const usage = m.state.usage || {};
  const created = ms(m.state.created);
  const stamps = [...m.journal.map((r) => ms(r.ts)), ms(m.heartbeat.last_tool_ts)].filter(Number.isFinite);
  const end = stamps.length ? Math.max(...stamps) : NaN;
  const minutes = Number.isFinite(created) && Number.isFinite(end) ? Math.max(0, Math.round((end - created) / 60000)) : null;
  const passed = m.units.filter((u) => u.status === 'passed').length;
  const items = [];
  items.push({ label: 'Wall clock (minutes)', used: minutes, cap: b.wall_clock_minutes ?? null });
  items.push({ label: 'Units passed', used: passed, cap: b.max_units ?? null });
  items.push({ label: 'Spend (USD)', used: Number.isFinite(Number(usage.usd)) ? Number(usage.usd) : null, cap: b.max_usd ?? null });
  const msgs = m.state.messages || {};
  items.push({ label: 'Messages in this hour window', used: Number.isFinite(Number(msgs.count)) ? Number(msgs.count) : null, cap: b.max_messages_per_hour ?? null });
  return items;
}

function diffText(g) { return g && g.commits && g.commits.length ? `${g.files} files, +${g.ins} -${g.del}` : 'no commit found'; }
function checkRows(m) {
  const rows = [];
  for (const u of m.units) {
    const v = u.verified;
    const cmd = (v && v.cmd) || u.done_when || '';
    if (!cmd) continue;
    let out = '';
    if (v && v.evidence) {
      const key = path.basename(String(v.evidence));
      out = m.evidence.texts[key] || '';
      if (!out) out = redactText((readText(path.join(m.runDir, String(v.evidence))) || '').slice(0, 4096));
    }
    const lines = out.split(/\r?\n/).filter((l) => l.trim()).slice(0, 3).map((l) => trunc(l, 160));
    rows.push({ id: u.id, cmd: redactText(cmd), exit: v ? v.exit : null, ts: v ? v.ts : '', evidence: v ? v.evidence : '', sha: v ? v.output_sha256 : '', quote: lines });
  }
  return rows;
}

function decisionUndo(d) {
  const ev = d.evidence || '';
  const um = /undo\s*:\s*([^;]+)/i.exec(ev);
  if (um) return um[1].trim();
  const sha = /\b([0-9a-f]{7,40})\b/.exec(ev);
  if (String(d.reversible).toLowerCase() === 'true' || String(d.reversible).toLowerCase() === 'yes') {
    return sha ? `git revert --no-edit ${sha[1]}` : 'Reversible. Change the choice and record a re-plan with lh.mjs replan.';
  }
  return 'Not marked reversible. Parked or needs a person to undo.';
}

// ---------- markdown ----------

function mdTable(head, rows) {
  if (!rows.length) return '_none_';
  const l = ['| ' + head.join(' | ') + ' |', '| ' + head.map(() => '---').join(' | ') + ' |'];
  for (const r of rows) l.push('| ' + r.map(cell).join(' | ') + ' |');
  return l.join('\n');
}

export function renderMarkdownBlocks(m) {
  const b = {};
  const total = m.units.length;
  const passed = m.units.filter((u) => u.status === 'passed').length;
  const counts = {};
  for (const u of m.units) counts[u.status || 'pending'] = (counts[u.status || 'pending'] || 0) + 1;
  const openQ = m.parked.filter((q) => q.status !== 'answered').length;
  b.summary = [
    '### Run summary',
    '',
    mdTable(['Item', 'Value'], [
      ['Session', m.session],
      ['Repo', m.repo],
      ['Run status', m.state.status || 'unknown'],
      ['Autonomy level', `${m.state.autonomy || 'unknown'}${m.state.autonomy_cap_reason ? ' (' + m.state.autonomy_cap_reason + ')' : ''}`],
      ['Units passed', `${passed} of ${total}`],
      ['By status', STATUS_ORDER.filter((s) => counts[s]).map((s) => `${s} ${counts[s]}`).join(', ') || 'no units'],
      ['Open parked questions', String(openQ)],
      ['Decisions taken on your behalf', String(m.decisions.length)],
      ['Last green commit', m.state.last_green_commit || m.heartbeat.last_green_commit || 'none recorded'],
      ['Git facts', m.git.available ? `branch ${m.git.branch || 'unknown'}, default ${m.git.defaultBranch || 'unknown'}` : `skipped (${m.git.reason})`]
    ]),
    '',
    'State words: built means on a branch with checks passed. merged means the commit is in the default branch. accepted means you said yes in a feedback file. deployed is never set by Longhaul.'
  ].join('\n');

  b.units = [
    '### Per unit results',
    '',
    mdTable(['Unit', 'Title', 'Status', 'State word', 'Attempts', 'Diff (from git)', 'Commits'],
      m.units.map((u) => {
        const g = m.git.perUnit[u.id];
        return [u.id, u.title || '', u.status || 'pending', stateWord(m, u), `${u.attempts ?? 0}/${u.max_attempts ?? '?'}`, m.git.available ? diffText(g) : 'git skipped', g ? g.commits.map((c) => short(c.sha)).join(' ') : ''];
      })),
    '',
    '#### Revert commands',
    '',
    revertBlock(m)
  ].join('\n');

  const rows = checkRows(m);
  b.checks = [
    '### Checks, exit codes and short output',
    '',
    mdTable(['Unit', 'Command', 'Exit', 'Verified at', 'Evidence file'], rows.map((r) => [r.id, '`' + r.cmd + '`', r.exit === null ? 'not run' : String(r.exit), r.ts ? fmtDate(r.ts) : '', r.evidence || ''])),
    '',
    ...rows.filter((r) => r.quote.length).flatMap((r) => ['Output of ' + r.id + ':', '', '```', ...r.quote, '```', ''])
  ].join('\n');

  b.debates = [
    '### Debate verdicts',
    '',
    mdTable(['Parent', 'Status', 'Rounds', 'Models', 'Blocker', 'Major', 'Minor', 'Accepted', 'Rejected'],
      m.debates.map((d) => [d.id, d.status, String(d.rounds), d.models, d.counts.blocker, d.counts.major, d.counts.minor, d.accepted, d.rejected].map(String))),
    '',
    ...m.debates.filter((d) => d.excerpt).map((d) => `${d.id}: ${d.excerpt}`)
  ].join('\n');

  b.parked = [
    '### Parked questions',
    '',
    mdTable(['Id', 'Class', 'Question', 'Default taken', 'Reversible', 'Blocks', 'If nobody answers', 'Suggested answer', 'Status'],
      m.parked.map((q) => [q.id, q.class, q.question, q.default_taken, String(q.reversible), (q.blocks || []).join(' '), q.if_nobody_answers, q.suggested_answer, q.status].map((x) => x ?? '')))
  ].join('\n');

  b.decisions = [
    '### Decisions made on your behalf',
    '',
    mdTable(['When', 'Class', 'Decision', 'Default taken', 'Reversible', 'How to undo', 'Status'],
      m.decisions.map((d) => [fmtDate(d.ts), d.class, d.decision, d.default_taken, d.reversible, decisionUndo(d), d.status]))
  ].join('\n');

  b.budget = [
    '### Budget',
    '',
    mdTable(['Measure', 'Used', 'Cap'], budgetInfo(m).map((x) => [x.label, x.used === null ? 'not recorded' : String(x.used), x.cap === null ? 'no cap' : String(x.cap)]))
  ].join('\n');

  b.warnings = [
    '### Integrity warnings',
    '',
    m.problems.length ? m.problems.map((x) => '- ' + x).join('\n') : 'No problems found in the run files.'
  ].join('\n');

  const ci = continueInfo(m);
  b.continue = [
    ...ci.lines.map((l) => '- ' + l),
    '',
    'Resume, unattended:',
    '',
    '```',
    ci.resumeUnattended,
    '```',
    ci.resumeInteractive ? '\nResume, interactive:\n\n```\n' + ci.resumeInteractive + '\n```' : '',
    '',
    'Status command:',
    '',
    '```',
    ci.statusCmd,
    '```',
    '',
    `State file: ${ci.stateFile}`,
    `Journal: ${ci.journalFile}`,
    `Plan: ${ci.planFile}`,
    `Last green commit: ${ci.lastGreen || 'none recorded'}`
  ].join('\n');

  b.rubrics = [
    mdTable(['Rubric', 'Composite', 'Scale', 'Bar', 'Judge family', 'Hash'], m.rubrics.map((r) => [r.name, r.composite === null || Number.isNaN(r.composite) ? 'not scored' : String(r.composite), String(r.scale), r.bar === null ? 'none' : String(r.bar), r.family || 'not recorded', short(r.sha)]))
  ].join('\n');
  return b;
}

function revertBlock(m) {
  const lines = [];
  for (const u of m.units) {
    const g = m.git.perUnit[u.id];
    if (!g || !g.commits.length) continue;
    lines.push('# ' + u.id);
    for (const c of g.commits) lines.push('git revert --no-edit ' + c.sha);
  }
  return lines.length ? '```\n' + lines.join('\n') + '\n```' : '_no unit commits found_';
}

const SCRIBE_START = '<!-- lh:scribe:start -->';
const SCRIBE_END = '<!-- lh:scribe:end -->';

export function skeleton(m) {
  return [
    `# Longhaul report: ${m.session}`,
    '',
    '## Report',
    '',
    SCRIBE_START,
    'In short: (the scribe writes this block: what happened, the things to decide, what was not checked, what was parked.)',
    SCRIBE_END,
    '',
    '## Where to continue',
    '',
    '## Rubrics',
    '',
    '## Logs',
    '',
    'Append only. Newest at the bottom. Every line starts with a timestamp.',
    ''
  ].join('\n');
}

function sectionRange(text, heading) {
  const re = /^## (.+?)\s*$/gm;
  let m, start = -1, bodyStart = -1;
  while ((m = re.exec(text))) {
    if (start >= 0) return { start, bodyStart, end: m.index };
    if (m[1].trim().toLowerCase() === heading.toLowerCase()) { start = m.index; bodyStart = m.index + m[0].length; }
  }
  return start >= 0 ? { start, bodyStart, end: text.length } : null;
}

function insertInSection(text, section, block) {
  let r = sectionRange(text, section);
  if (!r) {
    const logs = sectionRange(text, 'Logs');
    const add = `## ${section}\n\n${block}\n\n`;
    if (logs) return text.slice(0, logs.start) + add + text.slice(logs.start);
    return text.replace(/\s*$/, '\n\n') + add;
  }
  const body = text.slice(r.bodyStart, r.end).replace(/\s*$/, '');
  return text.slice(0, r.bodyStart) + body + '\n\n' + block + '\n\n' + text.slice(r.end);
}

export function setBlock(text, section, name, content) {
  const start = `<!-- lh:gen:${name}:start -->`;
  const end = `<!-- lh:gen:${name}:end -->`;
  const block = `${start}\n${content.trim()}\n${end}`;
  const si = text.indexOf(start);
  if (si >= 0) {
    const ei = text.indexOf(end, si);
    if (ei >= 0) return text.slice(0, si) + block + text.slice(ei + end.length);
  }
  return insertInSection(text, section, block);
}

function appendLog(text, line) {
  let r = sectionRange(text, 'Logs');
  if (!r) return text.replace(/\s*$/, '\n\n') + '## Logs\n\nAppend only. Newest at the bottom. Every line starts with a timestamp.\n' + line + '\n';
  const body = text.slice(r.bodyStart, r.end).replace(/\s*$/, '');
  return text.slice(0, r.bodyStart) + body + '\n' + line + '\n' + text.slice(r.end);
}

function atomicWrite(file, data) {
  const tmp = file + '.tmp-' + process.pid;
  fs.writeFileSync(tmp, data);
  fs.renameSync(tmp, file);
}

export function writeMarkdown(m, outDir) {
  const file = path.join(outDir, `longhaul-${m.session}-report.md`);
  let text = readText(file);
  if (text === null) text = skeleton(m);
  const b = renderMarkdownBlocks(m);
  const sections = { summary: 'Report', units: 'Report', checks: 'Report', debates: 'Report', parked: 'Report', decisions: 'Report', budget: 'Report', warnings: 'Report', continue: 'Where to continue', rubrics: 'Rubrics' };
  // Protect the Logs section: set blocks on a copy that excludes it, then rejoin.
  const lr = sectionRange(text, 'Logs');
  let head = lr ? text.slice(0, lr.start) : text;
  let tail = lr ? text.slice(lr.start) : '';
  if (!lr) { tail = '## Logs\n\nAppend only. Newest at the bottom. Every line starts with a timestamp.\n'; head = head.replace(/\s*$/, '\n\n'); }
  for (const [name, section] of Object.entries(sections)) head = setBlock(head, section, name, b[name]);
  let next = head + tail;
  const genHash = sha256(Object.values(b).join('\n')).slice(0, 8);
  const lastHash = [...next.matchAll(/render-report: regenerated.*?hash ([0-9a-f]{8})/g)].pop();
  if (!lastHash || lastHash[1] !== genHash) {
    const passed = m.units.filter((u) => u.status === 'passed').length;
    next = appendLog(next, `- ${m.now.toISOString()} render-report: regenerated, ${passed} of ${m.units.length} units passed, hash ${genHash}`);
  }
  if (next !== text) atomicWrite(file, next);
  return { file, changed: next !== text, hash: genHash };
}

// ---------- SVG diagrams ----------

function svgWrap(w, h, title, desc, inner) {
  return `<svg class="diagram" style="max-width:${w}px" viewBox="0 0 ${w} ${h}" role="img" aria-labelledby="t-${sha256(title).slice(0, 6)} d-${sha256(title).slice(0, 6)}" xmlns="http://www.w3.org/2000/svg"><title id="t-${sha256(title).slice(0, 6)}">${esc(title)}</title><desc id="d-${sha256(title).slice(0, 6)}">${esc(desc)}</desc>${inner}</svg>`;
}

export function dependencyGraph(nodes, edges, title) {
  const W = 156, H = 48, CG = 54, RG = 16, PAD = 14, MAX = 30;
  const shown = nodes.slice(0, MAX);
  const ids = new Set(shown.map((n) => n.id));
  const es = edges.filter((e) => ids.has(e.from) && ids.has(e.to));
  const depth = new Map();
  const visiting = new Set();
  const preds = new Map(shown.map((n) => [n.id, []]));
  for (const e of es) preds.get(e.to).push(e.from);
  function d(id) {
    if (depth.has(id)) return depth.get(id);
    if (visiting.has(id)) return 0;
    visiting.add(id);
    let v = 0;
    for (const p of preds.get(id)) v = Math.max(v, d(p) + 1);
    visiting.delete(id);
    depth.set(id, v);
    return v;
  }
  shown.forEach((n) => d(n.id));
  const cols = [];
  for (const n of shown) { const k = depth.get(n.id); (cols[k] = cols[k] || []).push(n); }
  const row = new Map();
  cols.forEach((c, ci) => {
    if (ci > 0) c.sort((a, b) => avg(preds.get(a.id)) - avg(preds.get(b.id)));
    c.forEach((n, i) => row.set(n.id, i));
  });
  function avg(list) { return list.length ? list.reduce((s, x) => s + (row.get(x) ?? 0), 0) / list.length : 0; }
  const maxRows = Math.max(1, ...cols.map((c) => (c ? c.length : 0)));
  const width = PAD * 2 + cols.length * W + Math.max(0, cols.length - 1) * CG;
  const height = PAD * 2 + maxRows * H + (maxRows - 1) * RG + (nodes.length > MAX ? 18 : 0);
  const pos = (id) => ({ x: PAD + depth.get(id) * (W + CG), y: PAD + row.get(id) * (H + RG) });
  let out = '<defs><marker id="arr" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0L10 5L0 10z" class="arrow-head"/></marker></defs>';
  for (const e of es) {
    const a = pos(e.from), b = pos(e.to);
    const x1 = a.x + W, y1 = a.y + H / 2, x2 = b.x, y2 = b.y + H / 2, mx = (x1 + x2) / 2;
    out += `<path class="edge" d="M${x1} ${y1} C${mx} ${y1} ${mx} ${y2} ${x2 - 2} ${y2}" marker-end="url(#arr)"/>`;
  }
  for (const n of shown) {
    const p = pos(n.id);
    out += `<g class="node st-${esc(n.status)}"><rect x="${p.x}" y="${p.y}" width="${W}" height="${H}" rx="8"/><text x="${p.x + 10}" y="${p.y + 20}" class="nid">${esc(trunc(n.id, 18))}</text><text x="${p.x + 10}" y="${p.y + 37}" class="nsub">${esc(trunc(n.label || '', 24))}</text><text x="${p.x + W - 10}" y="${p.y + 20}" text-anchor="end" class="nst">${esc(n.status)}</text></g>`;
  }
  if (nodes.length > MAX) out += `<text x="${PAD}" y="${height - 4}" class="nsub">and ${nodes.length - MAX} more not drawn</text>`;
  return svgWrap(Math.max(width, 200), Math.max(height, 80), title, `${shown.length} units and ${es.length} dependencies. Arrows point from a dependency to the unit that needs it.`, out);
}

export function statusBoard(m) {
  const rowH = 34, left = 190, W = 760, chipW = 30, chipH = 22;
  const parents = m.parents.length ? m.parents : [];
  let out = '';
  parents.slice(0, 20).forEach((p, i) => {
    const y = 10 + i * rowH;
    out += `<text x="0" y="${y + 15}" class="rowlabel">${esc(trunc(p.id + ' ' + (p.title || ''), 28))}</text><rect class="badge st-${esc(p.status)}" x="${left - 58}" y="${y}" width="52" height="${chipH}" rx="11"/><text x="${left - 32}" y="${y + 15}" text-anchor="middle" class="nst">${esc(p.status)}</text>`;
    const kids = m.children(p.id);
    kids.slice(0, 22).forEach((k, j) => {
      const x = left + j * (chipW + 4);
      out += `<g class="node st-${esc(k.status)}"><title>${esc(k.id + ' ' + (k.title || '') + ' (' + k.status + ')')}</title><rect x="${x}" y="${y}" width="${chipW}" height="${chipH}" rx="5"/><text x="${x + chipW / 2}" y="${y + 15}" text-anchor="middle" class="chip">${esc(k.id.replace(/^.*\./, ''))}</text></g>`;
    });
    if (kids.length > 22) out += `<text x="${left + 22 * (chipW + 4) + 4}" y="${y + 15}" class="nsub">+${kids.length - 22}</text>`;
  });
  const h = Math.max(40, parents.slice(0, 20).length * rowH + 14);
  return svgWrap(W, h, 'Status board by parent', `${parents.length} parent units with the status of each child unit.`, out);
}

export function timelineSvg(m) {
  const W = 760, left = 96, right = 16, lane = 22, top = 14;
  let rows = m.journal.map((r) => ({ t: ms(r.ts), phase: r.phase || 'other', result: String(r.result || '').toLowerCase(), decision: r.decision })).filter((r) => Number.isFinite(r.t));
  if (!rows.length) return svgWrap(W, 50, 'Timeline from the journal', 'The journal has no rows with a valid timestamp.', '<text x="0" y="24" class="nsub">No journal rows yet.</text>');
  const phases = [];
  for (const r of rows) if (!phases.includes(r.phase) && r.phase !== 'start') phases.push(r.phase);
  const shownPhases = phases.slice(0, 8);
  if (phases.length > 8) shownPhases.push('other');
  if (!shownPhases.length) shownPhases.push('start');
  if (rows.length > 400) {
    const keep = rows.filter((r) => r.phase === 'start' || /fail|red|error/.test(r.result));
    const rest = rows.filter((r) => !(r.phase === 'start' || /fail|red|error/.test(r.result)));
    const step = Math.ceil(rest.length / 300);
    rows = keep.concat(rest.filter((_, i) => i % step === 0)).sort((a, b) => a.t - b.t);
  }
  const t0 = Math.min(...rows.map((r) => r.t)), t1 = Math.max(...rows.map((r) => r.t));
  const span = Math.max(1, t1 - t0);
  const x = (t) => left + ((t - t0) / span) * (W - left - right);
  const h = top + shownPhases.length * lane + 34;
  let out = '';
  shownPhases.forEach((p, i) => { out += `<text x="0" y="${top + i * lane + 15}" class="rowlabel">${esc(trunc(p, 14))}</text><line class="grid" x1="${left}" x2="${W - right}" y1="${top + i * lane + 11}" y2="${top + i * lane + 11}"/>`; });
  for (const r of rows) {
    if (r.phase === 'start') { out += `<line class="startline" x1="${x(r.t)}" x2="${x(r.t)}" y1="${top - 4}" y2="${h - 30}"/>`; continue; }
    let i = shownPhases.indexOf(r.phase); if (i < 0) i = shownPhases.indexOf('other'); if (i < 0) continue;
    const cls = /fail|red|error|reject/.test(r.result) ? 'bad' : /pass|ok|green|^0$|done|success/.test(r.result) ? 'good' : 'neutral';
    out += `<circle class="tick ${cls}" cx="${x(r.t)}" cy="${top + i * lane + 11}" r="4"><title>${esc(fmtDate(new Date(r.t).toISOString()) + ' ' + r.phase + ': ' + trunc(r.decision || '', 80))}</title></circle>`;
  }
  const ay = h - 20;
  out += `<line class="grid" x1="${left}" x2="${W - right}" y1="${ay}" y2="${ay}"/><text x="${left}" y="${ay + 14}" class="nsub">${esc(fmtDate(new Date(t0).toISOString()))}</text><text x="${W - right}" y="${ay + 14}" text-anchor="end" class="nsub">${esc(fmtDate(new Date(t1).toISOString()))}</text>`;
  const restarts = rows.filter((r) => r.phase === 'start').length;
  return svgWrap(W, h, 'Timeline from the journal', `${rows.length} journal events across ${shownPhases.length} phases with ${restarts} restart markers. Dashed vertical lines are restarts.`, out);
}

export function budgetSvg(m) {
  const items = budgetInfo(m);
  const W = 760, left = 220, bw = 440, rowH = 32;
  let out = '';
  items.forEach((it, i) => {
    const y = 8 + i * rowH;
    out += `<text x="0" y="${y + 14}" class="rowlabel">${esc(it.label)}</text><rect class="track" x="${left}" y="${y}" width="${bw}" height="16" rx="8"/>`;
    if (it.cap && it.used !== null) {
      const f = Math.min(1, it.used / it.cap);
      out += `<rect class="fill${f >= 0.9 ? ' hot' : ''}" x="${left}" y="${y}" width="${Math.max(4, f * bw)}" height="16" rx="8"/><text x="${left + bw + 10}" y="${y + 13}" class="nsub">${esc(it.used + ' of ' + it.cap)}</text>`;
    } else {
      out += `<text x="${left + bw + 10}" y="${y + 13}" class="nsub">${esc(it.used === null ? 'not recorded' : String(it.used))}${it.cap ? '' : ', no cap'}</text>`;
    }
  });
  return svgWrap(W, 8 + items.length * rowH + 4, 'Budget used against caps', items.map((i) => `${i.label}: ${i.used === null ? 'not recorded' : i.used}${i.cap ? ' of ' + i.cap : ', no cap'}`).join('. '), out);
}

export function scoreSvg(m) {
  const items = m.rubrics.filter((r) => r.composite !== null && Number.isFinite(r.composite)).slice(0, 16);
  if (!items.length) return null;
  const W = 760, left = 220, bw = 440, rowH = 30;
  let out = '';
  const scale = Math.max(...items.map((r) => r.scale));
  items.forEach((r, i) => {
    const y = 8 + i * rowH;
    const w = Math.max(2, (r.composite / scale) * bw);
    out += `<text x="0" y="${y + 14}" class="rowlabel">${esc(trunc(r.name, 30))}</text><rect class="track" x="${left}" y="${y}" width="${bw}" height="16" rx="8"/><rect class="fill" x="${left}" y="${y}" width="${w}" height="16" rx="8"/>`;
    if (r.bar !== null) out += `<line class="barline" x1="${left + (r.bar / scale) * bw}" x2="${left + (r.bar / scale) * bw}" y1="${y - 3}" y2="${y + 19}"/>`;
    out += `<text x="${left + bw + 10}" y="${y + 13}" class="nsub">${esc(String(r.composite))}${r.family ? ' (' + esc(r.family) + ')' : ''}</text>`;
  });
  return svgWrap(W, 8 + items.length * rowH + 4, 'Rubric scores', items.map((r) => `${r.name}: ${r.composite} of ${r.scale}`).join('. ') + '. The vertical mark is the delivery bar where one is set.', out);
}

// ---------- HTML ----------

const CSS = `
:root{--paper:#faf9f6;--surface:#ffffff;--ink:#1b1d21;--muted:#5c626d;--line:#e2e0d8;--accent:#1d5c57;--accent-ink:#ffffff;
--pass:#2d7a4d;--pass-bg:#e6f1ea;--fail:#a93c2c;--fail-bg:#f6e4e0;--warn:#98660f;--warn-bg:#f6ecd6;--act:#2a5aa0;--act-bg:#e3ebf6;--pend:#6b717c;--pend-bg:#eeede8;
--font:system-ui,-apple-system,"Segoe UI",Roboto,Helvetica,Arial,sans-serif;--mono:ui-monospace,"Cascadia Code",Consolas,Menlo,monospace}
:root[data-theme=dark]{--paper:#14161a;--surface:#1b1e23;--ink:#e9e7e1;--muted:#9aa1ad;--line:#2d3139;--accent:#74bdb4;--accent-ink:#0f1a19;
--pass:#6fc08d;--pass-bg:#1c2b22;--fail:#e48a7a;--fail-bg:#321e1a;--warn:#e0b25c;--warn-bg:#2e2616;--act:#8fb4ea;--act-bg:#1a2535;--pend:#9aa1ad;--pend-bg:#23262c}
@media (prefers-color-scheme:dark){:root:not([data-theme=light]){--paper:#14161a;--surface:#1b1e23;--ink:#e9e7e1;--muted:#9aa1ad;--line:#2d3139;--accent:#74bdb4;--accent-ink:#0f1a19;
--pass:#6fc08d;--pass-bg:#1c2b22;--fail:#e48a7a;--fail-bg:#321e1a;--warn:#e0b25c;--warn-bg:#2e2616;--act:#8fb4ea;--act-bg:#1a2535;--pend:#9aa1ad;--pend-bg:#23262c}}
*{box-sizing:border-box}html{color-scheme:light dark}
body{margin:0;background:var(--paper);color:var(--ink);font:400 1rem/1.55 var(--font)}
main{max-width:62rem;margin:0 auto;padding:2rem 1.25rem 6rem}
h1{font-size:1.25rem;font-weight:600;margin:0}h2{font-size:1.25rem;font-weight:600;margin:3rem 0 .25rem}h3{font-size:1rem;font-weight:600;margin:1.5rem 0 .5rem}
p{margin:.4rem 0}.muted{color:var(--muted)}.small{font-size:.8rem}code,pre,.mono{font-family:var(--mono);font-size:.82rem}
pre{background:var(--surface);border:1px solid var(--line);border-radius:8px;padding:.75rem 1rem;overflow:auto;margin:.5rem 0}
.top{display:flex;justify-content:space-between;align-items:baseline;gap:1rem;flex-wrap:wrap}
.hero{margin:2rem 0 1rem}.hero .big{font-size:3.05rem;line-height:1.05;font-weight:650;letter-spacing:-.02em}
.hero .big span{color:var(--muted);font-weight:400}.hero .lead{font-size:1.25rem;margin-top:.4rem}
.meter{display:flex;height:10px;border-radius:5px;overflow:hidden;background:var(--pend-bg);margin:1rem 0 .4rem}
.meter i{display:block;height:100%}.m-passed{background:var(--pass)}.m-active{background:var(--act)}.m-failed,.m-blocked{background:var(--fail)}.m-parked{background:var(--warn)}.m-pending{background:var(--pend);opacity:.35}
.legend{display:flex;gap:1rem;flex-wrap:wrap;font-size:.8rem;color:var(--muted)}
.card{background:var(--surface);border:1px solid var(--line);border-radius:10px;padding:1rem 1.25rem;margin:1rem 0}
.card.needs{border-left:4px solid var(--warn)}.card.clear{border-left:4px solid var(--pass)}
ul.plain{margin:.4rem 0;padding-left:1.2rem}
table{width:100%;border-collapse:collapse;font-size:.88rem;margin:.5rem 0}
th{text-align:left;font-weight:600;color:var(--muted);font-size:.8rem;border-bottom:1px solid var(--line);padding:.4rem .5rem}
td{border-bottom:1px solid var(--line);padding:.45rem .5rem;vertical-align:top}
.chip{display:inline-block;border-radius:999px;padding:0 .55rem;font-size:.75rem;line-height:1.5;border:1px solid var(--line);background:var(--pend-bg);color:var(--pend)}
.chip.passed,.chip.built,.chip.merged,.chip.accepted{background:var(--pass-bg);color:var(--pass);border-color:transparent}
.chip.failed,.chip.blocked,.chip.rejected{background:var(--fail-bg);color:var(--fail);border-color:transparent}
.chip.parked{background:var(--warn-bg);color:var(--warn);border-color:transparent}.chip.active{background:var(--act-bg);color:var(--act);border-color:transparent}
.diagram{width:100%;height:auto;display:block;margin:.5rem 0;overflow:visible}
.diagram text{font-family:var(--font);fill:var(--ink)}.diagram .nid{font-size:12px;font-weight:600}.diagram .nsub,.diagram .rowlabel{font-size:11.5px;fill:var(--muted)}
.diagram .nst{font-size:10px;fill:var(--muted)}.diagram .chip{font-size:10px;fill:var(--ink)}
.diagram .edge{fill:none;stroke:var(--muted);stroke-width:1.2;opacity:.7}.diagram .arrow-head{fill:var(--muted)}
.diagram .node rect,.diagram .badge{fill:var(--pend-bg);stroke:var(--line);stroke-width:1}
.diagram .st-passed rect,.diagram .badge.st-passed{fill:var(--pass-bg);stroke:var(--pass)}.diagram .st-active rect,.diagram .badge.st-active{fill:var(--act-bg);stroke:var(--act)}
.diagram .st-failed rect,.diagram .st-blocked rect,.diagram .badge.st-failed,.diagram .badge.st-blocked{fill:var(--fail-bg);stroke:var(--fail)}
.diagram .st-parked rect,.diagram .badge.st-parked{fill:var(--warn-bg);stroke:var(--warn)}
.diagram .grid{stroke:var(--line);stroke-width:1}.diagram .startline{stroke:var(--muted);stroke-dasharray:3 3;opacity:.6}
.diagram .tick{stroke:var(--surface);stroke-width:1.5}.diagram .tick.good{fill:var(--pass)}.diagram .tick.bad{fill:var(--fail)}.diagram .tick.neutral{fill:var(--muted)}
.diagram .track{fill:var(--pend-bg)}.diagram .fill{fill:var(--accent)}.diagram .fill.hot{fill:var(--fail)}.diagram .barline{stroke:var(--ink);stroke-width:1.5}
details{margin:.4rem 0}summary{cursor:pointer;color:var(--accent)}
.gallery{display:grid;grid-template-columns:repeat(auto-fill,minmax(14rem,1fr));gap:1rem}
.gallery figure{margin:0;background:var(--surface);border:1px solid var(--line);border-radius:8px;overflow:hidden}.gallery img{width:100%;display:block;background:var(--pend-bg)}
.gallery figcaption{padding:.4rem .6rem;font-size:.78rem;color:var(--muted)}
button{font:inherit;font-size:.8rem;border:1px solid var(--line);background:var(--surface);color:var(--ink);border-radius:6px;padding:.15rem .6rem;cursor:pointer}
button.on-accept{background:var(--pass-bg);color:var(--pass);border-color:var(--pass)}button.on-reject{background:var(--fail-bg);color:var(--fail);border-color:var(--fail)}
button.primary{background:var(--accent);color:var(--accent-ink);border-color:var(--accent)}
.fb{display:flex;gap:.3rem;align-items:center;flex-wrap:wrap}.fb input{font:inherit;font-size:.8rem;border:1px solid var(--line);background:var(--paper);color:var(--ink);border-radius:6px;padding:.15rem .4rem;width:9rem}
.bar{position:fixed;left:0;right:0;bottom:0;background:var(--surface);border-top:1px solid var(--line);padding:.6rem 1.25rem;display:flex;gap:1rem;align-items:center;justify-content:center;flex-wrap:wrap;font-size:.85rem}
footer{margin-top:3rem;color:var(--muted);font-size:.8rem}
@media (max-width:40rem){.hero .big{font-size:2.44rem}table{font-size:.8rem}}
@media print{.bar,.fb,button{display:none}}
`;

function chip(s) { return `<span class="chip ${esc(String(s).split(' ')[0])}">${esc(s)}</span>`; }
function fbControl(kind, id) {
  return `<span class="fb" data-kind="${esc(kind)}" data-id="${esc(id)}"><button type="button" data-v="accept">Accept</button><button type="button" data-v="reject">Reject</button><input type="text" placeholder="note" aria-label="Note for ${esc(id)}"></span>`;
}
function table(head, rows, raw = false) {
  if (!rows.length) return '<p class="muted">None.</p>';
  return `<table><thead><tr>${head.map((h) => `<th>${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c) => `<td>${raw ? c : esc(c)}</td>`).join('')}</tr>`).join('')}</tbody></table>`;
}

function imageSrc(m, img, state, embed) {
  if (embed && img.size <= 400 * 1024 && state.total + img.size <= 6 * 1024 * 1024) {
    try {
      const data = fs.readFileSync(img.full).toString('base64');
      const ext = img.file.split('.').pop().toLowerCase();
      const mime = ext === 'svg' ? 'image/svg+xml' : ext === 'jpg' || ext === 'jpeg' ? 'image/jpeg' : 'image/' + ext;
      state.total += img.size;
      return `data:${mime};base64,${data}`;
    } catch { /* fall through */ }
  }
  return 'evidence/' + encodeURI(img.file);
}

export function renderHtml(m, opts = {}) {
  const embed = opts.embed !== false;
  const total = m.units.length;
  const passed = m.units.filter((u) => u.status === 'passed').length;
  const counts = {};
  for (const u of m.units) counts[u.status || 'pending'] = (counts[u.status || 'pending'] || 0) + 1;
  const openQ = m.parked.filter((q) => q.status !== 'answered');
  const ci = continueInfo(m);
  const st = m.state.status || 'unknown';
  const meter = STATUS_ORDER.filter((s) => counts[s]).map((s) => `<i class="m-${s}" style="width:${(counts[s] / Math.max(1, total)) * 100}%" title="${s} ${counts[s]}"></i>`).join('');
  const needsItems = [];
  if (m.flags.stop) needsItems.push('A STOP file is present, so work is paused.');
  if (m.flags.needsHuman) needsItems.push('NEEDS_HUMAN.md exists: ' + trunc(m.needsHumanText.replace(/\s+/g, ' '), 220));
  if (openQ.length) needsItems.push(`${openQ.length} parked question${openQ.length > 1 ? 's' : ''} open: ${openQ.map((q) => q.id).join(', ')}.`);
  if (m.problems.length) needsItems.push(`${m.problems.length} integrity warning${m.problems.length > 1 ? 's' : ''} in the run files.`);

  const parentsOverview = dependencyGraph(
    m.parents.map((p) => ({ id: p.id, label: p.title, status: p.status || 'pending' })),
    m.parents.flatMap((p) => (p.depends_on || []).filter((d) => m.byId.has(d)).map((d) => ({ from: baseParent(m, d), to: p.id }))).filter((e) => e.from !== e.to),
    'Parent task dependencies');
  const details = m.parents.map((p) => {
    const kids = m.children(p.id);
    if (!kids.length) return '';
    const g = dependencyGraph(kids.map((k) => ({ id: k.id, label: k.title, status: k.status || 'pending' })), kids.flatMap((k) => (k.depends_on || []).filter((d) => kids.some((x) => x.id === d)).map((d) => ({ from: d, to: k.id }))), `Subtasks of ${p.id}`);
    return `<details><summary>${esc(p.id)} subtasks (${kids.length})</summary>${g}</details>`;
  }).join('');
  const noParents = m.parents.length === 0 && total > 0 ? dependencyGraph(m.units.map((u) => ({ id: u.id, label: u.title, status: u.status || 'pending' })), m.units.flatMap((u) => (u.depends_on || []).map((d) => ({ from: d, to: u.id }))), 'Unit dependencies') : '';

  const imgState = { total: 0 };
  const gallery = m.evidence.images.length
    ? `<div class="gallery">${m.evidence.images.map((img) => `<figure><img loading="lazy" src="${imageSrc(m, img, imgState, embed)}" alt="${esc(img.file)}"><figcaption>${esc([img.unit, img.viewport ? img.viewport + ' px' : 'viewport unknown', img.theme || 'theme unknown', img.state].filter(Boolean).join(' / '))}<br><span class="mono">${esc(img.file)}</span></figcaption></figure>`).join('')}</div>`
    : '<p class="muted">No screenshots in evidence/.</p>';

  const unitRows = m.units.map((u) => {
    const g = m.git.perUnit[u.id];
    const fb = m.feedback.latest['unit:' + u.id];
    const indent = u.kind === 'sub' ? '&nbsp;&nbsp;&nbsp;' : '';
    return [`${indent}<strong>${esc(u.id)}</strong> ${esc(u.title || '')}`, chip(u.status || 'pending'), chip(stateWord(m, u)) + (fb ? ' <span class="muted small">you: ' + esc(fb.verdict) + '</span>' : ''), esc(`${u.attempts ?? 0}/${u.max_attempts ?? '?'}`), esc(m.git.available ? diffText(g) : 'git skipped'), fbControl('unit', u.id)];
  });

  const checks = checkRows(m);
  const checkRowsHtml = checks.map((r) => [esc(r.id), `<code>${esc(r.cmd)}</code>`, r.exit === null ? '<span class="muted">not run</span>' : `<strong style="color:var(${r.exit === 0 ? '--pass' : '--fail'})">${esc(r.exit)}</strong>`, esc(r.ts ? fmtDate(r.ts) : ''), r.quote.length ? `<details><summary>output</summary><pre>${esc(r.quote.join('\n'))}</pre></details>` : '']);

  const debateRows = m.debates.map((d) => [esc(d.id), chip(String(d.status)), esc(String(d.rounds)), esc(d.models), esc(`${d.counts.blocker} / ${d.counts.major} / ${d.counts.minor}`), esc(`${d.accepted} / ${d.rejected}`), esc(d.excerpt)]);
  const parkedRows = m.parked.map((q) => [esc(q.id), esc(q.class || ''), esc(q.question || ''), esc(q.default_taken || ''), esc(String(q.reversible)), esc((q.blocks || []).join(', ')), esc(q.if_nobody_answers || ''), esc(q.suggested_answer || ''), chip(q.status || 'open') + ' ' + fbControl('parked', q.id)]);
  const decisionRows = m.decisions.map((d, i) => [esc(fmtDate(d.ts)), esc(d.class), esc(d.decision), esc(d.default_taken), esc(d.reversible), `<code>${esc(decisionUndo(d))}</code>`, chip(d.status || 'recorded') + ' ' + fbControl('decision', d.ts + '#' + i)]);

  const scoreChart = scoreSvg(m);
  const meta = { session: m.session, generated: m.now.toISOString(), inbox: path.join(m.runDir, 'inbox') };
  const metaJson = JSON.stringify(meta).replace(/</g, '\\u003c');

  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Longhaul report: ${esc(m.session)}</title><style>${CSS}</style></head>
<body><main>
<div class="top"><div><h1>Longhaul report</h1><div class="muted small">${esc(m.session)}${m.repo ? ' on ' + esc(m.repo) : ''}. Generated ${esc(m.now.toISOString().slice(0, 16).replace('T', ' '))} UTC.</div></div><button type="button" id="theme" aria-label="Switch light and dark">Light / dark</button></div>

<section class="hero" aria-label="Run result">
<div class="big">${passed}<span> of ${total} units verified</span></div>
<div class="lead">Run status: ${esc(st)}. ${esc(ci.next || (total && passed === total ? 'Every unit passed.' : 'Nothing is queued.'))}</div>
<div class="meter" role="img" aria-label="Units by status">${meter}</div>
<div class="legend">${STATUS_ORDER.filter((s) => counts[s]).map((s) => `<span>${esc(s)} ${counts[s]}</span>`).join('')}</div>
</section>

<section class="card ${needsItems.length ? 'needs' : 'clear'}" aria-label="What needs you"><h3 style="margin-top:0">${needsItems.length ? 'What needs you' : 'Nothing needs you right now'}</h3>${needsItems.length ? '<ul class="plain">' + needsItems.map((x) => `<li>${esc(x)}</li>`).join('') + '</ul>' : '<p class="muted">No open questions, no STOP file, no integrity warnings.</p>'}</section>

<h2>Where to continue</h2>
<div class="card">${ci.lines.length ? '<ul class="plain">' + ci.lines.map((l) => `<li>${esc(l)}</li>`).join('') + '</ul>' : ''}
<p class="small muted">Resume, unattended</p><pre>${esc(ci.resumeUnattended)}</pre>${ci.resumeInteractive ? `<p class="small muted">Resume, interactive</p><pre>${esc(ci.resumeInteractive)}</pre>` : ''}
<p class="small muted">Status command</p><pre>${esc(ci.statusCmd)}</pre>
<p class="small">State file <span class="mono">${esc(ci.stateFile)}</span><br>Last green commit <span class="mono">${esc(ci.lastGreen || 'none recorded')}</span></p></div>

<h2>Plan and progress</h2>
<h3>Dependencies between parent tasks</h3>${parentsOverview}${noParents}${details}
<h3>Status board</h3>${statusBoard(m)}
<h3>Timeline</h3>${timelineSvg(m)}
<h3>Budget</h3>${budgetSvg(m)}
${scoreChart ? `<h3>Scores</h3>${scoreChart}<p class="small muted">One judge family can be biased. The family is shown beside each score where it was recorded.</p>` : ''}

<h2>Units</h2>
<p class="muted small">Diff numbers come from git, never from an agent summary. State words: built, merged, accepted. Deployed is never set by Longhaul.</p>
${table(['Unit', 'Status', 'State word', 'Attempts', 'Diff', 'Your verdict'], unitRows, true)}
<details><summary>Revert commands</summary><pre>${esc(revertBlock(m).replace(/^```\n?|\n?```$/g, ''))}</pre></details>

<h2>Checks</h2>
${table(['Unit', 'Command', 'Exit', 'Verified', 'Output'], checkRowsHtml, true)}

<h2>Debate verdicts</h2>
${table(['Parent', 'Status', 'Rounds', 'Models', 'Blocker / major / minor', 'Accepted / rejected', 'Summary'], debateRows, true)}

<h2>Parked questions</h2>
${table(['Id', 'Class', 'Question', 'Default taken', 'Reversible', 'Blocks', 'If nobody answers', 'Suggested', 'Status'], parkedRows, true)}

<h2>Decisions made on your behalf</h2>
${table(['When', 'Class', 'Decision', 'Default taken', 'Reversible', 'How to undo', 'Status'], decisionRows, true)}

<h2>Screenshots</h2>${gallery}

${m.problems.length ? `<h2>Integrity warnings</h2><ul class="plain">${m.problems.map((p) => `<li>${esc(p)}</li>`).join('')}</ul>` : ''}
<footer>Generated from the run files and git. Nothing here was written by a model except the scribe block in the markdown report.</footer>
</main>
<div class="bar"><span id="count" class="muted">No feedback yet.</span><button type="button" class="primary" id="download">Download feedback.json</button><span class="muted small">Save it into the inbox folder of the run directory.</span></div>
<script type="application/json" id="lh-meta">${metaJson}</script>
<script>
(function(){
var meta=JSON.parse(document.getElementById('lh-meta').textContent);
var key='lh-fb-'+meta.session,store={};
try{store=JSON.parse(localStorage.getItem(key)||'{}');}catch(e){store={};}
function save(){try{localStorage.setItem(key,JSON.stringify(store));}catch(e){}}
function paint(){var n=0;for(var k in store){if(store.hasOwnProperty(k))n++;}
document.getElementById('count').textContent=n?n+' item'+(n>1?'s':'')+' with feedback.':'No feedback yet.';
var all=document.querySelectorAll('.fb');for(var i=0;i<all.length;i++){var el=all[i],k2=el.getAttribute('data-kind')+':'+el.getAttribute('data-id'),v=store[k2],bs=el.querySelectorAll('button');
for(var j=0;j<bs.length;j++){bs[j].className=(v&&v.verdict===bs[j].getAttribute('data-v'))?'on-'+v.verdict:'';}
var inp=el.querySelector('input');if(inp&&v&&document.activeElement!==inp)inp.value=v.note||'';}}
document.addEventListener('click',function(e){var b=e.target;if(b.tagName!=='BUTTON')return;var fb=b.closest?b.closest('.fb'):null;if(!fb)return;
var k=fb.getAttribute('data-kind')+':'+fb.getAttribute('data-id'),v=b.getAttribute('data-v'),cur=store[k];
if(cur&&cur.verdict===v){delete store[k];}else{store[k]={kind:fb.getAttribute('data-kind'),id:fb.getAttribute('data-id'),verdict:v,note:fb.querySelector('input').value,ts:new Date().toISOString()};}
save();paint();});
document.addEventListener('input',function(e){var t=e.target;if(t.tagName!=='INPUT')return;var fb=t.closest('.fb');if(!fb)return;var k=fb.getAttribute('data-kind')+':'+fb.getAttribute('data-id');
if(t.value&&!store[k])store[k]={kind:fb.getAttribute('data-kind'),id:fb.getAttribute('data-id'),verdict:'note',note:t.value,ts:new Date().toISOString()};else if(store[k]){store[k].note=t.value;if(!t.value&&store[k].verdict==='note')delete store[k];}
save();paint();});
document.getElementById('download').addEventListener('click',function(){var items=[];for(var k in store){if(store.hasOwnProperty(k))items.push(store[k]);}
var out={version:1,kind:'longhaul-feedback',session:meta.session,generated:new Date().toISOString(),items:items};
var blob=new Blob([JSON.stringify(out,null,2)],{type:'application/json'});var a=document.createElement('a');
var stamp=new Date().toISOString().replace(/[-:]/g,'').slice(0,15);a.href=URL.createObjectURL(blob);a.download='feedback-'+meta.session+'-'+stamp+'.json';
document.body.appendChild(a);a.click();document.body.removeChild(a);});
var root=document.documentElement,saved=null;try{saved=localStorage.getItem('lh-theme');}catch(e){}
if(saved)root.setAttribute('data-theme',saved);
document.getElementById('theme').addEventListener('click',function(){var dark=root.getAttribute('data-theme')?root.getAttribute('data-theme')==='dark':window.matchMedia('(prefers-color-scheme: dark)').matches;
var next=dark?'light':'dark';root.setAttribute('data-theme',next);try{localStorage.setItem('lh-theme',next);}catch(e){}});
paint();
})();
</script></body></html>
`;
}

function baseParent(m, id) {
  const u = m.byId.get(id);
  return u && u.kind === 'sub' && u.parent ? u.parent : id;
}

export function writeHtml(m, outDir, opts = {}) {
  const file = path.join(outDir, `longhaul-${m.session}-report.html`);
  const html = renderHtml(m, opts);
  atomicWrite(file, html);
  return { file, bytes: Buffer.byteLength(html) };
}

// ---------- main ----------

export function main(argv, env = process.env) {
  const args = parseArgs(argv);
  if (args.help || args.h) { process.stdout.write(HELP); return 0; }
  const runDir = resolveRunDir(args, env);
  if (!runDir) { process.stderr.write('Need --run <dir>, env LONGHAUL_RUN, or --repo and --session.\n'); return 2; }
  if (!isDir(runDir)) { process.stderr.write(`Run directory not found: ${runDir}\n`); return 2; }
  const m = loadModel(runDir, { env });
  if (args.check) {
    if (m.problems.length) { process.stdout.write(m.problems.map((p) => 'problem: ' + p).join('\n') + '\n'); return 1; }
    process.stdout.write('ok: no problems found\n');
    return 0;
  }
  const outDir = args['out-dir'] ? path.resolve(String(args['out-dir'])) : runDir;
  fs.mkdirSync(outDir, { recursive: true });
  const summary = { session: m.session, units: m.units.length, passed: m.units.filter((u) => u.status === 'passed').length, problems: m.problems.length };
  if (!args['no-md']) summary.md = writeMarkdown(m, outDir);
  if (!args['no-html']) summary.html = writeHtml(m, outDir, { embed: !args['no-embed'] });
  if (args.json) process.stdout.write(JSON.stringify(summary, null, 2) + '\n');
  else {
    if (summary.md) process.stdout.write(`markdown: ${summary.md.file}${summary.md.changed ? '' : ' (unchanged)'}\n`);
    if (summary.html) process.stdout.write(`html: ${summary.html.file}\n`);
    if (m.problems.length) process.stdout.write(`warnings: ${m.problems.length} (run with --check to list)\n`);
  }
  return 0;
}

const thisFile = fileURLToPath(import.meta.url);
if (process.argv[1] && path.resolve(process.argv[1]) === thisFile) {
  process.exitCode = main(process.argv.slice(2));
}
