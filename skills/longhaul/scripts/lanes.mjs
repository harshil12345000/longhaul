#!/usr/bin/env node
// Longhaul lanes: the watcher for parallel design lanes. A script, not an agent.
// It owns lane folders, frozen inputs, the board, caps, score maths and the
// outside write guard. Node 20+, no dependencies.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';

const HELP = `lanes.mjs: coordinate parallel design lanes (script, not an agent)

Usage: node lanes.mjs <command> [options]   (run directory: --run, env LONGHAUL_RUN, or --repo and --session)

Commands:
  init   --lanes <1-4> --rubric <rubric.json> [--brief f.md] [--taste f.md] [--tokens f.css]
         [--seeds seeds.json] [--max-rounds 2] [--bar 8] [--cap-minutes N]
         Create lanes/lane-a.. , lanes/inputs (frozen, hashed), board.ndjson, inbox, config.json.
  round  start <lane> | end <lane> [--render-ok true|false] [--watch <dir> ...]
         start: enforce STOP, round cap and time cap, snapshot hashes outside the lane, copy steer notes.
         end:   re-hash, fail the pass if anything outside the lane changed, consume steer notes.
  score  <lane> --file <judge.json> [--round N]
         Validate judge JSON, compute the weighted composite (the script computes, not a model).
  board  [--tail N] [--lane x] [--type t] | --add '<json>'   Show or append board events.
  status [--json]      Recompute and write lanes/STATUS.md.
  finish [--winner <lane>] [--merged-composite N]   Pick the winner, write lanes/handoff/.

Rubric JSON: {"version":1,"scale":10,"bar":8,"criteria":[{"id":"layout","weight":0.3}],"gates":[{"id":"detector"}]}
Judge JSON:  {"scores":{"layout":8},"gates":{"detector":0},"render_ok":true,
              "must_fix":[{"viewport":390,"selector":".hero h1","issue":"text clipped","severity":"major"}],
              "judge":{"model":"opus","family":"claude"}}
Closed stop vocabulary: score>=bar, rounds==cap, render.ok==false, human.stop, budget.
Exit codes: 0 ok, 1 failed check or stop condition, 2 usage error.
`;

const HARD_MAX_ROUNDS = 3;
const SKIP_DIRS = new Set(['node_modules', '.git']);
const LETTERS = ['a', 'b', 'c', 'd'];

class Usage extends Error {}
class Fail extends Error {}

export function parseArgs(argv) {
  const a = { _: [], watch: [] };
  for (let i = 0; i < argv.length; i++) {
    const t = argv[i];
    if (t.startsWith('--')) {
      const k = t.slice(2);
      const next = argv[i + 1];
      let v = true;
      if (next !== undefined && !next.startsWith('--')) { v = next; i++; }
      if (k === 'watch') a.watch.push(String(v)); else a[k] = v;
    } else a._.push(t);
  }
  return a;
}

function runDirOf(args, env) {
  if (args.run) return path.resolve(String(args.run));
  if (env.LONGHAUL_RUN) return path.resolve(env.LONGHAUL_RUN);
  if (args.repo && args.session) return path.join(env.LONGHAUL_HOME || path.join(os.homedir(), '.longhaul'), String(args.repo), String(args.session));
  throw new Usage('Need --run <dir>, env LONGHAUL_RUN, or --repo and --session.');
}

const sha256 = (b) => crypto.createHash('sha256').update(b).digest('hex');
const nowIso = () => (process.env.LONGHAUL_NOW ? new Date(process.env.LONGHAUL_NOW).toISOString() : new Date().toISOString());
const exists = (p) => { try { fs.accessSync(p); return true; } catch { return false; } };
const readJson = (p, fb) => { try { return JSON.parse(fs.readFileSync(p, 'utf8').replace(/^﻿/, '')); } catch { return fb; } };
function writeAtomic(p, data) { const t = p + '.tmp-' + process.pid; fs.writeFileSync(t, data); fs.renameSync(t, p); }
const writeJson = (p, o) => writeAtomic(p, JSON.stringify(o, null, 2) + '\n');
const posix = (p) => p.split(path.sep).join('/');

export function snapshot(root, skip = () => false) {
  const out = {};
  if (!exists(root)) return out;
  (function walk(dir) {
    let entries;
    try { entries = fs.readdirSync(dir, { withFileTypes: true }); } catch { return; }
    for (const e of entries) {
      const full = path.join(dir, e.name);
      const rel = posix(path.relative(root, full));
      if (e.isDirectory()) { if (SKIP_DIRS.has(e.name) || skip(rel + '/')) continue; walk(full); continue; }
      if (skip(rel)) continue;
      try {
        const st = fs.statSync(full);
        out[rel] = st.size > 50 * 1024 * 1024 ? `big:${st.size}:${st.mtimeMs}` : sha256(fs.readFileSync(full));
      } catch { /* vanished */ }
    }
  })(root);
  return out;
}

export function diffSnap(a, b) {
  const ch = [];
  for (const k of Object.keys(a)) { if (!(k in b)) ch.push('removed ' + k); else if (a[k] !== b[k]) ch.push('changed ' + k); }
  for (const k of Object.keys(b)) if (!(k in a)) ch.push('added ' + k);
  return ch;
}

