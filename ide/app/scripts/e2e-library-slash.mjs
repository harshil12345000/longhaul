// End to end proof in the REAL desktop app: the Library loads (fast, at a full setup's scale, without
// starting MCP servers for the first paint), connector states come on demand, and the composer's `/` menu lists the
// user's skills and really loads the one chosen: the exact text the CLI receives holds the skill's SKILL.md body
// (bounded, no secrets) for a user, a project and a plugin skill; `/compact` stays a command; with Load everything
// `/skill` goes to the CLI as typed.
//
//   node ide/app/scripts/e2e-library-slash.mjs [--exe <path>] [--port 9226] [--root <scratch folder>]
//
// Nothing real is touched: a fake `claude` (scripts/e2e-fixtures/fake-claude-g2.mjs) through LONGHAUL_CLAUDE_BIN and
// first on PATH, a generated Claude home at a full setup's scale (200 skills, 61 MCP servers, 20 plugins, 18 agents) in
// LONGHAUL_CLAUDE_HOME, throwaway LONGHAUL_DATA_DIR and WebView2 folders under --root, and LONGHAUL_E2E=1. No model
// is called. The debug exe loads its UI from http://127.0.0.1:1420 (a Vite dev server or scripts/serve-dist.mjs).
// Prints one line per check and the timings; exits 0 only when every check passed. Results: <root>/result.json.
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
const port = Number(arg("--port", "9226"));
const base = arg("--root", path.join(os.tmpdir(), "longhaul-e2e-library"));
const root = path.join(base, `run-${Date.now()}`);
const fake = path.join(here, "e2e-fixtures", "fake-claude-g2.mjs");
const fixtures = path.resolve(appDir, "..", "crates", "longhaul-provider", "tests", "fixtures", "claude");
const shots = path.resolve(appDir, "..", "reports", "shots", "g2", "real");
fs.mkdirSync(shots, { recursive: true });

const dirs = { data: path.join(root, "data"), udf: path.join(root, "webview2"), home: path.join(root, "home", ".claude"), project: path.join(root, "project"), bin: path.join(root, "bin"), plugins: path.join(root, "plugins") };
for (const d of Object.values(dirs)) fs.mkdirSync(d, { recursive: true });
const write = (p, t) => { fs.mkdirSync(path.dirname(p), { recursive: true }); fs.writeFileSync(p, t); };

// ------------------------------------------------------------------ a full setup's scale, generated
const SECRET = "API_KEY=supersecretvalue1234567";
const skill = (name, marker, extra = "") => `---\nname: ${name}\ndescription: Use when the task is about ${name}.\n---\n\n# ${name}\n\n${marker}\n${extra}\n${"Steps and checks for this skill. ".repeat(40)}`;
for (let i = 0; i < 139; i++) write(path.join(dirs.home, "skills", `skill-${String(i).padStart(3, "0")}`, "SKILL.md"), skill(`skill-${String(i).padStart(3, "0")}`, `MARKER-USER-${i}`));
write(path.join(dirs.home, "skills", "big-builds-g2", "SKILL.md"), skill("big-builds-g2", "MARKER-USER-SKILL", `${SECRET}\n${"long body line ".repeat(1500)}`));
for (let i = 0; i < 18; i++) write(path.join(dirs.home, "agents", `agent-${String(i).padStart(2, "0")}.md`), `---\nname: agent-${String(i).padStart(2, "0")}\ndescription: An office role.\n---\nYou are agent ${i}.`);
for (let i = 0; i < 10; i++) write(path.join(dirs.home, "commands", `cmd-${String(i).padStart(2, "0")}.md`), "---\ndescription: A command.\n---\nDo it.");
const plugins = {};
const enabled = {};
for (let p = 0; p < 20; p++) {
  const id = String(p).padStart(2, "0");
  const dir = path.join(dirs.plugins, `p${id}`);
  write(path.join(dir, ".claude-plugin", "plugin.json"), JSON.stringify({ name: `plugin-${id}`, description: `Plugin ${p}.` }));
  for (let s = 0; s < 3; s++) write(path.join(dir, "skills", `ps-${id}-${s}`, "SKILL.md"), skill(`ps-${id}-${s}`, `MARKER-PLUGIN-${id}-${s}`));
  write(path.join(dir, ".mcp.json"), JSON.stringify({ mcpServers: { [`server-${id}`]: { command: "npx", env: { TOKEN: "plugin-secret" } } } }));
  plugins[`plugin-${id}@market`] = [{ installPath: dir }];
  enabled[`plugin-${id}@market`] = true;
}
write(path.join(dirs.home, "plugins", "installed_plugins.json"), JSON.stringify({ version: 2, plugins }));
write(path.join(dirs.home, "settings.json"), JSON.stringify({ enabledPlugins: enabled }));
const servers = Object.fromEntries(Array.from({ length: 40 }, (_, i) => [`mcp-${String(i).padStart(2, "0")}`, { command: "node", args: [`s${i}.js`], env: { KEY: "user-secret" } }]));
write(path.join(root, "home", ".claude.json"), JSON.stringify({ mcpServers: servers, projects: Object.fromEntries(Array.from({ length: 300 }, (_, i) => [`C:/work/p${i}`, { history: ["x".repeat(4000)] }])) }));
write(path.join(dirs.home, ".credentials.json"), "{}\n");
fs.mkdirSync(path.join(dirs.home, "projects"), { recursive: true });
write(path.join(dirs.project, "README.md"), "g2 e2e project\n");
write(path.join(dirs.project, ".claude", "skills", "proj-rules", "SKILL.md"), skill("proj-rules", "MARKER-PROJECT-SKILL"));
write(path.join(dirs.project, ".mcp.json"), JSON.stringify({ mcpServers: { "shared-db": { command: "psql", env: { PGPASSWORD: "hunter2hunter2" } } } }));
for (const w of ["claude"]) write(path.join(dirs.bin, `${w}.cmd`), `@node "${fake}" ${w} %*\r\n`);

