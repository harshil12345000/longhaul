import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { loadModel, renderHtml, renderMarkdownBlocks, writeMarkdown, writeHtml, redactText, redactDeep, dependencyGraph, stateWord, main } from '../render-report.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const SCRIPT = path.join(here, '..', 'render-report.mjs');
// 1x1 transparent png
import { planHashFrom } from '../plan-hash.mjs';
const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64');
const FAKE_SECRET = 'zzFAKEVALUE9988776655';

function tmp(prefix) { return fs.mkdtempSync(path.join(os.tmpdir(), prefix)); }
function write(dir, rel, text) { const p = path.join(dir, rel); fs.mkdirSync(path.dirname(p), { recursive: true }); fs.writeFileSync(p, text); return p; }

function makeRun(opts = {}) {
  const run = tmp('lh-run-');
  const charter = 'Goal: build a tiny thing.\n';
  const plan = 'Plan: two parents.\n';
  write(run, 'charter.md', charter);
  write(run, 'plan.md', plan);
  const sha = (s) => crypto.createHash('sha256').update(s).digest('hex');
  write(run, 'state.json', JSON.stringify({
    version: 1, session: 'demo', repo: 'sample-repo', created: '2026-12-09T22:00:00Z', status: 'running',
    autonomy: 'draft_pr', autonomy_cap_reason: 'repo rules ban ready PRs',
    charter_sha256: sha(charter), plan_sha256: sha(plan),
    budget: { wall_clock_minutes: 480, max_usd: 50, max_units: 10, max_messages_per_hour: 60 },
    usage: { usd: 12.5 }, messages: { count: 6, window_start: '2026-12-09T23:00:00Z' },
    dashboard: { enabled: true, kind: 'generic', token: FAKE_SECRET },
    session_id: 'sess-1234', last_green_commit: 'abc1234'
  }));
  const units = [
    { id: 'P1', kind: 'parent', title: 'Build core', goal: 'g', success_criteria: [{ text: 't', check: 'true' }], depends_on: [], children: ['P1.1', 'P1.2'], done_when: 'true', status: 'passed', attempts: 1, max_attempts: 3, debate: true, verified: { cmd: 'true', exit: 0, output_sha256: 'aa', ts: '2026-12-10T01:00:00Z', evidence: 'evidence/P1-1.txt' } },
    { id: 'P1.1', kind: 'sub', parent: 'P1', title: 'Add parser', goal: 'g', steps: ['s'], depends_on: [], done_when: 'node --test', status: 'passed', attempts: 1, max_attempts: 3, verified: { cmd: 'node --test', exit: 0, output_sha256: 'bb', ts: '2026-12-10T00:30:00Z', evidence: 'evidence/P1.1-1.txt' } },
    { id: 'P1.2', kind: 'sub', parent: 'P1', title: 'Add printer', goal: 'g', steps: ['s'], depends_on: ['P1.1'], done_when: 'node --test', status: 'passed', attempts: 2, max_attempts: 3, verified: { cmd: 'node --test', exit: 0, output_sha256: 'cc', ts: '2026-12-10T00:45:00Z', evidence: 'evidence/P1.2-1.txt' } },
    { id: 'P2', kind: 'parent', title: 'Build UI', goal: 'g', success_criteria: [{ text: 't', check: 'rubric:ui' }], depends_on: ['P1'], children: ['P2.1', 'P2.2'], done_when: 'true', status: 'active', attempts: 0, max_attempts: 3, debate: true, verified: null },
    { id: 'P2.1', kind: 'sub', parent: 'P2', title: 'Hero', goal: 'g', steps: ['s'], depends_on: [], done_when: 'node --test', status: 'active', attempts: 1, max_attempts: 3, verified: null },
    { id: 'P2.2', kind: 'sub', parent: 'P2', title: 'Footer', goal: 'g', steps: ['s'], depends_on: ['P2.1'], done_when: 'node --test', status: 'pending', attempts: 0, max_attempts: 3, verified: null }
  ];
  if (opts.badPassed) units[5].status = 'passed';
  const unitsDoc = { version: 1, goal: 'tiny', success_criteria: ['works'], units };
  write(run, 'units.json', JSON.stringify(unitsDoc));
  // the frozen plan hash uses the shared definition, the same one lh.mjs plan-freeze records
  const st = JSON.parse(fs.readFileSync(path.join(run, 'state.json'), 'utf8'));
  st.plan_sha256 = planHashFrom(Buffer.from(plan), unitsDoc);
  write(run, 'state.json', JSON.stringify(st));
  write(run, 'journal.tsv', [
    'ts\tphase\tdecision\twhy\tevidence\tresult',
    '2026-12-09T22:00:00Z\tstart\tbegin\tfirst start\t\tok',
    '2026-12-09T22:30:00Z\tbuild\tP1.1 green\ttests pass\tevidence/P1.1-1.txt\tpass',
    `2026-12-09T23:10:00Z\tbuild\tcall service\tneeded\ttoken: ${FAKE_SECRET}\tfail`,
    '2026-12-10T00:00:00Z\tstart\tresume\twatchdog\t\tok',
    '2026-12-10T00:40:00Z\treview\tP1 review\tclean\t\tpass'
  ].join('\n') + '\n');
  write(run, 'decisions.tsv', [
    'ts\tclass\tdecision\tdefault_taken\treversible\tevidence\tstatus',
    '2026-12-09T23:00:00Z\ttaste\tUsed teal accent\tteal\ttrue\tcommit deadbeef1\tdecided',
    '2026-12-09T23:05:00Z\tuser_challenge\tPick database\tsqlite\tfalse\tnone\tparked'
  ].join('\n') + '\n');
  write(run, 'parked.json', JSON.stringify([
    { id: 'Q1', ts: '2026-12-09T23:05:00Z', class: 'user_challenge', question: 'Which database?', default_taken: 'sqlite', reversible: false, blocks: ['P3'], not_blocked: ['P1'], if_nobody_answers: 'keep sqlite', suggested_answer: 'sqlite', status: 'open' }
  ]));
  write(run, 'heartbeat.json', JSON.stringify({ last_tool_ts: '2026-12-10T00:50:00Z', tool_count: 120, current_unit: 'P2.1', last_green_commit: 'abc1234', last_progress_ts: '2026-12-10T00:45:00Z', pid: 4242 }));
  write(run, 'debates/P1-verdict.md', '---\nstatus: closed\nmodels: sonnet, opus\n---\n# Verdict P1\n\nBoth debaters agreed the parser is fine.\n\n- major: missing error path, accepted, add test\n- minor: naming nit, rejected because style only\n');
  write(run, 'debates/P1-round1.md', 'round one transcript\n');
  write(run, 'rubrics/P2.1.rubric.json', JSON.stringify({ name: 'hero', scale: 10, bar: 8, judge_family: 'opus', criteria: [{ id: 'layout', weight: 0.6 }, { id: 'taste', weight: 0.4 }], scores: { layout: 9, taste: 6 } }));
  write(run, 'evidence/P1.1-1.txt', `ok 1 - parses\napi_key=${FAKE_SECRET}\nok 2 - prints\n`);
  write(run, 'evidence/P1.2-1.txt', 'ok 1 - prints\n');
  write(run, 'evidence/P1-1.txt', 'all green\n');
  fs.writeFileSync(path.join(run, 'evidence', 'P2.1-390-dark.png'), PNG);
  fs.writeFileSync(path.join(run, 'evidence', 'P2.1-1440-light.png'), PNG);
  return run;
}

