import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SCRIPTS = path.join(HERE, '..');
const LH = path.join(SCRIPTS, 'lh.mjs');

function mk() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'lh-test-'));
  const run = path.join(root, 'run');
  const repo = path.join(root, 'repo');
  fs.mkdirSync(repo);
  fs.writeFileSync(path.join(repo, 'ok.mjs'), 'console.log("fine");\n');
  fs.writeFileSync(path.join(repo, 'fail.mjs'), 'console.error("boom at line 42");\nprocess.exit(3);\n');
  fs.writeFileSync(path.join(repo, 'sleep.mjs'), 'setTimeout(() => {}, 4000);\n');
  const env = { ...process.env, LONGHAUL_RUN: run, LONGHAUL_REPO_CWD: repo, LONGHAUL_HOME: path.join(root, 'home'), LONGHAUL_LOCK_WAIT_MS: '400' };
  const lh = (args, extra = {}) => {
    const r = spawnSync(process.execPath, [LH, ...args], { env: { ...env, ...extra }, encoding: 'utf8' });
    return { code: r.status, out: r.stdout, err: r.stderr };
  };
  const rd = (f) => JSON.parse(fs.readFileSync(path.join(run, f), 'utf8'));
  const wr = (f, o) => fs.writeFileSync(path.join(run, f), typeof o === 'string' ? o : JSON.stringify(o, null, 2));
  const init = () => {
    const r = lh(['init', '--repo', 'demo', '--session', 's1']);
    assert.equal(r.code, 0, r.err);
    assert.equal(lh(['config', 'set', 'budget.wall_clock_minutes', '10000']).code, 0);
  };
  return { root, run, repo, lh, rd, wr, init };
}

const parent = (id, children, extra = {}) => ({
  id, kind: 'parent', title: `Parent ${id}`, goal: `goal of ${id}`,
  success_criteria: [{ text: 'works', check: 'node ok.mjs' }], depends_on: [], children,
  done_when: 'node ok.mjs', risk: 'low', tags: ['backend'], debate: false, status: 'pending',
  attempts: 0, max_attempts: 3, verified: null, ...extra,
});
const sub = (id, par, extra = {}) => ({
  id, kind: 'sub', parent: par, title: `Sub ${id}`, goal: `goal of ${id}`, steps: ['do it'], depends_on: [],
  done_when: 'node ok.mjs', owner: 'builder', estimate: 'S', status: 'pending', attempts: 0, max_attempts: 3, verified: null, ...extra,
});
const plan = (units) => ({ version: 1, goal: 'Build the demo', success_criteria: ['the demo works'], units });
const goodPlan = () => plan([
  parent('P1', ['P1.1', 'P1.2']), sub('P1.1', 'P1'), sub('P1.2', 'P1', { depends_on: ['P1.1'] }),
  parent('P2', ['P2.1'], { depends_on: ['P1'], debate: true }), sub('P2.1', 'P2'),
]);

// A plan.md that matches units.json: the headings plan-lint expects.
function planMd(units) {
  const out = ['# Plan: demo', '', '## Goal', units.goal, '', '## Success criteria', '- the demo works | check: node ok.mjs', '', '## Research pack', '- Rules: none', '', '## Dependency workflow', '```mermaid', 'flowchart LR', '  P1 --> P2', '```', '', '## Parents', ''];
  for (const u of units.units) {
    if (u.kind === 'parent') out.push(`### ${u.id}: ${u.title}`, `Goal: ${u.goal}`, `Done when: ${u.done_when}`, '', '#### Subtasks', '');
    else out.push(`##### ${u.id}: ${u.title}`, `Goal: ${u.goal}`, `Done when: ${u.done_when}`, '');
  }
  out.push('## Out of scope', '- nothing', '', '## Replan log', '(empty)', '');
  return out.join('\n');
}

function frozen(t, units = goodPlan()) {
  t.init();
  t.wr('charter.md', '# Charter\nBuild the demo.\n');
  t.wr('plan.md', planMd(units));
  t.wr('units.json', units);
  assert.equal(t.lh(['charter-freeze']).code, 0);
  const r = t.lh(['plan-freeze']);
  assert.equal(r.code, 0, r.out + r.err);
}

test('every script prints --help and exits 0', () => {
  for (const s of ['lh.mjs', 'heartbeat-hook.mjs', 'stop-gate.mjs', 'guard.mjs', 'precompact-note.mjs', 'style-gate.mjs', 'toolchain-check.mjs']) {
    const r = spawnSync(process.execPath, [path.join(SCRIPTS, s), '--help'], { encoding: 'utf8' });
    assert.equal(r.status, 0, s);
    assert.ok(r.stdout.length > 20, s);
  }
});

test('usage errors exit 2', () => {
  const t = mk();
  assert.equal(t.lh(['bogus']).code, 2);
  assert.equal(t.lh([]).code, 2);
  t.init();
  assert.equal(t.lh(['unit', 'start']).code, 2);
  assert.equal(t.lh(['journal', 'add']).code, 2);
});

test('init creates the run directory files and a valid state', () => {
  const t = mk();
  t.init();
  for (const f of ['state.json', 'units.json', 'journal.tsv', 'decisions.tsv', 'parked.json', 'guard.json', 'longhaul-s1-report.md']) {
    assert.ok(fs.existsSync(path.join(t.run, f)), f);
  }
  for (const d of ['rubrics', 'debates', 'lanes', 'evidence', 'inbox']) assert.ok(fs.statSync(path.join(t.run, d)).isDirectory(), d);
  const s = t.rd('state.json');
  assert.equal(s.status, 'intake');
  assert.equal(s.session, 's1');
  assert.equal(s.repo, 'demo');
  assert.match(fs.readFileSync(path.join(t.run, 'journal.tsv'), 'utf8'), /\tstart\t/);
  assert.equal(t.lh(['init', '--repo', 'demo', '--session', 's1']).code, 1, 'second init refused');
  assert.equal(t.lh(['status', '--json']).code, 0);
});

test('plan-lint passes a good plan', () => {
  const t = mk();
  t.init();
  t.wr('units.json', goodPlan());
  const r = t.lh(['plan-lint']);
  assert.equal(r.code, 0, r.out);
});

test('plan-lint fails each broken rule', () => {
  const cases = {
    'cycle': (p) => { p.units[1].depends_on = ['P1.2']; },
    'missing sub done_when': (p) => { delete p.units[1].done_when; },
    'trivial sub done_when': (p) => { p.units[1].done_when = 'true'; },
    'duplicate id': (p) => { p.units[2].id = 'P1.1'; },
    'missing estimate': (p) => { delete p.units[1].estimate; },
    'child parent mismatch': (p) => { p.units[1].parent = 'P2'; },
    'parent lists missing child': (p) => { p.units[0].children.push('P9.9'); },
    'missing goal': (p) => { p.units[0].goal = ''; },
    'parent without checked criterion': (p) => { p.units[0].success_criteria = []; },
    'parent without done_when': (p) => { p.units[0].done_when = ''; },
    'top level goal missing': (p) => { p.goal = ''; },
    'top level success criteria missing': (p) => { p.success_criteria = []; },
    'depends_on unknown': (p) => { p.units[1].depends_on = ['NOPE']; },
    'sub depends on own parent': (p) => { p.units[1].depends_on = ['P1']; },
  };
  for (const [name, mutate] of Object.entries(cases)) {
    const t = mk();
    t.init();
    const p = goodPlan();
    mutate(p);
    t.wr('units.json', p);
    const r = t.lh(['plan-lint']);
    assert.equal(r.code, 1, `${name}: ${r.out}`);
  }
});