const logFile = path.join(root, "fake.log");
const results = [];
const timings = {};
const check = (name, ok, detail = "") => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? "PASS" : "FAIL"} ${name}${detail ? ` -- ${detail}` : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const tid = (id) => `[data-testid="${id}"]`;
async function until(fn, timeout = 15000, every = 100) {
  const end = Date.now() + timeout;
  let v;
  while (Date.now() < end) { try { v = await fn(); if (v) return v; } catch { /* retry */ } await sleep(every); }
  return v ?? null;
}
const logged = () => (fs.existsSync(logFile) ? fs.readFileSync(logFile, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)) : []);

// ------------------------------------------------------------------ launch
const env = { ...process.env };
for (const k of Object.keys(env)) {
  if (/^(CLAUDE_CONFIG_DIR|CODEX_HOME|CLAUDECODE|CLAUDE_CODE_ENTRYPOINT|ANTHROPIC_API_KEY|ANTHROPIC_AUTH_TOKEN|CLAUDE_CODE_OAUTH_TOKEN|SLASH_COMMAND_TOOL_CHAR_BUDGET|ENABLE_TOOL_SEARCH)$/i.test(k)) delete env[k];
  if (k !== "PATH" && k.toUpperCase() === "PATH") { env.PATH = env[k]; delete env[k]; }
}
Object.assign(env, {
  PATH: `${dirs.bin};${env.PATH}`,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
  WEBVIEW2_USER_DATA_FOLDER: dirs.udf,
  LONGHAUL_E2E: "1",
  LONGHAUL_DATA_DIR: dirs.data,
  LONGHAUL_CLAUDE_HOME: dirs.home,
  LONGHAUL_CLAUDE_BIN: fake,
  LONGHAUL_E2E_PICK_FOLDER: dirs.project,
  FAKE_LOG: logFile,
  FAKE_FIXTURES: fixtures,
  FAKE_MCP_LIST_MS: "8000",
  FAKE_REPLY_MS: "600",
});
if (!fs.existsSync(exe)) { console.error(`no exe at ${exe}`); process.exit(2); }
console.log(`e2e-library-slash: ${exe}\ne2e-library-slash: throwaway root ${root}`);

