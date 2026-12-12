// End to end check of the REAL desktop app. Launches longhaul-app.exe with WebView2 remote debugging on a free
// port, its own WebView2 data folder and its own Longhaul data folders, attaches Playwright over CDP and drives it.
// It never touches the owner's data and can run beside the owner's own instance (LONGHAUL_E2E=1 turns off the
// single instance lock).
//
//   node ide/app/scripts/e2e-app.mjs [--stages window,chat,...] [--exe <path> | --release] [--selftest]
//
// Stages (default all, always run in this order): window palette chat tool stop project settings replay
// terminal browser cleanup nocli. A stage whose prerequisite is missing (no exe, no test id, no window) FAILS.
// Screenshots and result.json go to ide/reports/e2e only. Exit 0 only when every selected stage passed.
//
// Real model calls (chat, tool, stop): haiku, effort low, in the scratch folder below, nothing else.
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { windowsOf, processTable, descendants, WINDOW_TITLE } from "./app-running.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const longhaulDir = path.resolve(here, "..", "..");
const reportsDir = path.join(longhaulDir, "reports", "e2e");
const SCRATCH = process.env.LONGHAUL_E2E_SCRATCH ?? path.join(os.tmpdir(), "longhaul-e2e");
fs.mkdirSync(SCRATCH, { recursive: true });

export const STAGES = ["window", "palette", "chat", "tool", "stop", "project", "settings", "replay", "terminal", "browser", "cleanup", "nocli"];
const MAIN_ORIGIN = /^(https?:\/\/tauri\.localhost|http:\/\/(localhost|127\.0\.0\.1):1420)(\/|$)/;
const SHELLS = /^(pwsh|powershell|cmd|bash|sh|wsl|nu)\.exe$/i;

// ---------------------------------------------------------------- arguments

export function parseArgs(argv) {
  const o = { stages: [...STAGES], exe: null, release: false, selftest: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--selftest") o.selftest = true;
    else if (a === "--release") o.release = true;
    else if (a === "--exe" || a === "--stages") {
      const v = argv[++i];
      if (v === undefined || v.startsWith("--")) throw new Error(`${a} needs a value`);
      if (a === "--exe") o.exe = path.resolve(v);
      else {
        const asked = v.split(",").map((s) => s.trim()).filter(Boolean);
        const bad = asked.filter((s) => !STAGES.includes(s));
        if (bad.length) throw new Error(`unknown stage(s): ${bad.join(", ")}. Known: ${STAGES.join(", ")}`);
        if (!asked.length) throw new Error("--stages is empty");
        o.stages = STAGES.filter((s) => asked.includes(s));
      }
    } else throw new Error(`unknown argument: ${a}`);
  }
  if (o.exe && o.release) throw new Error("--exe and --release are exclusive");
  o.build = o.exe ? "custom" : o.release ? "release" : "debug";
  o.exe ??= path.join(longhaulDir, "target", o.release ? "release" : "debug", "longhaul-app.exe");
  return o;
}

// ---------------------------------------------------------------- small helpers

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const tid = (id) => `[data-testid="${id}"]`;
/** Ends a wait at once instead of retrying. */
class Fatal extends Error {}
/** A missing prerequisite: the stage FAILS with a clear message (never skips). */
class Prereq extends Fatal {}

function freePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.unref();
    s.on("error", reject);
    s.listen(0, "127.0.0.1", () => { const { port } = s.address(); s.close(() => resolve(port)); });
  });
}

async function until(fn, { timeout = 10000, every = 250, what = "condition" } = {}) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    try { const v = await fn(); if (v) return v; } catch (e) { if (e instanceof Fatal) throw e; last = e; }
    await sleep(every);
  }
  throw new Error(`timed out after ${Math.round(timeout / 1000)} s waiting for ${what}${last ? ` (last error: ${last.message.split("\n")[0]})` : ""}`);
}

/** PATH without any folder that holds a claude executable. */
export function pathWithoutClaude(p = process.env.PATH ?? "") {
  const names = ["claude.exe", "claude.cmd", "claude.bat", "claude.ps1", "claude"];
  const parts = p.split(path.delimiter);
  const removed = parts.filter((d) => d && names.some((n) => { try { return fs.statSync(path.join(d, n)).isFile(); } catch { return false; } }));
  return { value: parts.filter((d) => !removed.includes(d)).join(path.delimiter), removed };
}

