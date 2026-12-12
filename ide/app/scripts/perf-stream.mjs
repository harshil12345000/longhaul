// Streaming smoothness oracle. Serves the built app (dist/) like verify-ui.mjs does, opens the chat view with the mock
// scenario `?mock=stream-perf` (the chat mock then streams 20000 tokens at about 150 per second), and measures
// the whole stream in a headless Edge:
//   - long frames: requestAnimationFrame gaps over 50 ms, and PerformanceObserver "long-animation-frame" entries,
//     both as a share of all frames (the worse of the two counts),
//   - DOM node count: live nodes of every kind (elements and text) walked in the document once a second; the CDP "Nodes"
//     metric and the element count are written too, but CDP counts detached nodes that are not yet collected.
//   - JS heap, from a forced garbage collection (CDP HeapProfiler.collectGarbage) at the start and at the end.
//
//   node ide/app/scripts/perf-stream.mjs [--dist dist] [--no-build] [--scenario stream-perf] [--view chat]
//        [--size 1440x900] [--timeout 400] [--min-seconds 20] [--out <json>]
//   node ide/app/scripts/perf-stream.mjs --selftest
//
// It fails (exit 1) if more than 1 percent of the frames exceed 50 ms, the DOM node count passes 5000 at any sample, or
// the heap grows by more than 60 MB between the start and the end of the stream, or if the scenario did not visibly stream.
//
// BOUNDS: the four numbers below are PLACEHOLDERS set at five times an expected quiet measurement (a smooth stream
// should show about 0.2 percent long frames, about 1000 DOM nodes and about 12 MB of heap growth). They are generous
// on purpose and must be CALIBRATED on the first real run: read ide/reports/perf-stream.json, then replace each
// bound with five times the measured quiet number and write the measured number here in this comment.
//
// What the chat mock must provide:
//   * `?mock=stream-perf#chat` starts streaming by itself and keeps `[data-testid="chat-list"]` in the DOM;
//   * when the last token has been delivered it sets `window.__longhaulStreamDone = true`. Without that flag the script
//     treats the stream as finished when the text in chat-list stops growing for 5 seconds.
//
// Exit codes: 0 within bounds (or selftest ok), 1 a bound broken or no stream seen, 2 could not run (usage, no dist,
// build failed, Edge missing).
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { chromium } from "playwright-core";

const here = path.dirname(fileURLToPath(import.meta.url));
const appDir = path.resolve(here, "..");
const longhaulRoot = path.resolve(appDir, "..");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export const BOUNDS = { longFramePercent: 1, longFrameMs: 50, domNodes: 5000, heapGrowthMb: 60 };
const LIST = '[data-testid="chat-list"]';

// ------------------------------------------------------------------------------------------------ arguments
const OPTIONS = {
  selftest: { type: "boolean" }, help: { type: "boolean" }, dist: { type: "string" }, "no-build": { type: "boolean" }, scenario: { type: "string" },
  view: { type: "string" }, size: { type: "string" }, timeout: { type: "string" }, "min-seconds": { type: "string" }, out: { type: "string" },
};
const USAGE = "usage: node perf-stream.mjs [--dist dist] [--no-build] [--scenario stream-perf] [--view chat] [--size 1440x900] [--timeout 400] [--min-seconds 20] [--out <json>] | --selftest";
function usageError(msg) { console.error(`perf-stream: ${msg}\n${USAGE}`); process.exit(2); }

