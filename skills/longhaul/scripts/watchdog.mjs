#!/usr/bin/env node
// watchdog.mjs: cross platform outside watchdog for a Longhaul run. Node 20+, no dependencies.
// It applies the same stale rules as watchdog.ps1. Dry run by default: it prints what it would do.
// Exit codes: 0 ok (a resume, a wait or a skip), 1 failed check (--strict and a run needs a person), 2 usage error.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const HELP = `watchdog.mjs: resume a dead Longhaul run (cron, systemd or any scheduler)

Usage: node watchdog.mjs --run <RUN_DIR> [--execute] [--strict] [--no-process-scan] [--grace <min>] [--lock-stale <min>] [--max-failures <n>] [--now <iso>]
       node watchdog.mjs --root <dir> [same options]     check every <root>/<repo>/<session> run

Default is a dry run: it reads heartbeat.json, state.json and resume.json, applies the rules and prints
the decision and the exact command it would run. It launches nothing and writes nothing.
--no-process-scan: skip the process list lookup (the pid check still runs).
--execute: really run the resume command, write a start row to journal.tsv, keep watchdog-state.json
           (back off and failure count) and write NEEDS_HUMAN.md after --max-failures failures in a row.

Resume only when ALL hold:
  1. state.json status is running or wrapping_up, and there is no STOP file.
  2. last_tool_ts is older than 2 x heartbeat_minutes + grace (grace default 10 minutes).
  3. The watchdog is not halted and its back off time has passed (watchdog-state.json).
  4. resume.json names a session id and a repository folder, and does not ask for bypass mode.
  5. No live process holds the session: the pid in heartbeat.json is not alive, and no process
     command line contains the session id (best effort, skipped when the process list is unavailable).
  6. No fresh lock: .lock is younger than --lock-stale minutes (default 20) or its owner pid is alive.
     A stale lock (older and owner gone) is removed on --execute.

Settings come only from resume.json. permission_mode bypassPermissions and the flag
--dangerously-skip-permissions are declined. Cron example (untested):
  */5 * * * *  node /path/to/watchdog.mjs --run <RUN_DIR> --execute >> <RUN_DIR>/watchdog.log 2>&1
Exit codes: 0 ok, 1 failed check (--strict only), 2 usage error.
`;

function parseArgs(argv) {
  const a = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const t = argv[i];
    if (t.startsWith('--')) {
      const eq = t.indexOf('=');
      if (eq > 0) { a[t.slice(2, eq)] = t.slice(eq + 1); continue; }
      const next = argv[i + 1];
      if (next !== undefined && !next.startsWith('--')) { a[t.slice(2)] = next; i++; } else a[t.slice(2)] = true;
    } else a._.push(t);
  }
  return a;
}

const readJson = (f, fb = null) => { try { return JSON.parse(fs.readFileSync(f, 'utf8').replace(/^﻿/, '')); } catch { return fb; } };
const pidAlive = (pid) => {
  if (!pid || !Number.isFinite(Number(pid))) return false;
  try { process.kill(Number(pid), 0); return true; } catch (e) { return e.code === 'EPERM'; }
};

function sessionProcessAlive(sessionId) {
  if (!sessionId) return false;
  try {
    if (process.platform === 'win32') {
      const q = `Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like '*${sessionId.replace(/'/g, "''")}*' -and $_.ProcessId -ne ${process.pid} } | Select-Object -ExpandProperty ProcessId`;
      const r = spawnSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', q], { encoding: 'utf8', timeout: 15000, windowsHide: true });
      return r.status === 0 && /\d/.test(r.stdout || '');
    }
    const r = spawnSync('pgrep', ['-f', sessionId], { encoding: 'utf8', timeout: 10000 });
    return r.status === 0 && (r.stdout || '').split('\n').some((l) => l.trim() && Number(l) !== process.pid);
  } catch { return false; }
}