/** Text of a file written by Windows PowerShell (UTF-16 with BOM) or cmd and pwsh (UTF-8 or ANSI). */
function readShellFile(f) {
  const b = fs.readFileSync(f);
  if (b[0] === 0xff && b[1] === 0xfe) return b.subarray(2).toString("utf16le");
  if (b[0] === 0xef && b[1] === 0xbb && b[2] === 0xbf) return b.subarray(3).toString("utf8");
  return b.toString("utf8");
}

function rmQuiet(f) { try { fs.rmSync(f, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch { /* best effort */ } }

/** The environment overrides for one launch (also printed by --selftest). */
function launchEnv({ port, udf, dataDir, claudeHome, pickFolder, pathOverride }) {
  const env = {
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    WEBVIEW2_USER_DATA_FOLDER: udf,
    LONGHAUL_E2E: "1",
    LONGHAUL_DATA_DIR: dataDir,
    LONGHAUL_CLAUDE_HOME: claudeHome,
    // With LONGHAUL_E2E=1, `pick_folder` returns this path instead of opening a dialog.
    LONGHAUL_E2E_PICK_FOLDER: pickFolder,
  };
  if (pathOverride !== undefined) env.PATH = pathOverride;
  return env;
}

// ---------------------------------------------------------------- the app session

class App {
  constructor(opts, temp, { name, dataDir, udf, pathOverride }) {
    Object.assign(this, { opts, temp, name, dataDir, udf, pathOverride });
    this.errors = []; this.log = []; this.projectOpen = false;
  }

  async launch() {
    if (!fs.existsSync(this.opts.exe)) throw new Prereq(`app executable not found: ${this.opts.exe} (build it: pnpm --dir ide/app tauri build ${this.opts.release ? "" : "--debug "}--no-bundle)`);
    this.port = await freePort();
    this.overrides = launchEnv({ port: this.port, udf: this.udf, dataDir: this.dataDir, claudeHome: this.temp.claudeHome, pickFolder: SCRATCH, pathOverride: this.pathOverride });
    const env = { ...process.env, ...this.overrides };
    // The script may itself run inside Claude Code; do not leak that marker into the app's claude children.
    delete env.CLAUDECODE; delete env.CLAUDE_CODE_ENTRYPOINT;
    if (this.pathOverride !== undefined) for (const k of Object.keys(env)) if (k !== "PATH" && k.toUpperCase() === "PATH") delete env[k];
    this.proc = spawn(this.opts.exe, [], { env, cwd: SCRATCH, stdio: ["ignore", "pipe", "pipe"], windowsHide: false });
    this.pid = this.proc.pid;
    this.exited = null;
    this.proc.on("exit", (code, sig) => { this.exited = { code, sig }; });
    const keep = (d) => { this.log.push(...String(d).split(/\r?\n/).filter(Boolean)); if (this.log.length > 60) this.log.splice(0, this.log.length - 60); };
    this.proc.stdout.on("data", keep); this.proc.stderr.on("data", keep);

    const tail = () => (this.log.length ? `\n  app output (last lines):\n    ${this.log.slice(-15).join("\n    ")}` : "");
    await until(async () => {
      if (this.exited) throw new Prereq(`app exited during start (code ${this.exited.code})${tail()}`);
      const r = await fetch(`http://127.0.0.1:${this.port}/json/version`).catch(() => null);
      return r && r.ok;
    }, { timeout: 90000, every: 300, what: `the WebView2 debug port ${this.port}` }).catch((e) => { throw e instanceof Prereq ? e : new Prereq(`${e.message}: is WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS honoured?${tail()}`); });
    this.browser = await chromium.connectOverCDP(`http://127.0.0.1:${this.port}`);
    this.page = await until(() => this.pages().find((p) => MAIN_ORIGIN.test(p.url())), { timeout: 30000, what: "the main Longhaul page (tauri.localhost or localhost:1420)" })
      .catch((e) => {
        const seen = this.pages().map((p) => p.url());
        const hint = seen.some((u) => u.startsWith("chrome-error:")) ? " (the page failed to load: a plain cargo debug build loads the dev server http://localhost:1420; start `pnpm --dir ide/app dev` or build with `pnpm --dir ide/app tauri build --debug --no-bundle`)" : "";
        throw new Prereq(`${e.message}; pages seen: ${seen.join(", ") || "none"}${hint}`);
      });
    this.page.on("console", (m) => { if (m.type() === "error") this.errors.push(`console error: ${m.text()}`); });
    this.page.on("pageerror", (e) => this.errors.push(`page error: ${e.message}`));
    await this.page.waitForSelector(tid("titlebar"), { timeout: 30000 }).catch(() => {});
    return this;
  }

  pages() { return this.browser ? this.browser.contexts().flatMap((c) => c.pages()) : []; }

  alive() { return this.proc && !this.exited; }

  /** Quit through the palette command, else WM_CLOSE. Returns true when the process exited by itself. */
  async quit({ timeout = 20000 } = {}) {
    if (!this.alive()) return true;
    try { await palette(this.page, "quit", /quit|exit longhaul/i); } catch {
      await new Promise((r) => spawn("taskkill", ["/PID", String(this.pid)], { windowsHide: true, stdio: "ignore" }).on("exit", r));
    }
    const ok = await until(() => !this.alive(), { timeout, what: "the app to exit" }).then(() => true, () => false);
    await this.browser?.close().catch(() => {});
    return ok;
  }

  async kill() {
    await this.browser?.close().catch(() => {});
    if (this.alive()) {
      await new Promise((r) => spawn("taskkill", ["/PID", String(this.pid), "/T", "/F"], { windowsHide: true, stdio: "ignore" }).on("exit", r));
      await until(() => !this.alive(), { timeout: 10000, what: "the app to die" }).catch(() => {});
    }
  }
}

// ---------------------------------------------------------------- UI helpers

async function need(page, id, { timeout = 10000, within } = {}) {
  const loc = (within ?? page).locator(tid(id)).first();
  try { await loc.waitFor({ state: "visible", timeout }); } catch {
    const n = await (within ?? page).locator(tid(id)).count().catch(() => 0);
    throw new Prereq(n ? `data-testid="${id}" exists but is not visible` : `missing data-testid="${id}" (the UI must add it)`);
  }
  return loc;
}

async function gotoView(page, view, readyId) {
  await page.evaluate((v) => { location.hash = v; }, view);
  await until(() => page.evaluate(() => location.hash), { timeout: 3000, what: `hash #${view}` });
  if (readyId) await need(page, readyId, { timeout: 15000 });
}

async function palette(page, query, match) {
  await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
  await page.keyboard.press("Control+K");
  const pal = await need(page, "command-palette", { timeout: 5000 });
  await page.keyboard.type(query);
  const opt = pal.locator(`[role="option"], ${tid("palette-item")}`).filter({ hasText: match }).first();
  try { await opt.waitFor({ state: "visible", timeout: 5000 }); } catch {
    await page.keyboard.press("Escape");
    throw new Prereq(`no palette command matching ${match} for "${query}"`);
  }
  await opt.click();
}

/** Picks an option whose text matches `re` from a picker (a native select, or a button that opens a menu). */
async function choose(page, id, re) {
  const el = await need(page, id);
  if (await el.evaluate((e) => e.tagName === "SELECT")) {
    const opts = await el.locator("option").evaluateAll((os) => os.map((o) => ({ v: o.value, t: o.textContent ?? "" })));
    const hit = opts.find((o) => re.test(o.t) || re.test(o.v));
    if (!hit) throw new Prereq(`picker ${id} has no option matching ${re}`);
    await el.selectOption(hit.v);
  } else {
    await el.click();
    const opt = page.locator('[role="option"], [role="menuitem"], [role="menuitemradio"]').filter({ hasText: re }).first();
    try { await opt.waitFor({ state: "visible", timeout: 5000 }); } catch { await page.keyboard.press("Escape"); throw new Prereq(`picker ${id} shows no option matching ${re}`); }
    await opt.click();
  }
  await until(async () => re.test(await el.evaluate((e) => e.tagName === "SELECT" ? e.selectedOptions[0]?.textContent ?? "" : e.textContent ?? "")),
    { timeout: 3000, what: `picker ${id} to show ${re}` });
}

async function composerInput(page) {
  const c = await need(page, "composer");
  const isField = await c.evaluate((e) => e.tagName === "TEXTAREA" || e.isContentEditable);
  return isField ? c : c.locator("textarea, [contenteditable=true]").first();
}

const assistantSel = `${tid("chat-message")}[data-role="assistant"]`;

async function newChat(app) {
  await ensureProject(app);
  await gotoView(app.page, "chat", "composer");
  await (await need(app.page, "chat-new")).click();
  await choose(app.page, "composer-model", /haiku/i);
  await choose(app.page, "composer-effort", /low/i);
}

async function send(page, text) {
  const input = await composerInput(page);
  await input.fill(text);
  await (await need(page, "composer-send")).click();
}

async function chatError(page) {
  const e = page.locator(tid("chat-error")).first();
  return (await e.isVisible().catch(() => false)) ? (await e.innerText()).trim() : null;
}

/** Sends `text` and waits for the turn to end; returns the last assistant text and whether streaming was seen. */
async function turn(page, text, { timeout = 120000 } = {}) {
  const footers0 = await page.locator(tid("turn-footer")).count();
  const msgs0 = await page.locator(assistantSel).count();
  await send(page, text);
  let streamed = false;
  await until(async () => {
    const err = await chatError(page);
    if (err) throw new Fatal(`chat error banner: ${err}`);
    if (await page.locator(`${assistantSel}[data-streaming="true"]`).count()) streamed = true;
    return (await page.locator(tid("turn-footer")).count()) > footers0 && (await page.locator(assistantSel).count()) > msgs0;
  }, { timeout, every: 100, what: "an assistant message and the end of the turn" });
  return { text: await page.locator(assistantSel).last().innerText(), streamed };
}

async function ensureProject(app) {
  if (app.projectOpen) return;
  await openProject(app);
}

async function openProject(app) {
  try { await palette(app.page, "open folder", /open (a )?(project|folder)/i); } catch (e) {
    await gotoView(app.page, "welcome");
    const btn = app.page.locator(tid("welcome-open-project")).first();
    if (!(await btn.isVisible().catch(() => false))) throw new Prereq(`cannot open a project: ${e.message}, and no data-testid="welcome-open-project"`);
    await btn.click();
  }
  const base = path.basename(SCRATCH);
  await until(async () => (await (await need(app.page, "statusbar-cwd")).innerText()).includes(base), { timeout: 10000, what: `the status bar folder to show "${base}"` });
  app.projectOpen = true;
}

async function termTab(page) {
  await gotoView(page, "terminal", "term-tabs");
  const vp = page.locator(tid("term-viewport")).first();
  if (!(await vp.isVisible().catch(() => false))) await (await need(page, "term-new")).click();
  const v = await need(page, "term-viewport", { timeout: 15000 });
  await v.click();
  await sleep(1500); // let the shell print its prompt; keystrokes typed earlier are buffered by the pty anyway
  return v;
}

async function termRun(page, line) {
  await page.keyboard.type(line, { delay: 5 });
  await page.keyboard.press("Enter");
}

const mainIsReal = (page) => page.evaluate(() => typeof window.__TAURI_INTERNALS__ !== "undefined");

// ---------------------------------------------------------------- stages

const stageFns = {
  async window(ctx) {
    const app = await ctx.main();
    const wins = windowsOf().filter((w) => w.pid === app.pid);
    if (!wins.length) throw new Error(`no longhaul-app.exe process with pid ${app.pid}`);
    if (wins[0].title !== WINDOW_TITLE) throw new Error(`main window title is ${JSON.stringify(wins[0].title)}, expected "${WINDOW_TITLE}"`);
    app.errors.length = 0;
    await app.page.reload({ waitUntil: "load" });
    await need(app.page, "titlebar", { timeout: 30000 });
    await need(app.page, "rail");
    await sleep(2000);
    if (!(await mainIsReal(app.page))) throw new Error("window.__TAURI_INTERNALS__ is missing in the main page: this is not the real app");
    const origin = new URL(app.page.url()).origin;
    ctx.note(`origin ${origin}`);
    if (ctx.opts.release && origin !== "http://tauri.localhost") throw new Error(`release build origin is ${origin}, expected http://tauri.localhost`);
    if (app.errors.length) throw new Error(`console errors after load:\n  ${[...new Set(app.errors)].slice(0, 10).join("\n  ")}`);
  },

  async palette(ctx) {
    const { page } = await ctx.main();
    await gotoView(page, "chat");
    await palette(page, "settings", /settings/i);
    await until(() => page.evaluate(() => location.hash === "#settings"), { timeout: 5000, what: "the palette command to open #settings" });
    await need(page, "settings-nav-general");
    if (await page.locator(tid("command-palette")).first().isVisible().catch(() => false)) throw new Error("palette still open after running a command");
  },

  async chat(ctx) {
    const app = await ctx.main();
    await newChat(app);
    const { text, streamed } = await turn(app.page, "Reply with exactly: pong");
    if (!/pong/i.test(text)) throw new Error(`assistant reply does not contain pong: ${JSON.stringify(text.slice(0, 200))}`);
    ctx.note(streamed ? "saw data-streaming=true during the turn" : "reply was too fast to observe data-streaming=true");
  },

  async tool(ctx) {
    const app = await ctx.main();
    const { page } = app;
    const target = path.join(SCRATCH, "longhaul-e2e-tool.txt");
    rmQuiet(target);
    await newChat(app);
    const prompt = "Use the Write tool to create a file named longhaul-e2e-tool.txt in the current folder containing the single word ok. Do nothing else.";
    const footers0 = await page.locator(tid("turn-footer")).count();
    await send(page, prompt);
    const seen = await until(async () => {
      const err = await chatError(page);
      if (err) throw new Fatal(`chat error banner: ${err}`);
      if (await page.locator(tid("permission-card")).first().isVisible().catch(() => false)) return "card";
      if (await page.locator(tid("permission-denials")).first().isVisible().catch(() => false)) return "fallback";
      if ((await page.locator(tid("turn-footer")).count()) > footers0) return "ended";
      return null;
    }, { timeout: 120000, every: 200, what: "a permission card, a permission denial notice, or the end of the turn" });
    if (seen === "card") {
      await (await need(page, "permission-allow", { within: page.locator(tid("permission-card")).first() })).click();
      ctx.note("inline permission card, allowed");
    } else if (seen === "fallback") {
      // Documented fallback: the denial is shown, the user widens the permission mode and asks again.
      await choose(page, "composer-permission", /accept ?edits/i);
      await turn(page, prompt);
      ctx.note("fallback: permission denial shown, re-sent with acceptEdits");
    } else {
      throw new Error(fs.existsSync(target) ? "the file was written without any permission prompt (mode default must ask)" : "the turn ended with no permission card and no denial notice");
    }
    await until(() => fs.existsSync(target), { timeout: 90000, what: `${target} to exist` });
    const body = readShellFile(target);
    if (!/ok/i.test(body)) throw new Error(`file exists but holds ${JSON.stringify(body.slice(0, 80))}`);
  },

  async stop(ctx) {
    const app = await ctx.main();
    const { page } = app;
    await newChat(app);
    const msgs0 = await page.locator(assistantSel).count();
    await send(page, "Write the numbers from one to five hundred as English words, one per line, and nothing else.");
    const stopBtn = page.locator(tid("composer-stop")).first();
    await until(async () => {
      const err = await chatError(page);
      if (err) throw new Fatal(`chat error banner: ${err}`);
      return (await page.locator(assistantSel).count()) > msgs0 && (await page.locator(assistantSel).last().innerText()).length > 20;
    }, { timeout: 90000, every: 100, what: "the long reply to start streaming" });
    if (!(await stopBtn.isVisible().catch(() => false))) throw new Prereq(`missing or hidden data-testid="composer-stop" while a reply streams (or the turn finished before stop could be pressed)`);
    await stopBtn.click();
    await until(async () => !(await stopBtn.isVisible().catch(() => false)), { timeout: 20000, what: "the turn to end after stop" });
    const last = page.locator(assistantSel).last();
    await sleep(2000);
    const a = (await last.innerText()).length;
    await sleep(3000);
    const b = (await last.innerText()).length;
    if (a !== b) throw new Error(`reply still growing after stop (${a} then ${b} characters)`);
    if (/five hundred\s*$/i.test(await last.innerText())) throw new Error("the reply ran to the end: stop came too late to prove anything");
    const again = await turn(page, "Reply with exactly: pong");
    if (!/pong/i.test(again.text)) throw new Error(`composer did not work after stop: reply was ${JSON.stringify(again.text.slice(0, 200))}`);
  },

  async project(ctx) {
    const app = await ctx.main();
    const { page } = app;
    const marker = path.join(SCRATCH, "longhaul-e2e-marker.txt");
    const cwdProof = path.join(SCRATCH, "longhaul-e2e-cwd.txt");
    fs.writeFileSync(marker, "marker\n");
    rmQuiet(cwdProof);
    await openProject(app);
    await gotoView(page, "files", "file-tree");
    await until(async () => (await page.locator(tid("file-tree")).first().innerText()).includes("longhaul-e2e-marker.txt"),
      { timeout: 15000, what: "the file tree to list longhaul-e2e-marker.txt from the project folder" });
    // A new terminal starts in the project folder: a relative redirect must land there.
    await gotoView(page, "terminal", "term-tabs");
    await (await need(page, "term-new")).click();
    await (await need(page, "term-viewport", { timeout: 15000 })).click();
    await sleep(1500);
    await termRun(page, "echo longhaul-cwd > longhaul-e2e-cwd.txt");
    await until(() => fs.existsSync(cwdProof), { timeout: 15000, what: `the terminal to write longhaul-e2e-cwd.txt into ${SCRATCH} (its cwd)` });
  },

  async settings(ctx) {
    let app = await ctx.main();
    const read = async (page) => {
      await gotoView(page, "settings", "settings-nav-appearance");
      await (await need(page, "settings-nav-appearance")).click();
      await need(page, "settings-appearance");
      const sw = await need(page, "settings-reduce-motion");
      return { sw, state: await sw.evaluate((e) => e.getAttribute("aria-checked") ?? e.getAttribute("aria-pressed") ?? String(!!(e.checked ?? e.querySelector("input")?.checked))) };
    };
    const before = await read(app.page);
    await before.sw.click();
    const want = await until(async () => { const s = (await read(app.page)).state; return s !== before.state && s; }, { timeout: 5000, what: "the reduce motion switch to change" });
    await sleep(1000);
    app = await ctx.restartMain();
    const after = await read(app.page);
    if (after.state !== want) throw new Error(`setting did not persist across restart: was ${before.state}, set ${want}, after restart ${after.state}`);
    ctx.note(`reduce motion ${before.state} -> ${want}, kept after restart`);
  },

  async replay(ctx) {
    const { page } = await ctx.main();
    await palette(page, "demo", /demo/i);
    const tree = await need(page, "obligation-tree", { timeout: 20000 });
    await until(() => tree.locator(tid("obligation-row")).count(), { timeout: 15000, what: `rows (data-testid="obligation-row") in the obligation tree` });
    await need(page, "replay-bar");
    const seq = await need(page, "replay-seq");
    const s0 = (await seq.innerText()).trim();
    await (await need(page, "replay-step")).click();
    await until(async () => (await seq.innerText()).trim() !== s0, { timeout: 5000, what: `the sequence label to change from "${s0}" after a step` });
    ctx.note(`sequence ${s0} -> ${(await seq.innerText()).trim()}`);
  },

  async terminal(ctx) {
    const { page } = await ctx.main();
    const proof = path.join(SCRATCH, "longhaul-e2e-term.txt");
    rmQuiet(proof);
    await termTab(page);
    await termRun(page, `echo longhaul-ok > "${proof}"`);
    await until(() => fs.existsSync(proof) && readShellFile(proof).includes("longhaul-ok"), { timeout: 15000, what: "the terminal to run echo longhaul-ok" });
    const onScreen = await page.locator(tid("term-viewport")).first().innerText().catch(() => "");
    ctx.note(onScreen.includes("longhaul-ok") ? "longhaul-ok also visible in the DOM" : "longhaul-ok not in DOM text (WebGL renderer), proven by the file");
  },

  async browser(ctx) {
    const app = await ctx.main();
    const { page } = app;
    const title = "Longhaul e2e page";
    let hits = 0;
    const server = http.createServer((req, res) => { hits++; res.writeHead(200, { "content-type": "text/html" }); res.end(`<!doctype html><title>${title}</title><p>e2e</p>`); });
    await new Promise((r) => server.listen(0, "127.0.0.1", r));
    const url = `http://127.0.0.1:${server.address().port}/e2e-page.html`;
    try {
      await gotoView(page, "browser", "browser-toolbar");
      const bar = await need(page, "browser-address");
      const input = (await bar.evaluate((e) => e.tagName === "INPUT")) ? bar : bar.locator("input").first();
      await input.fill(url);
      await input.press("Enter");
      await until(() => hits > 0, { timeout: 15000, what: "the child webview to request the local page" });
      await until(async () => (await input.inputValue()).includes(url.replace(/^http:\/\//, "")), { timeout: 10000, what: "the address bar to show the page URL" });
      await until(async () => (await (await need(page, "browser-title")).innerText()).includes(title), { timeout: 10000, what: `the title "${title}" to show` });
      const child = await until(() => app.pages().find((p) => p.url().startsWith(url)), { timeout: 10000, every: 300, what: "the child page as a CDP target" }).catch(() => null);
      let probe;
      if (child) probe = await child.evaluate(() => [typeof window.__TAURI_INTERNALS__, typeof window.__TAURI__]);
      else probe = await rawEvaluate(app.port, url, "JSON.stringify([typeof window.__TAURI_INTERNALS__, typeof window.__TAURI__])").then(JSON.parse);
      if (probe.some((t) => t !== "undefined")) throw new Error(`the child page can reach Tauri IPC: __TAURI_INTERNALS__ is ${probe[0]}, __TAURI__ is ${probe[1]}`);
      ctx.note(`child page found via ${child ? "Playwright" : "raw CDP"}, no IPC`);
    } finally { server.close(); }
  },

  async cleanup(ctx) {
    const app = await ctx.main();
    await termTab(app.page); // make sure there is at least one shell child to watch
    const kids = descendants(app.pid);
    if (!kids.some((k) => SHELLS.test(k.name))) throw new Prereq(`no shell child under the app (children: ${kids.map((k) => k.name).join(", ") || "none"})`);
    ctx.note(`children before quit: ${[...new Set(kids.map((k) => k.name))].join(", ")}`);
    const exited = await app.quit();
    ctx.dropMain();
    if (!exited) { await app.kill(); throw new Error("the app did not exit within 20 s after quit (tray or confirm dialog?)"); }
    const key = (p) => `${p.pid}:${p.created}`;
    const watched = new Set(kids.map(key));
    let left = [];
    await until(() => { left = processTable().filter((p) => watched.has(key(p))); return left.length === 0; }, { timeout: 15000, every: 1000, what: "every child of the app to exit" })
      .catch(() => { throw new Error(`children still alive after the app exited: ${left.map((p) => `${p.name} (${p.pid})`).join(", ")}`); });
  },

  async nocli(ctx) {
    const { value, removed } = pathWithoutClaude();
    ctx.note(`removed ${removed.length} PATH folder(s) holding claude`);
    const app = await ctx.launchExtra("nocli", value);
    try {
      await gotoView(app.page, "welcome", "provider-status");
      const hint = await need(app.page, "provider-fix-hint", { timeout: 20000 });
      const text = (await hint.innerText()).trim();
      if (!/claude/i.test(text)) throw new Error(`fix hint does not mention Claude: ${JSON.stringify(text.slice(0, 160))}`);
      await ctx.shot(app.page);
    } finally { await app.kill(); }
  },
};

/** Evaluates in a CDP page target by raw WebSocket, for a child webview Playwright did not attach to. */
async function rawEvaluate(port, urlPrefix, expression) {
  const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const t = list.find((x) => x.type === "page" && x.url.startsWith(urlPrefix));
  if (!t) throw new Error(`no CDP target for ${urlPrefix} (targets: ${list.map((x) => x.url).join(", ")})`);
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = () => j(new Error("CDP socket failed")); });
  const res = await new Promise((r, j) => {
    ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id === 1) r(d); };
    setTimeout(() => j(new Error("CDP evaluate timed out")), 10000);
    ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
  });
  ws.close();
  return res.result.result.value;
}

// ---------------------------------------------------------------- runner

async function run(opts) {
  fs.mkdirSync(reportsDir, { recursive: true });
  fs.mkdirSync(SCRATCH, { recursive: true });
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "longhaul-e2e-"));
  const temp = { root, claudeHome: path.join(root, "claude-home") };
  fs.mkdirSync(path.join(temp.claudeHome, "projects"), { recursive: true }); // empty history fixture
  const mainDirs = { name: "main", dataDir: path.join(root, "data"), udf: path.join(root, "webview2") };
  let main = null;
  let launchError = null;
  const extras = [];
  const results = [];
  let current;

  const ctx = {
    opts,
    async main() {
      if (launchError) throw launchError;
      if (main?.alive()) return main;
      try { main = await new App(opts, temp, mainDirs).launch(); return main; } catch (e) { launchError = e instanceof Prereq ? e : new Prereq(e.message); await main?.kill(); throw launchError; }
    },
    async restartMain() {
      if (main) { const ok = await main.quit(); if (!ok) await main.kill(); main = null; }
      return ctx.main();
    },
    dropMain() { main = null; },
    async launchExtra(name, pathOverride) {
      const a = new App(opts, temp, { name, dataDir: path.join(root, `data-${name}`), udf: path.join(root, `webview2-${name}`), pathOverride });
      extras.push(a);
      return a.launch();
    },
    note(s) { current.notes.push(s); },
    async shot(page) {
      const f = path.join(reportsDir, `${current.name}.png`);
      if (await page.screenshot({ path: f, timeout: 10000 }).then(() => true, () => false)) current.shot = path.relative(longhaulDir, f).replaceAll("\\", "/");
    },
  };

  console.log(`e2e: ${opts.build} build ${opts.exe}\ne2e: stages ${opts.stages.join(", ")}`);
  for (const name of opts.stages) {
    current = { name, ok: false, ms: 0, notes: [], error: null, shot: null };
    const t0 = Date.now();
    try {
      await stageFns[name](ctx);
      current.ok = true;
    } catch (e) {
      current.error = `${e instanceof Prereq ? "prerequisite missing: " : ""}${e.message}`;
    }
    current.ms = Date.now() - t0;
    if (!current.shot && main?.alive() && main.page) await ctx.shot(main.page);
    results.push(current);
    console.log(`${current.ok ? "PASS" : "FAIL"} ${name} (${(current.ms / 1000).toFixed(1)} s)${current.notes.length ? ` [${current.notes.join("; ")}]` : ""}${current.error ? `\n     ${current.error.replaceAll("\n", "\n     ")}` : ""}`);
  }

  if (main) await main.kill();
  for (const a of extras) await a.kill();
  await sleep(1000);
  rmQuiet(root);
  const ok = results.every((r) => r.ok);
  const out = { ok, at: new Date().toISOString(), build: opts.build, exe: opts.exe, scratch: SCRATCH, stages: results };
  fs.writeFileSync(path.join(reportsDir, "result.json"), JSON.stringify(out, null, 2));
  console.log(`e2e ${ok ? "OK" : "FAILED"}: ${results.filter((r) => r.ok).length}/${results.length} stages passed, results in ${path.join(reportsDir, "result.json")}`);
  return ok ? 0 : 1;
}