test('plan-lint rejects a two parent cycle', () => {
  const t = mk();
  t.init();
  const p = goodPlan();
  p.units[0].depends_on = ['P2'];
  t.wr('units.json', p);
  const r = t.lh(['plan-lint']);
  assert.equal(r.code, 1);
  assert.match(r.out, /cycle/);
});

test('charter-freeze and plan-freeze set hashes and status ready; freeze needs a clean lint', () => {
  const t = mk();
  t.init();
  t.wr('charter.md', 'charter');
  t.wr('plan.md', planMd(goodPlan()));
  const bad = goodPlan();
  bad.units[1].done_when = '';
  t.wr('units.json', bad);
  assert.equal(t.lh(['plan-freeze']).code, 1, 'needs the charter first');
  assert.equal(t.lh(['charter-freeze']).code, 0);
  assert.equal(t.rd('state.json').status, 'planning');
  assert.equal(t.lh(['plan-freeze']).code, 1, 'lint failure blocks the freeze');
  t.wr('units.json', goodPlan());
  assert.equal(t.lh(['plan-freeze']).code, 0);
  const s = t.rd('state.json');
  assert.equal(s.status, 'ready');
  assert.match(s.plan_sha256, /^[0-9a-f]{64}$/);
  assert.match(s.charter_sha256, /^[0-9a-f]{64}$/);
  assert.equal(t.lh(['plan-freeze']).code, 1, 'second freeze refused, use replan');
});

test('next follows dependency order and parents come after their children', () => {
  const t = mk();
  frozen(t);
  const seq = [];
  for (let i = 0; i < 8; i++) {
    const r = t.lh(['next', '--json']);
    const n = JSON.parse(r.out);
    if (!n.id) { assert.equal(n.reason, 'all_done'); break; }
    seq.push(`${n.id}:${n.action}`);
    if (n.kind === 'parent') {
      if (n.id === 'P2') { /* needs a debate verdict, handled below */ }
      assert.equal(t.lh(['unit', 'start', n.id]).code, 0);
      if (n.id === 'P2') break;
      assert.equal(t.lh(['parent-close', n.id]).code, 0);
    } else {
      assert.equal(t.lh(['unit', 'start', n.id]).code, 0);
      assert.equal(t.lh(['unit', 'verify', n.id]).code, 0);
    }
  }
  assert.deepEqual(seq, ['P1.1:start', 'P1.2:start', 'P1:parent-close', 'P2.1:start', 'P2:parent-close']);
});

test('unit start is refused before dependencies pass and before the plan is frozen', () => {
  const t = mk();
  t.init();
  t.wr('units.json', goodPlan());
  assert.equal(t.lh(['unit', 'start', 'P1.1']).code, 1, 'plan not frozen');
  frozen(mk());
  const u = mk();
  frozen(u);
  assert.equal(u.lh(['unit', 'start', 'P1.2']).code, 1, 'depends on P1.1');
  assert.equal(u.lh(['unit', 'start', 'P2.1']).code, 1, 'parent waits for P1');
  assert.equal(u.lh(['unit', 'start', 'P1.1']).code, 0);
  assert.equal(u.rd('state.json').status, 'running');
});

test('unit verify passes: runs done_when in the repo cwd and records evidence', () => {
  const t = mk();
  const p = goodPlan();
  p.units[1].done_when = 'node ok.mjs';
  frozen(t, p);
  t.lh(['unit', 'start', 'P1.1']);
  const r = t.lh(['unit', 'verify', 'P1.1']);
  assert.equal(r.code, 0, r.out + r.err);
  const u = t.rd('units.json').units.find((x) => x.id === 'P1.1');
  assert.equal(u.status, 'passed');
  assert.equal(u.verified.exit, 0);
  assert.equal(u.verified.cmd, 'node ok.mjs');
  assert.equal(u.verified.evidence, 'evidence/P1.1-1.txt');
  const ev = fs.readFileSync(path.join(t.run, 'evidence', 'P1.1-1.txt'), 'utf8');
  assert.match(ev, /fine/);
  assert.equal(u.verified.output_sha256, crypto.createHash('sha256').update('fine\n').digest('hex'));
  t.lh(['unit', 'verify', 'P1.1']);
  assert.ok(fs.existsSync(path.join(t.run, 'evidence', 'P1.1-2.txt')), 'second run gets a new evidence file');
});

test('unit verify fails: status failed, attempts counted, nothing marked passed', () => {
  const t = mk();
  const p = goodPlan();
  p.units[1].done_when = 'node fail.mjs';
  frozen(t, p);
  t.lh(['unit', 'start', 'P1.1']);
  const r = t.lh(['unit', 'verify', 'P1.1']);
  assert.equal(r.code, 1);
  const u = t.rd('units.json').units.find((x) => x.id === 'P1.1');
  assert.equal(u.status, 'failed');
  assert.equal(u.attempts, 1);
  assert.equal(u.verified.exit, 3);
  assert.match(fs.readFileSync(path.join(t.run, 'evidence', 'P1.1-1.txt'), 'utf8'), /boom at line 42/);
  const n = JSON.parse(t.lh(['next', '--json']).out);
  assert.equal(n.id, 'P1.1');
  assert.equal(n.action, 'retry');
});

test('unit verify times out', () => {
  const t = mk();
  const p = goodPlan();
  p.units[1].done_when = 'node sleep.mjs';
  frozen(t, p);
  t.lh(['unit', 'start', 'P1.1']);
  const r = t.lh(['unit', 'verify', 'P1.1', '--timeout', '1']);
  assert.equal(r.code, 1);
  const u = t.rd('units.json').units.find((x) => x.id === 'P1.1');
  assert.equal(u.verified.exit, 124);
  assert.equal(u.status, 'failed');
});

test('a unit cannot be written as passed without verified.exit 0 (schema check)', () => {
  const t = mk();
  frozen(t);
  const u = t.rd('units.json');
  u.units[1].status = 'passed';
  t.wr('units.json', u);
  const r = t.lh(['unit', 'fail', 'P1.2']);
  assert.equal(r.code, 1);
  assert.match(r.err, /requires verified/);
});

test('parent close is gated by children, its own done_when and the debate verdict', () => {
  const t = mk();
  const p = goodPlan();
  p.units[3].done_when = 'node fail.mjs'; // P2 own check fails
  frozen(t, p);
  // children not passed
  assert.equal(t.lh(['parent-close', 'P1']).code, 1);
  for (const id of ['P1.1', 'P1.2']) { t.lh(['unit', 'start', id]); assert.equal(t.lh(['unit', 'verify', id]).code, 0); }
  assert.equal(t.lh(['parent-close', 'P1']).code, 0, 'no debate needed for P1');
  assert.equal(t.rd('units.json').units[0].status, 'passed');
  t.lh(['unit', 'start', 'P2.1']);
  t.lh(['unit', 'verify', 'P2.1']);
  // debate true, no verdict
  let r = t.lh(['parent-close', 'P2']);
  assert.equal(r.code, 1);
  assert.match(r.out, /verdict missing/);
  // open the verdict with status not closed
  fs.writeFileSync(path.join(t.run, 'debates', 'P2-verdict.md'), '---\nstatus: open\n---\nbody\n');
  r = t.lh(['parent-close', 'P2']);
  assert.equal(r.code, 1);
  assert.match(r.out, /need closed/);
  // closed verdict but own done_when fails
  fs.writeFileSync(path.join(t.run, 'debates', 'P2-verdict.md'), '---\nstatus: closed\n---\nbody\n');
  r = t.lh(['parent-close', 'P2']);
  assert.equal(r.code, 1);
  assert.equal(t.rd('units.json').units.find((x) => x.id === 'P2').status, 'failed');
  // fix the check, now it closes
  const u = t.rd('units.json');
  const p2 = u.units.find((x) => x.id === 'P2');
  p2.done_when = 'node ok.mjs';
  p2.status = 'pending';
  t.wr('units.json', u);
  r = t.lh(['parent-close', 'P2']);
  assert.equal(r.code, 0, r.out);
  assert.equal(t.rd('units.json').units.find((x) => x.id === 'P2').status, 'passed');
});

