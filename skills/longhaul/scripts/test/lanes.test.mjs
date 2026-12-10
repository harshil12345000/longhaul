import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { validateRubric, computeComposite, validateJudge } from '../lanes.mjs';

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'lanes.mjs');

function tmp(p) { return fs.mkdtempSync(path.join(os.tmpdir(), p)); }
function write(file, text) { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); }
function lanes(run, args, env = {}) {
  const r = spawnSync(process.execPath, [SCRIPT, ...args, '--run', run], { encoding: 'utf8', env: { ...process.env, ...env } });
  return { status: r.status, out: r.stdout, err: r.stderr };
}
const RUBRIC = { version: 1, scale: 10, bar: 8, criteria: [{ id: 'layout', weight: 0.6 }, { id: 'taste', weight: 0.4 }], gates: [{ id: 'detector' }] };
function judge(scores, extra = {}) { return { scores, gates: { detector: 0 }, render_ok: true, must_fix: [], judge: { model: 'opus', family: 'claude' }, ...extra }; }

function setup(opts = {}) {
  const run = tmp('lh-lanes-');
  const src = tmp('lh-src-');
  write(path.join(src, 'rubric.json'), JSON.stringify(opts.rubric || RUBRIC));
  write(path.join(src, 'brief.md'), '# Brief\nA landing page.\n');
  write(path.join(src, 'taste.md'), '# Taste\nquiet\n');
  const args = ['init', '--lanes', String(opts.lanes || 3), '--rubric', path.join(src, 'rubric.json'), '--brief', path.join(src, 'brief.md'), '--taste', path.join(src, 'taste.md')];
  if (opts.maxRounds) args.push('--max-rounds', String(opts.maxRounds));
  if (opts.capMinutes) args.push('--cap-minutes', String(opts.capMinutes));
  const r = lanes(run, args, opts.env);
  assert.equal(r.status, 0, r.out + r.err);
  return { run, src, ld: path.join(run, 'lanes') };
}
function jf(dir, name, obj) { const p = path.join(dir, name); write(p, JSON.stringify(obj)); return p; }

test('pure functions: rubric validation, composite, judge validation', () => {
  assert.deepEqual(validateRubric(RUBRIC), []);
  assert.ok(validateRubric({ criteria: [] }).length);
  assert.ok(validateRubric({ criteria: [{ id: 'a', weight: 1 }, { id: 'a', weight: 1 }] }).some((e) => /duplicate/.test(e)));
  assert.equal(computeComposite(RUBRIC, { layout: 9, taste: 6 }), 7.8);
  assert.equal(computeComposite({ criteria: [{ id: 'a', weight: 2 }, { id: 'b', weight: 2 }] }, { a: 10, b: 5 }), 7.5);
  const { errs, clean } = validateJudge(RUBRIC, judge({ layout: 9, taste: 6 }, { must_fix: [{ viewport: 390, selector: '.x', issue: 'clipped', severity: 'blocker' }, { issue: 'vague, improve overall feel' }] }));
  assert.deepEqual(errs, []);
  assert.equal(clean.must_fix.length, 1);
  assert.equal(clean.dropped_findings, 1);
  assert.ok(validateJudge(RUBRIC, judge({ layout: 11, taste: 6 })).errs.length);
  assert.ok(validateJudge(RUBRIC, judge({ layout: 5 })).errs.length);
  assert.ok(validateJudge(RUBRIC, { scores: { layout: 5, taste: 5 } }).errs.some((e) => /gate/.test(e)));
});

