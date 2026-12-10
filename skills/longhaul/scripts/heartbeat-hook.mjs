#!/usr/bin/env node
// PostToolUse hook. Writes RUN_DIR/heartbeat.json and nothing else.
// Liveness (last_tool_ts) and progress (last_progress_ts) are separate fields.
// Fails safe: any problem exits 0 and the session goes on.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import crypto from 'node:crypto';

if (process.argv.includes('--help') || process.argv.includes('-h')) {
  process.stdout.write(`heartbeat-hook.mjs: PostToolUse hook for Longhaul.
Reads the hook JSON on stdin. Updates RUN_DIR/heartbeat.json only.
Run dir: env LONGHAUL_RUN, or LONGHAUL_HOME/<repo dir name>/CURRENT.
Progress is the newest change time of units.json (written only by lh.mjs on unit changes).
Exit 0 always. Unverified: exact hook JSON fields beyond cwd are not used.
`);
  process.exit(0);
}

function readStdin() {
  try { return JSON.parse(fs.readFileSync(0, 'utf8') || '{}'); } catch { return {}; }
}
function resolveRun(cwd) {
  if (process.env.LONGHAUL_RUN) return path.resolve(process.env.LONGHAUL_RUN);
  const home = process.env.LONGHAUL_HOME || path.join(os.homedir(), '.longhaul');
  try {
    const repo = path.basename(cwd || process.cwd());
    const cur = fs.readFileSync(path.join(home, repo, 'CURRENT'), 'utf8').trim();
    if (cur) return path.join(home, repo, cur);
  } catch { /* no pointer */ }
  return null;
}
function note(dir, msg) {
  try { if (dir && fs.existsSync(dir)) fs.appendFileSync(path.join(dir, 'hook-notes.log'), `${new Date().toISOString()} heartbeat-hook: ${msg}\n`); } catch { /* ignore */ }
}

try {
  const input = readStdin();
  const dir = resolveRun(input.cwd);
  if (!dir) process.exit(0);
  if (!fs.existsSync(dir)) { process.exit(0); }
  const file = path.join(dir, 'heartbeat.json');
  let hb = {};
  try { hb = JSON.parse(fs.readFileSync(file, 'utf8')); } catch { hb = {}; }
  const nowIso = new Date().toISOString();
  let current = '';
  let progress = hb.last_progress_ts || '';
  try {
    const unitsFile = path.join(dir, 'units.json');
    const units = JSON.parse(fs.readFileSync(unitsFile, 'utf8'));
    const a = (units.units || []).find((u) => u.status === 'active');
    current = a ? a.id : '';
    const m = new Date(fs.statSync(unitsFile).mtimeMs).toISOString();
    if (!progress || m > progress) progress = m;
  } catch { /* units unreadable, keep old progress */ }
  let green = hb.last_green_commit || '';
  try { green = JSON.parse(fs.readFileSync(path.join(dir, 'state.json'), 'utf8')).last_green_commit || green; } catch { /* keep */ }
  if (!progress) progress = nowIso;
  const out = {
    last_tool_ts: nowIso,
    tool_count: (Number.isFinite(hb.tool_count) ? hb.tool_count : 0) + 1,
    current_unit: current,
    last_green_commit: green,
    last_progress_ts: progress,
    pid: process.ppid || 0,
  };
  const tmp = `${file}.tmp-${process.pid}-${crypto.randomBytes(3).toString('hex')}`;
  try {
    fs.writeFileSync(tmp, JSON.stringify(out, null, 2) + '\n');
    fs.renameSync(tmp, file);
  } catch (e) {
    try { fs.unlinkSync(tmp); } catch { /* ignore */ }
    note(dir, `write failed: ${e.message}`);
  }
} catch (e) {
  // never crash the session
  try { process.stderr.write(`heartbeat-hook note: ${e.message}\n`); } catch { /* ignore */ }
}
process.exit(0);