test('debate flow: model rule, round 1 evidence rule, round cap, close writes the verdict', () => {
  const t = mk();
  frozen(t);
  for (const id of ['P1.1', 'P1.2']) { t.lh(['unit', 'start', id]); t.lh(['unit', 'verify', id]); }
  t.lh(['parent-close', 'P1']);
  assert.equal(t.lh(['debate', 'open', 'P2']).code, 1, 'children not passed');
  t.lh(['unit', 'start', 'P2.1']);
  t.lh(['unit', 'verify', 'P2.1']);
  assert.equal(t.lh(['debate', 'open', 'P2', '--builder-model', 'sonnet', '--debater-a', 'sonnet']).code, 1, 'same model as builder');
  assert.equal(t.lh(['debate', 'open', 'P2', '--builder-model', 'sonnet']).code, 0);
  const d = JSON.parse(fs.readFileSync(path.join(t.run, 'debates', 'P2.json'), 'utf8'));
  assert.equal(d.models.debater_a, 'opus', 'default sonnet swaps to opus when the builder used sonnet');
  assert.equal(t.rd('state.json').debate.models_used.P2.builder, 'sonnet');
  assert.equal(t.lh(['debate', 'record', 'P2', '--round', '1', '--from', 'a', '--text', 'looks good to me']).code, 1, 'agreement without evidence refused');
  const finding = 'severity: major\nevidence: evidence/P2.1-1.txt line 3\nfix: add a retry';
  assert.equal(t.lh(['debate', 'record', 'P2', '--round', '1', '--from', 'a', '--text', finding]).code, 0);
  assert.equal(t.lh(['debate', 'close', 'P2', '--body', 'x']).code, 1, 'b has not spoken');
  assert.equal(t.lh(['debate', 'record', 'P2', '--round', '1', '--from', 'b', '--text', 'none found. checked: diff stat and outputs']).code, 0);
  assert.equal(t.lh(['debate', 'record', 'P2', '--round', '3', '--from', 'a', '--text', finding]).code, 1, 'round skipped');
  assert.equal(t.lh(['debate', 'record', 'P2', '--round', '4', '--from', 'a', '--text', finding]).code, 1, 'over the cap');
  assert.equal(t.lh(['debate', 'close', 'P2', '--body', '## Findings\n- accepted: add a retry', '--cost-note', 'small']).code, 0);
  const v = fs.readFileSync(path.join(t.run, 'debates', 'P2-verdict.md'), 'utf8');
  assert.match(v, /^---\nstatus: closed/);
  assert.match(v, /can_override_checks: false/);
  assert.equal(t.lh(['parent-close', 'P2']).code, 0, 'verdict satisfies the gate');
});

test('hash-check detects a changed charter, plan, unit definition and rubric', () => {
  const t = mk();
  frozen(t);
  assert.equal(t.lh(['hash-check']).code, 0);
  // status changes are not plan changes
  t.lh(['unit', 'start', 'P1.1']);
  assert.equal(t.lh(['hash-check']).code, 0);
  fs.appendFileSync(path.join(t.run, 'charter.md'), 'sneaky edit\n');
  let r = t.lh(['hash-check']);
  assert.equal(r.code, 1);
  assert.match(r.out, /charter\.md changed/);
  assert.equal(t.lh(['charter-freeze']).code, 1, 'refuses to re-freeze silently');
  const t2 = mk();
  frozen(t2);
  fs.appendFileSync(path.join(t2.run, 'plan.md'), 'more scope\n');
  assert.match(t2.lh(['hash-check']).out, /plan changed/);
  const t3 = mk();
  frozen(t3);
  const u = t3.rd('units.json');
  u.units[1].done_when = 'node fail.mjs';
  t3.wr('units.json', u);
  assert.equal(t3.lh(['hash-check']).code, 1, 'weakened or changed check is a plan change');
});

test('hash-check catches a rubric edited after the freeze', () => {
  const t = mk();
  t.init();
  fs.writeFileSync(path.join(t.run, 'rubrics', 'P1.1.rubric.json'), '{"criteria":[]}');
  t.wr('charter.md', 'c');
  t.wr('plan.md', planMd(goodPlan()));
  t.wr('units.json', goodPlan());
  t.lh(['charter-freeze']);
  assert.equal(t.lh(['plan-freeze']).code, 0);
  assert.equal(t.lh(['hash-check']).code, 0);
  fs.writeFileSync(path.join(t.run, 'rubrics', 'P1.1.rubric.json'), '{"criteria":["easy"]}');
  const r = t.lh(['hash-check']);
  assert.equal(r.code, 1);
  assert.match(r.out, /rubric P1\.1\.rubric\.json changed/);
});