test('init creates lanes, frozen inputs with hashes, board, folders; re-init and bad input fail', () => {
  const { run, ld, src } = setup();
  for (const d of ['lane-a/out', 'lane-b/rounds', 'lane-c/inputs', 'inputs', 'inbox/done', 'handoff', 'compare/blind']) assert.ok(fs.existsSync(path.join(ld, d)), d);
  assert.ok(!fs.existsSync(path.join(ld, 'lane-d')));
  const lock = JSON.parse(fs.readFileSync(path.join(ld, 'inputs', 'inputs.lock.json'), 'utf8'));
  assert.match(lock.files['rubric.json'], /^[0-9a-f]{64}$/);
  assert.ok(fs.existsSync(path.join(ld, 'lane-a', 'inputs', 'taste.md')));
  const board = fs.readFileSync(path.join(ld, 'board.ndjson'), 'utf8').trim().split('\n').map((l) => JSON.parse(l));
  assert.equal(board[0].type, 'init');
  assert.equal(board[0].seq, 1);
  assert.ok(fs.existsSync(path.join(ld, 'STATUS.md')));
  assert.equal(lanes(run, ['init', '--lanes', '2', '--rubric', path.join(src, 'rubric.json')]).status, 1);
  assert.equal(lanes(tmp('lh-x-'), ['init', '--lanes', '5', '--rubric', path.join(src, 'rubric.json')]).status, 2);
  assert.equal(lanes(tmp('lh-x-'), ['init', '--lanes', '2']).status, 2);
  write(path.join(src, 'bad.json'), JSON.stringify({ criteria: [{ id: 'a', weight: 0 }] }));
  assert.equal(lanes(tmp('lh-x-'), ['init', '--lanes', '2', '--rubric', path.join(src, 'bad.json')]).status, 1);
  assert.equal(lanes(run, ['bogus']).status, 2);
  assert.equal(lanes(run, ['--help']).status, 0);
});

test('score computes the composite in code, applies the bar, rejects malformed and duplicate scores', () => {
  const { run, ld, src } = setup();
  assert.equal(lanes(run, ['round', 'start', 'a']).status, 0);
  assert.equal(lanes(run, ['round', 'end', 'a']).status, 0);
  const bad = jf(src, 'bad-judge.json', { scores: { layout: 9 } });
  const rb = lanes(run, ['score', 'a', '--file', bad]);
  assert.equal(rb.status, 1);
  assert.match(rb.out, /rejected/);
  const good = jf(src, 'j1.json', judge({ layout: 9, taste: 6 }, { must_fix: [{ viewport: 390, selector: '.hero', issue: 'overflow', severity: 'major' }, { issue: 'no selector' }] }));
  const r = lanes(run, ['score', 'a', '--file', good]);
  assert.equal(r.status, 0, r.out + r.err);
  assert.match(r.out, /composite 7\.8 of 10 \(bar 8\)/);
  assert.match(r.out, /dropped 1 finding/);
  const res = JSON.parse(fs.readFileSync(path.join(ld, 'lane-a', 'result.json'), 'utf8'));
  assert.equal(res.best.composite, 7.8);
  assert.equal(res.stop_reason, null);
  assert.ok(fs.existsSync(path.join(ld, 'lane-a', 'rounds', 'r1', 'must-fix.md')));
  assert.equal(lanes(run, ['score', 'a', '--file', good]).status, 1, 'already scored');
  // round 2 reaches the bar
  assert.equal(lanes(run, ['round', 'start', 'a']).status, 0);
  assert.equal(lanes(run, ['round', 'end', 'a']).status, 0);
  const hi = lanes(run, ['score', 'a', '--file', jf(src, 'j2.json', judge({ layout: 9, taste: 8 }))]);
  assert.match(hi.out, /stop: score>=bar/);
  assert.equal(JSON.parse(fs.readFileSync(path.join(ld, 'lane-a', 'result.json'), 'utf8')).stop_reason, 'score>=bar');
});

test('a failed gate blocks score>=bar, a failed render scores zero and stops', () => {
  const { run, src } = setup();
  lanes(run, ['round', 'start', 'a']); lanes(run, ['round', 'end', 'a']);
  const g = lanes(run, ['score', 'a', '--file', jf(src, 'g.json', judge({ layout: 10, taste: 10 }, { gates: { detector: 1 } }))]);
  assert.match(g.out, /gates FAILED/);
  assert.ok(!/stop: score>=bar/.test(g.out));
  lanes(run, ['round', 'start', 'b']); lanes(run, ['round', 'end', 'b', '--render-ok', 'false']);
  const r = lanes(run, ['score', 'b', '--file', jf(src, 'r.json', judge({ layout: 10, taste: 10 }))]);
  assert.match(r.out, /composite 0 /);
  assert.match(r.out, /stop: render\.ok==false/);
});