function readConfig(argv) {
  let v;
  try { v = parseArgs({ args: argv, options: OPTIONS, strict: true, allowPositionals: false }).values; } catch (e) { usageError(e.message); }
  const num = (k, d, min, max) => { if (v[k] === undefined) return d; const n = Number(v[k]); if (!Number.isFinite(n) || n < min || n > max) usageError(`--${k} must be a number from ${min} to ${max}`); return n; };
  const size = (v.size ?? "1440x900").match(/^(\d{3,4})x(\d{3,4})$/);
  if (!size) usageError("--size must look like 1440x900");
  const scenario = v.scenario ?? "stream-perf";
  if (!/^[a-z0-9-]+$/i.test(scenario)) usageError("--scenario may only hold letters, digits and dashes");
  const view = v.view ?? "chat";
  if (!/^[a-z0-9-]+$/i.test(view)) usageError("--view may only hold letters, digits and dashes");
  const distName = v.dist ?? "dist";
  return {
    selftest: !!v.selftest, help: !!v.help, distName, dist: path.resolve(appDir, distName), noBuild: !!v["no-build"], scenario, view,
    width: Number(size[1]), height: Number(size[2]), timeoutS: num("timeout", 400, 10, 3600), minSeconds: num("min-seconds", 20, 1, 3600),
    out: path.resolve(v.out ?? path.join(longhaulRoot, "reports", "perf-stream.json")),
  };
}