export function decide(run, opts = {}) {
  const now = opts.now ? Date.parse(opts.now) : Date.now();
  const grace = Number(opts.grace ?? 10);
  const lockStale = Number(opts.lockStale ?? 20);
  const maxFailures = Number(opts.maxFailures ?? 5);
  const state = readJson(path.join(run, 'state.json'));
  if (!state) return { action: 'skip', why: 'no readable state.json' };
  if (!['running', 'wrapping_up'].includes(state.status)) return { action: 'skip', why: `status is ${state.status}` };
  if (fs.existsSync(path.join(run, 'STOP'))) return { action: 'skip', why: 'STOP file present' };
  const hb = readJson(path.join(run, 'heartbeat.json'), {});
  const hbMin = Number(state.heartbeat_minutes) > 0 ? Number(state.heartbeat_minutes) : 15;
  const limit = 2 * hbMin + grace;
  const last = hb.last_tool_ts ? Date.parse(hb.last_tool_ts) : NaN;
  if (Number.isFinite(last) && (now - last) / 60000 <= limit) return { action: 'wait', why: `heartbeat is fresh (${((now - last) / 60000).toFixed(1)} of ${limit} minutes)` };
  const age = Number.isFinite(last) ? `${((now - last) / 60000).toFixed(1)} minutes old` : 'missing';
  const ws = readJson(path.join(run, 'watchdog-state.json'), { failures: 0 });
  if (ws.halted) return { action: 'skip', why: 'halted after repeated failures: delete watchdog-state.json to retry' };
  if (ws.next_try && Date.parse(ws.next_try) > now) return { action: 'wait', why: `backing off until ${ws.next_try}` };
  const resume = readJson(path.join(run, 'resume.json'));
  if (!resume) return { action: 'skip', why: 'no resume.json' };
  if (!resume.session_id) return { action: 'skip', why: 'resume.json has no session_id (run: lh.mjs session-id <id>)' };
  if (!resume.cwd) return { action: 'skip', why: 'resume.json has no cwd' };
  if (String(resume.permission_mode || '') === 'bypassPermissions' || (resume.extra_args || []).some((x) => /dangerously-skip-permissions/.test(String(x)))) {
    return { action: 'skip', why: 'resume.json asks for bypass mode: declined' };
  }
  if (pidAlive(hb.pid)) return { action: 'skip', why: `pid ${hb.pid} from heartbeat.json is alive: a stall, not a crash (lh.mjs stall-check handles it)` };
  if (!opts.noProcessScan && sessionProcessAlive(resume.session_id)) return { action: 'skip', why: 'a live process holds the session' };
  const lock = path.join(run, '.lock');
  let reclaim = '';
  if (fs.existsSync(lock)) {
    const info = readJson(lock, null);
    const t = info && info.ts ? Date.parse(info.ts) : fs.statSync(lock).mtimeMs;
    const sameHost = !info || !info.host || info.host === os.hostname();
    const fresh = (now - t) / 60000 < lockStale || (sameHost && info && info.pid && pidAlive(info.pid));
    if (fresh) return { action: 'wait', why: 'fresh run lock' };
    reclaim = lock;
  }
  const args = ['-p', '--resume', resume.session_id, '--permission-mode', resume.permission_mode || 'auto', '--output-format', 'json'];
  if (resume.model) args.push('--model', resume.model);
  if (resume.settings) args.push('--settings', resume.settings);
  if (resume.max_budget_usd != null) args.push('--max-budget-usd', String(resume.max_budget_usd));
  for (const x of resume.extra_args || []) args.push(String(x));
  const prompt = resume.prompt || `Read ${path.join(run, 'state.json')} and the last rows of journal.tsv, run lh.mjs status, continue with the next unit, never ask a question, and park anything only a person can answer.`;
  args.push(prompt);
  return { action: 'resume', reclaim, why: `heartbeat ${age}${reclaim ? ', stale run lock will be removed' : ''}, limit ${limit} minutes`, command: resume.claude_path || 'claude', args, cwd: resume.cwd, env: { CLAUDE_CODE_RESUME_INTERRUPTED_TURN: '1', ...(resume.env || {}) }, failures: ws.failures || 0, maxFailures };
}

function journalStart(run, why, result) {
  const f = path.join(run, 'journal.tsv');
  const c = (v) => String(v ?? '').replace(/[\t\r\n]+/g, ' ').trim();
  try { fs.appendFileSync(f, [new Date().toISOString(), 'start', 'watchdog resume', why, '', result].map(c).join('\t') + '\n'); } catch { /* ignore */ }
}

