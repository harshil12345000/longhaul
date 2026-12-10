#!/usr/bin/env node
// install-watchdog.mjs: registers or removes the Longhaul watchdog on macOS (launchd) and prints a
// cron line on Linux. Windows uses install-watchdog.ps1. Node 20+, no dependencies.
// Preview by default: it prints exactly what it would write and run, and changes nothing.
// Add --apply to write the launchd agent and load it. --uninstall --apply removes it.
// It changes no power, sleep or other system setting. It writes one file under ~/Library/LaunchAgents.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const LABEL = 'com.longhaul.watchdog';

const HELP = `install-watchdog.mjs: register the Longhaul watchdog (macOS launchd, Linux cron line)

Usage: node install-watchdog.mjs [--root <dir>] [--interval <minutes>] [--label <label>] [--apply] [--uninstall]
       [--platform darwin|linux]   (for a preview of another system; --apply only works on the real one)

--root       run root the watchdog scans. Default: $LONGHAUL_HOME or ~/.longhaul
--interval   minutes between checks. Default 5.
--apply      really write the agent and load it. Without it nothing changes.
--uninstall  preview removal; with --apply it unloads the agent and deletes its file.

macOS: one file, ~/Library/LaunchAgents/<label>.plist, run as you, in your login session.
  The watchdog runs "node watchdog.mjs --root <root> --execute" every <interval> minutes and logs to
  <root>/watchdog.log. It resumes a dead run with claude -p --resume (see references/watchdog.md).
Linux: prints a crontab line. It never edits your crontab.
Windows: use install-watchdog.ps1.

UNVERIFIED on a real Mac: whether a launchd agent finds the Claude login (Keychain) the way your shell does,
and what a missed run does after sleep. Test it (references/watchdog.md) before you trust a night to it.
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

const xml = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

// Pure: builds the plist text. Exported for tests.
export function buildPlist({ label = LABEL, nodePath, watchdogPath, root, intervalMinutes = 5, pathEnv, logPath }) {
  const args = [nodePath, watchdogPath, '--root', root, '--execute'];
  const argXml = args.map((x) => `    <string>${xml(x)}</string>`).join('\n');
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>${xml(label)}</string>
  <key>ProgramArguments</key>
  <array>
${argXml}
  </array>
  <key>StartInterval</key>
  <integer>${Math.round(intervalMinutes * 60)}</integer>
  <key>RunAtLoad</key>
  <true/>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>${xml(pathEnv)}</string>
    <key>LONGHAUL_HOME</key>
    <string>${xml(root)}</string>
  </dict>
  <key>StandardOutPath</key>
  <string>${xml(logPath)}</string>
  <key>StandardErrorPath</key>
  <string>${xml(logPath)}</string>
</dict>
</plist>
`;
}

export function cronLine({ nodePath, watchdogPath, root, intervalMinutes = 5 }) {
  const q = (s) => (/\s/.test(s) ? `"${s}"` : s);
  return `*/${intervalMinutes} * * * *  ${q(nodePath)} ${q(watchdogPath)} --root ${q(root)} --execute >> ${q(path.join(root, 'watchdog.log'))} 2>&1`;
}

function findClaudeDir() {
  const r = spawnSync(process.platform === 'win32' ? 'where' : 'which', ['claude'], { encoding: 'utf8' });
  if (r.status === 0 && r.stdout.trim()) return path.dirname(r.stdout.trim().split(/\r?\n/)[0]);
  return '';
}

function launchPathEnv() {
  const dirs = [findClaudeDir(), path.dirname(process.execPath), path.join(os.homedir(), '.local', 'bin'), '/opt/homebrew/bin', '/usr/local/bin', '/usr/bin', '/bin', '/usr/sbin', '/sbin'];
  return [...new Set(dirs.filter(Boolean))].join(':');
}

