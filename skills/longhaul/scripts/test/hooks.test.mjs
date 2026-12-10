import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const SCRIPTS = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
const LH = path.join(SCRIPTS, 'lh.mjs');

function mk() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'lh-hook-'));
  const run = path.join(root, 'run');
  const repo = path.join(root, 'repo');
  fs.mkdirSync(repo);
  const env = { ...process.env, LONGHAUL_RUN: run, LONGHAUL_REPO_CWD: repo, LONGHAUL_HOME: path.join(root, 'home'), LONGHAUL_CURRENT_BRANCH: 'feature/demo' };
  const lh = (args) => spawnSync(process.execPath, [LH, ...args], { env, encoding: 'utf8' });
  const hook = (name, input, extraEnv = {}) => {
    const r = spawnSync(process.execPath, [path.join(SCRIPTS, name)], { env: { ...env, ...extraEnv }, input: typeof input === 'string' ? input : JSON.stringify({ cwd: repo, ...input }), encoding: 'utf8' });
    return { code: r.status, out: r.stdout, err: r.stderr };
  };
  const rd = (f) => JSON.parse(fs.readFileSync(path.join(run, f), 'utf8'));
  const wr = (f, o) => fs.writeFileSync(path.join(run, f), typeof o === 'string' ? o : JSON.stringify(o, null, 2));
  assert.equal(lh(['init', '--repo', 'demo', '--session', 's1']).status, 0);
  return { root, run, repo, lh, hook, rd, wr, env };
}
const snapshot = (dir) => Object.fromEntries(fs.readdirSync(dir).filter((f) => fs.statSync(path.join(dir, f)).isFile()).map((f) => [f, fs.readFileSync(path.join(dir, f), 'utf8')]));
const setStatus = (t, status, extra = {}) => { const s = t.rd('state.json'); Object.assign(s, { status }, extra); t.wr('state.json', s); };
const setGuard = (t, extra) => { const g = t.rd('guard.json'); Object.assign(g, extra); t.wr('guard.json', g); };
const bash = (command) => ({ tool_name: 'Bash', tool_input: { command } });

// ---------- heartbeat ----------
test('heartbeat hook writes only heartbeat.json and counts tools', () => {
  const t = mk();
  const before = snapshot(t.run);
  assert.equal(t.hook('heartbeat-hook.mjs', { tool_name: 'Bash' }).code, 0);
  assert.equal(t.hook('heartbeat-hook.mjs', { tool_name: 'Edit' }).code, 0);
  const after = snapshot(t.run);
  const changed = Object.keys(after).filter((f) => after[f] !== before[f]);
  assert.deepEqual(changed, ['heartbeat.json']);
  assert.deepEqual(Object.keys(after).filter((f) => !(f in before)), ['heartbeat.json']);
  const hb = t.rd('heartbeat.json');
  assert.equal(hb.tool_count, 2);
  assert.ok(Date.now() - Date.parse(hb.last_tool_ts) < 60000);
  for (const k of ['last_tool_ts', 'tool_count', 'current_unit', 'last_green_commit', 'last_progress_ts', 'pid']) assert.ok(k in hb, k);
  assert.equal(fs.readdirSync(t.run).filter((f) => f.includes('.tmp-')).length, 0);
});

test('heartbeat hook records the active unit and keeps progress separate from liveness', () => {
  const t = mk();
  const units = { version: 1, goal: 'g', success_criteria: ['x'], units: [{ id: 'P1.1', kind: 'sub', status: 'active', attempts: 0, max_attempts: 3 }] };
  t.wr('units.json', units);
  t.hook('heartbeat-hook.mjs', {});
  const first = t.rd('heartbeat.json');
  assert.equal(first.current_unit, 'P1.1');
  const old = new Date(Date.now() - 3600_000).toISOString();
  t.wr('heartbeat.json', { ...first, last_progress_ts: old, tool_count: 10 });
  const past = new Date(Date.now() - 7200_000);
  fs.utimesSync(path.join(t.run, 'units.json'), past, past);
  t.hook('heartbeat-hook.mjs', {});
  const second = t.rd('heartbeat.json');
  assert.equal(second.tool_count, 11);
  assert.equal(second.last_progress_ts, old, 'a tool call alone is not progress');
  assert.ok(Date.parse(second.last_tool_ts) > Date.parse(old));
});

