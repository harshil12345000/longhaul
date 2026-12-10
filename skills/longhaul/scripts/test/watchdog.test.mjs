import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WD = path.join(HERE, '..', 'watchdog.mjs');
const NOW = '2026-12-10T12:00:00.000Z';

function mkRun(over = {}) {
  const run = fs.mkdtempSync(path.join(os.tmpdir(), 'lh-wd-'));
  const w = (f, o) => fs.writeFileSync(path.join(run, f), typeof o === 'string' ? o : JSON.stringify(o));
  w('state.json', { status: 'running', heartbeat_minutes: 15, session: 's1', ...over.state });
  w('heartbeat.json', { last_tool_ts: '2026-12-10T10:00:00.000Z', pid: 0, ...over.heartbeat });
  w('resume.json', { session_id: 'sess-123', cwd: run, claude_path: 'claude', permission_mode: 'auto', model: '', settings: '', max_budget_usd: null, prompt: '', extra_args: [], env: {}, ...over.resume });
  w('journal.tsv', 'ts\tphase\tdecision\twhy\tevidence\tresult\n');
  return { run, w };
}
const wd = (args) => {
  const r = spawnSync(process.execPath, [WD, ...args], { encoding: 'utf8' });
  return { code: r.status, out: r.stdout, err: r.stderr };
};
const dry = (run, extra = []) => wd(['--run', run, '--now', NOW, '--no-process-scan', ...extra]);

test('watchdog prints help and refuses to run without a target', () => {
  assert.equal(wd(['--help']).code, 0);
  assert.equal(wd([]).code, 2);
});

test('stale heartbeat on a running run: dry run prints the resume command and launches nothing', () => {
  const { run } = mkRun();
  const r = dry(run);
  assert.equal(r.code, 0, r.err);
  assert.match(r.out, /^resume:/m);
  assert.match(r.out, /claude -p --resume sess-123 --permission-mode auto --output-format json/);
  assert.match(r.out, /dry run: nothing launched/);
  assert.equal(fs.readFileSync(path.join(run, 'journal.tsv'), 'utf8').split('\n').filter(Boolean).length, 1, 'dry run writes nothing');
  assert.equal(fs.existsSync(path.join(run, 'watchdog-state.json')), false);
});

test('watchdog waits or skips: fresh heartbeat, STOP, terminal status, live pid, fresh lock, bypass mode, halted', () => {
  let m = mkRun({ heartbeat: { last_tool_ts: '2026-12-10T11:50:00.000Z' } });
  assert.match(dry(m.run).out, /^wait:.*fresh/m);
  m = mkRun();
  m.w('STOP', 'x');
  assert.match(dry(m.run).out, /^skip:.*STOP/m);
  m = mkRun({ state: { status: 'done' } });
  assert.match(dry(m.run).out, /^skip:.*status is done/m);
  m = mkRun({ heartbeat: { pid: process.pid } });
  assert.match(dry(m.run).out, /^skip:.*alive/m);
  m = mkRun();
  m.w('.lock', { owner: 'x', pid: process.pid, host: os.hostname(), ts: NOW });
  assert.match(dry(m.run).out, /^wait:.*lock/m);
  m = mkRun({ resume: { permission_mode: 'bypassPermissions' } });
  assert.match(dry(m.run).out, /^skip:.*bypass/m);
  m = mkRun({ resume: { extra_args: ['--dangerously-skip-permissions'] } });
  assert.match(dry(m.run).out, /^skip:.*bypass/m);
  m = mkRun({ resume: { session_id: '' } });
  assert.match(dry(m.run).out, /^skip:.*session_id/m);
  m = mkRun();
  m.w('watchdog-state.json', { failures: 5, halted: true });
  assert.match(dry(m.run).out, /^skip:.*halted/m);
  m = mkRun();
  m.w('watchdog-state.json', { failures: 1, next_try: '2026-12-10T12:30:00.000Z' });
  assert.match(dry(m.run).out, /^wait:.*backing off/m);
});

test('--execute with a missing claude binary counts a failure, backs off, and halts after the cap', () => {
  const { run } = mkRun({ resume: { claude_path: path.join(os.tmpdir(), 'no-such-claude-binary') } });
  let r = wd(['--run', run, '--execute', '--now', NOW, '--no-process-scan', '--max-failures', '2']);
  assert.equal(r.code, 0, r.err);
  assert.match(r.out, /resume failed/);
  let ws = JSON.parse(fs.readFileSync(path.join(run, 'watchdog-state.json'), 'utf8'));
  assert.equal(ws.failures, 1);
  assert.ok(ws.next_try);
  assert.match(fs.readFileSync(path.join(run, 'journal.tsv'), 'utf8'), /\tstart\twatchdog resume\t/);
  fs.writeFileSync(path.join(run, 'watchdog-state.json'), JSON.stringify({ failures: 1 }));
  r = wd(['--run', run, '--execute', '--now', NOW, '--no-process-scan', '--max-failures', '2']);
  ws = JSON.parse(fs.readFileSync(path.join(run, 'watchdog-state.json'), 'utf8'));
  assert.equal(ws.halted, true);
  assert.ok(fs.existsSync(path.join(run, 'NEEDS_HUMAN.md')));
  assert.equal(fs.existsSync(path.join(run, '.watchdog.lock')), false, 'watchdog lock released');
});