test('round cap, hard cap of three, STOP file and per lane STOP', () => {
  const { run, ld } = setup({ maxRounds: 2 });
  for (let i = 0; i < 2; i++) { assert.equal(lanes(run, ['round', 'start', 'a']).status, 0); assert.equal(lanes(run, ['round', 'end', 'a']).status, 0); }
  const third = lanes(run, ['round', 'start', 'a']);
  assert.equal(third.status, 1);
  assert.match(third.out, /stop: rounds==cap/);
  write(path.join(ld, 'STOP-b'), 'stop');
  assert.match(lanes(run, ['round', 'start', 'b']).out, /stop: human\.stop/);
  assert.equal(lanes(run, ['round', 'start', 'c']).status, 0, 'only lane b is stopped');
  lanes(run, ['round', 'end', 'c']);
  write(path.join(ld, 'STOP'), 'stop');
  assert.match(lanes(run, ['round', 'start', 'c']).out, /stop: human\.stop/);
  const big = setup({ maxRounds: 9 });
  const cfg = JSON.parse(fs.readFileSync(path.join(big.ld, 'config.json'), 'utf8'));
  assert.equal(cfg.max_rounds, 3);
});

test('time cap stops lanes and drops a lane near the cap', () => {
  const { run, ld } = setup({ capMinutes: 100 });
  const cfg = JSON.parse(fs.readFileSync(path.join(ld, 'config.json'), 'utf8'));
  const t = (min) => new Date(Date.parse(cfg.created) + min * 60000).toISOString();
  const near = lanes(run, ['round', 'start', 'a'], { LONGHAUL_NOW: t(85) });
  assert.equal(near.status, 0);
  const cfg2 = JSON.parse(fs.readFileSync(path.join(ld, 'config.json'), 'utf8'));
  assert.equal(cfg2.dropped.length, 1, 'one lane dropped to reach two lanes');
  assert.notEqual(cfg2.dropped[0], 'a');
  lanes(run, ['round', 'end', 'a'], { LONGHAUL_NOW: t(86) });
  const over = lanes(run, ['round', 'start', 'a'], { LONGHAUL_NOW: t(101) });
  assert.equal(over.status, 1);
  assert.match(over.out, /stop: budget/);
  const dropped = cfg2.dropped[0];
  assert.equal(lanes(run, ['round', 'start', dropped], { LONGHAUL_NOW: t(90) }).status, 1);
});

test('guard: writes inside the lane pass, writes outside fail the pass', () => {
  const { run, ld } = setup();
  lanes(run, ['round', 'start', 'a']);
  write(path.join(ld, 'lane-a', 'out', 'index.html'), '<h1>ok</h1>');
  write(path.join(ld, 'lane-a', 'rounds', 'r1', 'shot-390.png'), 'png');
  const ok = lanes(run, ['round', 'end', 'a']);
  assert.equal(ok.status, 0, ok.out);

  lanes(run, ['round', 'start', 'b']);
  write(path.join(ld, 'lane-b', 'out', 'index.html'), 'b');
  write(path.join(ld, 'stray.txt'), 'outside the lane');
  const bad = lanes(run, ['round', 'end', 'b']);
  assert.equal(bad.status, 1);
  assert.match(bad.out, /guard failed/);
  assert.match(bad.out, /stray\.txt/);
  const events = fs.readFileSync(path.join(ld, 'board.ndjson'), 'utf8');
  assert.match(events, /guard_violation/);
});

test('guard: writing into another idle lane, into inputs, or into the watched repo is caught; parallel own writes are fine', () => {
  const { run, ld } = setup();
  const watch = tmp('lh-watch-');
  write(path.join(watch, 'src.js'), 'x');
  lanes(run, ['round', 'start', 'a', '--watch', watch]);
  write(path.join(ld, 'lane-c', 'out', 'sneaky.html'), 'a wrote into c');
  write(path.join(watch, 'src.js'), 'changed by lane a');
  const r = lanes(run, ['round', 'end', 'a']);
  assert.equal(r.status, 1);
  assert.match(r.out, /lane-c/);
  assert.match(r.out, /src\.js/);

  // parallel passes writing only their own folders do not trip each other
  lanes(run, ['round', 'start', 'b']);
  lanes(run, ['round', 'start', 'c']);
  write(path.join(ld, 'lane-b', 'out', 'x.html'), 'b');
  write(path.join(ld, 'lane-c', 'out', 'y.html'), 'c');
  assert.equal(lanes(run, ['round', 'end', 'b']).status, 0);
  assert.equal(lanes(run, ['round', 'end', 'c']).status, 0);

  // editing the lane's own frozen input copy fails the pass
  const { run: run2, ld: ld2 } = setup();
  lanes(run2, ['round', 'start', 'a']);
  const rub = path.join(ld2, 'lane-a', 'inputs', 'rubric.json');
  fs.chmodSync(rub, 0o666);
  fs.writeFileSync(rub, JSON.stringify({ ...RUBRIC, bar: 1 }));
  const r2 = lanes(run2, ['round', 'end', 'a']);
  assert.equal(r2.status, 1);
  assert.match(r2.out, /inputs\/rubric\.json/);
  // and the tampered input blocks the next start and scoring
  assert.equal(lanes(run2, ['round', 'start', 'b']).status, 1);
});

