#!/usr/bin/env node
// PreToolUse hook. Enforces the autonomy level and the frozen paths from RUN_DIR/guard.json.
// Exit 2 with a reason on stderr blocks the tool call. Exit 0 allows.
// On Windows launch it as "node <path>/guard.mjs" so the exit code is read correctly.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawnSync } from 'node:child_process';

const AUTONOMY = ['local', 'push_branch', 'draft_pr', 'ready_pr', 'merge'];

if (process.argv.includes('--help') || process.argv.includes('-h')) {
  process.stdout.write(`guard.mjs: PreToolUse hook for Longhaul.
Reads the hook JSON on stdin and RUN_DIR/guard.json. Exit 2 blocks, exit 0 allows.
Blocks: git push beyond the autonomy level, any push to a default branch, force push,
git add -A / --all / . / *, git commit -a, git worktree and worktree tools, deploy commands,
blocked commands (cloud and payment CLIs), outward send tools, edits to the frozen charter,
plan, rubrics and run state, writes to inbox/ and STOP, edits to frozen_paths, gh pr create/ready/merge beyond the level,
and AskUserQuestion while the run is running or wrapping up.
Run dir: env LONGHAUL_RUN, or LONGHAUL_HOME/<repo dir name>/CURRENT.
Test override: env LONGHAUL_CURRENT_BRANCH replaces the git branch lookup.
Fails safe: an unreadable run dir allows the call and writes a note. An unreadable guard.json
falls back to built in defaults (autonomy local) and writes a note.
`);
  process.exit(0);
}

const DEFAULTS = {
  autonomy: 'local',
  default_branches: ['main', 'master'],
  repo_root: '',
  block_commit_on_default_branch: true,
  block_ask_user_question_when_running: true,
  protected_paths: [],
  frozen_paths: [],
  blocked_commands: ['aws', 'stripe', 'gcloud', 'doctl', 'heroku'],
  deploy_patterns: [
    '\\b(vercel|netlify)\\s+(deploy|--prod)', '\\b(flyctl|fly)\\s+deploy', '\\bkubectl\\s+(apply|rollout|delete)',
    '\\bterraform\\s+(apply|destroy)', '\\b(npm|pnpm|yarn)\\s+publish', '\\bdocker\\s+push',
    '\\b(cdk|serverless|sls)\\s+deploy', '\\bgh\\s+release\\s+create',
  ],
  forbid_patterns: [],
  blocked_tool_patterns: [
    '^mcp__.*(send_message|send_email|schedule_message|slack_send|forward)',
    '^mcp__.*(create_deployment|request_promote|request_rollback)',
  ],
};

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
  } catch { /* none */ }
  return null;
}
function note(dir, msg) {
  try { if (dir && fs.existsSync(dir)) fs.appendFileSync(path.join(dir, 'hook-notes.log'), `${new Date().toISOString()} guard: ${msg}\n`); } catch { /* ignore */ }
}
function block(reason) {
  process.stderr.write(`Longhaul guard blocked this call: ${reason}\n`);
  process.exit(2);
}
const norm = (p) => path.resolve(p).replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
const rank = (a) => Math.max(0, AUTONOMY.indexOf(a));

