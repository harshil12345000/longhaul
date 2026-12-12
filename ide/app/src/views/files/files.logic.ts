// Pure helpers for the files view: unified diff parsing, tree flattening, git decorations, file kinds.
// Erasable TypeScript only (node --experimental-strip-types --test).

export interface DiffLine {
  type: " " | "-" | "+";
  text: string;
}
export interface Hunk {
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  header: string;
  lines: DiffLine[];
}
export interface FileDiff {
  oldPath: string;
  newPath: string;
  isNew: boolean;
  isDeleted: boolean;
  binary: boolean;
  hunks: Hunk[];
}

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$/;
const stripPrefix = (p: string) => p.replace(/^[ab]\//, "");
/** True once a hunk holds as many lines as its header promised. */
function done(h: Hunk): boolean {
  let o = 0;
  let n = 0;
  for (const l of h.lines) {
    if (l.type !== "+") o++;
    if (l.type !== "-") n++;
  }
  return o >= h.oldLines && n >= h.newLines;
}

/** Parses `git diff` output (one or many files). Unknown lines are skipped. */
export function parseUnifiedDiff(text: string): FileDiff[] {
  const files: FileDiff[] = [];
  let cur: FileDiff | null = null;
  let hunk: Hunk | null = null;
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const start = (oldPath = "", newPath = ""): FileDiff => {
    const f: FileDiff = { oldPath, newPath, isNew: false, isDeleted: false, binary: false, hunks: [] };
    files.push(f);
    hunk = null;
    return f;
  };
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (l.startsWith("diff --git ")) {
      const m = /^diff --git (\S+) (\S+)$/.exec(l);
      cur = start(m ? stripPrefix(m[1]) : "", m ? stripPrefix(m[2]) : "");
      continue;
    }
    if (l.startsWith("--- ") && lines[i + 1]?.startsWith("+++ ") && (!hunk || done(hunk))) {
      if (!cur || cur.hunks.length) cur = start();
      const p = l.slice(4).trim();
      if (p === "/dev/null") cur.isNew = true;
      else cur.oldPath = stripPrefix(p);
      hunk = null;
      continue;
    }
    if (l.startsWith("+++ ") && cur && !hunk && lines[i - 1]?.startsWith("--- ")) {
      const p = l.slice(4).trim();
      if (p === "/dev/null") cur.isDeleted = true;
      else cur.newPath = stripPrefix(p);
      continue;
    }
    if (!cur) continue;
    if (l.startsWith("new file mode")) cur.isNew = true;
    else if (l.startsWith("deleted file mode")) cur.isDeleted = true;
    else if (l.startsWith("Binary files")) cur.binary = true;
    const m = HUNK.exec(l);
    if (m) {
      hunk = {
        oldStart: Number(m[1]), oldLines: m[2] === undefined ? 1 : Number(m[2]),
        newStart: Number(m[3]), newLines: m[4] === undefined ? 1 : Number(m[4]), header: m[5] ?? "", lines: [],
      };
      cur.hunks.push(hunk);
      continue;
    }
    if (!hunk) continue;
    const h: Hunk = hunk;
    if (l.startsWith("\\")) continue; // "\ No newline at end of file"
    const t = l[0];
    if (t === " " || t === "-" || t === "+") h.lines.push({ type: t, text: l.slice(1) });
    else if (l === "" && i < lines.length - 1) h.lines.push({ type: " ", text: "" });
  }
  for (const f of files) {
    if (!f.newPath) f.newPath = f.oldPath;
    if (!f.oldPath) f.oldPath = f.newPath;
  }
  return files.filter((f) => f.newPath || f.oldPath);
}

/**
 * Rebuilds the old text from the new text and the diff. Returns null when the context does not match
 * (the file changed since the diff was made); callers then fall back to `hunkDocs`.
 */
export function reverseApply(newText: string, diff: FileDiff): string | null {
  if (diff.isNew) return "";
  const newLines = newText.split("\n");
  const out: string[] = [];
  let at = 0; // index into newLines
  for (const h of diff.hunks) {
    const startIdx = Math.max(0, h.newStart - 1);
    if (startIdx < at) return null;
    out.push(...newLines.slice(at, startIdx));
    at = startIdx;
    for (const l of h.lines) {
      if (l.type === "-") {
        out.push(l.text);
        continue;
      }
      if (newLines[at] !== l.text) return null;
      if (l.type === " ") out.push(l.text);
      at++;
    }
  }
  out.push(...newLines.slice(at));
  return out.join("\n");
}