// ---------- context ----------

function ctx(args, env = process.env) {
  const run = runDirOf(args, env);
  const ld = path.join(run, 'lanes');
  return {
    run, ld,
    cfgFile: path.join(ld, 'config.json'), stateFile: path.join(ld, 'lanes-state.json'), board: path.join(ld, 'board.ndjson'),
    lock: path.join(ld, 'inputs', 'inputs.lock.json'), guardDir: path.join(ld, '.guard'), inbox: path.join(ld, 'inbox')
  };
}
function loadCfg(c) {
  const cfg = readJson(c.cfgFile, null);
  if (!cfg) throw new Fail(`Lanes are not initialised in ${c.ld}. Run: lanes.mjs init`);
  return cfg;
}
function loadState(c) { return readJson(c.stateFile, { clock: 0, lanes: {} }); }
function saveState(c, s) { writeJson(c.stateFile, s); }
function laneDir(c, lane) { return path.join(c.ld, 'lane-' + lane); }
function checkLane(cfg, lane) {
  if (!lane || !cfg.lanes.includes(lane)) throw new Usage(`Unknown lane "${lane}". Lanes: ${cfg.lanes.join(', ')}`);
}

function addEvent(c, type, lane, data = {}) {
  let seq = 1;
  try { seq = fs.readFileSync(c.board, 'utf8').split('\n').filter(Boolean).length + 1; } catch { /* new file */ }
  const ev = { ts: nowIso(), seq, type, lane: lane || null, ...data };
  fs.appendFileSync(c.board, JSON.stringify(ev) + '\n');
  return ev;
}

// ---------- rubric ----------

export function validateRubric(r) {
  const errs = [];
  if (!r || typeof r !== 'object') return ['rubric is not an object'];
  if (!Array.isArray(r.criteria) || r.criteria.length === 0) errs.push('rubric needs a non empty criteria array');
  const ids = new Set();
  for (const c of r.criteria || []) {
    if (!c || typeof c.id !== 'string' || !c.id) errs.push('criterion without an id');
    else if (ids.has(c.id)) errs.push('duplicate criterion id ' + c.id);
    else ids.add(c.id);
    if (!(Number(c.weight) > 0)) errs.push(`criterion ${c && c.id} needs a weight above 0`);
  }
  if (r.scale !== undefined && !(Number(r.scale) > 0)) errs.push('scale must be a positive number');
  if (r.bar !== undefined && !(Number(r.bar) >= 0)) errs.push('bar must be a number');
  return errs;
}

export function computeComposite(rubric, scores) {
  let sw = 0, s = 0;
  for (const c of rubric.criteria) { sw += Number(c.weight); s += Number(c.weight) * Number(scores[c.id]); }
  return Math.round((s / sw) * 100) / 100;
}

export function validateJudge(rubric, j) {
  const errs = [];
  const clean = {};
  if (!j || typeof j !== 'object') return { errs: ['judge output is not a JSON object'], clean };
  const scale = Number(rubric.scale) || 10;
  const sc = j.scores;
  if (!sc || typeof sc !== 'object') errs.push('scores object missing');
  else {
    const want = rubric.criteria.map((c) => c.id);
    for (const id of want) {
      const v = sc[id];
      if (typeof v !== 'number' || !Number.isFinite(v)) errs.push(`score for ${id} missing or not a number`);
      else if (v < 0 || v > scale) errs.push(`score for ${id} is outside 0 to ${scale}`);
    }
    for (const k of Object.keys(sc)) if (!want.includes(k)) errs.push(`unknown criterion ${k}`);
  }
  const gates = Array.isArray(rubric.gates) ? rubric.gates : [];
  const gv = j.gates && typeof j.gates === 'object' ? j.gates : {};
  for (const g of gates) if (!(g.id in gv)) errs.push(`gate result for ${g.id} missing`);
  if (j.render_ok !== undefined && typeof j.render_ok !== 'boolean') errs.push('render_ok must be true or false');
  if (j.must_fix !== undefined && !Array.isArray(j.must_fix)) errs.push('must_fix must be an array');
  const kept = [];
  let dropped = 0;
  for (const f of Array.isArray(j.must_fix) ? j.must_fix : []) {
    const ok = f && (typeof f.viewport === 'number' || (typeof f.viewport === 'string' && f.viewport.trim())) && typeof f.selector === 'string' && f.selector.trim() && typeof f.issue === 'string' && f.issue.trim();
    if (ok) kept.push({ viewport: f.viewport, selector: f.selector, issue: f.issue, severity: ['blocker', 'major', 'minor'].includes(f.severity) ? f.severity : 'major' });
    else dropped++;
  }
  clean.scores = sc; clean.gates = gv; clean.render_ok = j.render_ok !== false; clean.must_fix = kept; clean.dropped_findings = dropped;
  clean.judge = j.judge && typeof j.judge === 'object' ? { model: String(j.judge.model || ''), family: String(j.judge.family || '') } : { model: '', family: '' };
  return { errs, clean };
}

// ---------- init ----------

