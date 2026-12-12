// End to end proof for provider accounts in the REAL desktop app: two added Claude accounts plus the
// default login, signed in or not as a fake CLI says, three chats open at the same time (one per account), a
// message sent in each at once, and every answer must name the config folder of ITS chat's account.
//
//   node ide/app/scripts/e2e-accounts.mjs [--exe <path>] [--port 9225] [--root <scratch folder>]
//
// Nothing real is touched: a fake `claude`/`codex` (scripts/e2e-fixtures/fake-claude-accounts.mjs) sits first on
// PATH, the app gets throwaway LONGHAUL_DATA_DIR, LONGHAUL_CLAUDE_HOME and WebView2 folders under --root, and
// LONGHAUL_E2E=1 turns off the single instance lock so it runs beside the owner's own app. No model is called.
// The debug exe loads its UI from http://127.0.0.1:1420 (a Vite dev server or scripts/serve-dist.mjs).
// Prints one line per check and exits 0 only when every check passed. Results: <root>/result.json.
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const appDir = path.resolve(here, "..");
const { chromium } = await import(pathToFileURL(path.join(appDir, "node_modules", "playwright-core", "index.mjs")).href);

const argv = process.argv.slice(2);
const arg = (name, fallback) => { const i = argv.indexOf(name); return i >= 0 ? argv[i + 1] : fallback; };
const exe = path.resolve(arg("--exe", path.join(appDir, "..", "target", "debug", "longhaul-app.exe")));
const port = Number(arg("--port", "9225"));
const base = arg("--root", path.join(os.tmpdir(), "longhaul-e2e-accounts"));
const root = path.join(base, `run-${Date.now()}`);
const fake = path.join(here, "e2e-fixtures", "fake-claude-accounts.mjs");
const fixtures = path.resolve(appDir, "..", "crates", "longhaul-provider", "tests", "fixtures", "claude");

const dirs = { data: path.join(root, "data"), udf: path.join(root, "webview2"), home: path.join(root, "claude-home"), project: path.join(root, "project"), bin: path.join(root, "bin") };
for (const d of Object.values(dirs)) fs.mkdirSync(d, { recursive: true });
fs.mkdirSync(path.join(dirs.home, "projects"), { recursive: true });
fs.writeFileSync(path.join(dirs.home, ".credentials.json"), "{}\n"); // the fake default login is signed in (empty marker)
fs.writeFileSync(path.join(dirs.project, "README.md"), "e2e project\n");
const logFile = path.join(root, "fake.log");
const control = path.join(root, "login-control.txt");
// .cmd for cmd and Rust, .ps1 because PowerShell runs a .ps1 before any .cmd or .exe of the same name, wherever
// they are on PATH (the npm folder also has claude.ps1), and a plain one for sh.
for (const w of ["claude", "codex"]) {
  fs.writeFileSync(path.join(dirs.bin, `${w}.cmd`), `@node "${fake}" ${w} %*\r\n`);
  fs.writeFileSync(path.join(dirs.bin, `${w}.ps1`), `& node "${fake}" ${w} @args\r\nexit $LASTEXITCODE\r\n`);
  fs.writeFileSync(path.join(dirs.bin, w), `#!/bin/sh\nexec node "${fake.replace(/\\\\/g, "/")}" ${w} "$@"\n`);
}

const results = [];
const check = (name, ok, detail = "") => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? "PASS" : "FAIL"} ${name}${detail ? ` -- ${detail}` : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const tid = (id) => `[data-testid="${id}"]`;
async function until(fn, timeout = 15000, every = 200) {
  const end = Date.now() + timeout;
  let v;
  while (Date.now() < end) { try { v = await fn(); if (v) return v; } catch (e) { if (String(e?.message).startsWith("STOP:")) throw e; } await sleep(every); }
  return v ?? null;
}
const logged = () => (fs.existsSync(logFile) ? fs.readFileSync(logFile, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)) : []);

