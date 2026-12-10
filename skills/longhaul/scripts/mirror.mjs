#!/usr/bin/env node
// Longhaul mirror: one way copy of outbox.ndjson events to an optional dashboard.
// Failures are logged and never block the run. The state files stay the source of truth.
// Node 20+ (uses global fetch), no dependencies.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';

const HELP = `mirror.mjs: one way mirror from outbox.ndjson to a dashboard HTTP endpoint

Usage: node mirror.mjs [--run <RUN_DIR>] [--endpoint <url>] [options]

Run directory: --run, env LONGHAUL_RUN, or --repo and --session with LONGHAUL_HOME.
Endpoint: --endpoint, else env LONGHAUL_MIRROR_URL, else state.json dashboard.endpoint.

Options:
  --dry-run          print what would be sent, send nothing, change nothing
  --auth-env <NAME>  name of an environment variable that holds a bearer token. Only the NAME is
                     recorded anywhere. The value is sent as an Authorization header and never printed.
  --limit <n>        send at most n events per call (default 200)
  --timeout <ms>     per request timeout (default 5000)
  --strict           exit 1 when any event failed to send (default: exit 0, failures are only logged)
  --help             show this text

Behaviour:
  Reads new lines of outbox.ndjson after the cursor in mirror.cursor.json. Each event is sent as
  one JSON POST: {"source":"longhaul","session":"<session>","event":{...}}. The cursor moves only
  after a 2xx answer, and sending stops at the first failure so order is kept and the next call retries.
  Delivery is at least once: an event can arrive twice if the endpoint answers after a failure.
  Failures are appended to mirror.log. The mirror never writes any other run file.
  Values of keys named like token, secret, password or key are replaced with [redacted] before sending.

UNVERIFIED: the payload shape above is a generic guess. No dashboard has been tested against it.
Only http and https endpoints are accepted.
Exit codes: 0 ok (including logged send failures), 1 failed check (--strict), 2 usage error.
`;

function parseArgs(argv) {
  const a = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const t = argv[i];
    if (t.startsWith('--')) {
      const next = argv[i + 1];
      if (next !== undefined && !next.startsWith('--')) { a[t.slice(2)] = next; i++; } else a[t.slice(2)] = true;
    } else a._.push(t);
  }
  return a;
}

const KEYWORDS = 'token|secret|passw(?:or)?d|credential|api[-_]?key|private[-_]?key|access[-_]?key';
const SECRET_KEY = new RegExp('(' + KEYWORDS + '|(?:^|[^a-z])key(?:$|[^a-z]))', 'i');
export function redactDeep(v) {
  if (typeof v === 'string') return v.replace(/\b(Bearer|Basic)\s+[A-Za-z0-9._~+/=-]{8,}/g, '$1 [redacted]').replace(/\bsk-[A-Za-z0-9_-]{16,}/g, '[redacted]').replace(/\bgh[pousr]_[A-Za-z0-9]{20,}/g, '[redacted]');
  if (Array.isArray(v)) return v.map(redactDeep);
  if (v && typeof v === 'object') {
    const o = {};
    for (const [k, val] of Object.entries(v)) o[k] = SECRET_KEY.test(k) && (typeof val === 'string' || typeof val === 'number') ? '[redacted]' : redactDeep(val);
    return o;
  }
  return v;
}

function readJson(p, fb) { try { return JSON.parse(fs.readFileSync(p, 'utf8').replace(/^﻿/, '')); } catch { return fb; } }
function logLine(run, msg) { try { fs.appendFileSync(path.join(run, 'mirror.log'), `${new Date().toISOString()} ${msg}\n`); } catch { /* never block */ } }
function writeAtomic(p, text) { const t = p + '.tmp-' + process.pid; fs.writeFileSync(t, text); fs.renameSync(t, p); }