function cmdInit(args, env) {
  const c = ctx(args, env);
  if (exists(c.cfgFile)) throw new Fail('Lanes are already initialised. Inputs are frozen; start a new run for a new design phase.');
  const n = Number(args.lanes || 3);
  if (!Number.isInteger(n) || n < 1 || n > 4) throw new Usage('--lanes must be 1 to 4');
  if (!args.rubric || args.rubric === true) throw new Usage('--rubric <file> is required');
  const rubricSrc = path.resolve(String(args.rubric));
  const rubric = readJson(rubricSrc, null);
  const errs = validateRubric(rubric);
  if (errs.length) throw new Fail('Rubric invalid: ' + errs.join('; '));
  const maxRounds = Math.min(HARD_MAX_ROUNDS, Number(args['max-rounds'] || 2));
  if (!(maxRounds >= 1)) throw new Usage('--max-rounds must be at least 1');
  const lanes = LETTERS.slice(0, n);
  fs.mkdirSync(path.join(c.ld, 'inputs'), { recursive: true });
  const inputs = { 'rubric.json': rubricSrc };
  for (const [flag, name] of [['brief', 'brief.md'], ['taste', 'taste.md'], ['tokens', 'tokens.css']]) {
    if (args[flag] && args[flag] !== true) {
      const p = path.resolve(String(args[flag]));
      if (!exists(p)) throw new Usage(`--${flag} file not found: ${p}`);
      inputs[name] = p;
    }
  }
  const files = {};
  for (const [name, src] of Object.entries(inputs)) {
    const dest = path.join(c.ld, 'inputs', name);
    fs.copyFileSync(src, dest);
    files[name] = sha256(fs.readFileSync(dest));
    try { fs.chmodSync(dest, 0o444); } catch { /* best effort */ }
  }
  writeJson(c.lock, { frozen_at: nowIso(), files });
  let seeds = [];
  if (args.seeds && args.seeds !== true) seeds = readJson(path.resolve(String(args.seeds)), []);
  const state = { clock: 0, lanes: {} };
  lanes.forEach((l, i) => {
    const d = laneDir(c, l);
    fs.mkdirSync(path.join(d, 'out'), { recursive: true });
    fs.mkdirSync(path.join(d, 'rounds'), { recursive: true });
    fs.mkdirSync(path.join(d, 'inputs'), { recursive: true });
    for (const name of Object.keys(files)) {
      const dest = path.join(d, 'inputs', name);
      fs.copyFileSync(path.join(c.ld, 'inputs', name), dest);
      try { fs.chmodSync(dest, 0o444); } catch { /* best effort */ }
    }
    if (typeof seeds[i] === 'string') fs.writeFileSync(path.join(d, 'seed.md'), seeds[i].trim() + '\n');
    state.lanes[l] = { status: 'idle', active: false, rounds_started: 0, rounds_ended: 0, stop_reason: null, passes: [] };
  });
  for (const d of ['inbox', path.join('inbox', 'done'), 'handoff', path.join('compare', 'blind'), '.guard']) fs.mkdirSync(path.join(c.ld, d), { recursive: true });
  const cfg = { version: 1, created: nowIso(), lanes, max_rounds: maxRounds, hard_max_rounds: HARD_MAX_ROUNDS, bar: Number.isFinite(Number(rubric.bar)) ? Number(rubric.bar) : Number(args.bar || 8), time_cap_minutes: args['cap-minutes'] ? Number(args['cap-minutes']) : null, dropped: [], fast_lane: n === 1 };
  writeJson(c.cfgFile, cfg);
  saveState(c, state);
  addEvent(c, 'init', null, { lanes, max_rounds: maxRounds, bar: cfg.bar, inputs: files });
  writeStatus(c);
  out(`initialised ${lanes.length} lane${lanes.length > 1 ? 's' : ''} in ${c.ld}`);
  out(`frozen inputs: ${Object.entries(files).map(([k, v]) => k + ' ' + v.slice(0, 8)).join(', ')}`);
  return 0;
}

function out(s) { process.stdout.write(s + '\n'); }

function verifyInputs(c, cfg) {
  const lock = readJson(c.lock, null);
  if (!lock) throw new Fail('inputs.lock.json is missing');
  const bad = [];
  const roots = [path.join(c.ld, 'inputs'), ...cfg.lanes.map((l) => path.join(laneDir(c, l), 'inputs'))];
  for (const root of roots) {
    for (const [name, h] of Object.entries(lock.files)) {
      const p = path.join(root, name);
      if (!exists(p) || sha256(fs.readFileSync(p)) !== h) bad.push(posix(path.relative(c.ld, p)));
    }
  }
  if (bad.length) throw new Fail('Frozen inputs changed or missing: ' + bad.join(', '));
}

// ---------- round ----------

