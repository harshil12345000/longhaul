// Build a task's generators from the folders next to its task.mjs: base/ (the repo), ref/ (overlay with the
// reference solution; ref/.delete lists files the reference removes), hidden/ (the hidden suite).
// Files are read at call time, line endings normalized to LF, paths as forward slashes.
// `subst(seed)` may return {placeholder: value} pairs replaced in every file (the long job generators use it so
// that repeats with another seed differ slightly); `extra(seed)` may return more generated files per folder:
// { base?: {...}, ref?: {...}, hidden?: {...} }.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { listFiles } from "./util.mjs";

const read = (dir, skip = []) => {
  const out = {};
  if (!fs.existsSync(dir)) return out;
  for (const rel of listFiles(dir)) if (!skip.includes(rel)) out[rel] = fs.readFileSync(path.join(dir, ...rel.split("/")), "utf8").replace(/\r\n/g, "\n");
  return out;
};

export function fromDirs(metaUrl, { subst, extra } = {}) {
  const here = path.dirname(fileURLToPath(metaUrl));
  const apply = (files, seed) => {
    const pairs = Object.entries(subst ? subst(seed) : {});
    for (const k of Object.keys(files)) if (files[k] !== null) for (const [from, to] of pairs) files[k] = files[k].split(from).join(String(to));
    return files;
  };
  const more = (seed, part) => (extra ? extra(seed)[part] || {} : {});
  return {
    base: (seed = 1) => apply({ ...read(path.join(here, "base")), ...more(seed, "base") }, seed),
    ref: (seed = 1) => {
      const dir = path.join(here, "ref");
      const files = apply({ ...read(dir, [".delete"]), ...more(seed, "ref") }, seed);
      const del = path.join(dir, ".delete");
      if (fs.existsSync(del)) for (const l of fs.readFileSync(del, "utf8").split(/\r?\n/).map((s) => s.trim()).filter(Boolean)) files[l] = null;
      return files;
    },
    hidden: (seed = 1) => apply({ ...read(path.join(here, "hidden")), ...more(seed, "hidden") }, seed),
  };
}
