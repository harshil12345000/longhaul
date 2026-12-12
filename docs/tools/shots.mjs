// Takes the README and website screenshots of the demo app (docs/screenshots/*.png, 1440x900 at 2x, dark).
// Serves ide/app/dist (run `pnpm build` in ide/app first) and drives it with the system Edge through playwright-core
// from ide/app/node_modules: no network, no installs. Before every shot it checks the page text for words that must
// never appear in a public picture and exits 1 if one does.
//   node docs/tools/shots.mjs [name ...]
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "..", "..");
const appDir = path.join(root, "ide", "app");
const dist = path.join(appDir, "dist");
const out = path.join(root, "docs", "screenshots");
const { chromium } = await import(pathToFileURL(path.join(appDir, "node_modules", "playwright-core", "index.mjs")).href);
if (!fs.existsSync(path.join(dist, "index.html"))) {
  console.error("ide/app/dist is missing: run `pnpm build` in ide/app first");
  process.exit(2);
}
fs.mkdirSync(out, { recursive: true });

// Words that must never show in a picture, kept as char codes so this file does not contain them either.
const codes = [
  [114, 111, 111, 118, 101], // product name 1
  [114, 111, 99, 107, 101, 116, 115, 112, 97, 99, 101], // product name 2
  [102, 117, 115, 101], // company name
  [104, 97, 114, 115, 104, 105, 108], // person
  [104, 97, 114, 115, 104], // person, short
  [110, 111, 114, 116, 104, 119, 105, 110, 100], // old demo name
  [98, 101, 108, 116], // old pipeline word
  [102, 114, 111, 110, 116, 32, 100, 101, 115, 107], // old product word
  [104, 97, 110, 100, 111, 102, 102], // old pipeline word
  [112, 114, 111, 112, 101, 114, 116, 121, 32, 109, 97, 110, 97, 103, 101, 114], // old product word
];
const forbidden = codes.map((c) => new RegExp(`\\b${String.fromCharCode(...c)}\\b`, "i"));