function elapsedMinutes(cfg) { return (Date.parse(nowIso()) - Date.parse(cfg.created)) / 60000; }
function pendingSteer(c, lane) {
  const files = [];
  for (const name of [`steer-${lane}.md`, 'steer-all.md']) { const p = path.join(c.inbox, name); if (exists(p)) files.push(p); }
  return files;
}
function overlapSkip(state, lane, startClock, endClock) {
  const skip = new Set();
  for (const [l, st] of Object.entries(state.lanes)) {
    if (l === lane) continue;
    for (const p of st.passes) {
      const pend = p.end === null || p.end === undefined ? Infinity : p.end;
      if (p.start <= endClock && pend >= startClock) skip.add(l);
    }
  }
  return skip;
}
function outsideSnapshot(c, cfg, lane, skipLanes, watch) {
  const skip = (rel) => {
    if (rel === 'lanes-state.json' || rel === 'board.ndjson' || rel === 'STATUS.md') return true;
    if (rel.startsWith('inbox/') || rel.startsWith('compare/') || rel.startsWith('.guard/')) return true;
    if (rel.includes('.tmp-')) return true;
    if (/^lane-[a-z]\/(result\.json|rounds\/r\d+\/(score\.json|must-fix\.md|steer\.md))$/.test(rel)) return true;
    const m = /^lane-([a-z])\//.exec(rel);
    if (m && (m[1] === lane || skipLanes.has(m[1]))) return true;
    return false;
  };
  const snap = { lanes_root: snapshot(c.ld, skip) };
  for (const w of watch) snap['watch:' + path.resolve(w)] = snapshot(path.resolve(w));
  return snap;
}
function ownFrozen(c, lane) {
  const d = laneDir(c, lane);
  const s = snapshot(path.join(d, 'inputs'));
  const r = path.join(d, 'result.json');
  const o = {};
  for (const [k, v] of Object.entries(s)) o['inputs/' + k] = v;
  if (exists(r)) o['result.json'] = sha256(fs.readFileSync(r));
  return o;
}

function cmdRound(args, env) {
  const c = ctx(args, env);
  const cfg = loadCfg(c);
  const sub = args._[1];
  const lane = args._[2];
  if (sub !== 'start' && sub !== 'end') throw new Usage('round needs start or end');
  checkLane(cfg, lane);
  const state = loadState(c);
  const ls = state.lanes[lane];
  if (sub === 'start') return roundStart(c, cfg, state, ls, lane, args);
  return roundEnd(c, cfg, state, ls, lane, args);
}

function stopLane(c, state, ls, lane, reason) {
  ls.status = 'stopped'; ls.stop_reason = reason;
  saveState(c, state);
  addEvent(c, 'stop', lane, { reason });
  writeStatus(c);
  out(`stop: ${reason}`);
  return 1;
}

function roundStart(c, cfg, state, ls, lane, args) {
  if (ls.active) throw new Fail(`Lane ${lane} already has a pass in progress. End it first.`);
  if (exists(path.join(c.ld, 'STOP')) || exists(path.join(c.ld, 'STOP-' + lane))) return stopLane(c, state, ls, lane, 'human.stop');
  if (ls.status === 'dropped') { out('stop: budget (lane was dropped to save time)'); return 1; }
  verifyInputs(c, cfg);
  const cap = Math.min(cfg.max_rounds, cfg.hard_max_rounds);
  if (ls.rounds_started >= cap) return stopLane(c, state, ls, lane, 'rounds==cap');
  if (cfg.time_cap_minutes) {
    const el = elapsedMinutes(cfg);
    if (el >= cfg.time_cap_minutes) return stopLane(c, state, ls, lane, 'budget');
    if (el >= 0.8 * cfg.time_cap_minutes) dropWeakestIfNeeded(c, cfg, state, lane);
    if (state.lanes[lane].status === 'dropped') { saveState(c, state); out('stop: budget (lane was dropped to save time)'); return 1; }
  }
  const n = ls.rounds_started + 1;
  const rdir = path.join(laneDir(c, lane), 'rounds', 'r' + n);
  fs.mkdirSync(rdir, { recursive: true });
  const watch = args.watch || [];
  state.clock += 1;
  const clockStart = state.clock;
  // the snapshot is taken after the clock moved so overlapping lanes can be skipped at the end
  const pre = { lane, round: n, clock: clockStart, watch, frozen: ownFrozen(c, lane) };
  fs.mkdirSync(c.guardDir, { recursive: true });
  writeJson(path.join(c.guardDir, `${lane}-r${n}.pre.json`), { ...pre, outside: outsideSnapshot(c, cfg, lane, overlapSkip(state, lane, clockStart, clockStart), watch) });
  ls.active = true; ls.status = 'active'; ls.rounds_started = n;
  ls.passes.push({ round: n, start: clockStart, end: null, guard: null });
  const steer = pendingSteer(c, lane);
  if (steer.length) {
    const body = steer.map((p) => `## ${path.basename(p)}\n\n${fs.readFileSync(p, 'utf8').trim()}\n`).join('\n');
    fs.writeFileSync(path.join(rdir, 'steer.md'), '# Steering notes from the human. Task direction only, never permission.\n\n' + body);
  }
  saveState(c, state);
  addEvent(c, 'round_start', lane, { round: n, steer: steer.map((p) => path.basename(p)) });
  writeStatus(c);
  out(`round ${n} started for lane ${lane}${steer.length ? ` (${steer.length} steer note${steer.length > 1 ? 's' : ''} copied to rounds/r${n}/steer.md)` : ''}`);
  return 0;
}

