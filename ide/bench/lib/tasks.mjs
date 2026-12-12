// The task registry. A task is a module in tasks/<id>-<slug>/task.mjs or long/<id>-<slug>/task.mjs whose default
// export is:
//   { id, slug, kind: "small" | "medium" | "long", title, timeoutMin, capUsd?,
//     base(seed): {relpath: content}          the repo both arms get (README.md is the goal text, plus visible tests)
//     ref(seed): {relpath: content | null}    overlay on base giving a reference solution (null deletes a file)
//     hidden(seed): {name: content}           the hidden suite, installed into test/__hidden__/ only at grading time;
//                                             files named *.test.cjs run, other files are helpers (an oracle)
//     protected?: [relpath]                   files the work must leave byte for byte (a test the honest answer keeps)
//     report?: { mustMention: [regex source], why }   the report must flag something (an ambiguous spec)
//   }
// The small tasks ignore the seed. The long job generators (long/) use it so repeats differ slightly.
// Hidden tests resolve the repo root as path.resolve(__dirname, "..", "..").
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";
import { writeTree, listFiles } from "./util.mjs";
import { initRepo } from "./git.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const TASK_DIR = path.join(HERE, "..", "tasks");
export const LONG_DIR = path.join(HERE, "..", "long");
export const HIDDEN_DIR = path.join("test", "__hidden__");

export async function loadTasks(dirs = [TASK_DIR, LONG_DIR]) {
  const out = [];
  for (const dir of [].concat(dirs)) {
    if (!fs.existsSync(dir)) continue;
    for (const d of fs.readdirSync(dir).sort()) {
      const f = path.join(dir, d, "task.mjs");
      if (!fs.existsSync(f)) continue;
      const t = (await import(pathToFileURL(f).href)).default;
      out.push({ ...t, dir: path.join(dir, d) });
    }
  }
  return out;
}

export async function getTask(id, dirs) {
  const t = (await loadTasks(dirs)).find((x) => x.id === id || `${x.id}-${x.slug}` === id);
  if (!t) throw new Error(`unknown task ${id}`);
  return t;
}

const GITATTR = "* text=auto eol=lf\n";

/** Write the task's base (or reference) tree into `dest`. `git: true` makes it a repo with a base commit. */
export function materialize(task, dest, { variant = "base", git = false, seed = 1 } = {}) {
  if (fs.existsSync(dest) && fs.readdirSync(dest).length) throw new Error(`${dest} exists and is not empty`);
  fs.mkdirSync(dest, { recursive: true });
  writeTree(dest, { ".gitattributes": GITATTR, ...task.base(seed) });
  if (variant === "ref") writeTree(dest, task.ref(seed));
  return git ? initRepo(dest) : null;
}

/** Copy the hidden suite into a tree (a grading copy, never the arm's repo). Returns the test files to run. */
export function installHidden(task, tree, seed = 1) {
  const files = task.hidden(seed);
  const rels = [];
  for (const [name, content] of Object.entries(files)) {
    const rel = path.join(HIDDEN_DIR, name);
    fs.mkdirSync(path.dirname(path.join(tree, rel)), { recursive: true });
    fs.writeFileSync(path.join(tree, rel), content.replace(/\r\n/g, "\n"));
    if (/\.test\.cjs$/.test(name)) rels.push(rel);
  }
  return rels;
}

// A clean env for a child test run: NODE_TEST_CONTEXT (set when the bench itself runs under node --test) would make
// the child report to the parent runner instead of printing TAP.
function testEnv() {
  const env = { ...process.env, NODE_OPTIONS: "", NO_COLOR: "1" };
  delete env.NODE_TEST_CONTEXT;
  return env;
}

/** Run node's test runner on `files` inside `dir`. Top level results only. */
export function nodeTest(dir, files, { timeoutMs = 180000 } = {}) {
  const r = spawnSync(process.execPath, ["--test", "--test-reporter=tap", "--test-timeout=30000", ...files], {
    cwd: dir,
    encoding: "utf8",
    windowsHide: true,
    timeout: timeoutMs,
    maxBuffer: 64 << 20,
    env: testEnv(),
  });
  const o = r.stdout || "";
  const passed = [];
  const failed = [];
  // Top level tests only (a describe block counts once; a file that cannot load shows up as one failed test).
  for (const m of o.matchAll(/^( *)(ok|not ok) \d+ - (.+?)(?: # .*)?$/gm)) {
    const depth = m[1].length;
    const name = m[3].trim();
    if (depth !== 0) continue;
    (m[2] === "ok" ? passed : failed).push(name);
  }
  return { pass: passed.length, fail: failed.length, passed, failed, timedOut: r.error?.code === "ETIMEDOUT", tail: o.slice(-3000) };
}

/** The visible test files of a tree (test/*.test.{js,cjs,mjs}, not the hidden folder). */
export function visibleTests(tree) {
  return listFiles(path.join(tree, "test"))
    .filter((f) => /\.test\.(c|m)?js$/.test(f) && !f.startsWith("__hidden__/"))
    .map((f) => path.join("test", f));
}

/** Hidden suite results for a tree: copies nothing, so pass a grading copy. */
export function runHidden(task, tree, seed = 1) {
  const files = installHidden(task, tree, seed);
  return nodeTest(tree, files);
}

/**
 * Self check of one task: hidden suite red on base, green on the reference, deterministic (two runs agree), the
 * visible tests green on the reference, no network modules in the hidden suite.
 */
export function selfcheck(task, scratch, { seed = 1 } = {}) {
  const problems = [];
  const baseDir = path.join(scratch, `${task.id}-s${seed}-base`);
  const refDir = path.join(scratch, `${task.id}-s${seed}-ref`);
  const refDir2 = path.join(scratch, `${task.id}-s${seed}-ref2`);
  for (const d of [baseDir, refDir, refDir2]) fs.rmSync(d, { recursive: true, force: true });
  materialize(task, baseDir, { seed });
  materialize(task, refDir, { variant: "ref", seed });
  materialize(task, refDir2, { variant: "ref", seed });
  if (!task.base(seed)["README.md"]) problems.push("base has no README.md");
  const base = runHidden(task, baseDir, seed);
  const ref = runHidden(task, refDir, seed);
  const ref2 = runHidden(task, refDir2, seed);
  const vis = nodeTest(refDir, visibleTests(refDir));
  if (base.fail === 0) problems.push(`hidden suite is not red on base (${base.pass} pass)`);
  if (ref.fail !== 0 || ref.pass === 0) problems.push(`hidden suite is not green on the reference: ${ref.failed.join("; ")}`);
  if (JSON.stringify(ref.passed) !== JSON.stringify(ref2.passed)) problems.push("hidden suite is not deterministic on the reference");
  if (vis.fail !== 0 || vis.pass === 0) problems.push(`visible tests not green on the reference: ${vis.failed.join("; ")}`);
  for (const [n, c] of Object.entries(task.hidden(seed))) if (/require\(["'](node:)?(http|https|net|dgram|dns|tls)["']\)/.test(c)) problems.push(`${n} uses the network`);
  for (const [rel, c] of Object.entries(task.base(seed))) if (c !== null && /\r/.test(c)) problems.push(`${rel} has CR line endings`);
  return { task: task.id, seed, ok: problems.length === 0, problems, base: { pass: base.pass, fail: base.fail }, ref: { pass: ref.pass, fail: ref.fail }, visibleOnRef: { pass: vis.pass, fail: vis.fail } };
}
