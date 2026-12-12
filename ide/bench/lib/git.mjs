// git for throwaway fixture repos. GIT_CEILING_DIRECTORIES stops git from ever walking up into an outer repository.
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";

export function gitEnv(dir) {
  return { ...process.env, GIT_CEILING_DIRECTORIES: path.dirname(path.resolve(dir)), GIT_TERMINAL_PROMPT: "0", GIT_CONFIG_NOSYSTEM: "1" };
}

export function git(dir, args, { check = true } = {}) {
  const r = spawnSync("git", args, { cwd: dir, encoding: "utf8", env: gitEnv(dir), windowsHide: true, maxBuffer: 64 << 20 });
  if (check && r.status !== 0) throw new Error(`git ${args.join(" ")} in ${dir}: ${r.stderr || r.error}`);
  return (r.stdout || "").trim();
}

/** Make `dir` (already filled) a repo with one base commit on `main`. Returns the commit sha. */
export function initRepo(dir) {
  git(dir, ["init", "-q", "-b", "main"]);
  for (const [k, v] of [
    ["user.name", "Bench Fixture"],
    ["user.email", "bench@example.invalid"],
    ["commit.gpgsign", "false"],
    ["core.autocrlf", "false"],
    ["core.eol", "lf"],
  ])
    git(dir, ["config", k, v]);
  fs.writeFileSync(path.join(dir, ".bench-throwaway"), "throwaway benchmark repo\n");
  const files = git(dir, ["ls-files", "--others", "--exclude-standard"]).split("\n").filter(Boolean);
  for (let i = 0; i < files.length; i += 100) git(dir, ["add", "--", ...files.slice(i, i + 100)]);
  git(dir, ["commit", "-q", "-m", "base"]);
  return git(dir, ["rev-parse", "HEAD"]);
}

/** A unified diff from folder `a` to folder `b` (siblings under `parent`), paths shown relative to each folder. */
export function diffDirs(parent, a, b) {
  const r = spawnSync("git", ["diff", "--no-index", "--no-color", "--src-prefix=a/", "--dst-prefix=b/", a, b], {
    cwd: parent,
    encoding: "utf8",
    env: gitEnv(path.join(parent, a)),
    windowsHide: true,
    maxBuffer: 64 << 20,
  });
  // exit 1 means "there are differences"
  const strip = (s) => s.split(`a/${a}/`).join("a/").split(`b/${b}/`).join("b/");
  return strip(r.stdout || "");
}
