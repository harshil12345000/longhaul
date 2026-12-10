#!/usr/bin/env node
// keepawake.mjs: keeps a Mac (caffeinate) or Linux box (systemd-inhibit) from idle sleeping while a
// Longhaul run is live. Windows uses keepawake.ps1. Node 20+, no dependencies.
// It holds the request in a child process, polls state.json, and releases when the run is no longer
// running or wrapping up, after --max-hours, or on Ctrl+C. It changes no setting.
// It cannot stop a lid close or a sleep you ask for. On a Mac, caffeinate -s only works on AC power.
import fs from 'node:fs';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const HELP = `keepawake.mjs: hold the machine awake while a Longhaul run is live (macOS, Linux)

Usage: node keepawake.mjs [--run <RUN_DIR>] [--poll <seconds>] [--max-hours <h>] [--dry-run]

--run        run directory to watch. Without it, holds until --max-hours or Ctrl+C.
--poll       seconds between checks. Default 30.
--max-hours  safety limit. Default 24.
--dry-run    print the command it would run and whether the run is live. Starts nothing.

macOS: caffeinate -i -s   (blocks idle sleep, and system sleep while on AC power)
Linux: systemd-inhibit --what=sleep:idle
Windows: use keepawake.ps1.
`;

function parseArgs(argv) {
  const a = {};
  for (let i = 0; i < argv.length; i++) {
    const t = argv[i];
    if (!t.startsWith('--')) continue;
    const eq = t.indexOf('=');
    if (eq > 0) { a[t.slice(2, eq)] = t.slice(eq + 1); continue; }
    const next = argv[i + 1];
    if (next !== undefined && !next.startsWith('--')) { a[t.slice(2)] = next; i++; } else a[t.slice(2)] = true;
  }
  return a;
}

export function holdCommand(platform) {
  if (platform === 'darwin') return { cmd: 'caffeinate', args: ['-i', '-s'] };
  if (platform === 'linux') return { cmd: 'systemd-inhibit', args: ['--what=sleep:idle', '--who=longhaul', '--why=longhaul run', 'sleep', 'infinity'] };
  return null;
}

export function runLive(dir) {
  if (!dir) return true;
  try {
    const s = JSON.parse(fs.readFileSync(path.join(dir, 'state.json'), 'utf8').replace(/^﻿/, ''));
    return s.status === 'running' || s.status === 'wrapping_up';
  } catch (e) {
    // A missing file means no run. A half written file is not a reason to let the machine sleep.
    return e.code === 'ENOENT' ? false : true;
  }
}

function main(argv) {
  const a = parseArgs(argv);
  if (a.help || a.h) { process.stdout.write(HELP); return 0; }
  const platform = typeof a.platform === 'string' ? a.platform : process.platform;
  const dir = typeof a.run === 'string' ? path.resolve(a.run) : '';
  const poll = Math.max(5, Number(a.poll === undefined ? 30 : a.poll));
  const maxHours = Number(a['max-hours'] === undefined ? 24 : a['max-hours']);
  if (!Number.isFinite(poll) || !Number.isFinite(maxHours) || maxHours <= 0) { process.stderr.write('usage error: --poll and --max-hours must be numbers\n'); return 2; }
  const hold = holdCommand(platform);
  if (!hold) { process.stdout.write('On Windows use keepawake.ps1.\n'); return platform === 'win32' ? 0 : 2; }
  if (a['dry-run']) {
    process.stdout.write(`dry run: would run ${hold.cmd} ${hold.args.join(' ')}\n`);
    process.stdout.write(`dry run: watching ${dir || '(nothing, runs until the limit)'}; live now: ${runLive(dir)}; poll ${poll} s; limit ${maxHours} h\n`);
    return 0;
  }
  const child = spawn(hold.cmd, hold.args, { stdio: 'ignore' });
  child.on('error', (e) => { process.stderr.write(`keepawake: could not start ${hold.cmd}: ${e.message}\n`); process.exit(1); });
  process.stdout.write(`keepawake: holding with ${hold.cmd}. Stop with Ctrl+C. Started ${new Date().toISOString()}\n`);
  const deadline = Date.now() + maxHours * 3600 * 1000;
  const release = (why) => {
    process.stdout.write(`keepawake: ${why}, releasing\n`);
    try { child.kill(); } catch { /* already gone */ }
    process.exit(0);
  };
  process.on('SIGINT', () => release('interrupted'));
  process.on('SIGTERM', () => release('terminated'));
  child.on('exit', () => { process.stdout.write('keepawake: holder exited\n'); process.exit(0); });
  setInterval(() => {
    if (Date.now() >= deadline) release('time limit reached');
    else if (!runLive(dir)) release('run is no longer live');
  }, poll * 1000);
  return null;
}

const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) { const code = main(process.argv.slice(2)); if (code !== null) process.exitCode = code; }