async function selftest(opts) {
  const problems = [];
  const expectThrow = (argv, what) => { try { parseArgs(argv); problems.push(`parseArgs accepted ${what}`); } catch { /* expected */ } };
  expectThrow(["--stages", "window,bogus"], "an unknown stage");
  expectThrow(["--bogus"], "an unknown flag");
  expectThrow(["--exe"], "--exe without a value");
  expectThrow(["--stages", ","], "an empty stage list");
  expectThrow(["--exe", "x.exe", "--release"], "--exe with --release");
  const order = parseArgs(["--stages", "nocli,window,chat"]).stages.join(",");
  if (order !== "window,chat,nocli") problems.push(`stage order not canonical: ${order}`);
  if (parseArgs(["--release"]).exe !== path.join(longhaulDir, "target", "release", "longhaul-app.exe")) problems.push("--release does not pick the release exe");
  if (Object.keys(stageFns).sort().join() !== [...STAGES].sort().join()) problems.push("stage table and stage list differ");

  const port = await freePort().catch((e) => { problems.push(`no free port: ${e.message}`); return 0; });
  const temp = path.join(os.tmpdir(), "longhaul-e2e-<random>");
  console.log(`e2e selftest: would run stages ${opts.stages.join(", ")}`);
  console.log(`e2e selftest: exe ${opts.exe} (${opts.build}) ${fs.existsSync(opts.exe) ? "exists" : "NOT built yet (a real run would fail every stage)"}`);
  console.log("e2e selftest: environment for the main launch:");
  for (const [k, v] of Object.entries(launchEnv({ port, udf: path.join(temp, "webview2"), dataDir: path.join(temp, "data"), claudeHome: path.join(temp, "claude-home"), pickFolder: SCRATCH }))) console.log(`  ${k}=${v}`);
  const { removed } = pathWithoutClaude();
  console.log(`  (nocli stage: PATH minus ${removed.length} folder(s) holding claude${removed.length ? `: ${removed.join("; ")}` : ""})`);
  console.log(`e2e selftest: chat cwd and file proofs in ${SCRATCH}; screenshots and result.json in ${reportsDir}`);
  if (port) console.log(`e2e selftest: free debug port found: ${port}`);

  try {
    const b = await chromium.launch({ channel: "msedge", headless: true });
    const p = await b.newPage();
    await p.setContent("<title>e2e selftest</title><p data-testid='x'>ok</p>");
    if ((await p.locator(tid("x")).innerText()) !== "ok") problems.push("Edge page did not render");
    await b.close();
    console.log("e2e selftest: Playwright launched the system Edge");
  } catch (e) { problems.push(`Playwright cannot launch the system Edge: ${e.message.split("\n")[0]}`); }

  try {
    const t = processTable();
    if (!t.some((p) => p.pid === process.pid)) problems.push("process table query misses this process");
    windowsOf();
    console.log("e2e selftest: process and window queries work");
  } catch (e) { problems.push(`PowerShell queries fail: ${e.message.split("\n")[0]}`); }

  if (problems.length) { console.error(`e2e selftest FAILED:\n  ${problems.join("\n  ")}`); return 1; }
  console.log("e2e selftest OK (the app was not launched)");
  return 0;
}

let opts;
try { opts = parseArgs(process.argv.slice(2)); } catch (e) { console.error(`e2e-app: ${e.message}`); process.exit(2); }
process.exit(opts.selftest ? await selftest(opts) : await run(opts));