function main(argv) {
  const a = parseArgs(argv);
  if (a.help || a.h) { process.stdout.write(HELP); return 0; }
  const platform = typeof a.platform === 'string' ? a.platform : process.platform;
  const interval = a.interval === undefined ? 5 : Number(a.interval);
  if (!Number.isFinite(interval) || interval < 1) { process.stderr.write('usage error: --interval must be a number of at least 1\n'); return 2; }
  const label = typeof a.label === 'string' ? a.label : LABEL;
  const root = path.resolve(typeof a.root === 'string' ? a.root : (process.env.LONGHAUL_HOME || path.join(os.homedir(), '.longhaul')));
  const watchdogPath = path.join(HERE, 'watchdog.mjs');
  const nodePath = process.execPath;
  const apply = !!a.apply;

  if (platform === 'win32') { process.stdout.write('On Windows use install-watchdog.ps1 (Task Scheduler).\n'); return 0; }

  if (platform === 'linux') {
    process.stdout.write('=== Linux: add this line with "crontab -e" (this script never edits your crontab) ===\n');
    process.stdout.write(cronLine({ nodePath, watchdogPath, root, intervalMinutes: interval }) + '\n');
    process.stdout.write('A systemd user timer is the sturdier option: see references/watchdog.md.\n');
    return 0;
  }

  if (platform !== 'darwin') { process.stderr.write(`unsupported platform: ${platform}\n`); return 2; }

  const agentDir = path.join(os.homedir(), 'Library', 'LaunchAgents');
  const plistFile = path.join(agentDir, `${label}.plist`);
  const logPath = path.join(root, 'watchdog.log');
  const exists = fs.existsSync(plistFile);
  const uid = typeof process.getuid === 'function' ? process.getuid() : 501;
  const domain = `gui/${uid}`;

  if (a.uninstall) {
    process.stdout.write('=== PLAN: remove the launchd agent ===\n');
    process.stdout.write(`File             : ${plistFile}\nCurrently exists : ${exists ? 'yes' : 'no'}\n`);
    process.stdout.write(`Change           : launchctl bootout ${domain}/${label}, then delete that one file. Nothing else is touched.\n\n`);
    if (!apply) { process.stdout.write('Preview only. Nothing was changed. Add --apply to do it.\n'); return 0; }
    if (!exists) { process.stdout.write('Agent file does not exist. Nothing to remove.\n'); return 0; }
    spawnSync('launchctl', ['bootout', `${domain}/${label}`], { encoding: 'utf8' });
    fs.unlinkSync(plistFile);
    process.stdout.write('Removed.\n');
    return 0;
  }

  const plist = buildPlist({ label, nodePath, watchdogPath, root, intervalMinutes: interval, pathEnv: launchPathEnv(), logPath });
  process.stdout.write('=== PLAN: register the launchd agent ===\n');
  process.stdout.write(`File             : ${plistFile}${exists ? ' (it will be replaced)' : ''}\n`);
  process.stdout.write(`Runs as          : you, in your login session (gui/${uid}), no admin rights\n`);
  process.stdout.write(`Program          : ${nodePath} ${watchdogPath} --root ${root} --execute\n`);
  process.stdout.write(`Every            : ${interval} minutes, and once when loaded\n`);
  process.stdout.write(`Log              : ${logPath}\n`);
  process.stdout.write('Not changed      : power settings, sleep timers, lid action, any other agent or login item\n');
  process.stdout.write('\n--- plist ---\n' + plist + '--- end ---\n\n');
  if (!apply) { process.stdout.write('Preview only. Nothing was changed. Add --apply to do it.\n'); return 0; }
  if (process.platform !== 'darwin') { process.stderr.write('--apply only works on a Mac.\n'); return 2; }

  fs.mkdirSync(agentDir, { recursive: true });
  fs.mkdirSync(root, { recursive: true });
  if (exists) spawnSync('launchctl', ['bootout', `${domain}/${label}`], { encoding: 'utf8' });
  fs.writeFileSync(plistFile, plist);
  const r = spawnSync('launchctl', ['bootstrap', domain, plistFile], { encoding: 'utf8' });
  if (r.status !== 0) {
    process.stderr.write(`launchctl bootstrap failed: ${(r.stderr || r.stdout || '').trim()}\nThe file is written at ${plistFile}. Fix the problem or remove it with --uninstall --apply.\n`);
    return 1;
  }
  process.stdout.write(`Registered. Check it with: launchctl print ${domain}/${label}\n`);
  return 0;
}

const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) process.exitCode = main(process.argv.slice(2));