function sh(cwd, args) {
  const r = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', ...args], { cwd, encoding: 'utf8' });
  assert.equal(r.status, 0, 'git ' + args.join(' ') + ': ' + r.stderr);
  return r.stdout;
}

function makeRepo() {
  const repo = tmp('lh-repo-');
  sh(repo, ['init', '-q', '-b', 'main']);
  write(repo, 'a.txt', 'one\n');
  sh(repo, ['add', 'a.txt']);
  sh(repo, ['commit', '-q', '-m', 'initial']);
  sh(repo, ['checkout', '-q', '-b', 'longhaul/demo']);
  write(repo, 'parser.js', 'line1\nline2\nline3\n');
  sh(repo, ['add', 'parser.js']);
  sh(repo, ['commit', '-q', '-m', 'P1.1: add parser']);
  write(repo, 'printer.js', 'p1\np2\n');
  sh(repo, ['add', 'printer.js']);
  sh(repo, ['commit', '-q', '-m', 'P1.2: add printer']);
  return repo;
}

test('redactText hides values of secret-like keys and token shapes, keeps commit hashes', () => {
  const t = redactText('password=hunter2 and "api_key": "abc123" and Authorization: Bearer abcdefghijkl1234 and sk-abcdefghijklmnopqrstuv and commit 1a2b3c4d5e6f7a8b9c0d');
  assert.ok(!t.includes('hunter2'));
  assert.ok(!t.includes('abc123"'));
  assert.ok(!t.includes('abcdefghijkl1234'));
  assert.ok(!t.includes('sk-abcdefghijklmnopqrstuv'));
  assert.ok(t.includes('1a2b3c4d5e6f7a8b9c0d'));
  const o = redactDeep({ dashboard: { token: 'x1', name: 'ok' }, list: [{ secret: 'y' }, 'plain'], monkey: 'banana' });
  assert.equal(o.dashboard.token, '[redacted]');
  assert.equal(o.dashboard.name, 'ok');
  assert.equal(o.list[0].secret, '[redacted]');
  assert.equal(o.monkey, 'banana');
});

