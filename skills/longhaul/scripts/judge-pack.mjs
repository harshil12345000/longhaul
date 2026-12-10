#!/usr/bin/env node
// Longhaul judge-pack: blind pairwise judging helper. A script, not an agent.
// pack: relabel candidates and strip metadata. validate: check judge JSON.
// decide: apply the pairwise rule (both orders must agree, else a tie).
// Node 20+, no dependencies.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';

const HELP = `judge-pack.mjs: blind pairwise judging helper

Usage: node judge-pack.mjs <command> [options]   (run directory: --run, env LONGHAUL_RUN, or --repo and --session)

Commands:
  pack      [--lanes a,b,c] [--top 3] [--seed N]
            Copy each lane's out/ for every pair into lanes/compare/blind/<pair>/X and Y, with neutral
            labels, a random side for each lane, comments and generator meta tags stripped, file names
            made neutral. The label map is written OUTSIDE the design folder: <run>/judge-private/labels.json.
            Also writes brief-order1.md and brief-order2.md (the two presentation orders) for each pair.
  validate  <judge.json> [--write <clean.json>]
            Check one judge output against the schema. Malformed output is a fail, never a pass.
            Findings without a viewport and a selector are dropped and counted.
  decide    (--pair <id> | --all)
            Read judge-*.json files in the pair folder (one judge per order). Both orders must name the
            same candidate, else the pair is a tie. Writes winner.json and prints the decision.

Judge JSON:
  {"pair":"pair-1a2b","order":"XY","winner":"X|Y|tie","confidence":"low|med|high",
   "findings":[{"side":"X","severity":"major","viewport":390,"selector":".hero h1","issue":"...","fix":"..."}],
   "judge":{"model":"opus","family":"claude"}}

Limits: image metadata (EXIF, PNG text chunks) is not stripped. Design style can still leak identity.
Exit codes: 0 ok, 1 failed check, 2 usage error.
`;

class Usage extends Error {}
class Fail extends Error {}

function parseArgs(argv) {
  const a = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const t = argv[i];
    if (t.startsWith('--')) {
      const next = argv[i + 1];
      if (next !== undefined && !next.startsWith('--')) { a[t.slice(2)] = next; i++; } else a[t.slice(2)] = true;
    } else a._.push(t);
  }
  return a;
}
const out = (s) => process.stdout.write(s + '\n');
const exists = (p) => { try { fs.accessSync(p); return true; } catch { return false; } };
const readJson = (p, fb) => { try { return JSON.parse(fs.readFileSync(p, 'utf8').replace(/^﻿/, '')); } catch { return fb; } };
function writeJson(p, o) { fs.mkdirSync(path.dirname(p), { recursive: true }); const t = p + '.tmp-' + process.pid; fs.writeFileSync(t, JSON.stringify(o, null, 2) + '\n'); fs.renameSync(t, p); }

function runDirOf(args, env) {
  if (args.run) return path.resolve(String(args.run));
  if (env.LONGHAUL_RUN) return path.resolve(env.LONGHAUL_RUN);
  if (args.repo && args.session) return path.join(env.LONGHAUL_HOME || path.join(os.homedir(), '.longhaul'), String(args.repo), String(args.session));
  throw new Usage('Need --run <dir>, env LONGHAUL_RUN, or --repo and --session.');
}

export function makeRng(seed) {
  if (seed === undefined || seed === true) return () => crypto.randomInt(0, 2 ** 31) / 2 ** 31;
  let t = (Number(seed) >>> 0) || 1;
  return () => { t += 0x6d2b79f5; let r = Math.imul(t ^ (t >>> 15), 1 | t); r ^= r + Math.imul(r ^ (r >>> 7), 61 | r); return ((r ^ (r >>> 14)) >>> 0) / 4294967296; };
}

// ---------- stripping ----------

const TEXT_EXT = new Set(['.html', '.htm', '.css', '.js', '.mjs', '.svg', '.json', '.txt', '.md']);