// ------------------------------------------------------------------ launch
const env = { ...process.env };
for (const k of Object.keys(env)) {
  if (/^(CLAUDE_CONFIG_DIR|CODEX_HOME|CLAUDECODE|CLAUDE_CODE_ENTRYPOINT|ANTHROPIC_API_KEY|ANTHROPIC_AUTH_TOKEN|CLAUDE_CODE_OAUTH_TOKEN|LONGHAUL_CLAUDE_BIN)$/i.test(k)) delete env[k];
  if (k !== "PATH" && k.toUpperCase() === "PATH") { env.PATH = env[k]; delete env[k]; }
}
Object.assign(env, {
  PATH: `${dirs.bin};${env.PATH}`,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
  WEBVIEW2_USER_DATA_FOLDER: dirs.udf,
  LONGHAUL_E2E: "1",
  LONGHAUL_DATA_DIR: dirs.data,
  LONGHAUL_CLAUDE_HOME: dirs.home,
  LONGHAUL_E2E_PICK_FOLDER: dirs.project,
  FAKE_LOG: logFile,
  FAKE_LOGIN_CONTROL: control,
  FAKE_FIXTURES: fixtures,
  FAKE_REPLY_MS: "8000",
});
if (!fs.existsSync(exe)) { console.error(`no exe at ${exe}`); process.exit(2); }
console.log(`e2e-accounts: ${exe}\ne2e-accounts: throwaway root ${root}`);
const proc = spawn(exe, [], { env, cwd: root, stdio: ["ignore", "pipe", "pipe"] });
const appLog = [];
proc.stdout.on("data", (d) => appLog.push(String(d)));
proc.stderr.on("data", (d) => appLog.push(String(d)));
let exited = false;
proc.on("exit", () => { exited = true; });

let browser;
const finish = async (code) => {
  await browser?.close().catch(() => {});
  if (!exited) await new Promise((r) => spawn("taskkill", ["/PID", String(proc.pid), "/T", "/F"], { stdio: "ignore" }).on("exit", r));
  const ok = results.length > 0 && results.every((r) => r.ok);
  fs.writeFileSync(path.join(root, "result.json"), JSON.stringify({ ok, at: new Date().toISOString(), results, fakeLog: logged() }, null, 2));
  console.log(`e2e-accounts ${ok ? "OK" : "FAILED"}: ${results.filter((r) => r.ok).length}/${results.length} checks passed (${path.join(root, "result.json")})`);
  process.exit(code ?? (ok ? 0 : 1));
};