let proc;
let browser;
let page;
async function launch() {
  const started = Date.now();
  proc = spawn(exe, [], { env, cwd: root, stdio: ["ignore", "pipe", "pipe"] });
  proc.exited = false;
  proc.on("exit", () => { proc.exited = true; });
  proc.stdout.on("data", () => {});
  proc.stderr.on("data", () => {});
  const up = await until(async () => (await fetch(`http://127.0.0.1:${port}/json/version`)).ok, 90000, 300);
  if (!up) throw new Error(`debug port ${port} never answered`);
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  page = await until(() => browser.contexts().flatMap((c) => c.pages()).find((p) => /tauri\.localhost|127\.0\.0\.1:1420|localhost:1420/.test(p.url())), 30000);
  if (!page) throw new Error("main page not found");
  await page.waitForSelector(tid("titlebar"), { timeout: 60000 });
  return Date.now() - started;
}
async function quit() {
  await browser?.close().catch(() => {});
  if (proc && !proc.exited) await new Promise((r) => spawn("taskkill", ["/PID", String(proc.pid), "/T", "/F"], { stdio: "ignore" }).on("exit", r));
  await sleep(800);
}
const finish = async (code) => {
  await quit();
  const ok = results.length > 0 && results.every((r) => r.ok);
  fs.writeFileSync(path.join(root, "result.json"), JSON.stringify({ ok, at: new Date().toISOString(), timings, results, fakeLog: logged().map((e) => ({ ...e, text: e.text ? `${e.text.length} chars` : undefined })) }, null, 2));
  console.log(`timings: ${JSON.stringify(timings)}`);
  console.log(`e2e-library-slash ${ok ? "OK" : "FAILED"}: ${results.filter((r) => r.ok).length}/${results.length} checks passed (${path.join(root, "result.json")})`);
  process.exit(code ?? (ok ? 0 : 1));
};
const go = async (view, ready) => { await page.evaluate((v) => { location.hash = v; }, view); if (ready) await page.locator(tid(ready)).first().waitFor({ timeout: 20000 }); };
const shot = (name) => page.screenshot({ path: path.join(shots, `${name}.png`) }).catch(() => {});
const skipTour = async () => { const skip = page.locator(tid("tour-skip")).first(); if (await until(() => skip.isVisible(), 3000)) await skip.click(); };
const palette = async (q, re) => {
  await page.keyboard.press("Control+K");
  await page.locator(tid("command-palette")).first().waitFor({ timeout: 5000 });
  await page.keyboard.type(q);
  await page.locator(`[role="option"], ${tid("palette-item")}`).filter({ hasText: re }).first().click({ timeout: 5000 });
};
const openProject = async () => {
  // The folder picker is a native dialog: put the throwaway project first in the recent list and reload, so the app
  // opens it the way it reopens the last project at start.
  await page.evaluate((p) => localStorage.setItem("longhaul.app.recentProjects", JSON.stringify([p])), dirs.project.replace(/\\/g, "/"));
  await page.reload({ waitUntil: "load" });
  await page.waitForSelector(tid("titlebar"), { timeout: 60000 });
  await skipTour();
  await go("chat").catch(() => {});
  return until(async () => /\bproject\b/.test(await page.locator(tid("titlebar")).first().innerText()), 15000);
};
/** Ms from setting the hash to the first library row on screen. */
const libraryPaint = async () => {
  await go("chat");
  await sleep(300);
  const t = Date.now();
  await go("library");
  await page.locator(tid("library-row")).first().waitFor({ timeout: 30000 });
  return Date.now() - t;
};