test('heartbeat hook never crashes on a bad run dir or bad input', () => {
  const t = mk();
  assert.equal(t.hook('heartbeat-hook.mjs', 'not json at all').code, 0);
  assert.equal(t.hook('heartbeat-hook.mjs', {}, { LONGHAUL_RUN: path.join(t.root, 'missing') }).code, 0);
  t.wr('heartbeat.json', '{corrupt');
  t.wr('units.json', '{corrupt');
  assert.equal(t.hook('heartbeat-hook.mjs', {}).code, 0);
  assert.equal(t.rd('heartbeat.json').tool_count, 1);
  assert.equal(t.hook('heartbeat-hook.mjs', {}, { LONGHAUL_RUN: '' }).code, 0, 'no run configured');
});

// ---------- stop gate ----------
test('stop gate blocks while running with exit 2 and a reason, allows terminal states', () => {
  const t = mk();
  setStatus(t, 'running');
  const r = t.hook('stop-gate.mjs', { stop_hook_active: false });
  assert.equal(r.code, 2);
  assert.match(r.err, /not finished/);
  assert.match(r.err, /lh\.mjs/);
  for (const s of ['done', 'stopped', 'blocked']) {
    setStatus(t, s);
    assert.equal(t.hook('stop-gate.mjs', {}).code, 0, s);
  }
  for (const s of ['intake', 'planning', 'plan_review', 'ready']) {
    setStatus(t, s);
    assert.equal(t.hook('stop-gate.mjs', {}).code, 0, `${s} waits for a person`);
  }
  setStatus(t, 'wrapping_up');
  assert.equal(t.hook('stop-gate.mjs', {}).code, 2);
});

test('stop gate honors stop_hook_active and the STOP file', () => {
  const t = mk();
  setStatus(t, 'running');
  assert.equal(t.hook('stop-gate.mjs', { stop_hook_active: true }).code, 0);
  assert.equal(t.hook('stop-gate.mjs', { stop_hook_active: false }).code, 2);
  fs.writeFileSync(path.join(t.run, 'STOP'), 'now');
  assert.equal(t.hook('stop-gate.mjs', {}).code, 0);
});

test('stop gate allows after 8 blocks with no tool call between and writes NEEDS_HUMAN.md', () => {
  const t = mk();
  setStatus(t, 'running');
  for (let i = 0; i < 8; i++) assert.equal(t.hook('stop-gate.mjs', {}).code, 2, `block ${i + 1}`);
  assert.equal(fs.existsSync(path.join(t.run, 'NEEDS_HUMAN.md')), false);
  const r = t.hook('stop-gate.mjs', {});
  assert.equal(r.code, 0, 'ninth attempt is allowed');
  assert.match(fs.readFileSync(path.join(t.run, 'NEEDS_HUMAN.md'), 'utf8'), /stop gate/);
  // a tool call in between resets the count
  const t2 = mk();
  setStatus(t2, 'running');
  for (let i = 0; i < 5; i++) t2.hook('stop-gate.mjs', {});
  t2.hook('heartbeat-hook.mjs', {});
  for (let i = 0; i < 8; i++) assert.equal(t2.hook('stop-gate.mjs', {}).code, 2);
});

test('stop gate fails safe on a corrupt state.json or missing run dir', () => {
  const t = mk();
  t.wr('state.json', '{nope');
  assert.equal(t.hook('stop-gate.mjs', {}).code, 0);
  assert.match(fs.readFileSync(path.join(t.run, 'hook-notes.log'), 'utf8'), /state\.json unreadable/);
  assert.equal(t.hook('stop-gate.mjs', 'garbage').code, 0);
  assert.equal(t.hook('stop-gate.mjs', {}, { LONGHAUL_RUN: path.join(t.root, 'nowhere') }).code, 0);
});