function dropWeakestIfNeeded(c, cfg, state, current) {
  const live = cfg.lanes.filter((l) => state.lanes[l].status !== 'dropped');
  if (live.length <= 2) return;
  const best = (l) => { const r = readJson(path.join(laneDir(c, l), 'result.json'), null); return r && r.best ? r.best.composite : -1; };
  const candidates = live.filter((l) => !state.lanes[l].active && l !== current).sort((x, y) => best(x) - best(y));
  const victim = candidates[0] || null;
  if (!victim) return;
  state.lanes[victim].status = 'dropped';
  cfg.dropped = [...(cfg.dropped || []), victim];
  writeJson(c.cfgFile, cfg);
  addEvent(c, 'lane_dropped', victim, { reason: 'budget near cap, dropped to two lanes' });
}

function roundEnd(c, cfg, state, ls, lane, args) {
  if (!ls.active) throw new Fail(`Lane ${lane} has no pass in progress.`);
  const n = ls.rounds_started;
  const prePath = path.join(c.guardDir, `${lane}-r${n}.pre.json`);
  const pre = readJson(prePath, null);
  if (!pre) throw new Fail('Guard snapshot missing for this pass: ' + prePath);
  state.clock += 1;
  const pass = ls.passes[ls.passes.length - 1];
  pass.end = state.clock;
  const skip = overlapSkip(state, lane, pass.start, pass.end);
  const post = outsideSnapshot(c, cfg, lane, skip, pre.watch || []);
  const preSkip = overlapSkip(state, lane, pass.start, pass.start);
  // compare only the areas that were scanned in both snapshots
  const violations = [];
  for (const key of Object.keys(pre.outside)) {
    const a = pre.outside[key], b = post[key] || {};
    const filt = (m) => Object.fromEntries(Object.entries(m).filter(([rel]) => {
      const mm = /^lane-([a-z])\//.exec(rel);
      return !(mm && skip.has(mm[1]));
    }));
    for (const d of diffSnap(filt(a), filt(b))) violations.push(`${key === 'lanes_root' ? 'lanes/' : key.replace('watch:', '') + '/'}${d.replace(/^(\w+) /, '$1 ').split(' ').slice(1).join(' ')} (${d.split(' ')[0]})`);
  }
  void preSkip;
  for (const d of diffSnap(pre.frozen, ownFrozen(c, lane))) violations.push(`lane-${lane}/${d.split(' ').slice(1).join(' ')} (${d.split(' ')[0]}, frozen in lane)`);
  const renderOk = String(args['render-ok'] ?? 'true') !== 'false';
  ls.active = false; ls.rounds_ended = n;
  pass.guard = violations.length ? 'failed' : 'ok';
  pass.render_ok = renderOk;
  ls.status = 'idle';
  // consume steer notes after the pass
  const done = path.join(c.inbox, 'done');
  fs.mkdirSync(done, { recursive: true });
  const stamp = nowIso().replace(/[:.]/g, '-');
  const lanePath = path.join(c.inbox, `steer-${lane}.md`);
  if (exists(lanePath)) fs.renameSync(lanePath, path.join(done, `${stamp}-steer-${lane}.md`));
  const anyActive = Object.values(state.lanes).some((x) => x.active);
  const allPath = path.join(c.inbox, 'steer-all.md');
  if (!anyActive && exists(allPath)) fs.renameSync(allPath, path.join(done, `${stamp}-steer-all.md`));
  saveState(c, state);
  if (violations.length) {
    addEvent(c, 'guard_violation', lane, { round: n, changes: violations.slice(0, 25), total: violations.length });
    writeStatus(c);
    out(`guard failed for lane ${lane} round ${n}: ${violations.length} change${violations.length > 1 ? 's' : ''} outside the lane`);
    for (const v of violations.slice(0, 10)) out('  ' + v);
    return 1;
  }
  addEvent(c, 'round_end', lane, { round: n, render_ok: renderOk });
  writeStatus(c);
  out(`round ${n} ended for lane ${lane}; no writes outside the lane found${renderOk ? '' : '; render failed, score will be zero'}`);
  return 0;
}

// ---------- score ----------

function verifyResult(c, state, lane) {
  const p = path.join(laneDir(c, lane), 'result.json');
  const want = state.lanes[lane].result_sha;
  if (!want && !exists(p)) return;
  if (!exists(p) || sha256(fs.readFileSync(p)) !== want) throw new Fail('lane-' + lane + '/result.json was changed outside lanes.mjs');
}