test('replan is the only way to change the frozen plan: logs, re-hashes, keeps passed state', () => {
  const t = mk();
  frozen(t);
  t.lh(['unit', 'start', 'P1.1']);
  t.lh(['unit', 'verify', 'P1.1']);
  const old = t.rd('state.json').plan_sha256;
  const next = goodPlan();
  next.units.push(parent('P3', ['P3.1'], { depends_on: ['P2'] }), sub('P3.1', 'P3'));
  const staged = path.join(t.root, 'staged.json');
  fs.writeFileSync(staged, JSON.stringify(next));
  const stagedPlan = path.join(t.root, 'staged-plan.md');
  assert.equal(t.lh(['replan', '--units-file', staged]).code, 2, 'reason is required');
  assert.equal(t.lh(['replan', '--reason', 'no heading', '--units-file', staged]).code, 1, 'plan.md must carry a heading for the new unit');
  fs.writeFileSync(stagedPlan, planMd(next));
  const r = t.lh(['replan', '--reason', 'add a docs parent', '--units-file', staged, '--plan-file', stagedPlan]);
  assert.equal(r.code, 0, r.out + r.err);
  assert.match(fs.readFileSync(path.join(t.run, 'plan.md'), 'utf8'), /## Replan log\n- \d{4}-\d\d-\d\d replan: add a docs parent/);
  assert.notEqual(t.rd('state.json').plan_sha256, old);
  assert.equal(t.lh(['hash-check']).code, 0);
  const units = t.rd('units.json').units;
  assert.ok(units.find((x) => x.id === 'P3.1'));
  assert.equal(units.find((x) => x.id === 'P1.1').status, 'passed', 'unchanged passed unit keeps its proof');
  assert.match(fs.readFileSync(path.join(t.run, 'journal.tsv'), 'utf8'), /replan\tadd a docs parent/);
  assert.match(fs.readFileSync(path.join(t.run, 'decisions.tsv'), 'utf8'), /scope change: add a docs parent/);
  // changing a done_when resets that unit
  const next2 = JSON.parse(JSON.stringify(next));
  next2.units.find((x) => x.id === 'P1.1').done_when = 'node ok.mjs && node ok.mjs';
  fs.writeFileSync(staged, JSON.stringify(next2));
  assert.equal(t.lh(['replan', '--reason', 'stricter check', '--units-file', staged]).code, 0);
  assert.equal(t.rd('units.json').units.find((x) => x.id === 'P1.1').status, 'pending');
  // a bad plan is refused and nothing changes
  const bad = JSON.parse(JSON.stringify(next2));
  bad.units[1].done_when = '';
  fs.writeFileSync(staged, JSON.stringify(bad));
  const before = t.rd('state.json').plan_sha256;
  assert.equal(t.lh(['replan', '--reason', 'bad', '--units-file', staged]).code, 1);
  assert.equal(t.rd('state.json').plan_sha256, before);
});

test('replan refuses before the plan is frozen', () => {
  const t = mk();
  t.init();
  assert.equal(t.lh(['replan', '--reason', 'x']).code, 1);
});

test('stall-check: alive with no progress, same error three times, and a healthy run', () => {
  const t = mk();
  frozen(t);
  const iso = (minAgo) => new Date(Date.now() - minAgo * 60000).toISOString();
  assert.equal(t.lh(['stall-check']).code, 0, 'no heartbeat is not a stall');
  t.wr('heartbeat.json', { last_tool_ts: iso(1), tool_count: 5, current_unit: 'P1.1', last_green_commit: '', last_progress_ts: iso(45), pid: 1 });
  let r = t.lh(['stall-check', '--minutes', '30']);
  assert.equal(r.code, 1);
  assert.match(r.out, /alive but no progress/);
  t.wr('heartbeat.json', { last_tool_ts: iso(1), tool_count: 5, current_unit: 'P1.1', last_green_commit: '', last_progress_ts: iso(5), pid: 1 });
  assert.equal(t.lh(['stall-check', '--minutes', '30']).code, 0);
  t.wr('heartbeat.json', { last_tool_ts: iso(200), tool_count: 5, current_unit: '', last_green_commit: '', last_progress_ts: iso(300), pid: 1 });
  assert.equal(t.lh(['stall-check', '--minutes', '30']).code, 0, 'dead is the watchdog job, not a stall');
  // same error hash: line numbers and timings differ but the shape is the same
  t.lh(['unit', 'start', 'P1.1']);
  t.lh(['unit', 'fail', 'P1.1', '--error', 'TypeError at line 10 after 31 ms']);
  t.lh(['unit', 'fail', 'P1.1', '--error', 'TypeError at line 12 after 44 ms']);
  assert.equal(t.lh(['stall-check']).code, 0);
  // reset cap by editing max attempts so the retry-cap rule does not mask the hash rule
  const u = t.rd('units.json');
  u.units[1].max_attempts = 9;
  t.wr('units.json', u);
  t.lh(['unit', 'fail', 'P1.1', '--error', 'TypeError at line 99 after 5 ms']);
  r = t.lh(['stall-check']);
  assert.equal(r.code, 1);
  assert.match(r.out, /same error hash 3 times/);
});

test('stall-check flags a unit at its retry cap', () => {
  const t = mk();
  frozen(t);
  t.lh(['unit', 'start', 'P1.1']);
  for (const e of ['a', 'bb', 'ccc']) t.lh(['unit', 'fail', 'P1.1', '--error', `distinct ${e}x`]);
  const r = t.lh(['stall-check']);
  assert.equal(r.code, 1);
  assert.match(r.out, /retry cap/);
  assert.equal(JSON.parse(t.lh(['next', '--json']).out).next, null, 'a capped unit is not offered again');
});

test('budget: ok, then breach on wall clock, spend and units', () => {
  const t = mk();
  frozen(t);
  assert.equal(t.lh(['budget']).code, 0);
  const s = t.rd('state.json');
  s.budget.wall_clock_minutes = 60;
  s.started = new Date(Date.now() - 3 * 3600_000).toISOString();
  t.wr('state.json', s);
  let r = t.lh(['budget']);
  assert.equal(r.code, 1);
  assert.match(r.out, /BREACH: wall clock/);
  s.started = new Date().toISOString();
  s.budget.max_usd = 5;
  t.wr('state.json', s);
  assert.equal(t.lh(['budget']).code, 0);
  r = t.lh(['budget', '--add-usd', '6']);
  assert.equal(r.code, 1);
  assert.match(r.out, /spend/);
  s.budget.max_usd = null;
  s.budget.max_units = 1;
  s.spent_usd = 0;
  t.wr('state.json', s);
  t.lh(['unit', 'start', 'P1.1']);
  t.lh(['unit', 'verify', 'P1.1']);
  assert.equal(t.lh(['budget']).code, 1, 'one unit done reaches max_units 1');
  const s2 = t.rd('state.json');
  assert.equal(s2.status, 'running');
  assert.equal(t.lh(['budget', '--apply']).code, 1);
  assert.equal(t.rd('state.json').status, 'wrapping_up');
});

test('msg-count records traffic and refuses past the hourly cap', () => {
  const t = mk();
  t.init();
  const s = t.rd('state.json');
  s.budget.max_messages_per_hour = 3;
  t.wr('state.json', s);
  assert.equal(t.lh(['msg-count']).code, 0);
  assert.equal(t.lh(['msg-count', '--n', '2']).code, 0);
  assert.equal(t.rd('state.json').messages.count, 3);
  assert.equal(t.lh(['msg-count', '--check']).code, 1);
  const r = t.lh(['msg-count']);
  assert.equal(r.code, 1);
  assert.match(r.out, /cap reached/);
  assert.equal(t.rd('state.json').messages.count, 3, 'refused messages are not counted');
  // a new hour resets the window
  const s2 = t.rd('state.json');
  s2.messages.window_start = new Date(Date.now() - 2 * 3600_000).toISOString();
  t.wr('state.json', s2);
  assert.equal(t.lh(['msg-count']).code, 0);
  assert.equal(t.rd('state.json').messages.count, 1);
});

test('lock: stale and dead owner locks are reclaimed, a live fresh lock refuses', () => {
  const t = mk();
  t.init();
  const lock = path.join(t.run, '.lock');
  // dead owner on this host
  fs.writeFileSync(lock, JSON.stringify({ owner: 'ghost', pid: 2147483000, host: os.hostname(), ts: new Date().toISOString() }));
  let r = t.lh(['journal', 'add', '--phase', 'x', '--decision', 'd', '--why', 'w']);
  assert.equal(r.code, 0, r.err);
  assert.equal(t.rd('state.json').stale_lock.previous_owner, 'ghost');
  assert.equal(fs.existsSync(lock), false, 'lock released');
  // very old lock from another host
  fs.writeFileSync(lock, JSON.stringify({ owner: 'far', pid: 1, host: 'other-host', ts: new Date(Date.now() - 3600_000).toISOString() }));
  assert.equal(t.lh(['journal', 'add', '--phase', 'x', '--decision', 'd2', '--why', 'w']).code, 0);
  // live owner (this test process), fresh
  fs.writeFileSync(lock, JSON.stringify({ owner: 'me', pid: process.pid, host: os.hostname(), ts: new Date().toISOString() }));
  r = t.lh(['journal', 'add', '--phase', 'x', '--decision', 'd3', '--why', 'w']);
  assert.equal(r.code, 1);
  assert.match(r.err, /locked/);
  fs.unlinkSync(lock);
});

test('writes are atomic: no temp files are left behind', () => {
  const t = mk();
  frozen(t);
  t.lh(['unit', 'start', 'P1.1']);
  t.lh(['unit', 'verify', 'P1.1']);
  const left = fs.readdirSync(t.run).filter((f) => f.includes('.tmp-'));
  assert.deepEqual(left, []);
});

test('journal, decision and park commands write their files', () => {
  const t = mk();
  frozen(t);
  assert.equal(t.lh(['journal', 'add', '--phase', 'build', '--decision', 'use tabs\tand lines', '--why', 'repo style', '--evidence', 'e', '--result', 'ok']).code, 0);
  const rows = fs.readFileSync(path.join(t.run, 'journal.tsv'), 'utf8').trim().split('\n');
  const last = rows[rows.length - 1].split('\t');
  assert.equal(last.length, 6, 'tabs inside a field are flattened');
  assert.equal(last[1], 'build');
  assert.equal(t.lh(['decision', 'add', '--class', 'taste', '--decision', 'rounded corners', '--default-taken', '8px']).code, 0);
  assert.equal(t.lh(['decision', 'add', '--class', 'nonsense', '--decision', 'x']).code, 2);
  assert.match(fs.readFileSync(path.join(t.run, 'decisions.tsv'), 'utf8'), /taste\trounded corners/);
  const r = t.lh(['park', 'add', '--question', 'Which brand colour?', '--default-taken', 'blue', '--blocks', 'P2.1', '--not-blocked', 'P1', '--suggested-answer', 'blue']);
  assert.equal(r.code, 0);
  assert.equal(r.out.trim(), 'Q1');
  assert.equal(t.rd('units.json').units.find((x) => x.id === 'P2.1').status, 'blocked');
  assert.equal(JSON.parse(t.lh(['next', '--json']).out).id, 'P1.1', 'run goes on with unblocked work');
  assert.ok(fs.existsSync(path.join(t.run, 'NEEDS_HUMAN.md')));
  assert.equal(t.lh(['park', 'answer', 'Q1', '--answer', 'green']).code, 0);
  assert.equal(t.rd('units.json').units.find((x) => x.id === 'P2.1').status, 'pending');
  assert.equal(t.rd('parked.json')[0].status, 'answered');
});

test('stop creates STOP and blocks starting units; set-status done needs finished units', () => {
  const t = mk();
  frozen(t);
  assert.equal(t.lh(['set-status', 'done']).code, 1);
  assert.equal(t.lh(['stop', '--reason', 'enough']).code, 0);
  assert.ok(fs.existsSync(path.join(t.run, 'STOP')));
  assert.equal(t.lh(['unit', 'start', 'P1.1']).code, 1);
  assert.equal(t.lh(['set-status', 'stopped']).code, 0);
  assert.equal(t.rd('state.json').status, 'stopped');
  assert.equal(t.lh(['set-status', 'flying']).code, 2);
});

test('report-data emits JSON with units, journal and counts', () => {
  const t = mk();
  frozen(t);
  const r = t.lh(['report-data']);
  assert.equal(r.code, 0);
  const d = JSON.parse(r.out);
  assert.equal(d.units.length, 5);
  assert.equal(d.counts.pending, 5);
  assert.ok(d.journal.length >= 1);
  assert.equal(d.state.status, 'ready');
});

test('toolchain-check reports drift in version and entry sha, ok otherwise', () => {
  const t = mk();
  t.init();
  const tool = path.join(t.root, 'tool');
  fs.mkdirSync(tool);
  fs.writeFileSync(path.join(tool, 'package.json'), JSON.stringify({ name: 'tool', version: '1.2.0' }));
  const sha = crypto.createHash('sha256').update(fs.readFileSync(path.join(tool, 'package.json'))).digest('hex');
  const s = t.rd('state.json');
  s.toolchain = [{ tool: 'tool', version: '1.2.0', path: tool, entry_sha256: sha }, { tool: '', version: '', path: '', entry_sha256: '' }];
  t.wr('state.json', s);
  const run = () => spawnSync(process.execPath, [path.join(SCRIPTS, 'toolchain-check.mjs')], { env: { ...process.env, LONGHAUL_RUN: t.run }, encoding: 'utf8' });
  assert.equal(run().status, 0);
  fs.writeFileSync(path.join(tool, 'package.json'), JSON.stringify({ name: 'tool', version: '1.3.0' }));
  const r = run();
  assert.equal(r.status, 1);
  assert.match(r.stdout, /version 1\.2\.0 recorded, 1\.3\.0 on disk/);
  assert.match(r.stdout, /entry file changed/);
  s.toolchain[0].path = path.join(t.root, 'gone');
  t.wr('state.json', s);
  assert.equal(run().status, 1, 'missing path is drift');
});

test('style-gate detects package.json scripts and go and python basics, and run exits 1 on failure', () => {
  const t = mk();
  const gate = (args, cwd) => spawnSync(process.execPath, [path.join(SCRIPTS, 'style-gate.mjs'), ...args], { cwd, encoding: 'utf8' });
  const node = path.join(t.root, 'nodeproj');
  fs.mkdirSync(node);
  fs.writeFileSync(path.join(node, 'package.json'), JSON.stringify({ scripts: { lint: 'node -e "process.exit(0)"', typecheck: 'node -e "process.exit(1)"', 'format:check': 'node -e "process.exit(0)"' } }));
  fs.writeFileSync(path.join(node, 'tsconfig.json'), '{}');
  const d = JSON.parse(gate(['detect', '--cwd', node]).stdout);
  assert.equal(d.linter[0].cmd, 'npm run lint');
  assert.equal(d.formatter[0].cmd, 'npm run format:check');
  assert.equal(d.typecheck[0].cmd, 'npm run typecheck', 'the repo script wins over a guessed tsc');
  const bad = gate(['run', '--cwd', node]);
  assert.equal(bad.status, 1);
  assert.match(bad.stdout, /FAIL typecheck/);
  assert.equal(gate(['run', '--cwd', node, '--only', 'linter,formatter']).status, 0);
  const go = path.join(t.root, 'goproj');
  fs.mkdirSync(go);
  fs.writeFileSync(path.join(go, 'go.mod'), 'module demo\n');
  const g = JSON.parse(gate(['detect', '--cwd', go]).stdout);
  assert.equal(g.typecheck[0].cmd, 'go build ./...');
  const py = path.join(t.root, 'pyproj');
  fs.mkdirSync(py);
  fs.writeFileSync(path.join(py, 'pyproject.toml'), '[tool.ruff]\nline-length = 100\n[tool.mypy]\nstrict = true\n');
  const p = JSON.parse(gate(['detect', '--cwd', py]).stdout);
  assert.equal(p.linter[0].cmd, 'ruff check .');
  assert.equal(p.typecheck[0].cmd, 'mypy .');
  const empty = path.join(t.root, 'empty');
  fs.mkdirSync(empty);
  assert.equal(gate(['run', '--cwd', empty]).status, 0);
  assert.equal(gate(['frobnicate']).status, 2);
});

// ---------- integration review additions ----------

test('plan-lint compares plan.md with units.json: headings, unit headings, orphans, dashes', () => {
  const t = mk();
  t.init();
  const p = goodPlan();
  t.wr('units.json', p);
  t.wr('plan.md', planMd(p));
  assert.equal(t.lh(['plan-lint']).code, 0);
  const good = planMd(p);
  const bad = {
    'missing section': good.replace('## Out of scope', '## Scope'),
    'sections out of order': good.replace('## Goal', '## Replan log\n(x)\n\n## Goal').replace(/## Replan log\n\(empty\)\n/, ''),
    'unit with no heading': good.replace('##### P1.2: Sub P1.2', '##### Sub P1.2'),
    'wrong heading level': good.replace('##### P1.2: Sub P1.2', '#### P1.2: Sub P1.2'),
    'heading for a unit that is not in units.json': good.replace('## Out of scope', '##### P7.7: ghost\nGoal: x\n\n## Out of scope'),
    'em dash in the plan text': good.replace('- nothing', '- nothing \u2014 at all'),
  };
  for (const [name, text] of Object.entries(bad)) {
    t.wr('plan.md', text);
    const r = t.lh(['plan-lint']);
    assert.equal(r.code, 1, `${name}: ${r.out}`);
  }
  // no plan.md: lint warns, the freeze refuses
  fs.rmSync(path.join(t.run, 'plan.md'));
  const r = t.lh(['plan-lint']);
  assert.equal(r.code, 0);
  assert.match(r.out, /warn: plan\.md was not checked/);
  t.wr('charter.md', 'c');
  assert.equal(t.lh(['charter-freeze']).code, 0);
  assert.equal(t.lh(['plan-freeze']).code, 1);
});

test('plan-lint rejects forbidden actions, missing steps, oversized units, and warns on builder without test-writer', () => {
  const cases = {
    'push to main in a done_when': (p) => { p.units[1].done_when = 'git push origin main'; },
    'force push in a step': (p) => { p.units[1].steps = ['git push --force origin feature']; },
    'git add -A in a step': (p) => { p.units[1].steps = ['run git add -A']; },
    'deploy command': (p) => { p.units[1].done_when = 'npm publish'; },
    'no steps': (p) => { p.units[1].steps = []; },
    'L with 9 steps': (p) => { p.units[1].estimate = 'L'; p.units[1].steps = Array.from({ length: 9 }, (_, i) => `step ${i}`); },
    'em dash in a title': (p) => { p.units[1].title = 'a \u2013 b'; },
  };
  for (const [name, mutate] of Object.entries(cases)) {
    const t = mk();
    t.init();
    const p = goodPlan();
    mutate(p);
    t.wr('units.json', p);
    const r = t.lh(['plan-lint']);
    assert.equal(r.code, 1, `${name}: ${r.out}`);
  }
  const t = mk();
  t.init();
  const p = goodPlan();
  p.units[1].owner = 'test-writer';
  p.units[2].depends_on = [];
  t.wr('units.json', p);
  const r = t.lh(['plan-lint']);
  assert.equal(r.code, 0);
  assert.match(r.out, /warn: P1\.2: builder subtask does not depend on a test-writer/);
});

test('charter-freeze refuses a run with no budget cap unless confirmed, and records the confirmation', () => {
  const t = mk();
  assert.equal(t.lh(['init', '--repo', 'demo', '--session', 's1']).code, 0);
  t.wr('charter.md', 'c');
  const r = t.lh(['charter-freeze']);
  assert.equal(r.code, 1);
  assert.match(r.err, /no budget cap/);
  assert.equal(t.lh(['charter-freeze', '--accept-no-budget']).code, 0);
  assert.match(fs.readFileSync(path.join(t.run, 'decisions.tsv'), 'utf8'), /no wall clock, dollar or unit cap/);
});

test('config set: validated, tighten only after the charter freeze, autonomy kept in sync with guard.json', () => {
  const t = mk();
  t.init();
  assert.equal(t.lh(['config', 'set', 'autonomy', 'bogus']).code, 2);
  assert.equal(t.lh(['config', 'set', 'nope', '1']).code, 2);
  assert.equal(t.lh(['config', 'set', 'debate.mode', 'sideways']).code, 2);
  assert.equal(t.lh(['config', 'set', 'autonomy', 'draft_pr']).code, 0);
  assert.equal(t.rd('guard.json').autonomy, 'draft_pr');
  assert.equal(t.rd('guard.json').repo_root, t.repo);
  assert.equal(t.lh(['config', 'set', 'models.builder', 'sonnet']).code, 0);
  assert.equal(t.rd('state.json').models.builder, 'sonnet');
  t.wr('charter.md', 'c');
  assert.equal(t.lh(['charter-freeze']).code, 0);
  assert.equal(t.lh(['config', 'set', 'autonomy', 'merge']).code, 1, 'cannot raise after freeze');
  assert.equal(t.lh(['config', 'set', 'budget.wall_clock_minutes', '20000']).code, 1, 'cannot raise a cap');
  assert.equal(t.lh(['config', 'set', 'budget.wall_clock_minutes', 'null']).code, 1, 'cannot remove a cap');
  assert.equal(t.lh(['config', 'set', 'autonomy', 'local']).code, 0);
  assert.equal(t.rd('guard.json').autonomy, 'local');
  const show = t.lh(['config', 'show']);
  assert.equal(show.code, 0);
  assert.equal(JSON.parse(show.out).autonomy, 'local');
});

test('init writes resume.json and guard.json; session-id updates both state and resume', () => {
  const t = mk();
  assert.equal(t.lh(['init', '--repo', 'demo', '--session', 's1', '--claude-session-id', 'sess-1']).code, 0);
  assert.equal(t.rd('resume.json').session_id, 'sess-1');
  assert.equal(t.rd('resume.json').cwd, t.repo);
  assert.equal(t.rd('resume.json').permission_mode, 'auto');
  assert.equal(t.rd('state.json').session_id, 'sess-1');
  assert.equal(t.lh(['session-id', 'sess-2']).code, 0);
  assert.equal(t.rd('resume.json').session_id, 'sess-2');
  assert.equal(t.rd('state.json').session_id, 'sess-2');
  assert.equal(t.rd('guard.json').autonomy, 'local');
});

test('retry cap and one escalation: unit escalate allows exactly one extra attempt', () => {
  const t = mk();
  frozen(t);
  assert.equal(t.lh(['unit', 'escalate', 'P1.1']).code, 1, 'not failed yet');
  t.lh(['unit', 'start', 'P1.1']);
  for (let i = 1; i <= 3; i++) t.lh(['unit', 'fail', 'P1.1', '--error', `try ${i}`]);
  assert.match(t.lh(['next']).out, /none|P1\.2/, 'P1.1 is at its cap');
  assert.equal(JSON.parse(t.lh(['next', '--json']).out).id === 'P1.1', false);
  assert.equal(t.lh(['unit', 'escalate', 'P1.1', '--reason', 'stronger model']).code, 0);
  assert.equal(JSON.parse(t.lh(['next', '--json']).out).id, 'P1.1');
  assert.equal(t.lh(['unit', 'fail', 'P1.1', '--error', 'try 4']).code, 0);
  assert.equal(t.rd('units.json').units.find((u) => u.id === 'P1.1').attempts, 4);
  assert.equal(t.lh(['unit', 'escalate', 'P1.1']).code, 1, 'only once');
  assert.equal(t.lh(['stall-check']).code, 1);
  assert.match(fs.readFileSync(path.join(t.run, 'journal.tsv'), 'utf8'), /escalation\tescalate P1\.1/);
});

test('unit add-fix adds a logged fix subtask under a frozen plan and keeps plan.md and units.json in step', () => {
  const t = mk();
  frozen(t);
  for (const id of ['P1.1', 'P1.2']) { t.lh(['unit', 'start', id]); t.lh(['unit', 'verify', id]); }
  t.lh(['parent-close', 'P1']);
  assert.equal(t.lh(['unit', 'add-fix', 'P1', '--title', 'x', '--goal', 'g', '--done-when', 'node ok.mjs', '--reason', 'late']).code, 1, 'passed parent: use replan');
  t.lh(['unit', 'start', 'P2.1']);
  t.lh(['unit', 'verify', 'P2.1']);
  assert.equal(t.lh(['unit', 'add-fix', 'P2', '--title', 'Fix retry', '--goal', 'retry exists', '--done-when', 'node ok.mjs']).code, 2, 'reason is required');
  const before = t.rd('state.json').plan_sha256;
  const r = t.lh(['unit', 'add-fix', 'P2', '--title', 'Fix retry', '--goal', 'retry exists', '--done-when', 'node ok.mjs', '--reason', 'debate P2 finding FA1 accepted']);
  assert.equal(r.code, 0, r.out + r.err);
  assert.notEqual(t.rd('state.json').plan_sha256, before);
  assert.equal(t.lh(['hash-check']).code, 0);
  assert.equal(t.lh(['plan-lint']).code, 0);
  const units = t.rd('units.json').units;
  assert.deepEqual(units.find((u) => u.id === 'P2').children, ['P2.1', 'P2.i1']);
  assert.equal(units.find((u) => u.id === 'P2.i1').parent, 'P2');
  const plan = fs.readFileSync(path.join(t.run, 'plan.md'), 'utf8');
  assert.match(plan, /##### P2\.i1: Fix retry/);
  assert.match(plan, /## Replan log\n- \d{4}-\d\d-\d\d add-fix P2\.i1 under P2: debate P2 finding FA1 accepted/);
  assert.match(fs.readFileSync(path.join(t.run, 'decisions.tsv'), 'utf8'), /fix subtask P2\.i1 added under P2/);
  // the parent now waits for the fix child
  assert.match(t.lh(['next']).out, /P2\.i1\tsub\tstart/);
  t.lh(['unit', 'start', 'P2.i1']);
  assert.equal(t.lh(['unit', 'verify', 'P2.i1']).code, 0);
  assert.equal(t.lh(['unit', 'add-fix', 'P2', '--title', 'Second', '--goal', 'g2', '--done-when', 'node ok.mjs', '--reason', 'again']).code, 0);
  assert.ok(t.rd('units.json').units.find((u) => u.id === 'P2.i2'));
});

test('debate: skip for debate false only, mode off verdict accepted by parent-close, same model needs a flag, uppercase from, verdict front matter', () => {
  const t = mk();
  frozen(t);
  assert.equal(t.lh(['debate', 'skip', 'P2', '--reason', 'tiny']).code, 1, 'P2 has debate true');
  for (const id of ['P1.1', 'P1.2']) { t.lh(['unit', 'start', id]); t.lh(['unit', 'verify', id]); }
  assert.equal(t.lh(['debate', 'skip', 'P1']).code, 2, 'reason required');
  assert.equal(t.lh(['debate', 'skip', 'P1', '--reason', 'fast lane parent']).code, 0);
  const v = fs.readFileSync(path.join(t.run, 'debates', 'P1-verdict.md'), 'utf8');
  assert.match(v, /mode: off/);
  assert.match(v, /skip_reason: fast lane parent/);
  assert.equal(t.lh(['parent-close', 'P1']).code, 0);
  // a mode off verdict does not satisfy a parent with debate true
  t.lh(['unit', 'start', 'P2.1']);
  t.lh(['unit', 'verify', 'P2.1']);
  fs.writeFileSync(path.join(t.run, 'debates', 'P2-verdict.md'), '---\nstatus: closed\nmode: off\n---\nx\n');
  const r = t.lh(['parent-close', 'P2']);
  assert.equal(r.code, 1);
  assert.match(r.out, /mode off verdict is only valid/);
  fs.rmSync(path.join(t.run, 'debates', 'P2-verdict.md'));
  // same model as the builder: refused unless allowed, then marked weak
  assert.equal(t.lh(['debate', 'open', 'P2', '--builder-model', 'opus', '--debater-a', 'opus', '--debater-b', 'opus']).code, 1);
  assert.equal(t.lh(['debate', 'open', 'P2', '--builder-model', 'opus', '--debater-a', 'opus', '--debater-b', 'opus', '--allow-same-model']).code, 0);
  const f = 'severity: minor\nevidence: a.txt\nfix: none';
  assert.equal(t.lh(['debate', 'record', 'P2', '--round', '1', '--from', 'A', '--text', f]).code, 0);
  assert.equal(t.lh(['debate', 'record', 'P2', '--round', '1', '--from', 'B', '--text', 'none found. checked: everything']).code, 0);
  const body = '---\nstatus: open\n---\n## Summary\nok\n';
  fs.writeFileSync(path.join(t.root, 'body.md'), body);
  assert.equal(t.lh(['debate', 'close', 'P2', '--file', path.join(t.root, 'body.md'), '--cards', 'a,b']).code, 0);
  const verdict = fs.readFileSync(path.join(t.run, 'debates', 'P2-verdict.md'), 'utf8');
  for (const k of ['status: closed', 'mode: relay', 'rounds_used: 1', 'messages_used: 2', 'message_cap: 12', 'truncated: false', 'independence: weak', 'cards: [a, b]', 'checks_unchanged: true', 'can_override_checks: false']) assert.ok(verdict.includes(k), k);
  assert.equal((verdict.match(/^---$/gm) || []).length, 2, 'builder front matter is stripped, lh writes its own');
  assert.equal(t.lh(['parent-close', 'P2']).code, 0);
});

test('decision add validates status and defaults it to taken; replan will not remove a passed unit', () => {
  const t = mk();
  frozen(t);
  assert.equal(t.lh(['decision', 'add', '--class', 'taste', '--decision', 'd', '--status', 'wishful']).code, 2);
  assert.equal(t.lh(['decision', 'add', '--class', 'taste', '--decision', 'd1']).code, 0);
  assert.equal(t.lh(['decision', 'add', '--class', 'taste', '--decision', 'd2', '--status', 'rejected']).code, 0);
  const rows = fs.readFileSync(path.join(t.run, 'decisions.tsv'), 'utf8').trim().split('\n');
  assert.match(rows[1], /\ttaken$/);
  assert.match(rows[2], /\trejected$/);
  t.lh(['unit', 'start', 'P1.1']);
  t.lh(['unit', 'verify', 'P1.1']);
  const next = goodPlan();
  next.units = next.units.filter((u) => u.id !== 'P1.1');
  next.units[0].children = ['P1.2'];
  next.units[1].depends_on = [];
  const staged = path.join(t.root, 'staged.json');
  fs.writeFileSync(staged, JSON.stringify(next));
  fs.writeFileSync(path.join(t.root, 'staged-plan.md'), planMd(next));
  const r = t.lh(['replan', '--reason', 'drop it', '--units-file', staged, '--plan-file', path.join(t.root, 'staged-plan.md')]);
  assert.equal(r.code, 1);
  assert.match(r.err, /already passed/);
});

test('inbox lists .md notes and feedback json, and --consume files them under inbox/done', () => {
  const t = mk();
  t.init();
  assert.match(t.lh(['inbox']).out, /inbox empty/);
  fs.writeFileSync(path.join(t.run, 'inbox', 'steer.md'), 'Please skip the footer.\n');
  fs.writeFileSync(path.join(t.run, 'inbox', 'feedback-s1-1.json'), JSON.stringify({ version: 1, items: [{ id: 'unit:P1', verdict: 'accept' }, { id: 'unit:P2', verdict: 'reject' }] }));
  fs.writeFileSync(path.join(t.run, 'inbox', 'random.txt'), 'ignored');
  const j = JSON.parse(t.lh(['inbox', '--json']).out);
  assert.deepEqual(j.items.map((i) => `${i.kind}:${i.file}`).sort(), ['feedback:feedback-s1-1.json', 'note:steer.md']);
  assert.equal(j.items.find((i) => i.kind === 'feedback').items, 2);
  assert.equal(t.lh(['inbox', '--consume']).code, 0);
  assert.equal(fs.readdirSync(path.join(t.run, 'inbox')).filter((f) => f !== 'done').join(','), 'random.txt');
  assert.equal(fs.readdirSync(path.join(t.run, 'inbox', 'done')).length, 2);
  assert.match(t.lh(['inbox']).out, /inbox empty/);
});

test('design-sync copies the lanes status into state.design', () => {
  const t = mk();
  t.init();
  assert.equal(t.lh(['design-sync']).code, 1, 'lanes not initialised');
  const rubric = path.join(t.root, 'rubric.json');
  fs.writeFileSync(rubric, JSON.stringify({ version: 1, scale: 10, bar: 8, criteria: [{ id: 'layout', weight: 1 }], gates: [{ id: 'detector' }] }));
  const r = spawnSync(process.execPath, [path.join(SCRIPTS, 'lanes.mjs'), 'init', '--lanes', '2', '--rubric', rubric], { env: { ...process.env, LONGHAUL_RUN: t.run }, encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(t.lh(['design-sync']).code, 0);
  const d = t.rd('state.json').design;
  assert.deepEqual(d.lanes, ['a', 'b']);
  assert.equal(d.phase, 'rounds');
});

test('outbox: a state change is appended to outbox.ndjson only when the dashboard mirror is enabled', () => {
  const t = mk();
  t.init();
  t.lh(['journal', 'add', '--phase', 'x', '--decision', 'before', '--why', 'w']);
  assert.equal(fs.existsSync(path.join(t.run, 'outbox.ndjson')), false);
  assert.equal(t.lh(['config', 'set', 'dashboard.enabled', 'true']).code, 0);
  t.lh(['journal', 'add', '--phase', 'x', '--decision', 'after', '--why', 'w', '--result', 'ok']);
  const lines = fs.readFileSync(path.join(t.run, 'outbox.ndjson'), 'utf8').trim().split('\n').map((l) => JSON.parse(l));
  assert.ok(lines.some((l) => l.decision === 'after' && l.type === 'x'));
});

test('regression: render-report --check agrees with lh about the frozen plan hash and the spend field', () => {
  const t = mk();
  frozen(t);
  t.lh(['budget', '--add-usd', '1.5']);
  assert.equal(t.rd('state.json').usage.usd, 1.5, 'spend is stored as usage.usd, the field render-report reads');
  const r = spawnSync(process.execPath, [path.join(SCRIPTS, 'render-report.mjs'), '--check'], { env: { ...process.env, LONGHAUL_RUN: t.run, LONGHAUL_REPO_CWD: t.repo }, encoding: 'utf8' });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  fs.appendFileSync(path.join(t.run, 'plan.md'), 'sneaky\n');
  const r2 = spawnSync(process.execPath, [path.join(SCRIPTS, 'render-report.mjs'), '--check'], { env: { ...process.env, LONGHAUL_RUN: t.run, LONGHAUL_REPO_CWD: t.repo }, encoding: 'utf8' });
  assert.equal(r2.status, 1);
});

test('next --card prints the step card, and config set toolchain is allowed only before the charter freeze', () => {
  const t = mk();
  frozen(t);
  const card = t.lh(['next', '--card']);
  assert.equal(card.code, 0);
  for (const k of ['unit:', 'goal:', 'inputs:', 'done_when:', 'probe:', 'attempt:     1 of 3', 'idempotency:', 'branch:']) assert.ok(card.out.includes(k), k);
  assert.match(card.out, /unit:\s+P1\.1/);
  const t2 = mk();
  t2.init();
  const tool = JSON.stringify([{ tool: 'demo-skill', version: '1.0.0', path: '/x', entry_sha256: 'a'.repeat(64) }]);
  assert.equal(t2.lh(['config', 'set', 'toolchain', 'not json']).code, 2);
  assert.equal(t2.lh(['config', 'set', 'toolchain', tool]).code, 0);
  assert.equal(t2.rd('state.json').toolchain[0].tool, 'demo-skill');
  t2.wr('charter.md', 'c');
  t2.lh(['charter-freeze']);
  assert.equal(t2.lh(['config', 'set', 'toolchain', tool]).code, 1);
});

test('model tiers: next suggests easy, default and key; key parents get a key tier debater', () => {
  const t = mk();
  const units = plan([
    parent('P1', ['P1.1', 'P1.2', 'P1.3']),
    sub('P1.1', 'P1'),
    sub('P1.2', 'P1', { depends_on: ['P1.1'], estimate: 'M' }),
    sub('P1.3', 'P1', { depends_on: ['P1.2'], key: true }),
    parent('P2', ['P2.1'], { depends_on: ['P1'], debate: true, risk: 'high' }),
    sub('P2.1', 'P2'),
  ]);
  frozen(t, units);
  const nextModel = (id) => {
    const r = t.lh(['next', '--json']);
    assert.equal(r.code, 0, r.err);
    const n = JSON.parse(r.out);
    assert.equal(n.id, id);
    return n.model;
  };
  assert.equal(nextModel('P1.1'), 'sonnet', 'small unit under a low risk parent is easy');
  t.lh(['unit', 'start', 'P1.1']); t.lh(['unit', 'verify', 'P1.1']);
  assert.equal(nextModel('P1.2'), 'opus', 'medium unit uses the default tier');
  t.lh(['unit', 'start', 'P1.2']); t.lh(['unit', 'verify', 'P1.2']);
  assert.equal(nextModel('P1.3'), 'fable', 'a unit marked key uses the key tier');
  t.lh(['unit', 'start', 'P1.3']); t.lh(['unit', 'verify', 'P1.3']);
  assert.equal(t.lh(['parent-close', 'P1']).code, 0);
  assert.equal(nextModel('P2.1'), 'opus', 'a small unit under a high risk parent is not easy');
  t.lh(['unit', 'start', 'P2.1']); t.lh(['unit', 'verify', 'P2.1']);
  assert.equal(t.lh(['debate', 'open', 'P2', '--builder-model', 'opus']).code, 0);
  const d = JSON.parse(fs.readFileSync(path.join(t.run, 'debates', 'P2.json'), 'utf8'));
  assert.equal(d.models.debater_a, 'sonnet');
  assert.equal(d.models.debater_b, 'fable', 'key parent gets a key tier debater');
});