test('markdown report has all sections and generated blocks', () => {
  const run = makeRun();
  const m = loadModel(run, { repoCwd: null, now: '2026-12-10T02:00:00Z' });
  const out = tmp('lh-out-');
  const r = writeMarkdown(m, out);
  const md = fs.readFileSync(r.file, 'utf8');
  for (const h of ['## Report', '## Where to continue', '## Rubrics', '## Logs']) assert.ok(md.includes(h), h);
  assert.ok(md.indexOf('## Logs') > md.indexOf('## Rubrics'));
  assert.match(md, /Units passed \| 3 of 6/);
  assert.match(md, /claude -p --resume sess-1234/);
  assert.match(md, /Open parked questions: Q1/);
  assert.match(md, /Which database\?/);
  assert.match(md, /git revert --no-edit deadbeef1/);
  assert.match(md, /\| P1\.1 \| `node --test` \| 0 \|/);
  assert.match(md, /Next action: Work unit P2\.1/);
  assert.match(md, /hero \| 7\.8 \|/);
  assert.match(md, /render-report: regenerated/);
});

test('rerender is idempotent and never rewrites scribe block or Logs content', () => {
  const run = makeRun();
  const out = tmp('lh-out-');
  const m1 = loadModel(run, { repoCwd: null, now: '2026-12-10T02:00:00Z' });
  const r1 = writeMarkdown(m1, out);
  let md = fs.readFileSync(r1.file, 'utf8');
  md = md.replace('In short: (the scribe writes this block: what happened, the things to decide, what was not checked, what was parked.)', 'In short: SCRIBE_SENTINEL kept as written.');
  md = md.replace(/\s*$/, '\n- 2026-12-10T01:00:00Z lead: LOG_SENTINEL a manual log line with ## Not A Heading\n');
  fs.writeFileSync(r1.file, md);
  // same data again: no change at all
  const again = writeMarkdown(loadModel(run, { repoCwd: null, now: '2026-12-10T03:00:00Z' }), out);
  assert.equal(again.changed, false);
  assert.equal(fs.readFileSync(r1.file, 'utf8'), md);
  // change data: generated parts change, scribe and Logs stay
  const units = JSON.parse(fs.readFileSync(path.join(run, 'units.json'), 'utf8'));
  units.units.find((u) => u.id === 'P2.1').status = 'failed';
  fs.writeFileSync(path.join(run, 'units.json'), JSON.stringify(units));
  const third = writeMarkdown(loadModel(run, { repoCwd: null, now: '2026-12-10T04:00:00Z' }), out);
  assert.equal(third.changed, true);
  const md3 = fs.readFileSync(r1.file, 'utf8');
  assert.ok(md3.includes('SCRIBE_SENTINEL kept as written.'));
  const logs3 = md3.slice(md3.indexOf('## Logs'));
  const logs1 = md.slice(md.indexOf('## Logs'));
  assert.ok(logs3.startsWith(logs1.replace(/\s*$/, '')), 'old Logs content must be an untouched prefix');
  assert.ok(logs3.includes('LOG_SENTINEL'));
  assert.equal((logs3.match(/render-report: regenerated/g) || []).length, 2);
  assert.ok(md3.includes('failed'));
});