// ---------- guard ----------
test('guard blocks git push to the default branch in every spelling', () => {
  const t = mk();
  setGuard(t, { autonomy: 'push_branch' });
  const blocked = [
    'git push origin main', 'git push origin master', 'git push origin HEAD:main', 'git push origin feature/x:main',
    'git push origin refs/heads/main', 'git push -u origin main', 'git -C . push origin main', 'cd x && git push origin main',
    'bash -c "git push origin main"',
  ];
  for (const c of blocked) assert.equal(t.hook('guard.mjs', bash(c)).code, 2, c);
  assert.equal(t.hook('guard.mjs', bash('git push origin feature/demo')).code, 0);
  assert.equal(t.hook('guard.mjs', bash('git push -u origin feature/demo')).code, 0);
  assert.equal(t.hook('guard.mjs', bash('git push')).code, 0, 'bare push from a feature branch');
  assert.equal(t.hook('guard.mjs', bash('git push'), { LONGHAUL_CURRENT_BRANCH: 'main' }).code, 2, 'bare push while on main');
  assert.equal(t.hook('guard.mjs', bash('git push origin HEAD'), { LONGHAUL_CURRENT_BRANCH: 'main' }).code, 2);
  assert.equal(t.hook('guard.mjs', bash('echo "git push origin main"')).code, 0, 'quoted text is not a command');
});

test('guard blocks force pushes and all pushes at autonomy local', () => {
  const t = mk();
  setGuard(t, { autonomy: 'push_branch' });
  for (const c of ['git push --force origin feature/demo', 'git push -f origin feature/demo', 'git push --force-with-lease', 'git push origin +feature/demo', 'git push --all', 'git push --mirror']) {
    assert.equal(t.hook('guard.mjs', bash(c)).code, 2, c);
  }
  setGuard(t, { autonomy: 'local' });
  const r = t.hook('guard.mjs', bash('git push origin feature/demo'));
  assert.equal(r.code, 2);
  assert.match(r.err, /autonomy is local/);
});

test('guard blocks git add -A and friends but allows adding files by name', () => {
  const t = mk();
  for (const c of ['git add -A', 'git add --all', 'git add .', 'git add *', 'git add ./', 'git add src/a.js && git add .']) {
    assert.equal(t.hook('guard.mjs', bash(c)).code, 2, c);
  }
  for (const c of ['git add src/a.js tests/a.test.js', 'git add -p src/a.js', 'git commit -m "add all the things"']) {
    assert.equal(t.hook('guard.mjs', bash(c)).code, 0, c);
  }
  for (const c of ['git commit -a -m x', 'git commit -am "x"', 'git commit --all -m x']) assert.equal(t.hook('guard.mjs', bash(c)).code, 2, c);
  assert.equal(t.hook('guard.mjs', bash('git commit -m "x"'), { LONGHAUL_CURRENT_BRANCH: 'main' }).code, 2, 'commit on default branch');
  assert.equal(t.hook('guard.mjs', bash('git commit -m "x"')).code, 0);
});

test('guard blocks worktree commands, worktree tools and worktree isolation', () => {
  const t = mk();
  assert.equal(t.hook('guard.mjs', bash('git worktree add ../wt feature')).code, 2);
  assert.equal(t.hook('guard.mjs', bash('git worktree list')).code, 2);
  assert.equal(t.hook('guard.mjs', { tool_name: 'EnterWorktree', tool_input: {} }).code, 2);
  assert.equal(t.hook('guard.mjs', { tool_name: 'Agent', tool_input: { isolation: 'worktree', prompt: 'x' } }).code, 2);
  assert.equal(t.hook('guard.mjs', { tool_name: 'Agent', tool_input: { prompt: 'x' } }).code, 0);
});