function cmdScore(args, env) {
  const c = ctx(args, env);
  const cfg = loadCfg(c);
  const lane = args._[1];
  checkLane(cfg, lane);
  if (!args.file || args.file === true) throw new Usage('--file <judge.json> is required');
  verifyInputs(c, cfg);
  const state = loadState(c);
  const ls = state.lanes[lane];
  const rubric = readJson(path.join(laneDir(c, lane), 'inputs', 'rubric.json'), null);
  const round = Number(args.round || ls.rounds_ended || ls.rounds_started);
  if (!(round >= 1) || round > ls.rounds_started) throw new Usage(`Lane ${lane} has no round ${round || '?'} to score`);
  if (ls.active && round === ls.rounds_started) throw new Fail('That round is still in progress. End it before scoring.');
  const rdir = path.join(laneDir(c, lane), 'rounds', 'r' + round);
  if (exists(path.join(rdir, 'score.json'))) throw new Fail(`Round ${round} of lane ${lane} is already scored.`);
  const raw = readJson(path.resolve(String(args.file)), null);
  const { errs, clean } = validateJudge(rubric, raw);
  if (errs.length) { addEvent(c, 'score_rejected', lane, { round, errors: errs }); out('judge output rejected (malformed output counts as a fail, never a pass):'); errs.forEach((e) => out('  ' + e)); return 1; }
  const pass = ls.passes.find((p) => p.round === round);
  const guardOk = !pass || pass.guard !== 'failed';
  const renderOk = clean.render_ok && !(pass && pass.render_ok === false);
  const gatesOk = Object.values(clean.gates || {}).every((v) => v === 0 || v === true) && (rubric.gates || []).every((g) => clean.gates[g.id] === 0 || clean.gates[g.id] === true);
  const composite = renderOk ? computeComposite(rubric, clean.scores) : 0;
  const bar = Number.isFinite(Number(rubric.bar)) ? Number(rubric.bar) : cfg.bar;
  const entry = { round, composite, gates_ok: gatesOk, render_ok: renderOk, guard_ok: guardOk, must_fix_count: clean.must_fix.length, blocking_must_fix: clean.must_fix.filter((f) => f.severity === 'blocker' || f.severity === 'major').length, dropped_findings: clean.dropped_findings, judge: clean.judge, scores: clean.scores };
  writeJson(path.join(rdir, 'score.json'), { ...entry, bar, must_fix: clean.must_fix, gates: clean.gates, scored_at: nowIso() });
  if (clean.must_fix.length) fs.writeFileSync(path.join(rdir, 'must-fix.md'), '# Must fix before the next round\n\n' + clean.must_fix.map((f) => `- [${f.severity}] viewport ${f.viewport}, selector ${f.selector}: ${f.issue}`).join('\n') + '\n');
  verifyResult(c, state, lane);
  const res = readJson(path.join(laneDir(c, lane), 'result.json'), { lane, rounds: [] });
  res.rounds = res.rounds.filter((r) => r.round !== round).concat(entry).sort((a, b) => a.round - b.round);
  res.lane = lane; res.bar = bar; res.scale = Number(rubric.scale) || 10;
  const eligible = res.rounds.filter((r) => r.gates_ok && r.render_ok && r.guard_ok);
  const pool = eligible.length ? eligible : res.rounds;
  const best = pool.reduce((b, r) => (b === null || r.composite > b.composite ? r : b), null);
  res.best = { round: best.round, composite: best.composite, eligible: eligible.length > 0 };
  const latest = res.rounds[res.rounds.length - 1];
  res.regression = latest.round !== best.round && latest.composite < best.composite;
  if (res.regression) res.revert_to_round = best.round; else delete res.revert_to_round;
  res.judge_family = clean.judge.family || res.judge_family || '';
  let stop = null;
  if (!latest.render_ok) stop = 'render.ok==false';
  else if (latest.gates_ok && latest.guard_ok && latest.composite >= bar) stop = 'score>=bar';
  else if (res.rounds.length >= Math.min(cfg.max_rounds, cfg.hard_max_rounds)) stop = 'rounds==cap';
  res.stop_reason = stop;
  writeJson(path.join(laneDir(c, lane), 'result.json'), res);
  ls.result_sha = sha256(fs.readFileSync(path.join(laneDir(c, lane), 'result.json')));
  saveState(c, state);
  if (stop) { ls.status = 'stopped'; ls.stop_reason = stop; saveState(c, state); }
  addEvent(c, 'score', lane, { round, composite, gates_ok: gatesOk, render_ok: renderOk, must_fix: clean.must_fix.length, stop });
  writeStatus(c);
  out(`lane ${lane} round ${round}: composite ${composite} of ${res.scale} (bar ${bar}), gates ${gatesOk ? 'ok' : 'FAILED'}, render ${renderOk ? 'ok' : 'FAILED'}, must fix ${clean.must_fix.length}${clean.dropped_findings ? `, dropped ${clean.dropped_findings} finding(s) without viewport and selector` : ''}`);
  if (res.regression) out(`regression: best is round ${best.round}; keep or revert to that round`);
  if (stop) out(`stop: ${stop}`);
  return 0;
}

// ---------- board ----------

function cmdBoard(args, env) {
  const c = ctx(args, env);
  loadCfg(c);
  if (args.add) {
    let ev;
    try { ev = JSON.parse(String(args.add)); } catch { throw new Usage('--add needs a JSON object'); }
    const allowed = ['taste-request', 'note'];
    if (!ev || !allowed.includes(ev.type)) throw new Usage('only these event types can be added by hand: ' + allowed.join(', '));
    const { type, lane, ...rest } = ev;
    const e = addEvent(c, type, lane || null, rest);
    out(`added event ${e.seq}`);
    return 0;
  }
  let lines = [];
  try { lines = fs.readFileSync(c.board, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)); } catch { /* empty */ }
  if (args.lane) lines = lines.filter((e) => e.lane === args.lane);
  if (args.type) lines = lines.filter((e) => e.type === args.type);
  if (args.tail) lines = lines.slice(-Number(args.tail));
  for (const e of lines) out(JSON.stringify(e));
  return 0;
}

