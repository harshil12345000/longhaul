#!/usr/bin/env node
// style-gate.mjs: find a repo's formatter, linter and typecheck commands, and run them.
// Usage: node style-gate.mjs detect|run [--cwd <dir>] [--only formatter,linter,typecheck] [--timeout <s>]
// Exit codes: 0 ok, 1 a command failed, 2 usage error.
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

const HELP = `style-gate.mjs: detect and run a repo's style checks.
  detect [--cwd <dir>]               print {formatter, linter, typecheck} as JSON
  run [--cwd <dir>] [--only a,b] [--timeout <s>]   run them, exit 1 on any failure
Sources: package.json scripts, common config files, python (ruff, black, flake8, mypy), go (gofmt, go vet, go build).
The repo's own scripts win over guessed commands. A repo with none detected passes with a note.
`;

function args() {
  const a = process.argv.slice(2);
  const flags = {};
  const pos = [];
  for (let i = 0; i < a.length; i++) {
    if (a[i].startsWith('--')) {
      const n = a[i + 1];
      if (n !== undefined && !n.startsWith('--')) { flags[a[i].slice(2)] = n; i++; } else flags[a[i].slice(2)] = true;
    } else pos.push(a[i]);
  }
  return { pos, flags };
}

const exists = (cwd, f) => fs.existsSync(path.join(cwd, f));
const anyExists = (cwd, list) => list.find((f) => exists(cwd, f));
function readText(cwd, f) { try { return fs.readFileSync(path.join(cwd, f), 'utf8'); } catch { return ''; } }