test('inbox: steer notes are copied at start and consumed after the pass', () => {
  const { run, ld } = setup();
  write(path.join(ld, 'inbox', 'steer-a.md'), 'Make the hero calmer.');
  write(path.join(ld, 'inbox', 'steer-all.md'), 'Use the shared tokens only.');
  const s = lanes(run, ['round', 'start', 'a']);
  assert.match(s.out, /2 steer notes/);
  const copied = fs.readFileSync(path.join(ld, 'lane-a', 'rounds', 'r1', 'steer.md'), 'utf8');
  assert.match(copied, /Make the hero calmer/);
  assert.match(copied, /shared tokens/);
  assert.ok(fs.existsSync(path.join(ld, 'inbox', 'steer-a.md')), 'not consumed before the pass ends');
  lanes(run, ['round', 'end', 'a']);
  assert.ok(!fs.existsSync(path.join(ld, 'inbox', 'steer-a.md')));
  assert.ok(!fs.existsSync(path.join(ld, 'inbox', 'steer-all.md')));
  const done = fs.readdirSync(path.join(ld, 'inbox', 'done'));
  assert.equal(done.length, 2);
  assert.ok(done.some((f) => /steer-a\.md$/.test(f)));
});

test('status writes STATUS.md and json; board filters and accepts only whitelisted hand events', () => {
  const { run, ld, src } = setup();
  lanes(run, ['round', 'start', 'a']); lanes(run, ['round', 'end', 'a']);
  lanes(run, ['score', 'a', '--file', jf(src, 'j.json', judge({ layout: 6, taste: 6 }))]);
  lanes(run, ['round', 'start', 'a']); lanes(run, ['round', 'end', 'a']);
  const rg = lanes(run, ['score', 'a', '--file', jf(src, 'j2.json', judge({ layout: 5, taste: 5 }))]);
  assert.match(rg.out, /regression/);
  const st = JSON.parse(lanes(run, ['status', '--json']).out);
  assert.equal(st.lanes[0].trend, 'down');
  assert.equal(st.lanes[0].best, 6);
  assert.match(fs.readFileSync(path.join(ld, 'STATUS.md'), 'utf8'), /\| a \| stopped \| 2 of 2 \| 6 \| 5 \| down \| rounds==cap regression \|/);
  const tail = lanes(run, ['board', '--lane', 'a', '--type', 'score']).out.trim().split('\n');
  assert.equal(tail.length, 2);
  assert.equal(lanes(run, ['board', '--add', JSON.stringify({ type: 'taste-request', lane: 'b', text: 'need a serif' })]).status, 0);
  assert.equal(lanes(run, ['board', '--add', JSON.stringify({ type: 'score', lane: 'b' })]).status, 2);
  const seqs = fs.readFileSync(path.join(ld, 'board.ndjson'), 'utf8').trim().split('\n').map((l) => JSON.parse(l).seq);
  assert.deepEqual(seqs, seqs.map((_, i) => i + 1));
});

test('result.json edited outside lanes.mjs is detected', () => {
  const { run, ld, src } = setup();
  lanes(run, ['round', 'start', 'a']); lanes(run, ['round', 'end', 'a']);
  lanes(run, ['score', 'a', '--file', jf(src, 'j.json', judge({ layout: 6, taste: 6 }))]);
  const p = path.join(ld, 'lane-a', 'result.json');
  const res = JSON.parse(fs.readFileSync(p, 'utf8'));
  res.best.composite = 10;
  fs.writeFileSync(p, JSON.stringify(res));
  const f = lanes(run, ['finish']);
  assert.equal(f.status, 1);
  assert.match(f.err, /changed outside lanes\.mjs/);
});