// ---------- status ----------

function laneSummary(c, cfg, state, l) {
  const st = state.lanes[l];
  const res = readJson(path.join(laneDir(c, l), 'result.json'), null);
  const rs = res ? res.rounds : [];
  const trend = rs.length < 2 ? 'none' : rs[rs.length - 1].composite > rs[rs.length - 2].composite ? 'up' : rs[rs.length - 1].composite < rs[rs.length - 2].composite ? 'down' : 'flat';
  let shots = [];
  const rd = path.join(laneDir(c, l), 'rounds', 'r' + Math.max(1, st.rounds_started));
  try { shots = fs.readdirSync(rd).filter((f) => /\.(png|jpe?g|webp)$/i.test(f)).map((f) => posix(path.join('lane-' + l, 'rounds', 'r' + st.rounds_started, f))); } catch { /* none */ }
  return {
    lane: l, state: st.status, round: st.rounds_started, rounds_cap: Math.min(cfg.max_rounds, cfg.hard_max_rounds),
    best: res && res.best ? res.best.composite : null, latest: rs.length ? rs[rs.length - 1].composite : null, trend,
    stop: st.stop_reason || null, regression: !!(res && res.regression), screenshots: shots
  };
}

export function statusData(c) {
  const cfg = loadCfg(c);
  const state = loadState(c);
  const lanes = cfg.lanes.map((l) => laneSummary(c, cfg, state, l));
  let steer = [];
  try { steer = fs.readdirSync(c.inbox).filter((f) => /^steer-.*\.md$/.test(f)); } catch { /* none */ }
  return {
    lanes, bar: cfg.bar, max_rounds: cfg.max_rounds, elapsed_minutes: Math.round(elapsedMinutes(cfg)), time_cap_minutes: cfg.time_cap_minutes,
    pending_steer: steer, stop: exists(path.join(c.ld, 'STOP')), dropped: cfg.dropped || [], fast_lane: !!cfg.fast_lane
  };
}

function writeStatus(c) {
  if (!exists(c.cfgFile)) return null;
  const d = statusData(c);
  const rows = d.lanes.map((l) => `| ${l.lane} | ${l.state} | ${l.round} of ${l.rounds_cap} | ${l.best ?? 'none'} | ${l.latest ?? 'none'} | ${l.trend} | ${l.stop || ''}${l.regression ? ' regression' : ''} |`);
  const md = [
    '# Design lanes status',
    '',
    `Updated ${nowIso()}. Delivery bar ${d.bar}. Round cap ${d.max_rounds}. Elapsed ${d.elapsed_minutes} minutes${d.time_cap_minutes ? ' of ' + d.time_cap_minutes : ''}.`,
    d.stop ? '\nA STOP file is present. All lanes halt at the next safe point.\n' : '',
    '| Lane | State | Round | Best | Latest | Trend | Stop reason |',
    '| --- | --- | --- | --- | --- | --- | --- |',
    ...rows,
    '',
    `Pending steering notes: ${d.pending_steer.length ? d.pending_steer.join(', ') : 'none'}. Drop a note as inbox/steer-<lane>.md or inbox/steer-all.md. It is read after the lane's current pass.`,
    d.dropped.length ? `Dropped lanes: ${d.dropped.join(', ')}.` : '',
    '',
    '## Latest screenshots',
    '',
    ...d.lanes.map((l) => `Lane ${l.lane}: ${l.screenshots.length ? l.screenshots.map((s) => `[${path.basename(s)}](${s})`).join(', ') : 'none yet'}`),
    ''
  ].join('\n');
  writeAtomic(path.join(c.ld, 'STATUS.md'), md);
  return d;
}

function cmdStatus(args, env) {
  const c = ctx(args, env);
  const d = writeStatus(c) || (() => { throw new Fail('Lanes are not initialised.'); })();
  if (args.json) { out(JSON.stringify(d, null, 2)); return 0; }
  out(`lanes: ${d.lanes.length}, bar ${d.bar}, elapsed ${d.elapsed_minutes} min${d.stop ? ', STOP present' : ''}`);
  for (const l of d.lanes) out(`  ${l.lane}: ${l.state}, round ${l.round}/${l.rounds_cap}, best ${l.best ?? 'none'}, latest ${l.latest ?? 'none'}, trend ${l.trend}${l.stop ? ', stop ' + l.stop : ''}`);
  out(`steer notes pending: ${d.pending_steer.length}`);
  return 0;
}

// ---------- finish ----------

