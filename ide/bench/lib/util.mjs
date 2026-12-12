// Small shared helpers: seeded random numbers, file writes with LF endings, process spawning with a hard timeout
// and a tree kill, JSON lines.
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { spawn, spawnSync } from "node:child_process";

/** mulberry32: a tiny seeded PRNG. Same seed, same sequence, on every machine. */
export function rng(seed) {
  let a = (Number(seed) >>> 0) || 0x9e3779b9;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function shuffle(arr, rand) {
  const a = [...arr];
  for (let i = a.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    [a[i], a[j]] = [a[j], a[i]];
  }
  return a;
}

export const randomId = (bytes = 5) => crypto.randomBytes(bytes).toString("hex");

/** Write `files` ({relpath: content}) under `dir` with LF line endings. A null content deletes the file. */
export function writeTree(dir, files) {
  for (const [rel, content] of Object.entries(files)) {
    const p = path.join(dir, ...rel.split("/"));
    if (content === null) {
      fs.rmSync(p, { force: true });
      continue;
    }
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, String(content).replace(/\r\n/g, "\n"));
  }
}

/** Copy a working tree without `.git`, `node_modules` and the kernel's data folders. */
export function copyTree(src, dst) {
  fs.cpSync(src, dst, {
    recursive: true,
    filter: (s) => {
      const b = path.basename(s);
      return b !== ".git" && b !== "node_modules";
    },
  });
}

/** Every file under `dir` (relative, forward slashes), skipping `.git` and `node_modules`. */
export function listFiles(dir, base = dir) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (e.name === ".git" || e.name === "node_modules") continue;
    const p = path.join(dir, e.name);
    if (e.isDirectory()) out.push(...listFiles(p, base));
    else out.push(path.relative(base, p).split(path.sep).join("/"));
  }
  return out.sort();
}

export function readJsonl(file) {
  if (!fs.existsSync(file)) return [];
  return fs
    .readFileSync(file, "utf8")
    .split("\n")
    .filter((l) => l.trim())
    .map((l) => JSON.parse(l));
}

export function appendJsonl(file, obj) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.appendFileSync(file, JSON.stringify(obj) + "\n");
}

export function writeJson(file, obj) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(obj, null, 2) + "\n");
}

export function killTree(pid) {
  if (!pid) return;
  if (process.platform === "win32") spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"], { windowsHide: true, stdio: "ignore" });
  else {
    try {
      process.kill(-pid, "SIGKILL");
    } catch {
      try {
        process.kill(pid, "SIGKILL");
      } catch {
        /* gone */
      }
    }
  }
}

/** A bin given as a `.js`/`.mjs`/`.cjs` script runs under this node. */
export function resolveCommand(bin, args) {
  if (/\.(c|m)?js$/i.test(bin)) return { cmd: process.execPath, args: [bin, ...args] };
  return { cmd: bin, args };
}

/**
 * Spawn without a shell, feed `input` on stdin, collect output. Resolves on exit, on `timeoutMs` (tree kill) or when
 * `watch()` (called every `watchMs`) returns a reason string (tree kill).
 */
export function run(bin, args, { cwd, env, input, timeoutMs = 10 * 60000, watch, watchMs = 2000, onSpawn } = {}) {
  const { cmd, args: a } = resolveCommand(bin, args);
  return new Promise((resolve) => {
    const t0 = Date.now();
    let child;
    try {
      child = spawn(cmd, a, { cwd, env, windowsHide: true, stdio: ["pipe", "pipe", "pipe"], detached: process.platform !== "win32" });
    } catch (e) {
      resolve({ code: null, stdout: "", stderr: String(e), wall_s: 0, killed: `spawn failed: ${e.message}` });
      return;
    }
    onSpawn?.(child);
    let stdout = "";
    let stderr = "";
    let killed = null;
    child.stdout.setEncoding("utf8").on("data", (d) => (stdout += d));
    child.stderr.setEncoding("utf8").on("data", (d) => (stderr += d));
    child.stdin.on("error", () => {});
    if (input !== undefined) child.stdin.end(input);
    else child.stdin.end();
    const stop = (why) => {
      if (killed) return;
      killed = why;
      killTree(child.pid);
    };
    const timer = setTimeout(() => stop(`timeout after ${Math.round(timeoutMs / 1000)} s`), timeoutMs);
    const poll = watch
      ? setInterval(() => {
          try {
            const why = watch();
            if (why) stop(why);
          } catch {
            /* a watch error never kills the run */
          }
        }, watchMs)
      : null;
    child.on("error", (e) => {
      stderr += String(e);
    });
    child.on("close", (code) => {
      clearTimeout(timer);
      if (poll) clearInterval(poll);
      resolve({ code, stdout, stderr, wall_s: (Date.now() - t0) / 1000, killed });
    });
  });
}

/** sha256 of a file's content with line endings normalized, or null when it does not exist. */
export function fileHash(p) {
  if (!fs.existsSync(p)) return null;
  return crypto.createHash("sha256").update(fs.readFileSync(p, "utf8").replace(/\r\n/g, "\n")).digest("hex");
}

export function parseArgs(argv) {
  const out = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith("--")) {
      const k = a.slice(2);
      const next = argv[i + 1];
      if (next === undefined || next.startsWith("--")) out[k] = true;
      else {
        out[k] = next;
        i++;
      }
    } else out._.push(a);
  }
  return out;
}