try {
  const up = await until(async () => (await fetch(`http://127.0.0.1:${port}/json/version`)).ok, 90000, 300);
  if (!up) { console.error(`debug port ${port} never answered\n${appLog.slice(-20).join("")}`); await finish(2); }
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  const page = await until(() => browser.contexts().flatMap((c) => c.pages()).find((p) => /tauri\.localhost|127\.0\.0\.1:1420|localhost:1420/.test(p.url())), 30000);
  if (!page) { console.error("main page not found"); await finish(2); }
  await page.waitForSelector(tid("titlebar"), { timeout: 30000 });
  check("real app (Tauri IPC present)", await page.evaluate(() => typeof window.__TAURI_INTERNALS__ !== "undefined"));

  const go = async (view, ready) => { await page.evaluate((v) => { location.hash = v; }, view); if (ready) await page.locator(tid(ready)).first().waitFor({ timeout: 15000 }); };
  const palette = async (q, re) => {
    await page.keyboard.press("Control+K");
    await page.locator(tid("command-palette")).first().waitFor({ timeout: 5000 });
    await page.keyboard.type(q);
    await page.locator(`[role="option"], ${tid("palette-item")}`).filter({ hasText: re }).first().click({ timeout: 5000 });
  };

  globalThis.__page = page;
  console.log(`e2e-accounts: page ${page.url()}`);
  let navs = 0;
  page.on("framenavigated", (f) => { if (f === page.mainFrame()) { navs++; console.log(`e2e-accounts: page navigated (${navs}) ${f.url()}`); } });
  const connected = await until(async () => /connected/i.test(await page.locator(tid("statusbar")).first().innerText()) && !/connecting/i.test(await page.locator(tid("statusbar")).first().innerText()), 60000, 500);
  check("backend connected", connected);
  // The first run tour covers the window: skip it.
  const skip = page.locator(tid("tour-skip")).first();
  if (await until(() => skip.isVisible(), 4000)) await skip.click();

  // ---------------------------------------------------------------- project
  // The folder dialog is native, so the throwaway project is put in this WebView's own (throwaway) project list.
  const proj = dirs.project.replace(/\\/g, "/");
  await page.evaluate((p) => {
    localStorage.setItem("longhaul.app.projects", JSON.stringify({ projects: [{ id: p.toLowerCase(), path: p, name: "project" }], active: p.toLowerCase() }));
    localStorage.setItem("longhaul.tour.done", "1");
  }, proj);
  await page.reload({ waitUntil: "load" });
  await page.waitForSelector(tid("titlebar"), { timeout: 30000 });
  if (await until(() => skip.isVisible(), 3000)) await skip.click();
  const opened = await until(async () => /project/.test(await page.locator(tid("titlebar")).first().innerText()), 10000);
  check("project opened", opened);

  // ---------------------------------------------------------------- accounts
  await go("settings", "settings-nav-providers");
  await page.locator(tid("settings-nav-providers")).first().click();
  await page.locator(tid("accounts-panel")).first().waitFor({ timeout: 15000 });

  // Accounts are added through the app's own command, not the Add button: the Add button opens the sign in terminal,
  // and that terminal (portable-pty) takes PATH from the Windows registry, not from this script, so it would run the
  // REAL `claude auth login` (open a browser). "Signing in" is simulated the way the CLI leaves it: the fake marker
  // .credentials.json appears in the account folder after the app already listed the account.
  const addAccount = async (label) => {
    const a = await page.evaluate(([label]) => window.__TAURI_INTERNALS__.invoke("account_add", { kind: "claude", label }), [label]);
    await page.locator(`${tid("account-row")}[data-account="${a.id}"]`).first().waitFor({ timeout: 10000 });
    return a.id;
  };
  const signIn = (id) => fs.writeFileSync(path.join(dirs.data, "accounts", id, ".credentials.json"), "{}\n");
  const workId = await addAccount("work");
  const personalId = await addAccount("personal");
  await sleep(1500);
  signIn(workId); // signed in after the app listed it, like the owner did
  // The owner comes back to the window from the browser sign in.
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  check("two accounts added", workId && personalId, `${workId}, ${personalId}`);
  const signedOnDisk = (id) => fs.existsSync(path.join(id ? path.join(dirs.data, "accounts", id) : dirs.home, ".credentials.json"));
  const expect = { "claude-default": signedOnDisk(null), [workId]: signedOnDisk(workId), [personalId]: signedOnDisk(personalId) };
  check("fake CLI truth: default and work signed in, personal not", expect["claude-default"] && expect[workId] && !expect[personalId]);

  // The owner opens Settings again (or closes the sign in window): the rows ask the CLI.
  await go("welcome");
  await sleep(500);
  await go("settings", "settings-nav-providers");
  await page.locator(tid("settings-nav-providers")).first().click();
  await page.locator(tid("accounts-panel")).first().waitFor({ timeout: 15000 });
  for (const [id, want] of Object.entries(expect)) {
    const words = want ? "Signed in" : "Not signed in";
    const got = await until(async () => { const t = (await page.locator(`${tid("account-row")}[data-account="${id}"] ${tid("account-status")}`).first().innerText()).trim(); return t === words ? t : null; }, 15000);
    check(`Settings row ${id} says "${words}"`, got === words, got ?? (await page.locator(`${tid("account-row")}[data-account="${id}"] ${tid("account-status")}`).first().innerText().catch(() => "?")));
  }

  // ---------------------------------------------------------------- chats
  await go("chat", "composer");
  const tabs = page.locator("nav.tabs .tab .tlabel");
  const activate = async (i) => { await tabs.nth(i).click(); await sleep(400); };
  const activeIndex = async () => { const n = await tabs.count(); for (let j = 0; j < n; j++) if ((await tabs.nth(j).getAttribute("aria-current")) === "true") return j; return 0; };
  const pickAccount = async (re, { readSignIn = false } = {}) => {
    await page.locator(tid("composer-model")).first().click();
    await page.locator(tid("model-picker")).first().waitFor({ timeout: 5000 });
    await page.locator(tid("model-account")).first().click();
    const opts = page.locator(tid("model-account-option"));
    await opts.first().waitFor({ timeout: 5000 });
    const texts = await opts.allInnerTexts();
    if (readSignIn) {
      const shows = (re2) => texts.find((t) => re2.test(t)) ?? "";
      check('picker: work is NOT marked "Not signed in"', !/not signed in/i.test(shows(/work/)), shows(/work/).replace(/\s+/g, " "));
      check('picker: personal IS marked "Not signed in"', /not signed in/i.test(shows(/personal/)), shows(/personal/).replace(/\s+/g, " "));
      check('picker: Default is NOT marked "Not signed in"', !/not signed in/i.test(shows(/default/i)), shows(/default/i).replace(/\s+/g, " "));
    }
    await opts.filter({ hasText: re }).first().click();
    await page.keyboard.press("Escape");
    await sleep(300);
  };
  const pill = async () => (await page.locator(tid("composer-account")).first().innerText().catch(() => "")).trim();

  const input = () => page.locator(tid("composer-input")).first();
  const draft = async (text) => { await input().fill(text); };
  const sendNow = async () => { await page.locator(tid("composer-send")).first().click(); };
  const send = async (text) => { await draft(text); await sendNow(); };

  // Three chats open at the same time: a typed draft keeps a tab from being reused by New chat.
  if ((await tabs.count()) === 0) await page.locator(tid("chat-new")).first().click();
  await activate(0);
  await pickAccount(/work/, { readSignIn: true });
  check("tab 1 pill shows work before start", /work/.test(await pill()), await pill());
  await draft("hello from work");
  await page.locator(tid("chat-new")).first().click();
  await sleep(500);
  await pickAccount(/default/i);
  check("tab 2 pill shows Default before start", /default/i.test(await pill()), await pill());
  await draft("hello from default");
  await page.locator(tid("chat-new")).first().click();
  await sleep(500);
  await pickAccount(/personal/);
  check("tab 3 pill shows personal before start", /personal/.test(await pill()), await pill());
  check("three chat tabs open", (await tabs.count()) >= 3, String(await tabs.count()));

  // Personal is not signed in: the header warns, sending is refused plainly, nothing falls back to another account.
  const warn = page.locator(tid("chat-account-warning")).first();
  check("tab 3 header warns that personal is not signed in", await until(() => warn.isVisible(), 8000), (await warn.innerText().catch(() => "(no warning shown)")).replace(/\s+/g, " "));
  const startsBefore = logged().filter((e) => e.event === "start").length;
  await send("hello from personal");
  const refusal = await until(async () => { const t = await page.locator(tid("chat-error")).first().innerText(); return /not signed in/i.test(t) ? t : null; }, 15000);
  check("sending on a signed out account is refused with a plain message", refusal, (refusal ?? (await page.locator(tid("chat-error")).first().innerText().catch(() => "(no error shown)"))).replace(/\s+/g, " "));
  await sleep(1000);
  const leaked = logged().filter((e) => e.event === "start").slice(startsBefore);
  check("no chat process started for the refused send (no silent fallback)", leaked.length === 0, JSON.stringify(leaked.map((e) => e.account)));

  // The Sign in button is there (not clicked: it would run the real CLI login, see above); the sign in is simulated.
  check("the chat offers a Sign in button for personal", await page.locator(tid("chat-account-signin")).first().isVisible().catch(() => false));
  signIn(personalId);
  await sleep(500);

  // Tabs are found by what they show (the strip may reorder them): before the send by the pill, after it by title.
  const want = ["work", "default", "personal"];
  const wantTag = { work: `ACCT=${workId}`, default: "ACCT=default", personal: `ACCT=${personalId}` };
  const findTab = async (pred) => { const n = await tabs.count(); for (let j = 0; j < n; j++) { await activate(j); if (await pred(j)) return j; } return -1; };
  const titled = (label) => async (j) => ((await tabs.nth(j).getAttribute("title")) ?? "").includes(`from ${label}`);
  const msgBefore = logged().filter((e) => e.event === "message").length;
  for (const label of want) {
    const j = await findTab(label === "personal" ? titled("personal") : async () => new RegExp(label, "i").test(await pill()) && !(await tabs.nth(await activeIndex()).getAttribute("title"))?.includes("from"));
    if (j < 0) {
      const seen = [];
      for (let k = 0; k < (await tabs.count()); k++) { await activate(k); seen.push(`${await tabs.nth(k).getAttribute("title")} / pill ${await pill()}`); }
      check(`found the ${label} chat`, false, seen.join(" | "));
      continue;
    }
    if (label === "personal") await send("hello again from personal");
    else await sendNow();
  }
  for (const label of want) {
    const j = await findTab(titled(label));
    if (j < 0) { check(`found the ${label} chat after sending`, false); continue; }
    const sel = `${tid("chat-message")}[data-role="assistant"]`;
    const text = await until(async () => { const t = await page.locator(sel).last().innerText(); return /ACCT=/.test(t) ? t.trim() : null; }, 30000);
    check(`the ${label} chat's answer names ITS account folder`, text && text.includes(wantTag[label]), `got ${JSON.stringify(text)} want ${wantTag[label]}`);
    const p = await pill();
    check(`the ${label} chat's pill shows the account it really runs on`, new RegExp(label, "i").test(p), p);
    if (label === "personal") check("the warning is gone once personal is signed in", await until(async () => !(await warn.isVisible().catch(() => false)), 15000));
  }
  const ev = logged().filter((e) => e.event === "message" || e.event === "reply");
  const msgs = ev.filter((e) => e.event === "message").slice(msgBefore);
  const firstReply = ev.filter((e) => e.event === "reply" && e.at >= (msgs[0]?.at ?? 0))[0];
  const accountsSeen = [...new Set(msgs.map((m) => m.account))];
  check("the three chats ran at the same time (all three messages reached their CLI before the first reply)", msgs.length >= 3 && firstReply && msgs.slice(0, 3).every((m) => m.at <= firstReply.at), `messages ${msgs.length}, accounts ${accountsSeen.join(", ")}`);
  check("three different config folders were used", accountsSeen.length === 3, accountsSeen.join(", "));
  await page.screenshot({ path: path.join(root, "chat.png") }).catch(() => {});
} catch (e) {
  check("script ran to the end", false, e.message.split("\n").slice(0, 3).join(" | "));
  await globalThis.__page?.screenshot({ path: path.join(root, "failure.png") }).catch(() => {});
}
await finish();