try {
  timings.app_start_ms = await launch();
  check("real app (Tauri IPC present)", await page.evaluate(() => typeof window.__TAURI_INTERNALS__ !== "undefined"));
  await skipTour();
  check("project opened", await openProject());

  // ---------------------------------------------------------------- Library
  timings.library_first_paint_ms = await libraryPaint();
  check("Library shows rows (it showed an error before)", (await page.locator(tid("library-row")).count()) > 0);
  check("Library first paint under 1 s on the real app", timings.library_first_paint_ms < 1000, `${timings.library_first_paint_ms} ms`);
  check("no error state", (await page.locator(tid("library-error")).count()) === 0);
  const tabText = async (id) => (await page.locator(tid(id)).first().innerText()).replace(/\s+/g, " ");
  check("Skills tab counts 201 (140 yours, 60 from plugins, 1 in the project)", /\b201\b/.test(await tabText("library-skills")), await tabText("library-skills"));
  check("Plugins 20, Agents 18", /\b20\b/.test(await tabText("library-plugins")) && /\b18\b/.test(await tabText("library-agents")), `${await tabText("library-plugins")} / ${await tabText("library-agents")}`);
  check("Connectors 61 names from config", /\b61\b/.test(await tabText("library-connectors")), await tabText("library-connectors"));
  check("the first paint started no MCP status check", !logged().some((e) => e.event === "mcp-list"));
  await shot("library-skills");
  timings.library_warm_paint_ms = await libraryPaint();

  const tCheck = Date.now();
  await page.locator(tid("library-connectors")).first().click();
  await page.locator(tid("library-connector-check")).first().waitFor({ timeout: 5000 });
  const notChecked = await page.locator(tid("connector-status")).filter({ hasText: /Not checked|Checking/ }).count();
  check("connectors show at once, states not checked yet or checking", notChecked > 0, `${notChecked} rows`);
  check("the check shows progress", await until(() => page.locator(tid("library-checking")).first().isVisible(), 3000));
  await shot("library-connectors-checking");
  const done = await until(async () => (await page.locator(tid("library-check")).count()) > 0, 40000, 200);
  timings.connector_check_ms = Date.now() - tCheck;
  check("the status check finished and the states show", done && (await page.locator(tid("connector-status")).filter({ hasText: "Connected" }).count()) >= 40, `${timings.connector_check_ms} ms`);
  check("a connector only the CLI knows is added (claude.ai Vercel)", (await page.locator(tid("library-row")).filter({ hasText: "claude.ai Vercel" }).count()) === 1);
  check("one status check for the visit", logged().filter((e) => e.event === "mcp-list").length === 1);
  const pageText = await page.locator("body").innerText();
  check("no connection target or secret on the page", !/SECRET|hunter2|user-secret|plugin-secret|s1\.js/.test(pageText));
  await shot("library-connectors-checked");
  const one = page.locator(`${tid("library-row")}[data-id="shared-db"] ${tid("library-check-one")}`).first();
  if (await one.count()) {
    await one.click();
    check("one server check (claude mcp get) answers", await until(() => logged().some((e) => e.event === "mcp-get" && e.name === "shared-db"), 10000));
  }
  await page.locator(tid("library-skills")).first().click();

  // ---------------------------------------------------------------- the / menu
  await go("chat", "composer");
  if ((await page.locator("nav.tabs .tab").count()) === 0) await page.locator(tid("chat-new")).first().click();
  else await page.locator(tid("chat-new")).first().click();
  await sleep(400);
  timings.slash_ready_ms_since_page_load = await page.evaluate(() => performance.getEntriesByName("longhaul-slash-ready")[0]?.startTime ?? null);
  const input = page.locator(tid("composer-input")).first();
  const tSlash = Date.now();
  await input.click();
  await page.keyboard.type("/");
  await page.locator(tid("slash-menu")).first().waitFor({ timeout: 5000 });
  timings.slash_menu_open_ms = Date.now() - tSlash;
  const items = await page.locator(tid("slash-item")).count();
  check("typing / lists commands and the user's skills at once", items >= 50, `${items} rows in ${timings.slash_menu_open_ms} ms`);
  await shot("slash-open");
  await page.keyboard.type("big-builds");
  const first = (await page.locator(tid("slash-item")).first().innerText()).replace(/\s+/g, " ");
  check("filtering puts the skill first with its description", /\/big-builds-g2/.test(first) && /Use when the task is about big-builds-g2/.test(first) && /Skill/.test(first), first);
  await shot("slash-filtered");
  await page.keyboard.press("Enter");
  check("choosing a skill inserts the skill chip", await until(() => page.locator(tid("skill-chip")).filter({ hasText: "big-builds-g2" }).first().isVisible(), 3000));
  await shot("slash-chip");

  const sendAndCatch = async (text) => {
    const before = logged().filter((e) => e.event === "message").length;
    const t = Date.now();
    await input.fill(text);
    await page.keyboard.press("Enter");
    const msg = await until(() => logged().filter((e) => e.event === "message")[before], 30000, 50);
    const took = msg ? msg.at - t : null;
    await until(() => logged().filter((e) => e.event === "reply").length > before, 15000);
    await sleep(400);
    return { msg, took };
  };
  const r1 = await sendAndCatch("please follow it");
  timings.first_message_with_skill_ms = r1.took;
  const w1 = r1.msg?.text ?? "";
  check("the CLI received the user skill's SKILL.md body", w1.includes('<skill name="big-builds-g2">') && w1.includes("MARKER-USER-SKILL") && w1.includes("please follow it"), `${w1.length} chars`);
  check("the body is bounded (12k per skill)", w1.length < 13_500, `${w1.length} chars`);
  check("no secret in what the CLI received", !w1.includes("supersecretvalue") && !w1.includes("description: Use when"));
  const start1 = logged().find((e) => e.event === "start");
  check("the chat started in Smart startup (no MCP servers, no skill listing)", start1?.strict_mcp === true && start1?.skill_budget === "1", JSON.stringify(start1));
  check("the transcript shows the skill by name, not its body", await until(async () => { const t = await page.locator("body").innerText(); return t.includes("Skill: big-builds-g2") && !t.includes("MARKER-USER-SKILL"); }, 5000));
  await shot("slash-sent");

  for (const [name, marker] of [["proj-rules", "MARKER-PROJECT-SKILL"], ["ps-07-1", "MARKER-PLUGIN-07-1"]]) {
    await input.click();
    await input.fill("");
    await page.keyboard.type(`/${name}`);
    await page.locator(tid("slash-item")).first().waitFor({ timeout: 5000 });
    await page.keyboard.press("Enter");
    const chip = await until(() => page.locator(tid("skill-chip")).filter({ hasText: name }).first().isVisible(), 3000);
    const r = await sendAndCatch(`use ${name} now`);
    check(`${name === "proj-rules" ? "project" : "plugin"} skill: chip, then the CLI received its body`, chip && (r.msg?.text ?? "").includes(marker), `${(r.msg?.text ?? "").length} chars`);
  }

  await input.click();
  await input.fill("");
  await page.keyboard.type("/compact");
  const top = (await page.locator(tid("slash-item")).first().innerText()).replace(/\s+/g, " ");
  check("/compact is the built in command, not a skill", /\/compact/.test(top) && /Claude Code/.test(top), top);
  await page.keyboard.press("Enter");
  const rc = await sendAndCatch(await input.inputValue()); // "/compact " (the menu closes at the space)
  check("/compact reached the CLI as the command, not expanded", (rc.msg?.text ?? "") === "/compact", JSON.stringify((rc.msg?.text ?? "").slice(0, 80)));

  // Add one MCP server to this chat: the server list is checked when Tools opens, then the next message restarts the
  // chat with the same session and says so instead of a blank wait.
  const listsBefore = logged().filter((e) => e.event === "mcp-list-done").length;
  await page.locator(tid("tools-open")).first().click();
  await until(() => logged().filter((e) => e.event === "mcp-list-done").length > listsBefore || listsBefore > 0, 15000);
  await sleep(500);
  await page.locator(tid("tools-add")).first().click();
  await page.keyboard.press("Escape");
  const startsAdd = logged().filter((e) => e.event === "start").length;
  const progress = page.locator(tid("toast")).filter({ hasText: /Adding .+…/ }).first();
  const progressSeen = until(() => progress.isVisible(), 8000, 50);
  const ra = await sendAndCatch("now with the server");
  timings.restart_to_add_server_ms = ra.took;
  check("adding a server shows progress (Adding <server>…)", await progressSeen, await progress.innerText().catch(() => ""));
  const startA = logged().filter((e) => e.event === "start")[startsAdd];
  check("the chat restarted with the same session to add the server", startA && startA.resume && !startA.strict_mcp, JSON.stringify(startA));
  await shot("server-added");

  // Load everything: the CLI handles /skill itself.
  await page.locator(tid("tools-open")).first().click();
  await page.locator(tid("tools-load-all")).first().click();
  await page.keyboard.press("Escape");
  await input.click();
  await input.fill("");
  await page.keyboard.type("/big-builds-g2");
  await page.locator(tid("slash-item")).first().waitFor({ timeout: 5000 });
  await page.keyboard.press("Enter");
  const typed = await input.inputValue();
  check("with Load everything, choosing a skill types /skill (no chip)", typed === "/big-builds-g2 " && (await page.locator(tid("skill-chip")).count()) === 0, JSON.stringify(typed));
  const startsBefore = logged().filter((e) => e.event === "start").length;
  const rf = await sendAndCatch(`${typed}go`);
  timings.restart_for_load_everything_ms = rf.took;
  const startF = logged().filter((e) => e.event === "start")[startsBefore];
  check("the chat restarted with the same session and without Smart flags", startF && startF.resume && !startF.strict_mcp && startF.skill_budget === null, JSON.stringify(startF));
  check("the CLI received /big-builds-g2 as typed, not expanded", (rf.msg?.text ?? "") === "/big-builds-g2 go", JSON.stringify((rf.msg?.text ?? "").slice(0, 80)));
  await shot("full-mode");

  // ---------------------------------------------------------------- next start: disk cache
  await quit();
  timings.app_restart_ms = await launch();
  await skipTour();
  await openProject();
  timings.library_paint_after_restart_ms = await libraryPaint();
  check("after a restart the Library paints from the disk cache", timings.library_paint_after_restart_ms < 1000, `${timings.library_paint_after_restart_ms} ms`);
  await page.locator(tid("library-connectors")).first().click();
  await sleep(500);
  check("remembered states show after a restart (no new check needed for names)", (await page.locator(tid("connector-status")).filter({ hasText: "Connected" }).count()) >= 40);
  await shot("library-after-restart");
} catch (e) {
  check("script ran to the end", false, e.message.split("\n").slice(0, 3).join(" | "));
  await page?.screenshot({ path: path.join(shots, "failure.png") }).catch(() => {});
}
await finish();