export function detect(cwd) {
  const found = { formatter: [], linter: [], typecheck: [] };
  const add = (kind, name, cmd, source, extra = {}) => {
    if (!found[kind].some((x) => x.cmd === cmd)) found[kind].push({ name, cmd, source, ...extra });
  };
  // node
  if (exists(cwd, 'package.json')) {
    let pkg = {};
    try { pkg = JSON.parse(readText(cwd, 'package.json')); } catch { /* ignore */ }
    const scripts = pkg.scripts || {};
    const runner = exists(cwd, 'pnpm-lock.yaml') ? 'pnpm run' : exists(cwd, 'yarn.lock') ? 'yarn' : exists(cwd, 'bun.lockb') || exists(cwd, 'bun.lock') ? 'bun run' : 'npm run';
    const pick = (names) => names.find((n) => scripts[n]);
    const fmt = pick(['format:check', 'fmt:check', 'prettier:check', 'check:format', 'format-check', 'fmt']);
    if (fmt) add('formatter', fmt, `${runner} ${fmt}`, 'package.json scripts');
    const lint = pick(['lint', 'lint:check', 'eslint', 'check:lint']);
    if (lint) add('linter', lint, `${runner} ${lint}`, 'package.json scripts');
    const tc = pick(['typecheck', 'type-check', 'check-types', 'check:types', 'tsc']);
    if (tc) add('typecheck', tc, `${runner} ${tc}`, 'package.json scripts');
    if (!fmt) {
      if (anyExists(cwd, ['.prettierrc', '.prettierrc.json', '.prettierrc.js', '.prettierrc.yaml', '.prettierrc.yml', 'prettier.config.js', 'prettier.config.mjs']) || pkg.prettier) add('formatter', 'prettier', 'npx --no-install prettier --check .', 'prettier config');
      if (anyExists(cwd, ['biome.json', 'biome.jsonc'])) add('formatter', 'biome', 'npx --no-install biome format .', 'biome config');
    }
    if (!lint) {
      if (anyExists(cwd, ['eslint.config.js', 'eslint.config.mjs', 'eslint.config.cjs', 'eslint.config.ts', '.eslintrc', '.eslintrc.js', '.eslintrc.cjs', '.eslintrc.json', '.eslintrc.yml', '.eslintrc.yaml']) || pkg.eslintConfig) add('linter', 'eslint', 'npx --no-install eslint .', 'eslint config');
      else if (anyExists(cwd, ['biome.json', 'biome.jsonc'])) add('linter', 'biome', 'npx --no-install biome lint .', 'biome config');
    }
    if (!tc && exists(cwd, 'tsconfig.json')) add('typecheck', 'tsc', 'npx --no-install tsc --noEmit', 'tsconfig.json');
  }
  // python
  const pyproject = readText(cwd, 'pyproject.toml');
  const setupCfg = readText(cwd, 'setup.cfg');
  if (pyproject || setupCfg || exists(cwd, 'ruff.toml') || exists(cwd, '.ruff.toml') || exists(cwd, 'mypy.ini') || exists(cwd, '.flake8') || exists(cwd, 'tox.ini')) {
    if (/\[tool\.ruff/.test(pyproject) || exists(cwd, 'ruff.toml') || exists(cwd, '.ruff.toml')) {
      add('linter', 'ruff', 'ruff check .', 'ruff config');
      add('formatter', 'ruff format', 'ruff format --check .', 'ruff config');
    }
    if (/\[tool\.black/.test(pyproject)) add('formatter', 'black', 'black --check .', 'pyproject.toml');
    if (exists(cwd, '.flake8') || /\[flake8\]/.test(setupCfg) || /\[flake8\]/.test(readText(cwd, 'tox.ini'))) add('linter', 'flake8', 'flake8', 'flake8 config');
    if (/\[tool\.mypy/.test(pyproject) || exists(cwd, 'mypy.ini') || /\[mypy/.test(setupCfg)) add('typecheck', 'mypy', 'mypy .', 'mypy config');
    if (/\[tool\.pyright/.test(pyproject) || exists(cwd, 'pyrightconfig.json')) add('typecheck', 'pyright', 'pyright', 'pyright config');
  }
  // go
  if (exists(cwd, 'go.mod')) {
    add('formatter', 'gofmt', 'gofmt -l .', 'go.mod', { fail_if_output: true });
    add('linter', 'go vet', 'go vet ./...', 'go.mod');
    add('typecheck', 'go build', 'go build ./...', 'go.mod');
  }
  return found;
}

function runOne(item, cwd, timeoutSec) {
  const r = spawnSync(item.cmd, { shell: true, cwd, encoding: 'utf8', timeout: timeoutSec * 1000, maxBuffer: 20 * 1024 * 1024, windowsHide: true });
  const text = `${r.stdout || ''}${r.stderr || ''}`;
  let ok = r.status === 0 && !r.error;
  if (ok && item.fail_if_output && text.trim()) ok = false;
  return { ok, exit: r.status, text, timedOut: !!(r.error && r.error.code === 'ETIMEDOUT') };
}

function main() {
  const { pos, flags } = args();
  if (flags.help || flags.h || pos[0] === 'help') { process.stdout.write(HELP); return 0; }
  const cmd = pos[0];
  if (!['detect', 'run'].includes(cmd)) { process.stderr.write(`usage error: need detect or run\n${HELP}`); return 2; }
  const cwd = path.resolve(flags.cwd && flags.cwd !== true ? flags.cwd : process.env.LONGHAUL_REPO_CWD || process.cwd());
  if (!fs.existsSync(cwd)) { process.stderr.write(`usage error: ${cwd} does not exist\n`); return 2; }
  const found = detect(cwd);
  if (cmd === 'detect') { process.stdout.write(JSON.stringify(found, null, 2) + '\n'); return 0; }
  const only = flags.only && flags.only !== true ? String(flags.only).split(',').map((x) => x.trim()) : ['formatter', 'linter', 'typecheck'];
  for (const k of only) if (!['formatter', 'linter', 'typecheck'].includes(k)) { process.stderr.write(`usage error: unknown kind ${k}\n`); return 2; }
  const timeout = Number(flags.timeout || 600);
  let total = 0;
  let bad = 0;
  for (const kind of only) {
    for (const item of found[kind]) {
      total++;
      const r = runOne(item, cwd, timeout);
      process.stdout.write(`${r.ok ? 'PASS' : 'FAIL'} ${kind} ${item.cmd}\n`);
      if (!r.ok) {
        bad++;
        process.stdout.write(r.text.split('\n').slice(-20).join('\n') + '\n');
      }
    }
  }
  if (total === 0) process.stdout.write('note: no formatter, linter or typecheck command detected; nothing was run\n');
  return bad ? 1 : 0;
}

import { fileURLToPath } from 'node:url';
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main();