test('secrets never appear in markdown or html output', () => {
  const run = makeRun();
  const m = loadModel(run, { repoCwd: null, now: '2026-12-10T02:00:00Z' });
  const out = tmp('lh-out-');
  const md = fs.readFileSync(writeMarkdown(m, out).file, 'utf8');
  const html = fs.readFileSync(writeHtml(m, out).file, 'utf8');
  assert.ok(!md.includes(FAKE_SECRET));
  assert.ok(!html.includes(FAKE_SECRET));
  assert.ok(html.includes('[redacted]') || md.includes('[redacted]'));
});

test('html is self contained, has diagrams, both themes, labelled screenshots and feedback control', () => {
  const run = makeRun();
  const m = loadModel(run, { repoCwd: null, now: '2026-12-10T02:00:00Z' });
  const html = renderHtml(m);
  assert.match(html, /^<!doctype html>/);
  assert.ok((html.match(/<svg/g) || []).length >= 5, 'dependency graphs, board, timeline, budget, scores');
  assert.match(html, /role="img"/);
  assert.match(html, /prefers-color-scheme:dark/);
  assert.match(html, /data-theme=dark/);
  assert.match(html, /Download feedback\.json/);
  assert.match(html, /data:image\/png;base64,/);
  assert.match(html, /P2\.1 \/ 390 px \/ dark/);
  assert.match(html, /P2\.1 \/ 1440 px \/ light/);
  assert.match(html, /3<span> of 6 units verified/);
  assert.ok(!/(src|href)="https?:/.test(html), 'no external resources');
  assert.ok(!/<script[^>]+src=/.test(html));
  assert.match(html, /How to undo/);
  assert.match(html, /Resume, unattended/);
  const noEmbed = renderHtml(m, { embed: false });
  assert.match(noEmbed, /src="evidence\/P2\.1-390-dark\.png"/);
});

test('git facts: diff stat per unit, revert commands, state word built', () => {
  const run = makeRun();
  const repo = makeRepo();
  const m = loadModel(run, { repoCwd: repo, now: '2026-12-10T02:00:00Z' });
  assert.equal(m.git.available, true);
  assert.equal(m.git.perUnit['P1.1'].files, 1);
  assert.equal(m.git.perUnit['P1.1'].ins, 3);
  assert.equal(m.git.perUnit['P1.2'].ins, 2);
  assert.equal(m.git.perUnit['P1'].commits.length, 0, 'P1 must not match P1.1 commits');
  assert.equal(stateWord(m, m.byId.get('P1.1')), 'built');
  const blocks = renderMarkdownBlocks(m);
  assert.match(blocks.units, /1 files, \+3 -0/);
  assert.match(blocks.units, /git revert --no-edit [0-9a-f]{40}/);
});

test('git facts: merged state word when commit is in the default branch', () => {
  const run = makeRun();
  const repo = makeRepo();
  sh(repo, ['checkout', '-q', 'main']);
  sh(repo, ['merge', '-q', '--ff-only', 'longhaul/demo']);
  const m = loadModel(run, { repoCwd: repo, now: '2026-12-10T02:00:00Z' });
  assert.equal(stateWord(m, m.byId.get('P1.1')), 'merged');
});

test('git missing is reported, not fatal', () => {
  const run = makeRun();
  const m = loadModel(run, { repoCwd: path.join(os.tmpdir(), 'lh-does-not-exist-xyz'), now: '2026-12-10T02:00:00Z' });
  assert.equal(m.git.available, false);
  assert.match(renderMarkdownBlocks(m).summary, /skipped/);
});

test('feedback file with accept turns a passed unit into accepted', () => {
  const run = makeRun();
  write(run, 'inbox/feedback-demo-20261210T020000.json', JSON.stringify({ version: 1, items: [{ kind: 'unit', id: 'P1.1', verdict: 'accept', note: 'looks right', ts: '2026-12-10T02:00:00Z' }] }));
  const m = loadModel(run, { repoCwd: null });
  assert.equal(stateWord(m, m.byId.get('P1.1')), 'accepted');
  assert.equal(stateWord(m, m.byId.get('P1.2')), 'built');
});

test('integrity check flags passed without verified and unknown dependencies', () => {
  const run = makeRun({ badPassed: true });
  const m = loadModel(run, { repoCwd: null });
  assert.ok(m.problems.some((p) => /P2\.2 is marked passed but has no verified/.test(p)));
  const run2 = makeRun();
  const u = JSON.parse(fs.readFileSync(path.join(run2, 'units.json'), 'utf8'));
  u.units[1].depends_on = ['P9'];
  fs.writeFileSync(path.join(run2, 'units.json'), JSON.stringify(u));
  assert.ok(loadModel(run2, { repoCwd: null }).problems.some((p) => /unknown unit P9/.test(p)));
  // frozen charter changed
  const run3 = makeRun();
  fs.writeFileSync(path.join(run3, 'charter.md'), 'tampered\n');
  assert.ok(loadModel(run3, { repoCwd: null }).problems.some((p) => /charter\.md/.test(p)));
});

test('dependency graph survives a cycle without hanging', () => {
  const svg = dependencyGraph([{ id: 'A', label: 'a', status: 'pending' }, { id: 'B', label: 'b', status: 'pending' }], [{ from: 'A', to: 'B' }, { from: 'B', to: 'A' }], 'cycle');
  assert.match(svg, /<svg/);
  const run = makeRun();
  const u = JSON.parse(fs.readFileSync(path.join(run, 'units.json'), 'utf8'));
  u.units[1].depends_on = ['P1.2'];
  fs.writeFileSync(path.join(run, 'units.json'), JSON.stringify(u));
  assert.ok(loadModel(run, { repoCwd: null }).problems.some((p) => /dependency cycle/.test(p)));
});

test('CLI: help exits 0, no run dir exits 2, --check exit codes, full run writes both files', () => {
  const help = spawnSync(process.execPath, [SCRIPT, '--help'], { encoding: 'utf8' });
  assert.equal(help.status, 0);
  assert.match(help.stdout, /Exit codes/);
  const none = spawnSync(process.execPath, [SCRIPT], { encoding: 'utf8', env: { ...process.env, LONGHAUL_RUN: '' } });
  assert.equal(none.status, 2);
  const run = makeRun();
  const ok = spawnSync(process.execPath, [SCRIPT, '--run', run, '--check'], { encoding: 'utf8' });
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  const bad = makeRun({ badPassed: true });
  assert.equal(spawnSync(process.execPath, [SCRIPT, '--run', bad, '--check'], { encoding: 'utf8' }).status, 1);
  const full = spawnSync(process.execPath, [SCRIPT, '--run', run, '--json'], { encoding: 'utf8', env: { ...process.env, LONGHAUL_REPO_CWD: '' } });
  assert.equal(full.status, 0, full.stderr);
  assert.ok(fs.existsSync(path.join(run, 'longhaul-demo-report.md')));
  assert.ok(fs.existsSync(path.join(run, 'longhaul-demo-report.html')));
  assert.equal(main(['--run', path.join(os.tmpdir(), 'lh-nope-123')]), 2);
});

test('empty run directory still renders', () => {
  const run = tmp('lh-empty-');
  const m = loadModel(run, { repoCwd: null, now: '2026-12-10T02:00:00Z' });
  const html = renderHtml(m);
  assert.match(html, /<svg/);
  const out = tmp('lh-out-');
  assert.ok(fs.readFileSync(writeMarkdown(m, out).file, 'utf8').includes('## Logs'));
});