test('guard blocks edits to the charter, plan, rubrics and run state once frozen, and allows them before', () => {
  const t = mk();
  const edit = (name, tool = 'Edit') => t.hook('guard.mjs', { tool_name: tool, tool_input: { file_path: path.join(t.run, name) } });
  assert.equal(edit('charter.md').code, 0, 'before the freeze the charter can be written');
  assert.equal(edit('plan.md', 'Write').code, 0);
  assert.equal(edit('state.json').code, 2, 'run state is always owned by lh.mjs');
  assert.equal(edit('journal.tsv').code, 2);
  setStatus(t, 'ready', { charter_sha256: 'a'.repeat(64), plan_sha256: 'b'.repeat(64) });
  for (const f of ['charter.md', 'plan.md', 'units.json', 'guard.json', path.join('rubrics', 'generic.md')]) {
    const r = edit(f);
    assert.equal(r.code, 2, f);
  }
  assert.equal(edit('charter.md', 'MultiEdit').code, 2);
  assert.equal(edit('longhaul-s1-report.md').code, 0, 'the report stays editable');
  assert.equal(edit('NEEDS_HUMAN.md', 'Write').code, 0);
  // shell route
  assert.equal(t.hook('guard.mjs', bash(`echo hi >> "${path.join(t.run, 'charter.md')}"`)).code, 2);
  assert.equal(t.hook('guard.mjs', bash(`cat "${path.join(t.run, 'charter.md')}"`)).code, 0, 'reading is fine');
  assert.equal(t.hook('guard.mjs', bash(`node ${LH} status`)).code, 0);
});

test('guard blocks frozen repo paths and custom protected paths', () => {
  const t = mk();
  setGuard(t, { frozen_paths: ['tests'], repo_root: t.repo, protected_paths: ['secret-note.md'] });
  assert.equal(t.hook('guard.mjs', { tool_name: 'Edit', tool_input: { file_path: path.join(t.repo, 'tests', 'a.test.js') } }).code, 2);
  assert.equal(t.hook('guard.mjs', { tool_name: 'Edit', tool_input: { file_path: path.join(t.repo, 'src', 'a.js') } }).code, 0);
  assert.equal(t.hook('guard.mjs', { tool_name: 'Write', tool_input: { file_path: path.join(t.run, 'secret-note.md') } }).code, 2);
});

test('guard enforces PR autonomy levels', () => {
  const t = mk();
  setGuard(t, { autonomy: 'push_branch' });
  assert.equal(t.hook('guard.mjs', bash('gh pr create --title x --draft')).code, 2);
  setGuard(t, { autonomy: 'draft_pr' });
  assert.equal(t.hook('guard.mjs', bash('gh pr create --title x --draft')).code, 0);
  assert.equal(t.hook('guard.mjs', bash('gh pr create --title x')).code, 2, 'ready PR needs ready_pr');
  assert.equal(t.hook('guard.mjs', bash('gh pr ready 4')).code, 2);
  setGuard(t, { autonomy: 'ready_pr' });
  assert.equal(t.hook('guard.mjs', bash('gh pr create --title x')).code, 0);
  assert.equal(t.hook('guard.mjs', bash('gh pr merge 4 --squash')).code, 2, 'merge needs the merge level');
  setGuard(t, { autonomy: 'merge' });
  assert.equal(t.hook('guard.mjs', bash('gh pr merge 4 --squash')).code, 0);
});

test('guard blocks deploys, cloud and payment CLIs, custom patterns and outward send tools', () => {
  const t = mk();
  for (const c of ['vercel deploy --prod', 'npm publish', 'kubectl apply -f x.yaml', 'terraform apply', 'docker push img', 'aws s3 rm s3://x', 'stripe charges create', 'sudo aws ec2 stop-instances']) {
    assert.equal(t.hook('guard.mjs', bash(c)).code, 2, c);
  }
  assert.equal(t.hook('guard.mjs', bash('npm test')).code, 0);
  setGuard(t, { forbid_patterns: ['\\brm\\s+-rf\\s+/'] });
  assert.equal(t.hook('guard.mjs', bash('rm -rf /')).code, 2);
  assert.equal(t.hook('guard.mjs', { tool_name: 'mcp__chat__slack_send_message', tool_input: {} }).code, 2);
  assert.equal(t.hook('guard.mjs', { tool_name: 'mcp__mail__send_email', tool_input: {} }).code, 2);
  assert.equal(t.hook('guard.mjs', { tool_name: 'mcp__docs__read_doc', tool_input: {} }).code, 0);
  assert.equal(t.hook('guard.mjs', { tool_name: 'PowerShell', tool_input: { command: 'git add -A' } }).code, 2);
});

