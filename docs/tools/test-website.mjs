// Tests the static website: serves website/, renders it at 390, 768, 1280 and 1600 px in dark
// and light, saves full page screenshots, and fails (exit 1) on console errors, failed requests, sideways
// scrolling, serious or critical axe violations, images without alt or size, and any external URL that is not
// on github.com or the site's own Pages address (in the HTML, CSS and JS, and in the requests the page makes).
//   node docs/tools/test-website.mjs [--site <folder>] [--shots <folder>]
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createRequire } from "node:module";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "..", "..");
const appDir = path.join(root, "ide", "app");
const { chromium } = await import(pathToFileURL(path.join(appDir, "node_modules", "playwright-core", "index.mjs")).href);
const require = createRequire(path.join(appDir, "package.json"));
const axeSource = fs.readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");

const args = process.argv.slice(2);
const get = (k, d) => { const i = args.indexOf(`--${k}`); return i >= 0 ? args[i + 1] : d; };
const site = path.resolve(get("site", fs.existsSync(path.join(here, "..", "website")) ? path.join(here, "..", "website") : path.join(root, "website")));
const shots = path.resolve(get("shots", path.join(site, "..", ".site-shots")));
fs.mkdirSync(shots, { recursive: true });
const failures = [];

// 1. Static scan for external URLs.
// The site's own Pages address is allowed too: it appears only in og:url, og:image and canonical metadata,
// and the request check below still fails if the page loads anything from it.
const allowed = /^https:\/\/(github\.com|harshil12345000\.github\.io\/longhaul)\//;
for (const f of ["index.html", "styles.css", "script.js"]) {
  const text = fs.readFileSync(path.join(site, f), "utf8");
  for (const m of text.matchAll(/(?:https?:)?\/\/[a-z0-9.-]+\.[a-z]{2,}[^\s"'()<>]*/gi)) {
    if (!allowed.test(m[0]) && !m[0].startsWith("http://www.w3.org/2000/svg")) failures.push(`${f}: external URL ${m[0]}`);
  }
}

// 2. Serve and render.
const mime = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".webp": "image/webp", ".woff2": "font/woff2" };
const server = http.createServer((req, res) => {
  const p = decodeURIComponent((req.url || "/").split("?")[0]);
  const f = path.join(site, p === "/" ? "index.html" : p);
  if (!f.startsWith(site) || !fs.existsSync(f)) { res.writeHead(404); res.end(); return; }
  res.writeHead(200, { "content-type": mime[path.extname(f)] || "application/octet-stream" });
  fs.createReadStream(f).pipe(res);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}`;
const browser = await chromium.launch({ channel: "msedge", headless: true });

for (const scheme of ["dark", "light"]) {
  for (const w of [390, 768, 1280, 1600]) {
    const tag = `${w}-${scheme}`;
    const ctx = await browser.newContext({ viewport: { width: w, height: 900 }, colorScheme: scheme, reducedMotion: "reduce" });
    const page = await ctx.newPage();
    const problems = [];
    page.on("console", (m) => { if (m.type() === "error") problems.push(`console: ${m.text()}`); });
    page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
    page.on("requestfailed", (r) => problems.push(`request failed: ${r.url()}`));
    page.on("request", (r) => { if (!r.url().startsWith(base) && !r.url().startsWith("data:")) problems.push(`external request: ${r.url()}`); });
    page.on("response", (r) => { if (r.status() >= 400) problems.push(`HTTP ${r.status()}: ${r.url()}`); });
    await page.goto(base + "/", { waitUntil: "load" });
    // load every lazy image before measuring
    await page.evaluate(async () => { for (const img of document.images) img.loading = "eager"; await Promise.all([...document.images].map((i) => i.decode().catch(() => {}))); });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    if (overflow > 1) problems.push(`sideways scroll of ${overflow}px`);
    const badImgs = await page.evaluate(() => [...document.images].filter((i) => !i.hasAttribute("alt") || !i.getAttribute("width") || !i.naturalWidth).map((i) => i.src));
    if (badImgs.length) problems.push(`images without alt, size or content: ${badImgs.join(", ")}`);
    await page.evaluate(axeSource);
    const axe = await page.evaluate(async () => (await axe.run(document, { resultTypes: ["violations"] })).violations.filter((v) => ["serious", "critical"].includes(v.impact)).map((v) => `${v.id} x${v.nodes.length}: ${v.nodes[0]?.html.slice(0, 100)}`));
    for (const v of axe) problems.push(`axe ${v}`);
    await page.screenshot({ path: path.join(shots, `site-${tag}.png`), fullPage: true });
    // keyboard: the first Tab lands on the skip link and it becomes visible
    await page.keyboard.press("Tab");
    const skip = await page.evaluate(() => { const a = document.activeElement; return a?.classList.contains("skip") && a.getBoundingClientRect().top >= 0; });
    if (!skip) problems.push("the first Tab does not show the skip link");
    if (problems.length) failures.push(`[${tag}]\n  ` + [...new Set(problems)].join("\n  "));
    console.log(`${tag}: ${problems.length ? "PROBLEMS" : "ok"}`);
    await ctx.close();
  }
}
await browser.close();
server.close();
if (failures.length) { console.error("\nwebsite test FAILED:\n" + failures.join("\n")); process.exit(1); }
console.log(`\nwebsite test OK. Screenshots in ${shots}`);