test('finish picks the winner by wins, then clean, then composite; ties go to a person; handoff is written', () => {
  const { run, ld, src } = setup({ lanes: 2 });
  for (const l of ['a', 'b']) { lanes(run, ['round', 'start', l]); write(path.join(ld, 'lane-' + l, 'out', 'index.html'), '<p>' + l + '</p>'); lanes(run, ['round', 'end', l]); }
  lanes(run, ['score', 'a', '--file', jf(src, 'ja.json', judge({ layout: 7, taste: 7 }))]);
  lanes(run, ['score', 'b', '--file', jf(src, 'jb.json', judge({ layout: 8, taste: 8 }))]);
  const f = lanes(run, ['finish']);
  assert.equal(f.status, 0, f.out + f.err);
  assert.match(f.out, /winner: lane b/);
  assert.equal(fs.readFileSync(path.join(ld, 'handoff', 'winner', 'index.html'), 'utf8'), '<p>b</p>');
  assert.ok(fs.existsSync(path.join(ld, 'handoff', 'TASTE.md')));
  assert.equal(JSON.parse(fs.readFileSync(path.join(ld, 'handoff', 'HANDOFF.json'), 'utf8')).winner, 'b');
  // pairwise wins beat a higher composite
  write(path.join(ld, 'compare', 'blind', 'pair-1111', 'winner.json'), JSON.stringify({ pair: 'pair-1111', winner_lane: 'a' }));
  assert.match(lanes(run, ['finish']).out, /winner: lane a/);
  // merged result worse than the winner keeps the winner untouched
  const m = lanes(run, ['finish', '--merged-composite', '5']);
  assert.match(m.out, /keeps the winner untouched/);
  assert.equal(JSON.parse(fs.readFileSync(path.join(ld, 'handoff', 'HANDOFF.json'), 'utf8')).policy, 'keep_winner_untouched');
  assert.equal(lanes(run, ['finish', '--winner', 'b']).status, 0);
  assert.equal(JSON.parse(fs.readFileSync(path.join(ld, 'handoff', 'HANDOFF.json'), 'utf8')).chosen_by_person, true);
});

test('finish with an exact tie asks a person', () => {
  const { run, ld, src } = setup({ lanes: 2 });
  for (const l of ['a', 'b']) { lanes(run, ['round', 'start', l]); lanes(run, ['round', 'end', l]); lanes(run, ['score', l, '--file', jf(src, 'j' + l + '.json', judge({ layout: 7, taste: 7 }))]); }
  const f = lanes(run, ['finish']);
  assert.equal(f.status, 0);
  assert.match(f.out, /tie between/);
  assert.ok(fs.existsSync(path.join(ld, 'handoff', 'DECISION_NEEDED.md')));
  assert.equal(lanes(run, ['finish', '--winner', 'z']).status, 2);
});

// ---------- judge-pack (kept here because it feeds lanes.mjs finish) ----------

const JP = path.join(path.dirname(SCRIPT), 'judge-pack.mjs');
function jp(run, args) {
  const r = spawnSync(process.execPath, [JP, ...args, '--run', run], { encoding: 'utf8' });
  return { status: r.status, out: r.stdout, err: r.stderr };
}

test('judge-pack pack: neutral labels, stripped metadata, private label map, random sides', () => {
  const { run, ld } = setup({ lanes: 2 });
  write(path.join(ld, 'lane-a', 'out', 'index.html'), '<!-- made by lane-a model -->\n<meta name="generator" content="x"><link rel="stylesheet" href="styles/main.css"><h1>Hello from Lane A</h1>');
  write(path.join(ld, 'lane-a', 'out', 'styles', 'main.css'), '/* lane-a secret comment */ h1{color:red}');
  write(path.join(ld, 'lane-b', 'out', 'index.html'), '<h1>B</h1>');
  const r = jp(run, ['pack', '--seed', '7']);
  assert.equal(r.status, 0, r.out + r.err);
  const priv = JSON.parse(fs.readFileSync(path.join(run, 'judge-private', 'labels.json'), 'utf8'));
  const ids = Object.keys(priv.pairs);
  assert.equal(ids.length, 1);
  assert.match(ids[0], /^pair-[0-9a-f]{4}$/);
  const base = path.join(ld, 'compare', 'blind', ids[0]);
  const aSide = priv.pairs[ids[0]].X === 'a' ? 'X' : 'Y';
  const html = fs.readFileSync(path.join(base, aSide, 'index.html'), 'utf8');
  assert.ok(!/made by|generator|lane-a/i.test(html), html);
  assert.match(html, /Hello from candidate/i);
  assert.match(html, /asset-01\.css/);
  const css = fs.readFileSync(path.join(base, aSide, 'asset-01.css'), 'utf8');
  assert.ok(!/secret comment/.test(css));
  assert.ok(fs.existsSync(path.join(base, 'brief-order1.md')) && fs.existsSync(path.join(base, 'brief-order2.md')));
  assert.ok(!fs.existsSync(path.join(base, 'labels.json')));
  // the same seed gives the same sides, a second pack call does not duplicate pairs
  assert.match(jp(run, ['pack', '--seed', '7']).out, /already packed/);
  // sides are not always the same lane across many seeds
  const firsts = new Set();
  for (let s = 1; s <= 12; s++) { const t = setup({ lanes: 2 }); write(path.join(t.ld, 'lane-a', 'out', 'index.html'), 'a'); write(path.join(t.ld, 'lane-b', 'out', 'index.html'), 'b'); jp(t.run, ['pack', '--seed', String(s)]); const p = JSON.parse(fs.readFileSync(path.join(t.run, 'judge-private', 'labels.json'), 'utf8')); firsts.add(Object.values(p.pairs)[0].X); }
  assert.equal(firsts.size, 2);
});