export function stripText(ext, text, laneIds = []) {
  let t = text;
  if (['.html', '.htm', '.svg', '.md'].includes(ext)) t = t.replace(/<!--[\s\S]*?-->/g, '');
  if (['.html', '.htm'].includes(ext)) t = t.replace(/<meta\b[^>]*\bname\s*=\s*["']?(generator|author|application-name|creator)["']?[^>]*>/gi, '');
  if (['.css', '.js', '.mjs', '.html', '.htm', '.svg'].includes(ext)) t = t.replace(/\/\*[\s\S]*?\*\//g, '');
  for (const id of laneIds) {
    const re = new RegExp('\\blane[-_ ]?' + id.replace(/[^a-z0-9]/gi, '') + '\\b', 'gi');
    t = t.replace(re, 'candidate');
  }
  return t;
}

function listFiles(dir) {
  const res = [];
  (function walk(d) {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const full = path.join(d, e.name);
      if (e.isDirectory()) walk(full); else res.push(path.relative(dir, full).split(path.sep).join('/'));
    }
  })(dir);
  return res.sort();
}

export function copyNeutral(srcDir, destDir, laneIds) {
  const files = listFiles(srcDir);
  const entry = files.find((f) => f === 'index.html') || files.find((f) => /\.html?$/i.test(f));
  const map = {};
  let n = 0;
  for (const f of files) {
    const ext = path.extname(f).toLowerCase();
    map[f] = f === entry ? 'index.html' : `asset-${String(++n).padStart(2, '0')}${ext}`;
  }
  fs.rmSync(destDir, { recursive: true, force: true });
  fs.mkdirSync(destDir, { recursive: true });
  const order = Object.keys(map).sort((a, b) => b.length - a.length);
  for (const f of files) {
    const ext = path.extname(f).toLowerCase();
    const dest = path.join(destDir, map[f]);
    if (TEXT_EXT.has(ext)) {
      let t = stripText(ext, fs.readFileSync(path.join(srcDir, f), 'utf8'), laneIds);
      for (const old of order) {
        if (old === map[old]) continue;
        t = t.split(old).join(map[old]);
        const base = path.posix.basename(old);
        if (base !== old) t = t.split(base).join(map[old]);
      }
      fs.writeFileSync(dest, t);
    } else fs.copyFileSync(path.join(srcDir, f), dest);
  }
  return { files: files.length, entry: entry || null };
}

// ---------- pack ----------

function cmdPack(args, env) {
  const run = runDirOf(args, env);
  const ld = path.join(run, 'lanes');
  const cfg = readJson(path.join(ld, 'config.json'), null);
  let lanes = args.lanes && args.lanes !== true ? String(args.lanes).split(',').map((s) => s.trim()).filter(Boolean) : cfg ? cfg.lanes.filter((l) => !(cfg.dropped || []).includes(l)) : [];
  if (lanes.length < 2) throw new Usage('Need at least two lanes (use --lanes a,b or initialise lanes first).');
  const top = Number(args.top || 3);
  const allLanes = cfg ? cfg.lanes : lanes;
  if (lanes.length > top) {
    const best = (l) => { const r = readJson(path.join(ld, 'lane-' + l, 'result.json'), null); return r && r.best ? r.best.composite : -1; };
    lanes = [...lanes].sort((a, b) => best(b) - best(a)).slice(0, top).sort();
  }
  for (const l of lanes) if (!exists(path.join(ld, 'lane-' + l, 'out'))) throw new Fail(`lane-${l}/out is missing`);
  const rng = makeRng(args.seed);
  const privFile = path.join(run, 'judge-private', 'labels.json');
  const priv = readJson(privFile, { pairs: {} });
  const made = [];
  for (let i = 0; i < lanes.length; i++) {
    for (let j = i + 1; j < lanes.length; j++) {
      const pair = lanes[i] + '+' + lanes[j];
      if (Object.values(priv.pairs).some((p) => p.lanes.slice().sort().join('+') === pair)) continue;
      let id;
      do { id = 'pair-' + Math.floor(rng() * 0xffff).toString(16).padStart(4, '0'); } while (priv.pairs[id]);
      const flip = rng() < 0.5;
      const X = flip ? lanes[j] : lanes[i];
      const Y = flip ? lanes[i] : lanes[j];
      const base = path.join(ld, 'compare', 'blind', id);
      const rx = copyNeutral(path.join(ld, 'lane-' + X, 'out'), path.join(base, 'X'), allLanes);
      const ry = copyNeutral(path.join(ld, 'lane-' + Y, 'out'), path.join(base, 'Y'), allLanes);
      const firstFirst = rng() < 0.5;
      const o1 = firstFirst ? 'XY' : 'YX';
      const o2 = firstFirst ? 'YX' : 'XY';
      for (const [n, ord] of [[1, o1], [2, o2]]) {
        const first = ord[0], second = ord[1];
        fs.writeFileSync(path.join(base, `brief-order${n}.md`), [
          `# Blind comparison ${id}, presentation order ${ord}`,
          '',
          `Look at candidate ${first} first (folder ${first}/index.html), then candidate ${second} (folder ${second}/index.html).`,
          'Judge each at 390, 768, 1024 and 1440 pixels wide against the frozen rubric and taste file.',
          'You do not know who made either candidate. Do not guess. Do not read any other folder.',
          '',
          'Write one JSON file only, named judge-' + n + '.json, in this folder:',
          '',
          '```',
          JSON.stringify({ pair: id, order: ord, winner: 'X or Y or tie', confidence: 'low or med or high', findings: [{ side: 'X or Y', severity: 'blocker or major or minor', viewport: 390, selector: 'css selector', issue: 'what is wrong', fix: 'concrete fix' }], judge: { model: 'your model', family: 'your model family' } }, null, 2),
          '```',
          '',
          'Every finding needs a viewport and a selector. A finding without both is dropped.',
          'A vague note such as "improve the overall feel" is not a finding.',
          ''
        ].join('\n'));
      }
      priv.pairs[id] = { lanes: [lanes[i], lanes[j]], X, Y, order1: o1, order2: o2, created: new Date().toISOString() };
      made.push({ pair: id, files: { X: rx.files, Y: ry.files } });
    }
  }
  writeJson(privFile, priv);
  out(`packed ${made.length} pair${made.length === 1 ? '' : 's'}: ${made.map((m) => m.pair).join(', ') || 'none (already packed)'}`);
  out(`label map (keep judges away from it): ${privFile}`);
  return 0;
}

// ---------- validate ----------

const SEVERITIES = ['blocker', 'major', 'minor'];

export function validateJudgeOutput(j) {
  const errors = [];
  const clean = {};
  if (!j || typeof j !== 'object' || Array.isArray(j)) return { errors: ['judge output is not a JSON object'], clean };
  if (typeof j.pair !== 'string' || !j.pair) errors.push('pair missing');
  if (j.order !== 'XY' && j.order !== 'YX') errors.push('order must be "XY" or "YX"');
  if (!['X', 'Y', 'tie'].includes(j.winner)) errors.push('winner must be "X", "Y" or "tie"');
  if (j.confidence !== undefined && !['low', 'med', 'high'].includes(j.confidence)) errors.push('confidence must be low, med or high');
  if (!Array.isArray(j.findings)) errors.push('findings must be an array');
  if (!j.judge || typeof j.judge !== 'object' || typeof j.judge.model !== 'string' || !j.judge.model) errors.push('judge.model missing');
  const kept = [];
  let dropped = 0;
  for (const f of Array.isArray(j.findings) ? j.findings : []) {
    const ok = f && typeof f === 'object' && ['X', 'Y'].includes(f.side) && SEVERITIES.includes(f.severity)
      && (typeof f.viewport === 'number' || (typeof f.viewport === 'string' && f.viewport.trim()))
      && typeof f.selector === 'string' && f.selector.trim() && typeof f.issue === 'string' && f.issue.trim();
    if (ok) kept.push({ side: f.side, severity: f.severity, viewport: f.viewport, selector: f.selector, issue: f.issue, fix: typeof f.fix === 'string' ? f.fix : '' });
    else dropped++;
  }
  if (j.winner !== 'tie' && Array.isArray(j.findings) && kept.length === 0 && dropped === 0) { /* a winner with no findings is allowed but noted by the caller */ }
  Object.assign(clean, { pair: j.pair, order: j.order, winner: j.winner, confidence: j.confidence || 'med', findings: kept, dropped_findings: dropped, judge: { model: j.judge && j.judge.model, family: (j.judge && j.judge.family) || '' } });
  return { errors, clean };
}

function cmdValidate(args) {
  const f = args._[1];
  if (!f) throw new Usage('validate needs a judge JSON file');
  const raw = readJson(path.resolve(f), undefined);
  if (raw === undefined) { out('invalid: file is missing or not JSON'); return 1; }
  const { errors, clean } = validateJudgeOutput(raw);
  if (errors.length) { out('invalid:'); errors.forEach((e) => out('  ' + e)); return 1; }
  if (args.write && args.write !== true) writeJson(path.resolve(String(args.write)), clean);
  out(`valid: winner ${clean.winner}, ${clean.findings.length} finding(s) kept${clean.dropped_findings ? `, ${clean.dropped_findings} dropped (no viewport or selector)` : ''}`);
  return 0;
}

// ---------- decide ----------

export function decidePair(a, b) {
  // a and b are validated judge outputs, one per presentation order
  if (a.order === b.order) return { winner: null, error: 'need one judge output per order (XY and YX)' };
  const sameFamily = a.judge.family && a.judge.family === b.judge.family;
  const note = sameFamily ? 'both judges share a model family, independence is weaker' : '';
  if (a.winner === 'tie' || b.winner === 'tie') return { winner: 'tie', reason: 'at least one judge called a tie', needs_third_call: false, note };
  if (a.winner !== b.winner) return { winner: 'tie', reason: 'the two orders disagree, so position bias cannot be ruled out', needs_third_call: true, note };
  return { winner: a.winner, reason: 'both orders agree', needs_third_call: false, note };
}

function decideOne(run, id, priv) {
  const dir = path.join(run, 'lanes', 'compare', 'blind', id);
  const label = priv.pairs[id];
  if (!label) throw new Fail(`No private label map for ${id}. Run pack first.`);
  const files = (exists(dir) ? fs.readdirSync(dir) : []).filter((f) => /^judge-.*\.json$/.test(f)).sort();
  const outs = [];
  for (const f of files) {
    const raw = readJson(path.join(dir, f), undefined);
    const { errors, clean } = validateJudgeOutput(raw);
    if (errors.length) throw new Fail(`${id}/${f} is invalid: ${errors.join('; ')}`);
    if (clean.pair !== id) throw new Fail(`${id}/${f} names pair ${clean.pair}`);
    outs.push(clean);
  }
  if (outs.length < 2) throw new Fail(`${id} needs two judge files, found ${outs.length}`);
  const d = decidePair(outs[0], outs[1]);
  if (d.error) throw new Fail(`${id}: ${d.error}`);
  const winnerLane = d.winner === 'tie' ? null : label[d.winner];
  const result = { pair: id, winner: d.winner, winner_lane: winnerLane, tie: d.winner === 'tie', reason: d.reason, needs_third_call: d.needs_third_call, note: d.note, judges: outs.map((o) => o.judge), findings: outs.flatMap((o) => o.findings) };
  writeJson(path.join(dir, 'winner.json'), result);
  return result;
}

function cmdDecide(args, env) {
  const run = runDirOf(args, env);
  const priv = readJson(path.join(run, 'judge-private', 'labels.json'), { pairs: {} });
  const ids = args.all ? Object.keys(priv.pairs) : args.pair && args.pair !== true ? [String(args.pair)] : null;
  if (!ids) throw new Usage('decide needs --pair <id> or --all');
  if (!ids.length) throw new Fail('No packed pairs found.');
  const wins = {};
  const results = [];
  for (const id of ids) {
    const r = decideOne(run, id, priv);
    results.push(r);
    if (r.winner_lane) wins[r.winner_lane] = (wins[r.winner_lane] || 0) + 1;
    out(`${id}: ${r.tie ? 'tie' : 'winner lane ' + r.winner_lane} (${r.reason})${r.needs_third_call ? '; spend a third call on this pair if it is in the top two' : ''}${r.note ? '; ' + r.note : ''}`);
  }
  if (ids.length > 1) out('wins: ' + JSON.stringify(wins));
  return 0;
}

export function main(argv, env = process.env) {
  const args = parseArgs(argv);
  const cmd = args._[0];
  if (args.help || !cmd || cmd === 'help') { process.stdout.write(HELP); return cmd || args.help ? 0 : 2; }
  try {
    if (cmd === 'pack') return cmdPack(args, env);
    if (cmd === 'validate') return cmdValidate(args);
    if (cmd === 'decide') return cmdDecide(args, env);
    throw new Usage('Unknown command ' + cmd);
  } catch (e) {
    if (e instanceof Usage) { process.stderr.write('usage error: ' + e.message + '\nRun with --help.\n'); return 2; }
    if (e instanceof Fail) { process.stderr.write('failed: ' + e.message + '\n'); return 1; }
    throw e;
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main(process.argv.slice(2));