export async function mirror({ run, endpoint, dryRun = false, authEnv, limit = 200, timeoutMs = 5000, env = process.env, fetchImpl = globalThis.fetch }) {
  const state = readJson(path.join(run, 'state.json'), {});
  const outbox = path.join(run, 'outbox.ndjson');
  const cursorFile = path.join(run, 'mirror.cursor.json');
  const cursor = readJson(cursorFile, { lines: 0 });
  let text = '';
  try { text = fs.readFileSync(outbox, 'utf8'); } catch { return { sent: 0, failed: 0, pending: 0, note: 'no outbox.ndjson yet' }; }
  const lines = text.split(/\r?\n/).filter((l) => l.trim());
  const todo = lines.slice(cursor.lines, cursor.lines + limit);
  const pending = lines.length - cursor.lines;
  const headers = { 'content-type': 'application/json' };
  if (authEnv) {
    const val = env[authEnv];
    if (!val) { logLine(run, `auth env ${authEnv} is not set, sending without auth`); } else headers.authorization = 'Bearer ' + val;
  }
  let sent = 0, failed = 0;
  let done = cursor.lines;
  for (const line of todo) {
    let ev;
    try { ev = JSON.parse(line); } catch { done++; logLine(run, 'skipped a line that is not JSON'); continue; }
    const body = JSON.stringify({ source: 'longhaul', session: state.session || path.basename(run), event: redactDeep(ev) });
    if (dryRun) { process.stdout.write(`would POST ${endpoint || '(no endpoint)'} ${body}\n`); sent++; done++; continue; }
    try {
      const ctl = new AbortController();
      const timer = setTimeout(() => ctl.abort(), timeoutMs);
      const res = await fetchImpl(endpoint, { method: 'POST', headers, body, signal: ctl.signal });
      clearTimeout(timer);
      if (res.status >= 200 && res.status < 300) { sent++; done++; } else { failed++; logLine(run, `endpoint answered ${res.status}, will retry from line ${done + 1}`); break; }
    } catch (e) {
      failed++;
      logLine(run, `send failed (${e && e.name ? e.name : 'error'}), will retry from line ${done + 1}`);
      break;
    }
  }
  if (!dryRun && done !== cursor.lines) { try { writeAtomic(cursorFile, JSON.stringify({ lines: done, updated: new Date().toISOString() }) + '\n'); } catch { /* never block */ } }
  return { sent, failed, pending: pending - sent };
}

export async function main(argv, env = process.env) {
  const args = parseArgs(argv);
  if (args.help) { process.stdout.write(HELP); return 0; }
  const run = args.run ? path.resolve(String(args.run)) : env.LONGHAUL_RUN ? path.resolve(env.LONGHAUL_RUN) : args.repo && args.session ? path.join(env.LONGHAUL_HOME || path.join(os.homedir(), '.longhaul'), String(args.repo), String(args.session)) : null;
  if (!run) { process.stderr.write('Need --run <dir>, env LONGHAUL_RUN, or --repo and --session.\n'); return 2; }
  if (!fs.existsSync(run)) { process.stderr.write('Run directory not found: ' + run + '\n'); return 2; }
  const state = readJson(path.join(run, 'state.json'), {});
  const endpoint = args.endpoint && args.endpoint !== true ? String(args.endpoint) : env.LONGHAUL_MIRROR_URL || (state.dashboard && state.dashboard.endpoint) || '';
  if (!endpoint && !args['dry-run']) { process.stderr.write('No endpoint. Use --endpoint, LONGHAUL_MIRROR_URL, or state.json dashboard.endpoint.\n'); return 2; }
  if (endpoint && !/^https?:\/\//i.test(endpoint)) { process.stderr.write('Only http and https endpoints are accepted.\n'); return 2; }
  if (state.dashboard && state.dashboard.enabled === false && !args['dry-run'] && !args.force) {
    process.stdout.write('Dashboard is disabled in state.json. Nothing sent. Use --dry-run to preview.\n');
    return 0;
  }
  const r = await mirror({ run, endpoint, dryRun: !!args['dry-run'], authEnv: args['auth-env'] && args['auth-env'] !== true ? String(args['auth-env']) : undefined, limit: Number(args.limit || 200), timeoutMs: Number(args.timeout || 5000), env });
  process.stdout.write(`sent ${r.sent}, failed ${r.failed}, pending ${r.pending}${r.note ? ' (' + r.note + ')' : ''}${args['dry-run'] ? ' (dry run, nothing sent)' : ''}\n`);
  return args.strict && r.failed ? 1 : 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then((c) => { process.exitCode = c; }, (e) => { try { process.stderr.write('mirror error (not blocking): ' + (e && e.message) + '\n'); } catch { /* ignore */ } process.exitCode = 0; });
}
