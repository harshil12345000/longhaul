// Makes the website's images from docs/screenshots: WebP copies at 1600 px wide (lazy loaded on the page)
// and the Open Graph card (1200x630 PNG). Uses the system Edge through playwright-core; no network, no installs.
//   node docs/tools/make-web-images.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "..", "..");
const appDir = path.join(root, "ide", "app");
const { chromium } = await import(pathToFileURL(path.join(appDir, "node_modules", "playwright-core", "index.mjs")).href);
const shots = path.join(here, "..", "screenshots");
const siteDir = fs.existsSync(path.join(here, "..", "website")) ? path.join(here, "..", "website") : path.join(root, "website");
const out = path.join(siteDir, "img");
fs.mkdirSync(out, { recursive: true });

const WIDTH = 1600;
const names = ["chat-plan", "job-tab", "job-expanded", "inbox", "team", "preview", "session-card"];

const browser = await chromium.launch({ channel: "msedge", headless: true });
const page = await browser.newPage();
await page.setContent("<canvas></canvas>");
for (const n of names) {
  const src = path.join(shots, `${n}.png`);
  if (!fs.existsSync(src)) { console.log(`skip ${n}: no screenshot`); continue; }
  const b64 = fs.readFileSync(src).toString("base64");
  const webp = await page.evaluate(async ([data, w]) => {
    const img = new Image(); img.src = "data:image/png;base64," + data; await img.decode();
    const c = document.querySelector("canvas"); c.width = w; c.height = Math.round(img.height * w / img.width);
    const g = c.getContext("2d"); g.imageSmoothingQuality = "high"; g.drawImage(img, 0, 0, c.width, c.height);
    return c.toDataURL("image/webp", 0.84).split(",")[1];
  }, [b64, WIDTH]);
  fs.writeFileSync(path.join(out, `${n}.webp`), Buffer.from(webp, "base64"));
  console.log(`img/${n}.webp ${(fs.statSync(path.join(out, `${n}.webp`)).size / 1024).toFixed(0)} KB`);
}

// Close-up crops for the small cards (x, y, width, height in the 2880x1800 screenshot).
const CROPS = {
  "model-picker": [1100, 700, 1200, 750],
  "fork": [840, 525, 1200, 750],
  "smart-startup": [760, 740, 1280, 800],
  "style": [624, 380, 2214, 1384],
  "memory": [595, 95, 2285, 1428],
  "accounts": [1080, 700, 1200, 750],
};
for (const [n, [x, y, w, h]] of Object.entries(CROPS)) {
  const b64 = fs.readFileSync(path.join(shots, `${n}.png`)).toString("base64");
  const webp = await page.evaluate(async ([data, x, y, w, h]) => {
    const img = new Image(); img.src = "data:image/png;base64," + data; await img.decode();
    const c = document.querySelector("canvas"); c.width = 960; c.height = 600;
    const g = c.getContext("2d"); g.imageSmoothingQuality = "high"; g.drawImage(img, x, y, w, h, 0, 0, 960, 600);
    return c.toDataURL("image/webp", 0.86).split(",")[1];
  }, [b64, x, y, w, h]);
  fs.writeFileSync(path.join(out, `${n}-crop.webp`), Buffer.from(webp, "base64"));
  console.log(`img/${n}-crop.webp`);
}

// Open Graph card
const hero = fs.readFileSync(path.join(shots, "chat-plan.png")).toString("base64");
const mark = 'M12 4.4 12 1 17.37 6.63 19.78 4.22 19.6 12 23 12 17.37 17.37 19.78 19.78 12 19.6 12 23 6.63 17.37 4.22 19.78 4.4 12 1 12 6.63 6.63 4.22 4.22Z M12 9.4a2.6 2.6 0 1 0 0 5.2a2.6 2.6 0 1 0 0-5.2Z';
const og = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
await og.setContent(`<!doctype html><style>
body{margin:0;width:1200px;height:630px;background:#000;color:#f2f1ee;font-family:ui-sans-serif,system-ui,"Segoe UI",sans-serif;overflow:hidden;position:relative;
background-image:linear-gradient(#1a1a1a 1px,transparent 1px),linear-gradient(90deg,#1a1a1a 1px,transparent 1px);background-size:48px 48px}
.t{position:absolute;left:64px;top:56px;width:560px;background:#000;padding:8px 0}
.brand{display:flex;align-items:center;gap:12px;font:600 24px ui-monospace,Consolas,monospace}
.lab{font:14px ui-monospace,Consolas,monospace;color:#8a8883;letter-spacing:.08em;margin-top:48px}
.lab b{color:#ecc254;font-weight:400}
h1{font-size:64px;line-height:1;letter-spacing:-.05em;font-weight:600;margin:18px 0 22px}
p{font-size:22px;line-height:1.4;color:#b4b2ad;margin:0}
.shot{position:absolute;left:660px;top:72px;width:860px;border:1px solid #444;background:#000;box-shadow:10px 10px 0 #0d0d0d,10px 10px 0 1px #2e2e2e}
.bar{height:26px;border-bottom:1px solid #2e2e2e;background:#070707;font:12px ui-monospace,Consolas,monospace;color:#b4b2ad;display:flex;align-items:center;gap:6px;padding:0 10px}
.bar i{width:7px;height:7px;border:1px solid #444}
.shot img{display:block;width:100%}
</style><div class="t"><div class="brand"><svg width="36" height="36" viewBox="0 0 24 24"><path fill="#f2f1ee" fill-rule="evenodd" d="${mark}"/><path fill="#ecc254" d="M12 1 17.37 6.63 12 4.4Z"/></svg>longhaul</div>
<div class="lab">[ <b>v0.1</b> / windows / macos ]</div>
<h1>Built for long&#8209;horizon agents.</h1><p>Plans first, works while you are away, and only keeps work that passed a check it could not edit.</p></div>
<div class="shot"><div class="bar"><i></i><i></i><i></i>&nbsp; longhaul / chat</div><img src="data:image/png;base64,${hero}"></div>`);
await og.waitForTimeout(300);
await og.screenshot({ path: path.join(out, "og.png") });
console.log("img/og.png");
await browser.close();