// ---- shell parsing (quote aware, small) ----
function splitSegments(cmd) {
  const segs = [];
  let cur = '';
  let q = null;
  for (let i = 0; i < cmd.length; i++) {
    const c = cmd[i];
    if (q) {
      cur += c;
      if (c === q) q = null;
      else if (c === '\\' && q === '"' && i + 1 < cmd.length) cur += cmd[++i];
      continue;
    }
    if (c === '"' || c === "'") { q = c; cur += c; continue; }
    if (c === ';' || c === '\n' || c === '|' || c === '&') {
      if ((c === '|' || c === '&') && cmd[i + 1] === c) i++;
      if (cur.trim()) segs.push(cur.trim());
      cur = '';
      continue;
    }
    cur += c;
  }
  if (cur.trim()) segs.push(cur.trim());
  return segs;
}
function words(seg) {
  const w = [];
  let cur = '';
  let q = null;
  let has = false;
  for (let i = 0; i < seg.length; i++) {
    const c = seg[i];
    if (q) {
      if (c === q) q = null;
      else if (c === '\\' && q === '"' && i + 1 < seg.length) cur += seg[++i];
      else cur += c;
      continue;
    }
    if (c === '"' || c === "'") { q = c; has = true; continue; }
    if (/\s/.test(c)) { if (has || cur) w.push(cur); cur = ''; has = false; continue; }
    cur += c;
  }
  if (has || cur) w.push(cur);
  return w;
}
function stripPrefixes(w) {
  let i = 0;
  const skip = new Set(['sudo', 'env', 'command', 'time', 'nohup', 'exec']);
  while (i < w.length && (skip.has(w[i].toLowerCase()) || /^[A-Za-z_][A-Za-z0-9_]*=/.test(w[i]))) i++;
  return w.slice(i);
}

function currentBranch(cwd) {
  if (process.env.LONGHAUL_CURRENT_BRANCH !== undefined) return process.env.LONGHAUL_CURRENT_BRANCH;
  try {
    const r = spawnSync('git', ['rev-parse', '--abbrev-ref', 'HEAD'], { cwd: cwd || process.cwd(), encoding: 'utf8', timeout: 5000, windowsHide: true });
    return r.status === 0 ? r.stdout.trim() : '';
  } catch { return ''; }
}

