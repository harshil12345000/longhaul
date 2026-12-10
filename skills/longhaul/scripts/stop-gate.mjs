#!/usr/bin/env node
// Stop hook. Blocks the end of a turn while a run is unfinished.
// Exit 2 plus stderr text blocks. Exit 0 allows.
// Rules: terminal status allows; stop_hook_active allows (never block twice in a row);
// after 8 consecutive blocks with no tool call between, allow and write NEEDS_HUMAN.md.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';

const CAP = 8;
const TERMINAL = ['done', 'stopped', 'blocked'];
// Interactive phases wait for a person, so a stop there is normal. Unverified choice, see SKILL notes.
const WAITING = ['intake', 'planning', 'plan_review', 'ready'];

if (process.argv.includes('--help') || process.argv.includes('-h')) {
  process.stdout.write(`stop-gate.mjs: Stop hook for Longhaul.
Reads the hook JSON on stdin. Blocks (exit 2, reason on stderr) while state.status is running or wrapping_up.
Allows when status is done, stopped or blocked, when a STOP file exists, when stop_hook_active is true,
when the run is in intake, planning, plan_review or ready (waiting for a person), or after ${CAP} consecutive blocks.
Block counter file: RUN_DIR/stop-gate.json. Cap writes NEEDS_HUMAN.md.
Fails safe: a bad run dir allows the stop and writes a note.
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
function note(dir, msg) {
  try { if (dir && fs.existsSync(dir)) fs.appendFileSync(path.join(dir, 'hook-notes.log'), `${new Date().toISOString()} stop-gate: ${msg}\n`); } catch { /* ignore */ }
}
function writeAtomic(file, data) {
  const tmp = `${file}.tmp-${process.pid}-${crypto.randomBytes(3).toString('hex')}`;
  fs.writeFileSync(tmp, data);
  fs.renameSync(tmp, file);
}

let dir = null;
try {
  const input = readStdin();
  dir = resolveRun(input.cwd);
  if (!dir) process.exit(0);
  if (!fs.existsSync(dir)) { process.exit(0); }
  let state;
  try {
    state = JSON.parse(fs.readFileSync(path.join(dir, 'state.json'), 'utf8'));
  } catch (e) {
    note(dir, `state.json unreadable (${e.message}); allowing stop`);
    process.exit(0);
  }
  if (TERMINAL.includes(state.status) || WAITING.includes(state.status)) process.exit(0);
  if (fs.existsSync(path.join(dir, 'STOP'))) process.exit(0);
  if (input.stop_hook_active === true) process.exit(0);

  const gateFile = path.join(dir, 'stop-gate.json');
  let gate = { blocks: 0, tool_count: -1 };
  try { gate = JSON.parse(fs.readFileSync(gateFile, 'utf8')); } catch { /* fresh */ }
  let toolCount = 0;
  try { toolCount = JSON.parse(fs.readFileSync(path.join(dir, 'heartbeat.json'), 'utf8')).tool_count || 0; } catch { /* none */ }
  if (gate.tool_count !== toolCount) gate.blocks = 0; // a tool call happened since the last block
  if (gate.blocks >= CAP) {
    try {
      fs.appendFileSync(path.join(dir, 'NEEDS_HUMAN.md'), `- ${new Date().toISOString()} stop gate: blocked ${CAP} stops in a row with no tool call between, so the stop was allowed. The run is not finished (status ${state.status}). A person should look.\n`);
    } catch { /* ignore */ }
    note(dir, `block cap of ${CAP} reached, allowing stop`);
    gate.blocks = 0;
    writeAtomic(gateFile, JSON.stringify(gate) + '\n');
    process.exit(0);
  }
  gate.blocks += 1;
  gate.tool_count = toolCount;
  gate.ts = new Date().toISOString();
  writeAtomic(gateFile, JSON.stringify(gate) + '\n');
  const lh = path.join(path.dirname(fileURLToPath(import.meta.url)), 'lh.mjs');
  process.stderr.write(
    `Longhaul: the run is not finished (status ${state.status}). Do not stop. ` +
    `Run "node ${lh} next" to get the next unit, and keep working until status is done, stopped or blocked. ` +
    `If a person is needed, park the question with "park add" and continue with other units. (block ${gate.blocks} of ${CAP})\n`,
  );
  process.exit(2);
} catch (e) {
  note(dir, `internal error: ${e.message}; allowing stop`);
  process.exit(0);
}
