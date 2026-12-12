// The UI oracle. Serves the built app (dist/) on an ephemeral port, loads one view with mock IPC at several
// sizes and themes, and fails (exit 1) on: console or page errors, missing required test ids, horizontal
// overflow, serious or critical axe violations (including color contrast). Saves screenshots.
//
//   pnpm --dir ide/app build && node ide/app/scripts/verify-ui.mjs --view chat \
//     --testids composer,message-list [--sizes 980x620,1440x900] [--themes dark,light] \
//     [--click "sel"]... [--eval "js"]... [--shots ide/reports/shots] [--no-axe] [--wait 400]
//
// The shell opens the view named by the URL hash, so `#chat` shows the chat view.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const require = createRequire(import.meta.url);
const here = path.dirname(fileURLToPath(import.meta.url));
const distArgIdx = process.argv.indexOf("--dist");
const distName = distArgIdx >= 0 ? process.argv[distArgIdx + 1] : "dist";
const dist = path.resolve(here, "..", distName);

const args = process.argv.slice(2);
const get = (k, d) => { const i = args.indexOf(`--${k}`); return i >= 0 && args[i + 1] !== undefined ? args[i + 1] : d; };
const all = (k) => args.flatMap((a, i) => (a === `--${k}` ? [args[i + 1]] : []));
const view = get("view", "");
const testids = get("testids", "").split(",").filter(Boolean);
const sizes = get("sizes", "980x620,1440x900").split(",").map((s) => s.split("x").map(Number));
const themes = get("themes", "dark,light").split(",");
const wait = Number(get("wait", 400));
const shots = path.resolve(get("shots", path.join(here, "..", "..", "reports", "shots")));
const useAxe = !args.includes("--no-axe");
const density = get("density", "");
const scenario = get("scenario", "");
const stepsFile = get("steps", "");
const steps = stepsFile ? JSON.parse(fs.readFileSync(path.resolve(stepsFile), "utf8")) : [];

if (!fs.existsSync(path.join(dist, "index.html"))) { console.error("dist/ missing: run `pnpm build` first"); process.exit(2); }

const mime = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".woff2": "font/woff2", ".woff": "font/woff", ".json": "application/json" };
const server = http.createServer((req, res) => {
  let p = decodeURIComponent((req.url || "/").split("?")[0]);
  let f = path.join(dist, p);
  if (!f.startsWith(dist) || !fs.existsSync(f) || fs.statSync(f).isDirectory()) f = path.join(dist, "index.html");
  res.writeHead(200, { "content-type": mime[path.extname(f)] || "application/octet-stream" });
  fs.createReadStream(f).pipe(res);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}/`;

const axeSource = fs.readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");
const browser = await chromium.launch({ channel: "msedge", headless: true });
const failures = [];
fs.mkdirSync(shots, { recursive: true });

for (const theme of themes) {
  for (const [w, h] of sizes) {
    const ctx = await browser.newContext({ viewport: { width: w, height: h }, colorScheme: theme === "light" ? "light" : "dark" });
    const page = await ctx.newPage();
    const tag = `${view || "app"}${scenario ? "-" + scenario : ""}-${w}x${h}-${theme}`;
    const problems = [];
    page.on("console", (m) => { if (m.type() === "error") problems.push(`console error: ${m.text()}`); });
    page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
    page.on("requestfailed", (r) => problems.push(`request failed: ${r.url()}`));
    await page.goto(base + (scenario ? `?mock=${scenario}` : "") + (view ? `#${view}` : ""), { waitUntil: "load" });
    await page.evaluate(([t, d]) => { document.documentElement.dataset.theme = t; if (d) document.documentElement.dataset.density = d; }, [theme, density]);
    await page.waitForTimeout(wait);
    for (const sel of all("click")) { try { await page.click(sel, { timeout: 4000 }); } catch (e) { problems.push(`click failed: ${sel}`); } }
    for (const js of all("eval")) { try { await page.evaluate(js); } catch (e) { problems.push(`eval failed: ${e.message}`); } }
    await page.waitForTimeout(wait);
    // behaviour steps: {click}, {type:{sel,text}}, {press}, {eval}, {wait}, {expect:{testid|sel, visible, text, count}}
    for (const [i, st] of steps.entries()) {
      try {
        if (st.click) await page.click(st.click, { timeout: 4000 });
        else if (st.type) await page.fill(st.type.sel, st.type.text, { timeout: 4000 });
        else if (st.press) await page.keyboard.press(st.press);
        else if (st.eval) await page.evaluate(st.eval);
        else if (st.wait) await page.waitForTimeout(st.wait);
        else if (st.expect) {
          const e = st.expect; const sel = e.testid ? `[data-testid="${e.testid}"]` : e.sel;
          const loc = page.locator(sel);
          await page.waitForTimeout(e.after ?? 150);
          const n = await loc.count();
          if (e.count !== undefined) { if (n !== e.count) problems.push(`step ${i}: expected ${e.count} of ${sel}, found ${n}`); }
          else if (e.visible === false) { if (n > 0 && await loc.first().isVisible()) problems.push(`step ${i}: ${sel} should be hidden`); }
          else if (n === 0) problems.push(`step ${i}: ${sel} not found`);
          else if (!(await loc.first().isVisible())) problems.push(`step ${i}: ${sel} not visible`);
          else if (e.text !== undefined && !(await loc.first().innerText()).includes(e.text)) problems.push(`step ${i}: ${sel} text does not include "${e.text}"`);
        }
        await page.waitForTimeout(st.settle ?? 60);
      } catch (err) { problems.push(`step ${i} failed: ${err.message.split("\n")[0]}`); }
    }
    for (const id of testids) {
      const n = await page.locator(`[data-testid="${id}"]`).count();
      if (n === 0) problems.push(`missing data-testid="${id}"`);
      else if (!(await page.locator(`[data-testid="${id}"]`).first().isVisible())) problems.push(`data-testid="${id}" is not visible`);
    }
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    if (overflow > 1) problems.push(`horizontal overflow of ${overflow}px`);
    if (useAxe) {
      await page.evaluate(axeSource);
      const res = await page.evaluate(async () => {
        // eslint-disable-next-line no-undef
        const r = await axe.run(document, { resultTypes: ["violations"] });
        return r.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => ({ id: v.id, impact: v.impact, n: v.nodes.length, sample: v.nodes[0]?.html?.slice(0, 120), help: v.help }));
      });
      for (const v of res) problems.push(`axe ${v.impact} ${v.id} x${v.n}: ${v.help} e.g. ${v.sample}`);
    }
    await page.screenshot({ path: path.join(shots, `${tag}.png`) });
    if (problems.length) failures.push(`[${tag}]\n  ` + [...new Set(problems)].slice(0, 12).join("\n  "));
    await ctx.close();
  }
}
await browser.close();
server.close();
if (failures.length) { console.error(`verify-ui FAILED for view "${view}":\n` + failures.join("\n")); process.exit(1); }
console.log(`verify-ui OK: view "${view}", ${sizes.length * themes.length} renders, screenshots in ${shots}`);