test('judge-pack validate and decide: both orders must agree, else tie; feeds finish', () => {
  const { run, ld, src } = setup({ lanes: 2 });
  for (const l of ['a', 'b']) { write(path.join(ld, 'lane-' + l, 'out', 'index.html'), l); lanes(run, ['round', 'start', l]); lanes(run, ['round', 'end', l]); lanes(run, ['score', l, '--file', jf(src, 'j' + l + '.json', judge({ layout: l === 'a' ? 9 : 7, taste: l === 'a' ? 9 : 7 }))]); }
  jp(run, ['pack', '--seed', '3']);
  const priv = JSON.parse(fs.readFileSync(path.join(run, 'judge-private', 'labels.json'), 'utf8'));
  const id = Object.keys(priv.pairs)[0];
  const dir = path.join(ld, 'compare', 'blind', id);
  const j = (order, winner, family) => ({ pair: id, order, winner, confidence: 'med', findings: [{ side: 'X', severity: 'major', viewport: 390, selector: '.hero', issue: 'clipped', fix: 'wrap' }, { side: 'Y', severity: 'minor', issue: 'no selector or viewport' }], judge: { model: 'm', family } });
  // malformed is a fail
  const badFile = jf(src, 'bad.json', { pair: id, winner: 'maybe' });
  assert.equal(jp(run, ['validate', badFile]).status, 1);
  const okFile = jf(src, 'ok.json', j('XY', 'X', 'one'));
  const v = jp(run, ['validate', okFile]);
  assert.equal(v.status, 0);
  assert.match(v.out, /1 finding\(s\) kept, 1 dropped/);
  // agree: lane that was X wins
  write(path.join(dir, 'judge-1.json'), JSON.stringify(j('XY', 'X', 'one')));
  write(path.join(dir, 'judge-2.json'), JSON.stringify(j('YX', 'X', 'two')));
  const d1 = jp(run, ['decide', '--pair', id]);
  assert.equal(d1.status, 0, d1.out + d1.err);
  const w1 = JSON.parse(fs.readFileSync(path.join(dir, 'winner.json'), 'utf8'));
  assert.equal(w1.winner_lane, priv.pairs[id].X);
  assert.equal(w1.tie, false);
  // disagree: tie and a third call is suggested
  write(path.join(dir, 'judge-2.json'), JSON.stringify(j('YX', 'Y', 'one')));
  const d2 = jp(run, ['decide', '--pair', id]);
  assert.match(d2.out, /tie/);
  assert.match(d2.out, /third call/);
  assert.match(d2.out, /share a model family/);
  assert.equal(JSON.parse(fs.readFileSync(path.join(dir, 'winner.json'), 'utf8')).winner_lane, null);
  // two outputs for the same order are rejected
  write(path.join(dir, 'judge-2.json'), JSON.stringify(j('XY', 'X', 'two')));
  assert.equal(jp(run, ['decide', '--pair', id]).status, 1);
  // pairwise result feeds finish: lane b wins the pair although a scored higher
  write(path.join(dir, 'judge-1.json'), JSON.stringify(j('XY', priv.pairs[id].X === 'b' ? 'X' : 'Y', 'one')));
  write(path.join(dir, 'judge-2.json'), JSON.stringify(j('YX', priv.pairs[id].X === 'b' ? 'X' : 'Y', 'two')));
  assert.equal(jp(run, ['decide', '--all']).status, 0);
  assert.match(lanes(run, ['finish']).out, /winner: lane b/);
  assert.equal(jp(run, ['decide']).status, 2);
  assert.equal(jp(run, ['--help']).status, 0);
});