function checkGit(w, ctx) {
  let i = 1;
  while (i < w.length) {
    const a = w[i];
    if (a === '-C' || a === '-c' || a === '--git-dir' || a === '--work-tree' || a === '--namespace') i += 2;
    else if (a.startsWith('-')) i += 1;
    else break;
  }
  const sub = (w[i] || '').toLowerCase();
  const args = w.slice(i + 1);
  const g = ctx.guard;
  const isDefault = (b) => g.default_branches.map((x) => x.toLowerCase()).includes(String(b).toLowerCase());
  if (sub === 'worktree') block('git worktree is forbidden: one checkout, branch inside it');
  if (sub === 'add') {
    for (const a of args) {
      if (['-A', '--all', '.', './', '*', ':/'].includes(a)) block(`git add ${a} stages everything: add files by name`);
    }
  }
  if (sub === 'commit') {
    const takesValue = new Set(['-m', '-F', '-C', '-c', '-t', '--message', '--file', '--author', '--date', '-S']);
    let prev = '';
    for (const a of args) {
      if (!takesValue.has(prev)) {
        if (a === '--all') block('git commit --all stages everything: add files by name');
        if (/^-[a-zA-Z]+$/.test(a) && a.slice(1).includes('a')) block('git commit -a stages everything: add files by name');
      }
      prev = a;
    }
    if (g.block_commit_on_default_branch) {
      const b = currentBranch(ctx.cwd);
      if (b && isDefault(b)) block(`committing on the default branch (${b}) is not allowed: use a feature branch`);
    }
  }
  if (sub === 'push') {
    if (rank(g.autonomy) < 1) block(`autonomy is ${g.autonomy}: pushing is not allowed (needs push_branch or higher)`);
    const flags = args.filter((a) => a.startsWith('-'));
    const pos = args.filter((a) => !a.startsWith('-'));
    for (const f of flags) {
      if (f === '--force' || f.startsWith('--force-with-lease') || f === '--force-if-includes') block('force push is forbidden');
      if (/^-[a-zA-Z]+$/.test(f) && f.slice(1).includes('f')) block('force push is forbidden');
      if (f === '--mirror') block('git push --mirror is forbidden');
      if (f === '--all') block('git push --all would include the default branch');
    }
    const refs = pos.slice(1);
    for (const r of refs) {
      if (r.startsWith('+')) block('force push (+refspec) is forbidden');
    }
    const del = flags.includes('--delete') || flags.includes('-d');
    if (refs.length === 0) {
      const b = currentBranch(ctx.cwd);
      if (b && isDefault(b)) block(`pushing the default branch (${b}) is forbidden`);
      if (!b) block('cannot tell which branch a bare git push would send: name a feature branch');
    }
    for (const r of refs) {
      let dst = r.includes(':') ? r.split(':').slice(1).join(':') : r;
      dst = dst.replace(/^refs\/heads\//, '');
      if (dst === 'HEAD' || dst === '') dst = currentBranch(ctx.cwd);
      if (isDefault(dst)) block(`pushing to the default branch (${dst}) is forbidden${del ? ' (delete)' : ''}`);
    }
  }
}

function checkGh(w, ctx) {
  const a = (w[1] || '').toLowerCase();
  const b = (w[2] || '').toLowerCase();
  const r = rank(ctx.guard.autonomy);
  if (a === 'pr' && b === 'create') {
    const draft = w.includes('--draft') || w.includes('-d');
    if (r < 2) block(`autonomy is ${ctx.guard.autonomy}: opening a PR needs draft_pr or higher`);
    if (!draft && r < 3) block('autonomy allows draft PRs only: add --draft');
  }
  if (a === 'pr' && b === 'ready' && r < 3) block(`autonomy is ${ctx.guard.autonomy}: marking a PR ready needs ready_pr or higher`);
  if (a === 'pr' && b === 'merge' && r < 4) block(`autonomy is ${ctx.guard.autonomy}: merging needs merge`);
}

function checkCommand(cmdText, ctx, depth = 0) {
  const g = ctx.guard;
  for (const seg of splitSegments(cmdText)) {
    let w = stripPrefixes(words(seg));
    if (w.length === 0) continue;
    const first = path.basename(w[0]).replace(/\.(exe|cmd|bat)$/i, '').toLowerCase();
    if (depth < 3 && ['bash', 'sh', 'zsh', 'cmd', 'powershell', 'pwsh'].includes(first)) {
      const idx = w.findIndex((x) => ['-c', '/c', '-command', '-Command', '-lc'].includes(x));
      if (idx > 0 && w[idx + 1]) checkCommand(w.slice(idx + 1).join(' '), ctx, depth + 1);
    }
    if (first === 'git') checkGit(w, ctx);
    if (first === 'gh') checkGh(w, ctx);
    if (g.blocked_commands.map((x) => x.toLowerCase()).includes(first)) block(`${first} is a blocked command (cloud or payment CLI)`);
    for (const p of g.deploy_patterns) {
      try { if (new RegExp(p, 'i').test(seg)) block(`deploy command blocked (${p}): Longhaul never deploys`); } catch { /* bad pattern ignored */ }
    }
    for (const p of g.forbid_patterns) {
      try { if (new RegExp(p, 'i').test(seg)) block(`command matches a forbidden pattern (${p})`); } catch { /* ignore */ }
    }
  }
  // writes to protected files through the shell
  const flat = cmdText.replace(/\\/g, '/').toLowerCase();
  const writeish = /(>>?|\btee\b|\bsed\s+-i|\brm\b|\bmv\b|\bcp\b|\bdel\b|\bremove-item\b|\bset-content\b|\bout-file\b|\badd-content\b|\bcopy-item\b|\bmove-item\b)/i.test(cmdText);
  if (writeish) {
    for (const p of ctx.protectedList) {
      if (flat.includes(p)) block(`shell command writes to a protected run file (${path.basename(p)})`);
    }
  }
}

try {
  const input = readStdin();
  const dir = resolveRun(input.cwd);
  if (!dir) process.exit(0);
  if (!fs.existsSync(dir)) process.exit(0);

  let guard = { ...DEFAULTS };
  try {
    const g = JSON.parse(fs.readFileSync(path.join(dir, 'guard.json'), 'utf8'));
    guard = { ...DEFAULTS, ...g };
    for (const k of ['default_branches', 'protected_paths', 'frozen_paths', 'blocked_commands', 'deploy_patterns', 'forbid_patterns', 'blocked_tool_patterns']) {
      if (!Array.isArray(guard[k])) guard[k] = DEFAULTS[k];
    }
    if (!AUTONOMY.includes(guard.autonomy)) guard.autonomy = 'local';
  } catch (e) {
    note(dir, `guard.json unreadable (${e.message}); using built in defaults`);
  }
  let state = {};
  try { state = JSON.parse(fs.readFileSync(path.join(dir, 'state.json'), 'utf8')); } catch { /* state unknown */ }

  const cwd = input.cwd || process.cwd();
  const tool = String(input.tool_name || '');
  const ti = input.tool_input || {};

  // protected run files
  const runPath = (f) => norm(path.join(dir, f));
  const protectedList = [runPath('state.json'), runPath('journal.tsv'), runPath('decisions.tsv'), runPath('parked.json'), runPath('heartbeat.json')];
  const protectedDirs = [runPath('inbox'), runPath('lanes/inbox')]; // human notes: an agent must not forge them
  protectedList.push(runPath('STOP'));
  if (state.charter_sha256) { protectedList.push(runPath('charter.md'), runPath('guard.json')); }
  if (state.plan_sha256) { protectedList.push(runPath('plan.md'), runPath('units.json')); protectedDirs.push(runPath('rubrics')); }
  for (const p of guard.protected_paths) protectedList.push(norm(path.isAbsolute(p) ? p : path.join(dir, p)));
  const frozen = guard.frozen_paths.map((p) => norm(path.isAbsolute(p) ? p : path.join(guard.repo_root || cwd, p)));

  if (['Edit', 'Write', 'MultiEdit', 'NotebookEdit'].includes(tool)) {
    const fp = ti.file_path || ti.notebook_path || ti.path;
    if (fp) {
      const n = norm(path.isAbsolute(fp) ? fp : path.join(cwd, fp));
      if (protectedList.includes(n)) block(`${path.basename(n)} is frozen or owned by lh.mjs: change it only through lh.mjs (replan for the plan)`);
      for (const d of protectedDirs) {
        if (n === d || n.startsWith(d + '/')) block(d.endsWith('/rubrics') ? 'rubrics are frozen after the plan gate: change them only through a logged replan' : 'the inbox is for the human only: an agent never writes there (use lh.mjs inbox --consume to read and file notes)');
      }
      for (const f of frozen) if (n === f || n.startsWith(f + '/')) block(`${fp} is a frozen path`);
    }
    process.exit(0);
  }

  if (tool === 'EnterWorktree' || tool === 'ExitWorktree') block('worktrees are forbidden: one checkout, branch inside it');
  if ((tool === 'Agent' || tool === 'Task') && String(ti.isolation || '').toLowerCase() === 'worktree') block('worktree isolation is forbidden');
  if (tool === 'AskUserQuestion' && guard.block_ask_user_question_when_running && ['running', 'wrapping_up'].includes(state.status)) {
    block('AskUserQuestion is blocked while the run is unattended: park the question with lh.mjs park add and continue');
  }
  for (const p of guard.blocked_tool_patterns) {
    try { if (new RegExp(p, 'i').test(tool)) block(`tool ${tool} sends something outward and is blocked`); } catch { /* ignore */ }
  }
  if (['Bash', 'PowerShell'].includes(tool) && typeof ti.command === 'string') {
    checkCommand(ti.command, { guard, cwd, protectedList: [...protectedList, ...protectedDirs] });
  }
  process.exit(0);
} catch (e) {
  note(resolveRun(undefined), `internal error: ${e.message}; allowing call`);
  process.exit(0);
}
