// Builds the app, then runs the UI oracle for every view listed in scripts/views.json.
// Required test ids come from views.json and cannot be removed by a view. A view's own
// src/views/<id>/verify.json adds { "clicks": [...], "evals": [...], "steps": [...] }.
// Scenarios: each view must also pass with ?mock=empty and ?mock=error, showing <view>-empty and <view>-error.
// Exit 1 if any view or scenario fails, or a listed view folder does not exist.
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const app = path.resolve(here, "..");
const views = JSON.parse(fs.readFileSync(path.join(here, "views.json"), "utf8"));
const only = process.argv.includes("--only") ? process.argv[process.argv.indexOf("--only") + 1].split(",") : null;
const noBuild = process.argv.includes("--no-build");

if (!noBuild) {
  const b = spawnSync("pnpm", ["build"], { cwd: app, stdio: "inherit", shell: true });
  if (b.status !== 0) { console.error("build failed"); process.exit(1); }
}

const shots = path.resolve(app, "..", "reports", "shots");
let failed = 0;
function run(id, args, label) {
  const r = spawnSync(process.execPath, [path.join(here, "verify-ui.mjs"), "--view", id, "--shots", shots, ...args], { stdio: "inherit" });
  if (r.status !== 0) { failed++; console.error(`FAILED: ${label}`); }
}

for (const [id, spec] of Object.entries(views)) {
  if (only && !only.includes(id)) continue;
  const dir = path.join(app, "src", "views", id);
  if (!fs.existsSync(path.join(dir, "index.ts"))) { failed++; console.error(`view "${id}" is listed in views.json but src/views/${id}/index.ts does not exist`); continue; }
  const vf = path.join(dir, "verify.json");
  const own = fs.existsSync(vf) ? JSON.parse(fs.readFileSync(vf, "utf8")) : {};
  const base = ["--testids", spec.testids.join(","), "--no-build-check"].filter((x) => x !== "--no-build-check");
  const extra = [];
  for (const c of own.clicks || []) extra.push("--click", c);
  for (const e of own.evals || []) extra.push("--eval", e);
  if (own.steps && own.steps.length) {
    const tmp = path.join(shots, `.steps-${id}.json`);
    fs.mkdirSync(shots, { recursive: true });
    fs.writeFileSync(tmp, JSON.stringify(own.steps));
    extra.push("--steps", tmp);
  } else if (!["welcome"].includes(id)) {
    failed++; console.error(`view "${id}" has no behaviour steps in verify.json (a view that only renders is not done)`); 
  }
  run(id, [...base, ...extra], `${id} default`);
  // Extra step files (paths relative to app/): each runs as its own verify-ui pass so state never leaks between flows.
  for (const entry of spec.extraSteps || []) {
    const rel = typeof entry === "string" ? entry : entry.file;
    const ids = typeof entry === "string" ? spec.testids.slice(0, 2) : entry.testids;
    const p = path.resolve(app, rel);
    if (!fs.existsSync(p)) { failed++; console.error(`extra steps file missing: ${rel}`); continue; }
    // An entry may name a mock scenario (`{ "file", "testids", "scenario" }`), for steps about loading or errors.
    const sc = typeof entry === "string" ? [] : entry.scenario ? ["--scenario", entry.scenario] : [];
    run(id, ["--testids", ids.join(","), "--steps", p, "--sizes", "1100x700", "--themes", "dark", ...sc], `${id} steps ${rel}`);
  }
  for (const sc of spec.scenarios || []) {
    run(id, ["--testids", `${id}-${sc}`, "--scenario", sc, "--sizes", "1100x700", "--themes", "dark"], `${id} scenario ${sc}`);
  }
}
if (failed) { console.error(`${failed} problem(s)`); process.exit(1); }
console.log("all views OK");