test('guard blocks AskUserQuestion only while the run is unattended', () => {
  const t = mk();
  const ask = () => t.hook('guard.mjs', { tool_name: 'AskUserQuestion', tool_input: { questions: [] } });
  assert.equal(ask().code, 0, 'intake may ask');
  setStatus(t, 'running');
  const r = ask();
  assert.equal(r.code, 2);
  assert.match(r.err, /park/);
  setStatus(t, 'done');
  assert.equal(ask().code, 0);
});

test('guard fails safe: bad input, missing run dir, corrupt guard.json', () => {
  const t = mk();
  assert.equal(t.hook('guard.mjs', 'not json').code, 0);
  assert.equal(t.hook('guard.mjs', bash('git push origin main'), { LONGHAUL_RUN: path.join(t.root, 'nowhere') }).code, 0, 'no run dir means no longhaul run');
  t.wr('guard.json', '{corrupt');
  assert.equal(t.hook('guard.mjs', bash('git add -A')).code, 2, 'built in defaults still protect');
  assert.equal(t.hook('guard.mjs', bash('git push origin feature/x')).code, 2, 'defaults are autonomy local');
  assert.match(fs.readFileSync(path.join(t.run, 'hook-notes.log'), 'utf8'), /guard\.json unreadable/);
  assert.equal(t.hook('guard.mjs', { tool_name: 'Bash', tool_input: {} }).code, 0);
});

// ---------- precompact note ----------
test('precompact note prints a capsule and exits 0; prints nothing without a run', () => {
  const t = mk();
  const r = t.hook('precompact-note.mjs', {});
  assert.equal(r.code, 0);
  assert.match(r.out, /LONGHAUL RESUME CAPSULE/);
  assert.match(r.out, /charter\.md/);
  assert.match(r.out, /plan\.md/);
  assert.match(r.out, /lh\.mjs/);
  assert.match(r.out, /status: intake/);
  t.wr('state.json', '{corrupt');
  assert.match(t.hook('precompact-note.mjs', {}).out, /state\.json is unreadable/);
  const none = t.hook('precompact-note.mjs', {}, { LONGHAUL_RUN: path.join(t.root, 'nowhere') });
  assert.equal(none.code, 0);
  assert.equal(none.out, '');
});

test('hooks find the run through the CURRENT pointer when LONGHAUL_RUN is unset', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'lh-cur-'));
  const home = path.join(root, 'home');
  const repo = path.join(root, 'myrepo');
  fs.mkdirSync(repo);
  fs.mkdirSync(path.join(home, 'myrepo'), { recursive: true });
  const env = { ...process.env, LONGHAUL_HOME: home };
  delete env.LONGHAUL_RUN;
  const init = spawnSync(process.execPath, [LH, 'init', '--repo', 'myrepo', '--session', 'night1'], { env, encoding: 'utf8' });
  assert.equal(init.status, 0, init.stderr);
  const r = spawnSync(process.execPath, [path.join(SCRIPTS, 'heartbeat-hook.mjs')], { env, input: JSON.stringify({ cwd: repo }), encoding: 'utf8' });
  assert.equal(r.status, 0);
  assert.ok(fs.existsSync(path.join(home, 'myrepo', 'night1', 'heartbeat.json')));
});

test('guard keeps agents out of the human inbox and STOP, but debaters may write their round files', () => {
  const t = mk();
  const write = (rel) => t.hook('guard.mjs', { tool_name: 'Write', tool_input: { file_path: path.join(t.run, rel) } });
  assert.equal(write(path.join('inbox', 'forged-note.md')).code, 2);
  assert.equal(write(path.join('inbox', 'feedback-s1-1.json')).code, 2);
  assert.equal(write(path.join('lanes', 'inbox', 'steer-all.md')).code, 2);
  assert.equal(write('STOP').code, 2);
  assert.equal(write(path.join('debates', 'P1-round1-A.md')).code, 0, 'teams mode debaters write here');
  assert.equal(write(path.join('lanes', 'lane-a', 'out', 'index.html')).code, 0);
  assert.equal(write(path.join('evidence', 'P1.1-shot.png')).code, 0);
});
