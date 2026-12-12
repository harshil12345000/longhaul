// The scratch-root guard. Every run, repo, data folder and grade copy lives under one scratch root passed on the
// command line. The harness refuses a root that:
//   - is relative, a drive root, or the user's home folder itself;
//   - is inside (or is) a git repository, unless that repository's top folder holds the `.bench-throwaway` marker;
//   - already exists, is not empty, and does not hold the `.bench-root` marker the harness writes.
// `inside(root, p)` refuses any write path outside the root.
import fs from "node:fs";
import path from "node:path";
import os from "node:os";

export const ROOT_MARKER = ".bench-root";
export const THROWAWAY_MARKER = ".bench-throwaway";

export class GuardError extends Error {
  constructor(msg) {
    super(msg);
    this.name = "GuardError";
  }
}

const norm = (p) => path.resolve(p).toLowerCase();

/** The nearest folder at or above `p` (which may not exist yet) that holds `.git`, or null. */
export function enclosingRepo(p) {
  let cur = path.resolve(p);
  for (;;) {
    if (fs.existsSync(path.join(cur, ".git"))) return cur;
    const up = path.dirname(cur);
    if (up === cur) return null;
    cur = up;
  }
}

/** Throws GuardError when `root` is not a safe scratch root; otherwise creates it (with the marker) and returns it. */
export function assertScratchRoot(root, { create = true } = {}) {
  if (!root || typeof root !== "string") throw new GuardError("no scratch root given (--root <folder>)");
  if (!path.isAbsolute(root)) throw new GuardError(`the scratch root must be an absolute path: ${root}`);
  const abs = path.resolve(root);
  if (path.dirname(abs) === abs) throw new GuardError(`refusing a drive or filesystem root: ${abs}`);
  if (norm(abs) === norm(os.homedir())) throw new GuardError(`refusing the home folder itself: ${abs}`);
  const repo = enclosingRepo(abs);
  if (repo && !fs.existsSync(path.join(repo, THROWAWAY_MARKER)))
    throw new GuardError(`refusing ${abs}: it is inside the git repository ${repo}, which is not a throwaway (no ${THROWAWAY_MARKER} marker)`);
  if (fs.existsSync(abs)) {
    if (!fs.statSync(abs).isDirectory()) throw new GuardError(`the scratch root is not a folder: ${abs}`);
    const entries = fs.readdirSync(abs);
    if (entries.length && !entries.includes(ROOT_MARKER))
      throw new GuardError(`refusing ${abs}: it is not empty and was not made by the bench (no ${ROOT_MARKER} marker)`);
  }
  if (create) {
    fs.mkdirSync(abs, { recursive: true });
    const m = path.join(abs, ROOT_MARKER);
    if (!fs.existsSync(m)) fs.writeFileSync(m, `bench scratch root, made ${new Date().toISOString()}\n`);
  }
  return abs;
}

/** Throws unless `p` is inside `root` (or is it). Returns the resolved path. */
export function inside(root, p) {
  const r = path.relative(path.resolve(root), path.resolve(p));
  if (r.startsWith("..") || path.isAbsolute(r)) throw new GuardError(`refusing ${p}: outside the scratch root ${root}`);
  return path.resolve(p);
}