const mime = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".woff2": "font/woff2", ".woff": "font/woff", ".json": "application/json" };
const server = http.createServer((req, res) => {
  const p = decodeURIComponent((req.url || "/").split("?")[0]);
  let f = path.join(dist, p);
  if (!f.startsWith(dist) || !fs.existsSync(f) || fs.statSync(f).isDirectory()) f = path.join(dist, "index.html");
  res.writeHead(200, { "content-type": mime[path.extname(f)] || "application/octet-stream" });
  fs.createReadStream(f).pipe(res);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}/`;

const T = (id) => `[data-testid="${id}"]`;
const moonChat = `${T("thread-row")}:has(${T("chat-moon")}) >> nth=0`;
const openPanel = `(() => { if (!document.querySelector('[data-testid="right-panel"]')) document.querySelector('[data-testid="right-panel-toggle"]').click(); })()`;

// Each shot: the hash to open and the steps that reach its state (taken from scripts/steps and the views' verify files).
const SHOTS = {
  home: { hash: "welcome", steps: [{ wait: 1500 }] },
  "chat-plan": {
    hash: "chat",
    steps: [
      { wait: 1200 }, { click: T("chat-new"), settle: 400 },
      { click: `${T("composer-permission")} [data-mode="plan"]`, settle: 200 },
      { type: [T("composer-input"), "Send the reminder once a day"] }, { press: "Enter" },
      { expect: `${T("plan-card")}[data-stage="proposal"]`, timeout: 9000 },
      { click: T("plan-run-job") },
      { expect: `${T("plan-card")}[data-stage="review"]`, timeout: 4000 },
      { click: T("plan-test-checks") },
      { expect: `${T("plan-approve")}:not([disabled])`, timeout: 6000 },
      { eval: `document.querySelector('[data-testid="plan-card"]').scrollIntoView({ block: "end" })`, settle: 500 },
    ],
  },
  "job-tab": {
    hash: "chat",
    steps: [
      { wait: 1500 }, { click: moonChat, settle: 1000 }, { eval: openPanel, settle: 600 },
      { click: T("job-tab"), settle: 800 }, { expect: T("job-tree"), timeout: 4000 },
      { click: `${T("job-tree")} ${T("prove-it")} >> nth=0`, settle: 800 },
    ],
  },
  "job-expanded": {
    hash: "chat",
    steps: [
      { wait: 1500 }, { click: moonChat, settle: 1000 }, { eval: openPanel, settle: 600 },
      { click: T("job-tab"), settle: 800 }, { expect: T("job-tree"), timeout: 4000 },
      { click: T("expand-job"), settle: 1500 }, { expect: `${T("job-panel")}.full` },
    ],
  },
  inbox: { hash: "review", steps: [{ wait: 1800 }, { expect: T("digest-sentence"), timeout: 4000 }] },
  "session-card": { hash: "chat", steps: [{ wait: 1500 }, { click: T("vitals-usage") }, { expect: T("session-card"), timeout: 3000 }, { wait: 500 }] },
  team: {
    hash: "chat",
    steps: [
      { wait: 1500 }, { click: `${T("thread-row")} >> text=The reminder is sent twice`, settle: 1500 },
      { eval: openPanel, settle: 600 }, { click: T("panel-tab-team"), settle: 1500 },
      { expect: T("team-summary"), timeout: 3000 },
    ],
  },
  "model-picker": { hash: "chat", steps: [{ wait: 1500 }, { click: T("composer-model"), settle: 600 }, { expect: T("effort-slider") }] },
  accounts: {
    hash: "chat",
    steps: [{ wait: 1500 }, { click: T("composer-model"), settle: 400 }, { click: T("model-account"), settle: 500 }, { expect: T("model-account-option") }],
  },
  "smart-startup": {
    hash: "chat",
    steps: [{ wait: 1500 }, { click: T("chat-new"), settle: 700 }, { click: T("tools-open"), settle: 600 }, { expect: T("tools-popover") }, { wait: 300 }],
  },
  fork: {
    hash: "chat",
    steps: [
      { wait: 1500 }, { click: `${T("thread-row")} >> text=The reminder is sent twice`, settle: 1500 },
      { expect: T("msg-actions"), timeout: 3000 },
      { click: `${T("msg-fork")} >> nth=1`, settle: 600 }, { expect: T("fork-dialog") },
    ],
  },
  style: { hash: "taste", steps: [{ wait: 2000 }] },
  memory: { hash: "memory", steps: [{ wait: 2000 }] },
  tour: {
    hash: "welcome",
    steps: [
      { wait: 1800 }, { click: T("tour-restart"), settle: 400 },
      { press: "ArrowRight", settle: 700 }, { press: "ArrowRight", settle: 700 }, { press: "ArrowRight", settle: 1000 },
      { expect: `${T("tour-card")}[data-step="job"]` },
    ],
  },
  preview: {
    hash: "browser",
    steps: [
      { wait: 1200 }, { type: [T("browser-address"), "localhost:5173/today"] }, { press: "Enter", settle: 1200 },
      { click: T("browser-pick"), optional: true, settle: 600 },
    ],
  },
  annotate: {
    hash: "browser",
    steps: [
      { wait: 1200 }, { type: [T("browser-address"), "localhost:5173/habits"] }, { press: "Enter", settle: 1000 },
      { click: T("browser-annotate"), settle: 800 }, { expect: T("browser-annotator") },
      { eval: `(() => { const c = document.querySelector('[data-testid="browser-annotator"] canvas'); const r = c.getBoundingClientRect(); const ev = (t, x, y) => c.dispatchEvent(new PointerEvent(t, { bubbles: true, button: 0, pointerId: 1, clientX: r.left + x, clientY: r.top + y })); ev("pointerdown", r.width * 0.3, r.height * 0.3); ev("pointermove", r.width * 0.55, r.height * 0.42); ev("pointerup", r.width * 0.55, r.height * 0.42); })()`, settle: 300 },
      { type: ['[aria-label="Note for Claude"]', "The badge row needs a clearer status"] },
    ],
  },
  settings: { hash: "settings", steps: [{ wait: 1500 }] },
};

async function step(page, s) {
  try {
    if (s.wait) await page.waitForTimeout(s.wait);
    else if (s.click) await page.click(s.click, { timeout: 5000 });
    else if (s.type) await page.fill(s.type[0], s.type[1], { timeout: 5000 });
    else if (s.press) await page.keyboard.press(s.press);
    else if (s.eval) await page.evaluate(s.eval);
    else if (s.expect) await page.locator(s.expect).first().waitFor({ state: "visible", timeout: s.timeout ?? 3000 });
  } catch (e) {
    if (!s.optional) throw e;
  }
  if (s.settle) await page.waitForTimeout(s.settle);
}

const only = process.argv.slice(2);
const browser = await chromium.launch({ channel: "msedge", headless: true });
let bad = 0;
for (const [name, shot] of Object.entries(SHOTS)) {
  if (only.length && !only.includes(name)) continue;
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2, colorScheme: "dark" });
  const page = await ctx.newPage();
  await page.goto(`${base}#${shot.hash}`, { waitUntil: "load" });
  await page.evaluate(() => { document.documentElement.dataset.theme = "dark"; });
  try {
    for (const s of shot.steps) await step(page, s);
  } catch (e) {
    console.error(`${name}: could not reach the state: ${e.message.split("\n")[0]}`);
    bad++;
    await ctx.close();
    continue;
  }
  await page.mouse.move(1, 899);
  const text = await page.evaluate(() => document.body.innerText + "\n" + [...document.querySelectorAll("input,textarea")].map((i) => i.value).join("\n"));
  const hit = forbidden.find((re) => re.test(text));
  if (hit) {
    console.error(`${name}: the page shows a forbidden word (pattern ${forbidden.indexOf(hit)}); no picture taken`);
    await browser.close();
    server.close();
    process.exit(1);
  }
  await page.screenshot({ path: path.join(out, `${name}.png`) });
  console.log(`docs/screenshots/${name}.png`);
  await ctx.close();
}
await browser.close();
server.close();
process.exit(bad ? 1 : 0);
