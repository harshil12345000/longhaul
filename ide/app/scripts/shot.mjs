// Screenshot harness for the UI in a plain browser (mock IPC). Drives the system Edge through playwright-core.
// node scripts/shot.mjs --url http://127.0.0.1:1420/ --out shot.png [--w 1440] [--h 900] [--theme dark|light]
//   [--density compact] [--wait 500] [--click "selector"]... [--eval "js"]... [--full] [--scale 1]
// Prints console errors and page errors, so a broken screen is visible in the output.
import { chromium } from "playwright-core";
import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);
const get = (k, d) => { const i = args.indexOf(`--${k}`); return i >= 0 && args[i + 1] !== undefined ? args[i + 1] : d; };
const all = (k) => args.flatMap((a, i) => (a === `--${k}` ? [args[i + 1]] : []));

const url = get("url", "http://127.0.0.1:1420/");
const out = get("out", "shot.png");
const width = Number(get("w", 1440));
const height = Number(get("h", 900));
const theme = get("theme", "dark");
const density = get("density", "");
const wait = Number(get("wait", 500));
const scale = Number(get("scale", 1));

const browser = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await browser.newContext({ viewport: { width, height }, colorScheme: theme === "light" ? "light" : "dark", deviceScaleFactor: scale });
const page = await ctx.newPage();
const problems = [];
page.on("console", (m) => { if (["error", "warning"].includes(m.type())) problems.push(`${m.type()}: ${m.text()}`); });
page.on("pageerror", (e) => problems.push(`pageerror: ${e.message}`));
page.on("requestfailed", (r) => problems.push(`requestfailed: ${r.url()}`));

await page.goto(url, { waitUntil: "load" });
await page.evaluate(([t, d]) => { document.documentElement.dataset.theme = t; if (d) document.documentElement.dataset.density = d; }, [theme, density]);
for (const sel of all("click")) await page.click(sel, { timeout: 5000 });
for (const js of all("eval")) await page.evaluate(js);
await page.waitForTimeout(wait);
fs.mkdirSync(path.dirname(path.resolve(out)), { recursive: true });
await page.screenshot({ path: out, fullPage: args.includes("--full") });
console.log(`saved ${out} (${width}x${height}, ${theme}${density ? ", " + density : ""})`);
if (problems.length) { console.log("PROBLEMS:"); for (const p of problems.slice(0, 20)) console.log("  " + p); process.exitCode = 0; }
await browser.close();