function execute(run, d) {
  const stamp = new Date().toISOString().replace(/[-:]/g, '').slice(0, 15);
  const lockFile = path.join(run, '.watchdog.lock');
  let fd;
  try { fd = fs.openSync(lockFile, 'wx'); } catch { return { ok: false, note: 'another watchdog holds .watchdog.lock' }; }
  try {
    fs.mkdirSync(path.join(run, 'watchdog'), { recursive: true });
    if (d.reclaim) { try { fs.unlinkSync(d.reclaim); } catch { /* already gone */ } }
    journalStart(run, d.why, 'resuming');
    const r = spawnSync(d.command, d.args, { cwd: d.cwd, env: { ...process.env, ...d.env }, encoding: 'utf8', windowsHide: true, maxBuffer: 50 * 1024 * 1024 });
    fs.writeFileSync(path.join(run, 'watchdog', `resume-${stamp}.out.json`), r.stdout || '');
    fs.writeFileSync(path.join(run, 'watchdog', `resume-${stamp}.err.txt`), (r.stderr || '') + (r.error ? `\n${r.error.message}` : ''));
    const text = `${r.stdout || ''}${r.stderr || ''}`;
    const ws = readJson(path.join(run, 'watchdog-state.json'), { failures: 0 });
    if (r.status === 0) {
      fs.writeFileSync(path.join(run, 'watchdog-state.json'), JSON.stringify({ failures: 0 }, null, 2) + '\n');
      return { ok: true, note: 'resume finished with exit 0' };
    }
    ws.failures = (ws.failures || 0) + 1;
    const limitHit = /usage limit|rate limit|quota|429/i.test(text);
    const base = limitHit ? 15 : 5;
    const cap = limitHit ? 240 : 60;
    const wait = Math.min(cap, base * 2 ** (ws.failures - 1));
    ws.next_try = new Date(Date.now() + wait * 60000).toISOString();
    ws.last_reason = limitHit ? 'limit reached' : `exit ${r.status}`;
    if (ws.failures >= d.maxFailures) {
      ws.halted = true;
      fs.appendFileSync(path.join(run, 'NEEDS_HUMAN.md'), `- ${new Date().toISOString()} watchdog halted after ${ws.failures} failed resumes (${ws.last_reason}). Delete watchdog-state.json to let it try again.\n`);
    }
    fs.writeFileSync(path.join(run, 'watchdog-state.json'), JSON.stringify(ws, null, 2) + '\n');
    journalStart(run, `resume failed: ${ws.last_reason}; next try ${ws.next_try}`, 'failed');
    return { ok: false, note: `resume failed (${ws.last_reason}), backing off ${wait} minutes` };
  } finally {
    try { fs.closeSync(fd); fs.unlinkSync(lockFile); } catch { /* ignore */ }
  }
}

function main(argv) {
  const a = parseArgs(argv);
  if (a.help || a.h) { process.stdout.write(HELP); return 0; }
  let runs = [];
  if (a.run && a.run !== true) runs = [path.resolve(a.run)];
  else if (a.root || process.env.LONGHAUL_HOME) {
    const root = path.resolve(a.root && a.root !== true ? a.root : process.env.LONGHAUL_HOME);
    try {
      for (const repo of fs.readdirSync(root)) {
        const rp = path.join(root, repo);
        if (!fs.statSync(rp).isDirectory()) continue;
        for (const ses of fs.readdirSync(rp)) if (fs.existsSync(path.join(rp, ses, 'state.json'))) runs.push(path.join(rp, ses));
      }
    } catch { /* none */ }
  } else {
    process.stderr.write('usage error: give --run <RUN_DIR> or --root <dir>\n');
    return 2;
  }
  const opts = { grace: a.grace === undefined ? 10 : Number(a.grace), lockStale: a['lock-stale'] === undefined ? 20 : Number(a['lock-stale']), maxFailures: a['max-failures'] === undefined ? 5 : Number(a['max-failures']), now: a.now && a.now !== true ? a.now : undefined, noProcessScan: !!a['no-process-scan'] };
  if (![opts.grace, opts.lockStale, opts.maxFailures].every((x) => Number.isFinite(x) && x >= 0)) { process.stderr.write('usage error: numeric options must be numbers\n'); return 2; }
  let bad = 0;
  for (const run of runs) {
    const d = decide(run, opts);
    const label = `${d.action}: ${run}: ${d.why}`;
    process.stdout.write(label + '\n');
    if (d.action !== 'resume') continue;
    const shown = [d.command, ...d.args.map((x) => (/\s/.test(x) ? JSON.stringify(x) : x))].join(' ');
    process.stdout.write(`  command (cwd ${d.cwd}, CLAUDE_CODE_RESUME_INTERRUPTED_TURN=1): ${shown}\n`);
    if (!a.execute) { process.stdout.write('  dry run: nothing launched. Add --execute to run it.\n'); continue; }
    const r = execute(run, d);
    process.stdout.write(`  ${r.note}\n`);
    if (!r.ok) bad++;
  }
  if (!runs.length) process.stdout.write('no runs found\n');
  return a.strict && bad ? 1 : 0;
}

const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) process.exitCode = main(process.argv.slice(2));