// ------------------------------------------------------------------------------------------------ static server (same as verify-ui.mjs)
const MIME = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".woff2": "font/woff2", ".woff": "font/woff", ".json": "application/json" };
async function serve(dist) {
  const server = http.createServer((req, res) => {
    const p = decodeURIComponent((req.url || "/").split("?")[0]);
    let f = path.join(dist, p);
    if (!f.startsWith(dist) || !fs.existsSync(f) || fs.statSync(f).isDirectory()) f = path.join(dist, "index.html");
    res.writeHead(200, { "content-type": MIME[path.extname(f)] || "application/octet-stream" });
    fs.createReadStream(f).pipe(res);
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return { server, base: `http://127.0.0.1:${server.address().port}/` };
}

// ------------------------------------------------------------------------------------------------ in page harness
// Installed AFTER the chat list is visible, so page load and start up work are not counted as streaming.
const HARNESS = `(() => {
  const H = (window.__perfHarness = { gaps: [], last: 0, stop: false, loaf: 0, loafMax: 0, loafSupported: false, longtasks: 0 });
  const tick = (t) => { if (H.stop) return; if (H.last) H.gaps.push(t - H.last); H.last = t; requestAnimationFrame(tick); };
  requestAnimationFrame(tick);
  try { new PerformanceObserver((l) => { for (const e of l.getEntries()) { H.loaf++; if (e.duration > H.loafMax) H.loafMax = e.duration; } }).observe({ type: "long-animation-frame" }); H.loafSupported = true; } catch (e) {}
  try { new PerformanceObserver((l) => { H.longtasks += l.getEntries().length; }).observe({ type: "longtask" }); } catch (e) {}
})()`;

const pct = (sorted, q) => (sorted.length ? sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] : 0);

/**
 * Measures one stream in `page`. `cdp` is a CDP session of the same page. Returns the raw numbers; `evaluate` judges them.
 * Finished = window.__longhaulStreamDone is true, or the list text stopped growing for 5 s (after at least `minSeconds`).
 * Gives up early when the list has not grown at all after `noStreamS` seconds (the scenario is not streaming).
 */
export async function measureStream(page, cdp, { timeoutS = 400, minSeconds = 20, noStreamS = 10, listSelector = LIST, log = () => {} } = {}) {
  await cdp.send("Performance.enable");
  await cdp.send("HeapProfiler.enable");
  const metric = async () => { const { metrics } = await cdp.send("Performance.getMetrics"); const m = Object.fromEntries(metrics.map((x) => [x.name, x.value])); return { heap: m.JSHeapUsedSize ?? 0, nodes: m.Nodes ?? 0, task: m.TaskDuration ?? 0, script: m.ScriptDuration ?? 0 }; };
  await page.evaluate(HARNESS);
  await cdp.send("HeapProfiler.collectGarbage");
  const before = await metric();
  const started = Date.now();
  const samples = [];
  let text0 = null, textMax = 0, lastText = -1, stalled = 0, done = false, timedOut = false;
  for (;;) {
    await sleep(1000);
    const s = await page.evaluate((sel) => { const el = document.querySelector(sel); let live = 0; const w = document.createTreeWalker(document, NodeFilter.SHOW_ALL); while (w.nextNode()) live++; return { text: el ? (el.textContent || "").length : -1, els: document.getElementsByTagName("*").length, live, done: window.__longhaulStreamDone === true }; }, listSelector);
    const m = await metric();
    const t = (Date.now() - started) / 1000;
    samples.push({ t: Math.round(t * 10) / 10, text: s.text, elements: s.els, nodes: s.live, cdp_nodes: m.nodes, heap_mb: Math.round((m.heap / 1048576) * 10) / 10 });
    if (text0 === null) text0 = Math.max(0, s.text);
    textMax = Math.max(textMax, s.text);
    stalled = s.text === lastText ? stalled + 1 : 0;
    lastText = s.text;
    if (samples.length % 10 === 0) log(`  ${t.toFixed(0)} s: ${s.text} chars, ${s.live} nodes, heap ${(m.heap / 1048576).toFixed(1)} MB`);
    if (s.done) { done = true; break; }
    if (t >= minSeconds && textMax > text0 && stalled >= 5) break;
    if (t >= noStreamS && textMax <= text0) break;
    if (t >= timeoutS) { timedOut = true; break; }
  }
  const h = await page.evaluate(() => { const H = window.__perfHarness; H.stop = true; return { gaps: H.gaps, loaf: H.loaf, loafMax: H.loafMax, loafSupported: H.loafSupported, longtasks: H.longtasks }; });
  await sleep(300);
  await cdp.send("HeapProfiler.collectGarbage");
  const after = await metric();
  const seconds = (Date.now() - started) / 1000;
  const sorted = [...h.gaps].sort((a, b) => a - b);
  return {
    seconds: Math.round(seconds * 10) / 10, done_flag: done, timed_out: timedOut,
    frames: h.gaps.length, long_frames: h.gaps.filter((g) => g > BOUNDS.longFrameMs).length,
    frame_ms: { p50: round(pct(sorted, 0.5), 1), p95: round(pct(sorted, 0.95), 1), p99: round(pct(sorted, 0.99), 1), max: round(sorted[sorted.length - 1] ?? 0, 1) },
    long_animation_frames: h.loaf, long_animation_frame_max_ms: round(h.loafMax, 1), long_animation_frames_supported: h.loafSupported, long_tasks: h.longtasks,
    peak_nodes: Math.max(0, ...samples.map((s) => s.nodes)), peak_elements: Math.max(0, ...samples.map((s) => s.elements)), peak_cdp_nodes: Math.max(0, ...samples.map((s) => s.cdp_nodes)),
    heap_before_mb: round(before.heap / 1048576, 1), heap_after_mb: round(after.heap / 1048576, 1), heap_growth_mb: round((after.heap - before.heap) / 1048576, 1),
    peak_heap_mb_uncollected: Math.max(0, ...samples.map((s) => s.heap_mb)),
    main_thread_busy_percent: round((100 * (after.task - before.task)) / seconds, 1),
    text_chars_start: text0, text_chars_peak: textMax, samples,
  };
}
const round = (x, d) => Math.round(x * 10 ** d) / 10 ** d;

/** The rules. Returns the broken ones as plain sentences (empty means within bounds). "More than" and "passes" are strict. */
export function evaluate(m, b = BOUNDS) {
  const f = [];
  if (m.timed_out) f.push(`the stream did not finish within the time limit (${m.seconds} s measured)`);
  if (m.frames < 120) f.push(`only ${m.frames} frames were measured, too few to judge smoothness`);
  const streamed = m.done_flag || m.text_chars_peak - m.text_chars_start >= 500;
  if (!streamed) f.push(`the chat list did not grow (text went from ${m.text_chars_start} to ${m.text_chars_peak} characters): the ?mock scenario did not stream, so nothing was measured`);
  if (m.seconds < 1) f.push("the measurement window was shorter than one second");
  const rafPct = m.frames ? (100 * m.long_frames) / m.frames : 0;
  const loafPct = m.long_animation_frames_supported && m.frames ? (100 * m.long_animation_frames) / m.frames : 0;
  const worst = Math.max(rafPct, loafPct);
  if (worst > b.longFramePercent) f.push(`${worst.toFixed(2)} percent of ${m.frames} frames exceed ${b.longFrameMs} ms (animation frame gaps ${rafPct.toFixed(2)} percent, long animation frames ${loafPct.toFixed(2)} percent); the bound is ${b.longFramePercent} percent`);
  if (m.peak_nodes > b.domNodes) f.push(`the DOM reached ${m.peak_nodes} nodes; the bound is ${b.domNodes}`);
  if (m.heap_growth_mb > b.heapGrowthMb) f.push(`the JS heap grew by ${m.heap_growth_mb} MB after a forced collection; the bound is ${b.heapGrowthMb} MB`);
  return f;
}

// ------------------------------------------------------------------------------------------------ selftest
async function selftest(cfg) {
  const problems = [];
  const ok = (m) => console.log(`  ok    ${m}`);
  const bad = (m) => { problems.push(m); console.log(`  FAIL  ${m}`); };
  const later = (m) => console.log(`  later ${m}`);
  console.log("perf-stream selftest: measures a synthetic page, not the app");
  const url = `<server>/?mock=${cfg.scenario}#${cfg.view}`;
  console.log(`  would: ${fs.existsSync(path.join(cfg.dist, "index.html")) ? "use" : "build (pnpm --dir ide/app build) and then use"} ${cfg.dist}, serve it, open ${url} at ${cfg.width}x${cfg.height} in headless Edge`);
  console.log(`  would: wait for ${LIST}, then sample once a second until the stream ends (max ${cfg.timeoutS} s, at least ${cfg.minSeconds} s), write ${cfg.out}`);
  console.log(`  would fail at: more than ${BOUNDS.longFramePercent} percent of frames over ${BOUNDS.longFrameMs} ms, DOM nodes over ${BOUNDS.domNodes}, heap growth over ${BOUNDS.heapGrowthMb} MB, or no visible stream`);

  // the rules on synthetic numbers
  const base = { seconds: 133, done_flag: true, timed_out: false, frames: 8000, long_frames: 40, long_animation_frames: 10, long_animation_frames_supported: true, peak_nodes: 1200, heap_growth_mb: 12, text_chars_start: 0, text_chars_peak: 90000 };
  const cases = [
    ["a quiet stream passes", {}, 0], ["exactly 1 percent long frames passes", { long_frames: 80 }, 0], ["1.01 percent long frames fails", { long_frames: 81 }, 1],
    ["long animation frames over 1 percent fail", { long_animation_frames: 81 }, 1], ["5000 DOM nodes passes", { peak_nodes: 5000 }, 0], ["5001 DOM nodes fail", { peak_nodes: 5001 }, 1],
    ["60 MB heap growth passes", { heap_growth_mb: 60 }, 0], ["60.1 MB heap growth fails", { heap_growth_mb: 60.1 }, 1],
    ["a list that never grew fails", { done_flag: false, text_chars_peak: 0 }, 1], ["a timed out stream fails", { timed_out: true, done_flag: false }, 1], ["too few frames fail", { frames: 50, long_frames: 0 }, 1],
  ];
  const wrong = cases.filter(([, patch, n]) => { const r = evaluate({ ...base, ...patch }); return n === 0 ? r.length !== 0 : r.length < n; });
  if (!wrong.length) ok(`bounds: ${cases.length} synthetic cases judged as expected (strict at the edges)`); else bad(`bounds wrong for: ${wrong.map((c) => c[0]).join("; ")}`);

  // prerequisites
  const distIndex = path.join(cfg.dist, "index.html");
  if (fs.existsSync(distIndex)) {
    ok(`dist exists: ${cfg.dist}`);
    const { server, base: b } = await serve(cfg.dist);
    try { const r = await fetch(b); const t = await r.text(); if (r.status === 200 && /<html/i.test(t)) ok("the static server serves dist/index.html"); else bad(`the static server answered ${r.status}`); } catch (e) { bad(`the static server failed: ${e.message}`); }
    server.close();
  } else {
    const pv = spawnSync("pnpm", ["--version"], { encoding: "utf8", shell: true, windowsHide: true });
    if (pv.status === 0) later(`dist is missing (${cfg.dist}); a real run would build it with pnpm ${pv.stdout.trim()}`); else bad("dist is missing and pnpm is not available to build it");
  }

  // the measurement code on a synthetic stream (about 3 s, 150 elements a second)
  let browser;
  try {
    browser = await chromium.launch({ channel: "msedge", headless: true, args: ["--enable-precise-memory-info"] });
    ok("headless Edge launches through playwright-core");
    const ctx = await browser.newContext({ viewport: { width: cfg.width, height: cfg.height } });
    const page = await ctx.newPage();
    await page.setContent(`<!doctype html><div data-testid="chat-list" id="l"></div><script>
      let n = 0; const l = document.getElementById("l");
      const iv = setInterval(() => { const s = document.createElement("span"); s.textContent = "token" + (n++) + " "; l.appendChild(s); if (n >= 450) { clearInterval(iv); window.__longhaulStreamDone = true; } }, 7);
    </script>`);
    const cdp = await ctx.newCDPSession(page);
    const m = await measureStream(page, cdp, { timeoutS: 30, minSeconds: 1 });
    const finite = ["seconds", "frames", "peak_nodes", "heap_before_mb", "heap_after_mb", "heap_growth_mb", "peak_elements"].every((k) => Number.isFinite(m[k]));
    if (finite && m.done_flag && m.frames >= 30 && m.peak_nodes >= 450 && m.heap_before_mb > 0 && m.text_chars_peak > 1000) ok(`measurement works on a synthetic stream: ${m.frames} frames in ${m.seconds} s, p95 frame ${m.frame_ms.p95} ms, ${m.peak_nodes} nodes, heap ${m.heap_before_mb} to ${m.heap_after_mb} MB, long animation frames ${m.long_animation_frames_supported ? "supported" : "not supported"}`);
    else bad(`measurement of the synthetic stream looks wrong: ${JSON.stringify({ ...m, samples: m.samples.length })}`);
    const verdict = evaluate(m);
    if (!verdict.some((x) => /did not grow|did not finish/.test(x))) ok(`the synthetic stream is recognised as a stream (${verdict.length ? "bounds note: " + verdict.join("; ") : "within bounds"})`); else bad(`synthetic stream not recognised: ${verdict.join("; ")}`);
    // a page that never streams must fail
    const page2 = await ctx.newPage();
    await page2.setContent(`<!doctype html><div data-testid="chat-list">hello</div>`);
    const cdp2 = await ctx.newCDPSession(page2);
    const idle = await measureStream(page2, cdp2, { timeoutS: 12, minSeconds: 1, noStreamS: 3 });
    if (evaluate(idle).some((x) => /did not grow/.test(x))) ok("a page that does not stream is rejected"); else bad(`a page that does not stream was not rejected: ${evaluate(idle).join("; ") || "no failure"}`);
  } catch (e) {
    bad(`could not drive headless Edge: ${e.message.split("\n")[0]}`);
  } finally { await browser?.close(); }

  if (problems.length) { console.error(`perf-stream selftest FAILED:\n  ${problems.join("\n  ")}`); return 1; }
  console.log("perf-stream selftest OK");
  return 0;
}

// ------------------------------------------------------------------------------------------------ the real run
async function realRun(cfg) {
  const distIndex = path.join(cfg.dist, "index.html");
  if (!fs.existsSync(distIndex)) {
    if (cfg.noBuild || cfg.distName !== "dist") { console.error(`perf-stream: ${distIndex} is missing${cfg.noBuild ? " and --no-build was given" : ""}; build it with: pnpm --dir ide/app build`); return 2; }
    console.log("dist/ is missing: building with pnpm --dir ide/app build");
    const b = spawnSync("pnpm", ["--dir", appDir, "build"], { stdio: "inherit", shell: true });
    if (b.status !== 0 || !fs.existsSync(distIndex)) { console.error("perf-stream: the build failed"); return 2; }
  }
  const { server, base } = await serve(cfg.dist);
  let browser;
  try {
    try { browser = await chromium.launch({ channel: "msedge", headless: true, args: ["--enable-precise-memory-info"] }); }
    catch (e) { console.error(`perf-stream: cannot start Edge through playwright-core: ${e.message.split("\n")[0]}`); return 2; }
    const ctx = await browser.newContext({ viewport: { width: cfg.width, height: cfg.height } });
    const page = await ctx.newPage();
    const warnings = [];
    page.on("console", (m) => { if (m.type() === "error") warnings.push(`console error: ${m.text()}`); });
    page.on("pageerror", (e) => warnings.push(`page error: ${e.message}`));
    const url = `${base}?mock=${cfg.scenario}#${cfg.view}`;
    console.log(`opening ${url} at ${cfg.width}x${cfg.height}`);
    await page.goto(url, { waitUntil: "load" });
    try { await page.waitForSelector(LIST, { state: "visible", timeout: 20000 }); }
    catch { console.error(`perf-stream FAILED: ${LIST} never appeared at ${url}. The chat view or the ${cfg.scenario} scenario is not available in this build.`); if (warnings.length) console.error(`  page said: ${[...new Set(warnings)].slice(0, 5).join(" | ")}`); return 1; }
    const cdp = await ctx.newCDPSession(page);
    const m = await measureStream(page, cdp, { timeoutS: cfg.timeoutS, minSeconds: cfg.minSeconds, log: (s) => console.log(s) });
    const failures = evaluate(m);
    const report = { measured_at: new Date().toISOString(), url: `?mock=${cfg.scenario}#${cfg.view}`, viewport: `${cfg.width}x${cfg.height}`, bounds: BOUNDS, bounds_note: "placeholders at five times an expected quiet measurement; calibrate on the first real run", pass: failures.length === 0, failures, warnings: [...new Set(warnings)].slice(0, 20), ...m };
    fs.mkdirSync(path.dirname(cfg.out), { recursive: true });
    fs.writeFileSync(cfg.out, JSON.stringify(report, null, 2) + "\n");
    console.log(`${m.frames} frames in ${m.seconds} s: ${m.long_frames} over ${BOUNDS.longFrameMs} ms (p95 ${m.frame_ms.p95} ms, max ${m.frame_ms.max} ms), long animation frames ${m.long_animation_frames_supported ? m.long_animation_frames : "n/a"}, peak ${m.peak_nodes} DOM nodes, heap growth ${m.heap_growth_mb} MB, main thread busy ${m.main_thread_busy_percent} percent`);
    console.log(`written ${cfg.out}`);
    if (warnings.length) console.log(`warnings (not failures): ${[...new Set(warnings)].slice(0, 3).join(" | ")}`);
    if (failures.length) { console.error(`perf-stream FAILED:\n  ${failures.join("\n  ")}`); return 1; }
    console.log("perf-stream OK: within bounds");
    return 0;
  } finally { await browser?.close(); server.close(); }
}

// ------------------------------------------------------------------------------------------------ main
const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const cfg = readConfig(process.argv.slice(2));
  if (cfg.help) { console.log(USAGE); process.exit(0); }
  process.exit(cfg.selftest ? await selftest(cfg) : await realRun(cfg));
}