function cmdFinish(args, env) {
  const c = ctx(args, env);
  const cfg = loadCfg(c);
  const state = loadState(c);
  const rank = {};
  const wins = Object.fromEntries(cfg.lanes.map((l) => [l, 0]));
  const blindDir = path.join(c.ld, 'compare', 'blind');
  let pairs = 0;
  try {
    for (const p of fs.readdirSync(blindDir)) {
      const w = readJson(path.join(blindDir, p, 'winner.json'), null);
      if (w) { pairs++; if (w.winner_lane && wins[w.winner_lane] !== undefined) wins[w.winner_lane]++; }
    }
  } catch { /* no pairwise */ }
  for (const l of cfg.lanes) {
    if (state.lanes[l].status === 'dropped') continue;
    verifyResult(c, state, l);
    const res = readJson(path.join(laneDir(c, l), 'result.json'), null);
    if (!res || !res.best) continue;
    const bestRound = res.rounds.find((r) => r.round === res.best.round);
    rank[l] = { lane: l, wins: wins[l], composite: res.best.composite, clean: !!(bestRound && bestRound.gates_ok && bestRound.render_ok && bestRound.guard_ok && bestRound.blocking_must_fix === 0), round: res.best.round };
  }
  const ranked = Object.values(rank).sort((a, b) => b.wins - a.wins || Number(b.clean) - Number(a.clean) || b.composite - a.composite);
  if (!ranked.length && !args.winner) throw new Fail('No scored lane found. Score at least one round first.');
  let winner = null, tie = false, human = false;
  if (args.winner && args.winner !== true) {
    checkLane(cfg, String(args.winner));
    winner = String(args.winner); human = true;
  } else if (ranked.length === 1) winner = ranked[0].lane;
  else {
    const [a, b] = ranked;
    if (a.wins === b.wins && a.clean === b.clean && a.composite === b.composite) tie = true; else winner = a.lane;
  }
  const hd = path.join(c.ld, 'handoff');
  fs.mkdirSync(hd, { recursive: true });
  let policy = 'winner';
  if (winner) {
    const src = path.join(laneDir(c, winner), 'out');
    const dest = path.join(hd, 'winner');
    fs.rmSync(dest, { recursive: true, force: true });
    fs.cpSync(src, dest, { recursive: true });
    for (const name of ['taste.md', 'tokens.css', 'rubric.json', 'brief.md']) {
      const p = path.join(c.ld, 'inputs', name);
      if (exists(p)) { const d = path.join(hd, name === 'taste.md' ? 'TASTE.md' : name); fs.rmSync(d, { force: true }); fs.writeFileSync(d, fs.readFileSync(p)); }
    }
    if (args['merged-composite'] !== undefined) {
      const mc = Number(args['merged-composite']);
      if (!Number.isFinite(mc)) throw new Usage('--merged-composite must be a number');
      policy = mc >= rank[winner].composite ? 'merged_ok' : 'keep_winner_untouched';
    }
  } else {
    fs.writeFileSync(path.join(hd, 'DECISION_NEEDED.md'), 'In short: the top two lanes tie on wins, cleanliness and composite score.\n\nPick one with: lanes.mjs finish --winner <lane>\n\nCandidates: ' + ranked.slice(0, 2).map((r) => r.lane).join(', ') + '\nOther lanes keep working on separate units. This unit waits for the choice.\n');
  }
  const report = ['# Score report', '', `Pairwise results counted: ${pairs}.`, '', '| Lane | Pair wins | Best composite | Clean | Best round |', '| --- | --- | --- | --- | --- |', ...ranked.map((r) => `| ${r.lane} | ${r.wins} | ${r.composite} | ${r.clean ? 'yes' : 'no'} | ${r.round} |`), '', winner ? `Winner: lane ${winner}${human ? ' (chosen by a person)' : ''}.` : 'No winner: tie, a person must choose.', policy === 'keep_winner_untouched' ? 'The integrator result scored below the winner, so the handoff holds the winner untouched.' : ''].join('\n') + '\n';
  fs.writeFileSync(path.join(hd, 'score-report.md'), report);
  writeJson(path.join(hd, 'HANDOFF.json'), { generated: nowIso(), winner, tie, chosen_by_person: human, policy, ranking: ranked, pairs_counted: pairs });
  addEvent(c, 'finish', winner, { winner, tie, policy });
  writeStatus(c);
  out(winner ? `winner: lane ${winner}${human ? ' (person choice)' : ''}; handoff written to ${hd}` : `tie between ${ranked.slice(0, 2).map((r) => r.lane).join(' and ')}; see handoff/DECISION_NEEDED.md`);
  if (policy === 'keep_winner_untouched') out('merged result scored below the winner: handoff keeps the winner untouched');
  return 0;
}

// ---------- main ----------

export function main(argv, env = process.env) {
  const args = parseArgs(argv);
  const cmd = args._[0];
  if (args.help || !cmd || cmd === 'help') { process.stdout.write(HELP); return cmd || args.help ? 0 : 2; }
  try {
    switch (cmd) {
      case 'init': return cmdInit(args, env);
      case 'round': return cmdRound(args, env);
      case 'score': return cmdScore(args, env);
      case 'board': return cmdBoard(args, env);
      case 'status': return cmdStatus(args, env);
      case 'finish': return cmdFinish(args, env);
      default: throw new Usage('Unknown command ' + cmd);
    }
  } catch (e) {
    if (e instanceof Usage) { process.stderr.write('usage error: ' + e.message + '\nRun with --help.\n'); return 2; }
    if (e instanceof Fail) { process.stderr.write('failed: ' + e.message + '\n'); return 1; }
    throw e;
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main(process.argv.slice(2));