/** Old and new text made of the hunks only (for a diff string with no file behind it). */
export function hunkDocs(diff: FileDiff): { a: string; b: string } {
  const a: string[] = [];
  const b: string[] = [];
  diff.hunks.forEach((h, i) => {
    if (i > 0) {
      a.push("");
      b.push("");
    }
    for (const l of h.lines) {
      if (l.type !== "+") a.push(l.text);
      if (l.type !== "-") b.push(l.text);
    }
  });
  return { a: a.join("\n"), b: b.join("\n") };
}

/** Added and removed line counts. */
export function diffStats(diff: FileDiff): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const h of diff.hunks) for (const l of h.lines) {
    if (l.type === "+") added++;
    else if (l.type === "-") removed++;
  }
  return { added, removed };
}

/** A unified diff for a new file (git shows untracked files with no diff). */
export function addedFileDiff(path: string, text: string): string {
  const lines = text.endsWith("\n") ? text.slice(0, -1).split("\n") : text.split("\n");
  return [`diff --git a/${path} b/${path}`, "new file mode 100644", "--- /dev/null", `+++ b/${path}`,
    `@@ -0,0 +1,${lines.length} @@`, ...lines.map((l) => "+" + l), ""].join("\n");
}

// ---- tree ----

export interface Entry {
  name: string;
  path: string;
  is_dir: boolean;
}
export interface Row<E extends Entry = Entry> {
  entry: E;
  depth: number;
}

/** Visible rows in order: children of expanded folders follow their folder. */
export function flattenTree<E extends Entry>(children: Readonly<Record<string, readonly E[]>>, expanded: ReadonlySet<string>, root = ""): Row<E>[] {
  const rows: Row<E>[] = [];
  const walk = (dir: string, depth: number) => {
    for (const e of children[dir] ?? []) {
      rows.push({ entry: e, depth });
      if (e.is_dir && expanded.has(e.path)) walk(e.path, depth + 1);
    }
  };
  walk(root, 0);
  return rows;
}

export type GitMark = "M" | "A" | "D" | "R" | "U" | "C";
export interface GitFileLike {
  path: string;
  index: string;
  worktree: string;
}

/** One letter per changed file (worktree wins over index; untracked shows U) and a dot for their folders. */
export function gitMarks(files: readonly GitFileLike[]): { files: Map<string, GitMark>; dirs: Map<string, GitMark> } {
  const out = new Map<string, GitMark>();
  const dirs = new Map<string, GitMark>();
  const rank: Record<GitMark, number> = { C: 5, D: 4, M: 3, R: 2, A: 1, U: 1 };
  for (const f of files) {
    const m = markOf(f);
    out.set(f.path, m);
    const parts = f.path.split("/");
    for (let i = 1; i < parts.length; i++) {
      const d = parts.slice(0, i).join("/");
      const prev = dirs.get(d);
      if (!prev || rank[m] > rank[prev]) dirs.set(d, m);
    }
  }
  return { files: out, dirs };
}

export function markOf(f: GitFileLike): GitMark {
  if (f.index === "?" || f.worktree === "?") return "U";
  if (f.index === "U" || f.worktree === "U") return "C";
  const w = f.worktree.trim();
  const i = f.index.trim();
  const l = w || i;
  if (l === "A") return "A";
  if (l === "D") return "D";
  if (l === "R") return "R";
  return "M";
}

/** True when the file has changes in the index (staged). */
export const isStaged = (f: GitFileLike) => f.index !== " " && f.index !== "?" && f.index !== "";
/** True when the file has changes not yet staged, untracked included. */
export const isUnstaged = (f: GitFileLike) => f.worktree !== " " && f.worktree !== "";

export type FileKind = "code" | "style" | "markup" | "data" | "doc" | "image" | "test" | "config" | "lock" | "other";

/** A coarse kind for the file icon. */
export function fileKind(name: string): FileKind {
  const n = name.toLowerCase();
  if (/\.(test|spec)\.[a-z]+$/.test(n)) return "test";
  if (/(^|\.)lock$|lock\.(json|yaml)$/.test(n)) return "lock";
  if (/^\.|config\.|rc$|\.toml$|\.ini$|^dockerfile/.test(n)) return "config";
  const ext = n.split(".").pop() ?? "";
  if (["ts", "tsx", "js", "jsx", "mjs", "cjs", "rs", "py", "go", "java", "cs", "c", "cpp", "h", "rb", "php", "sh", "ps1"].includes(ext)) return "code";
  if (["css", "scss", "sass", "less"].includes(ext)) return "style";
  if (["html", "svelte", "vue", "astro", "xml", "svg"].includes(ext)) return "markup";
  if (["json", "yaml", "yml", "csv", "sql"].includes(ext)) return "data";
  if (["md", "mdx", "txt", "rst"].includes(ext)) return "doc";
  if (["png", "jpg", "jpeg", "gif", "webp", "ico", "avif", "bmp"].includes(ext)) return "image";
  return "other";
}

