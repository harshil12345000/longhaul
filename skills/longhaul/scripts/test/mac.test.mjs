import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { buildPlist, cronLine } from '../install-watchdog.mjs';
import { holdCommand, runLive } from '../keepawake.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const INSTALL = path.join(HERE, '..', 'install-watchdog.mjs');
const KEEP = path.join(HERE, '..', 'keepawake.mjs');
const node = (script, args) => spawnSync(process.execPath, [script, ...args], { encoding: 'utf8' });

test('plist has label, interval, escaped args and no secrets', () => {
  const p = buildPlist({ nodePath: '/usr/local/bin/node', watchdogPath: '/skills/a & b/watchdog.mjs', root: '/Users/x/.longhaul', intervalMinutes: 5, pathEnv: '/usr/bin:/bin', logPath: '/Users/x/.longhaul/watchdog.log' });
  assert.match(p, /<string>com\.longhaul\.watchdog<\/string>/);
  assert.match(p, /<key>StartInterval<\/key>\s*<integer>300<\/integer>/);
  assert.match(p, /a &amp; b/);
  assert.match(p, /<string>--execute<\/string>/);
  assert.doesNotMatch(p, /dangerously|bypass/i);
});

test('cron line quotes paths with spaces', () => {
  const l = cronLine({ nodePath: '/usr/bin/node', watchdogPath: '/my skills/watchdog.mjs', root: '/home/x/.longhaul', intervalMinutes: 5 });
  assert.match(l, /^\*\/5 \* \* \* \*/);
  assert.match(l, /"\/my skills\/watchdog\.mjs"/);
});

test('install preview on darwin changes nothing and prints the plan', () => {
  const r = node(INSTALL, ['--platform', 'darwin', '--root', path.join(os.tmpdir(), 'lh-mac-root')]);
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /PLAN: register the launchd agent/);
  assert.match(r.stdout, /Preview only\. Nothing was changed/);
});

test('install uninstall preview and bad interval', () => {
  assert.match(node(INSTALL, ['--platform', 'darwin', '--uninstall']).stdout, /PLAN: remove the launchd agent/);
  assert.equal(node(INSTALL, ['--interval', '0']).status, 2);
});

test('install on linux prints a cron line only', () => {
  const r = node(INSTALL, ['--platform', 'linux', '--root', '/tmp/x']);
  assert.equal(r.status, 0);
  assert.match(r.stdout, /crontab -e/);
});

test('keepawake picks caffeinate on mac and systemd-inhibit on linux', () => {
  assert.equal(holdCommand('darwin').cmd, 'caffeinate');
  assert.equal(holdCommand('linux').cmd, 'systemd-inhibit');
  assert.equal(holdCommand('win32'), null);
});

test('keepawake runLive follows state.json status', () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), 'lh-ka-'));
  assert.equal(runLive(d), false, 'no state file means no run');
  fs.writeFileSync(path.join(d, 'state.json'), JSON.stringify({ status: 'running' }));
  assert.equal(runLive(d), true);
  fs.writeFileSync(path.join(d, 'state.json'), JSON.stringify({ status: 'done' }));
  assert.equal(runLive(d), false);
  fs.writeFileSync(path.join(d, 'state.json'), '{half');
  assert.equal(runLive(d), true, 'a half written file keeps the machine awake');
});

test('keepawake dry run starts nothing', () => {
  const r = node(KEEP, ['--platform', 'darwin', '--dry-run']);
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /would run caffeinate -i -s/);
});
