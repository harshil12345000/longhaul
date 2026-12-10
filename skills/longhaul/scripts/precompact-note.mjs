#!/usr/bin/env node
// PreCompact and SessionStart(compact) hook. Prints a short capsule to stdout so the
// lead can find its place again after compaction. Exit 0 always.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';

if (process.argv.includes('--help') || process.argv.includes('-h')) {
  process.stdout.write(`precompact-note.mjs: prints a resume capsule (charter and plan paths, status, current unit,
next action, resume command) to stdout. Use for PreCompact and SessionStart with matcher compact.
Run dir: env LONGHAUL_RUN, or LONGHAUL_HOME/<repo dir name>/CURRENT. Prints nothing when no run is found.
Unverified: whether PreCompact stdout is injected into context; SessionStart output is.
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
  } catch { /* none */ }
  return null;
}

try {
  const input = readStdin();
  const dir = resolveRun(input.cwd);
  if (!dir || !fs.existsSync(dir)) process.exit(0);
  const lh = path.join(path.dirname(fileURLToPath(import.meta.url)), 'lh.mjs');
  let state = null;
  try { state = JSON.parse(fs.readFileSync(path.join(dir, 'state.json'), 'utf8')); } catch { /* unreadable */ }
  const lines = ['LONGHAUL RESUME CAPSULE (read this, then re-read the files, do not trust memory)'];
  lines.push(`run dir: ${dir}`);
  lines.push(`charter: ${path.join(dir, 'charter.md')}`);
  lines.push(`plan: ${path.join(dir, 'plan.md')}`);
  if (!state) {
    lines.push('state.json is unreadable. Do not guess. Read journal.tsv and report the problem in NEEDS_HUMAN.md.');
  } else {
    lines.push(`status: ${state.status}, autonomy: ${state.autonomy}, session: ${state.session}`);
    let current = '';
    let counts = '';
    try {
      const units = JSON.parse(fs.readFileSync(path.join(dir, 'units.json'), 'utf8')).units || [];
      const a = units.find((u) => u.status === 'active');
      current = a ? `${a.id} (${a.title})` : 'none active';
      const c = {};
      for (const u of units) c[u.status] = (c[u.status] || 0) + 1;
      counts = JSON.stringify(c);
    } catch { current = 'unknown'; }
    lines.push(`current unit: ${current}; unit counts: ${counts}`);
    lines.push(`STOP file: ${fs.existsSync(path.join(dir, 'STOP'))}`);
    lines.push(`report: ${path.join(dir, `longhaul-${state.session}-report.md`)}`);
  }
  lines.push(`next action: run  node ${lh} next  then continue the unit loop. Check inbox/ for notes. Never change frozen files.`);
  lines.push(`resume command: LONGHAUL_RUN="${dir}" node ${lh} status`);
  process.stdout.write(lines.join('\n') + '\n');
} catch (e) {
  try { process.stderr.write(`precompact-note: ${e.message}\n`); } catch { /* ignore */ }
}
process.exit(0);