const ext = (name: string) => (name.includes(".") ? (name.toLowerCase().split(".").pop() ?? "") : "");

/** Pictures the editor shows as an image (the ones `chat_image` reads; svg is text and opens as code). */
export function canShowImage(name: string): boolean {
  return ["png", "jpg", "jpeg", "gif", "webp", "avif"].includes(ext(name));
}

/** Pages the built-in browser can show from disk. */
export function canPreview(name: string): boolean {
  return ["html", "htm"].includes(ext(name));
}

const BINARY = new Set(["png", "jpg", "jpeg", "gif", "webp", "avif", "ico", "bmp", "exe", "dll", "zip", "gz", "pdf", "woff", "woff2", "ttf", "mp4", "mp3", "wasm"]);

/** The file to show when a project opens: README.md, else the first top level file that is not binary. */
export function firstFileToOpen(top: readonly { name: string; path: string; is_dir: boolean }[]): string | undefined {
  const filesOnly = top.filter((e) => !e.is_dir);
  return (filesOnly.find((e) => e.name.toLowerCase() === "readme.md") ?? filesOnly.find((e) => !BINARY.has(ext(e.name))))?.path;
}

/** Splits "src/lib/cart.ts" into its folder ("src/lib") and name ("cart.ts"). */
export function splitPath(path: string): { dir: string; name: string } {
  const i = path.lastIndexOf("/");
  return i < 0 ? { dir: "", name: path } : { dir: path.slice(0, i), name: path.slice(i + 1) };
}

/** Folders to expand so `path` is visible in the tree. */
export function ancestors(path: string): string[] {
  const parts = path.split("/");
  return parts.slice(0, -1).map((_, i) => parts.slice(0, i + 1).join("/"));
}

/** A display name for the language of a file. */
export function languageLabel(name: string): string {
  const ext = name.toLowerCase().split(".").pop() ?? "";
  const map: Record<string, string> = {
    ts: "TypeScript", tsx: "TypeScript JSX", js: "JavaScript", jsx: "JavaScript JSX", mjs: "JavaScript", svelte: "Svelte",
    json: "JSON", md: "Markdown", css: "CSS", html: "HTML", rs: "Rust", py: "Python", toml: "TOML", yaml: "YAML", yml: "YAML",
  };
  return map[ext] ?? (name.startsWith(".") ? "Plain text" : "Plain text");
}

/**
 * Fuzzy match for "go to file": every query character must appear in order. Higher is better; -1 is no match.
 * Matches in the file name, at word starts and in a row score more; shorter paths win ties.
 */
export function fuzzyScore(query: string, path: string): number {
  const q = query.toLowerCase().replace(/\s+/g, "");
  if (!q) return 0;
  const p = path.toLowerCase();
  const nameStart = p.lastIndexOf("/") + 1;
  const from = (start: number): number => {
    let score = 0;
    let at = start - 1;
    let run = 0;
    for (const ch of q) {
      const i = p.indexOf(ch, at + 1);
      if (i < 0) return -1;
      run = i === at + 1 ? run + 1 : 0;
      score += 1 + run * 2;
      if (i >= nameStart) score += 2;
      const prev = p[i - 1];
      if (i === 0 || prev === "/" || prev === "." || prev === "-" || prev === "_" || prev === "+") score += 3;
      at = i;
    }
    return score;
  };
  // Prefer a match inside the file name; fall back to the whole path.
  const best = Math.max(from(nameStart), from(0));
  return best < 0 ? -1 : best * 100 - path.length;
}

/** The best `limit` paths for `query`, best first. An empty query keeps the given order. */
export function fuzzyFilter(query: string, paths: readonly string[], limit = 50): string[] {
  if (!query.trim()) return paths.slice(0, limit);
  return paths
    .map((p) => ({ p, s: fuzzyScore(query, p) }))
    .filter((x) => x.s >= 0)
    .sort((a, b) => b.s - a.s)
    .slice(0, limit)
    .map((x) => x.p);
}
