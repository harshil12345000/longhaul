#!/usr/bin/env node
// toolchain-check.mjs: compare the toolchain block in state.json with what is on disk.
// Each entry: { tool, version, path, entry_sha256, entry_file? }.
// Version on disk comes from package.json "version", a VERSION file, or "version:" in SKILL.md front matter.
// Entry file: entry_file (relative to path) if set, else path itself if a file, else SKILL.md, else package.json.
// Exit codes: 0 ok, 1 drift or missing, 2 usage error.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';

const HELP = `toolchain-check.mjs [--run <dir>] [--json]
Reads RUN_DIR/state.json (RUN_DIR from --run or env LONGHAUL_RUN) and compares each toolchain entry
with the files on disk: version and the sha256 of the entry file.
Exit 0 when nothing drifted. Exit 1 on drift or a missing path. Entries with an empty tool name are skipped.
An entry with an empty entry_sha256 or version is reported as unpinned (a warning, not drift).
`;

const sha = (buf) => crypto.createHash('sha256').update(buf).digest('hex');

function diskVersion(root) {
  const dir = fs.statSync(root).isDirectory() ? root : path.dirname(root);
  try {
    const v = JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8')).version;
    if (v) return String(v);
  } catch { /* next */ }
  try {
    const v = fs.readFileSync(path.join(dir, 'VERSION'), 'utf8').trim();
    if (v) return v;
  } catch { /* next */ }
  try {
    const m = /^---\r?\n([\s\S]*?)\r?\n---/.exec(fs.readFileSync(path.join(dir, 'SKILL.md'), 'utf8'));
    if (m) {
      const l = m[1].split(/\r?\n/).find((x) => /^\s*version\s*:/.test(x));
      if (l) return l.split(':').slice(1).join(':').trim().replace(/^["']|["']$/g, '');
    }
  } catch { /* none */ }
  return '';
}

function entryFile(e) {
  const st = fs.statSync(e.path);
  if (e.entry_file) return path.resolve(e.path, e.entry_file);
  if (st.isFile()) return e.path;
  for (const f of ['SKILL.md', 'package.json']) if (fs.existsSync(path.join(e.path, f))) return path.join(e.path, f);
  return null;
}

function main() {
  const a = process.argv.slice(2);
  if (a.includes('--help') || a.includes('-h')) { process.stdout.write(HELP); return 0; }
  const runIdx = a.indexOf('--run');
  const runDir = runIdx >= 0 ? a[runIdx + 1] : process.env.LONGHAUL_RUN;
  if (!runDir) { process.stderr.write(`usage error: pass --run <dir> or set LONGHAUL_RUN\n${HELP}`); return 2; }
  let state;
  try { state = JSON.parse(fs.readFileSync(path.join(path.resolve(runDir), 'state.json'), 'utf8')); } catch (e) {
    process.stderr.write(`usage error: cannot read state.json: ${e.message}\n`);
    return 2;
  }
  const drift = [];
  const warn = [];
  let checked = 0;
  for (const e of Array.isArray(state.toolchain) ? state.toolchain : []) {
    if (!e || !e.tool) continue;
    checked++;
    if (!e.path || !fs.existsSync(e.path)) { drift.push(`${e.tool}: path missing (${e.path || 'none'})`); continue; }
    const v = diskVersion(e.path);
    if (!e.version) warn.push(`${e.tool}: version not pinned (disk has ${v || 'unknown'})`);
    else if (v !== e.version) drift.push(`${e.tool}: version ${e.version} recorded, ${v || 'unknown'} on disk`);
    const ef = entryFile(e);
    if (!ef || !fs.existsSync(ef)) { drift.push(`${e.tool}: entry file not found`); continue; }
    const h = sha(fs.readFileSync(ef));
    if (!e.entry_sha256) warn.push(`${e.tool}: entry_sha256 not pinned (disk ${h})`);
    else if (h !== e.entry_sha256) drift.push(`${e.tool}: entry file changed (${path.basename(ef)})`);
  }
  const json = a.includes('--json');
  if (json) process.stdout.write(JSON.stringify({ ok: drift.length === 0, checked, drift, warnings: warn }, null, 2) + '\n');
  else {
    for (const w of warn) process.stdout.write(`warn: ${w}\n`);
    for (const d of drift) process.stdout.write(`DRIFT: ${d}\n`);
    process.stdout.write(drift.length ? `toolchain drift: ${drift.length}\n` : `toolchain ok (${checked} checked)\n`);
  }
  return drift.length ? 1 : 0;
}

process.exitCode = main();
