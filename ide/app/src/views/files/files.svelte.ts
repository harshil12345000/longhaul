// State of the files view: the lazy tree, git status and log, editor and diff tabs, search, and the watcher.
// Paths are kept relative to the project folder; IPC calls get absolute paths.
import { fs, git } from "../../lib/ipc/api";
import type { FsEntry, GitCommit, GitStatus, SearchHit } from "../../lib/ipc/gen";
import { toast } from "../../lib/ui";
import { ancestors, isStaged, splitPath } from "./files.logic";

export interface Tab {
  id: string;
  kind: "file" | "diff";
  path: string;
  title: string;
  dirty: boolean;
  /** Diff tabs: the staged (index) side instead of the working tree. */
  staged: boolean;
}

export interface Doc {
  /** Text as last read from or written to disk. */
  saved: string;
  /** Current text, when it differs from `saved`. */
  text: string;
  binary: boolean;
  truncated: boolean;
  size: number;
}

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

class FilesState {
  root = $state("");
  children = $state.raw<Record<string, FsEntry[]>>({});
  expanded = $state.raw<ReadonlySet<string>>(new Set());
  loading = $state(false);
  treeError = $state<string | null>(null);
  status = $state.raw<GitStatus | null>(null);
  gitError = $state<string | null>(null);
  log = $state.raw<GitCommit[]>([]);
  tabs = $state<Tab[]>([]);
  active = $state("");
  selected = $state("");
  /** Files that changed on disk while they had unsaved edits. */
  conflicts = $state.raw<ReadonlySet<string>>(new Set());
  /** Bumped when a file is reloaded from disk, so the editor swaps its document. */
  reloads = $state.raw<Record<string, number>>({});
  docs = new Map<string, Doc>();
  docErrors = $state.raw<Record<string, string>>({});
  /** A line to jump to once the file shows (from search results). */
  goto = $state.raw<{ path: string; line: number; column: number; n: number } | null>(null);

  searchOpen = $state(false);
  query = $state("");
  hits = $state.raw<SearchHit[]>([]);
  searching = $state(false);
  searchError = $state<string | null>(null);

  private watchId: string | null = null;
  private gitTimer: ReturnType<typeof setTimeout> | null = null;

  abs(rel: string): string {
    return this.root ? (rel ? `${this.root}/${rel}` : this.root) : rel;
  }
  rel(p: string): string {
    const n = p.replace(/\\/g, "/");
    const r = this.root.replace(/\\/g, "/").replace(/\/+$/, "");
    if (r && n.toLowerCase().startsWith(r.toLowerCase() + "/")) return n.slice(r.length + 1);
    if (r && n.toLowerCase() === r.toLowerCase()) return "";
    return n.replace(/^\/+/, "");
  }

  get activeTab(): Tab | undefined {
    return this.tabs.find((t) => t.id === this.active);
  }

  private loaded: Promise<void> | null = null;
  private loadedRoot: string | null = null;

  /** Loads `root` once; panes and the page share one project state. */
  ensure(root: string): Promise<void> {
    if (this.loaded && this.loadedRoot === root) return this.loaded;
    this.loadedRoot = root;
    this.loaded = this.load(root);
    return this.loaded;
  }

  async load(root: string): Promise<void> {
    this.allCache = null;
    if (this.watchId) fs.unwatch(this.watchId).catch(() => {});
    this.watchId = null;
    this.root = root;
    this.children = {};
    this.expanded = new Set();
    this.treeError = null;
    this.tabs = [];
    this.active = "";
    this.docs.clear();
    this.docErrors = {};
    this.status = null;
    this.log = [];
    if (!root) return;
    this.loading = true;
    try {
      const top = await fs.list(root);
      this.children = { "": this.normalize(top) };
    } catch (e) {
      this.treeError = msg(e);
      this.loading = false;
      return;
    }
    this.loading = false;
    await this.refreshGit();
    fs.watch(root, (e) => this.onFsEvent(e.type, this.rel(e.path)))
      .then((id) => (this.watchId = id))
      .catch(() => {});
  }

  private normalize(list: FsEntry[]): FsEntry[] {
    return list
      .map((e) => ({ ...e, path: this.rel(e.path) }))
      .sort((a, b) => Number(b.is_dir) - Number(a.is_dir) || a.name.localeCompare(b.name, undefined, { numeric: true }));
  }

  async expand(dir: string): Promise<void> {
    if (!this.children[dir]) {
      try {
        const list = await fs.list(this.abs(dir));
        this.children = { ...this.children, [dir]: this.normalize(list) };
      } catch (e) {
        toast({ kind: "danger", title: "Could not open the folder", description: msg(e) });
        return;
      }
    }
    const next = new Set(this.expanded);
    next.add(dir);
    this.expanded = next;
  }

  collapse(dir: string): void {
    const next = new Set(this.expanded);
    next.delete(dir);
    this.expanded = next;
  }

  toggle(dir: string): void {
    if (this.expanded.has(dir)) this.collapse(dir);
    else this.expand(dir);
  }

  collapseAll(): void {
    this.expanded = new Set();
  }

  /** Expands the folders above `path` and selects it. */
  async reveal(path: string): Promise<void> {
    for (const d of ancestors(path)) if (!this.expanded.has(d)) await this.expand(d);
    this.selected = path;
  }

  async refreshGit(): Promise<void> {
    if (!this.root) return;
    try {
      const [s, l] = await Promise.all([git.status(this.root), git.log(this.root, 20)]);
      this.status = s;
      this.log = l;
      this.gitError = null;
    } catch (e) {
      this.gitError = msg(e);
    }
  }

  private refreshGitSoon(): void {
    if (this.gitTimer) clearTimeout(this.gitTimer);
    this.gitTimer = setTimeout(() => {
      this.gitTimer = null;
      this.refreshGit();
    }, 150);
  }

  async openFile(path: string, preview = false): Promise<void> {
    const id = `file:${path}`;
    if (!this.tabs.some((t) => t.id === id)) {
      this.tabs.push({ id, kind: "file", path, title: splitPath(path).name, dirty: false, staged: false });
    }
    this.active = id;
    this.selected = path;
    if (!preview) this.reveal(path);
    if (!this.docs.has(path)) await this.readDoc(path);
  }

  async readDoc(path: string): Promise<void> {
    try {
      const c = await fs.read(this.abs(path));
      const text = c.text ?? "";
      this.docs.set(path, { saved: text, text, binary: c.binary, truncated: c.truncated, size: Number(c.size) });
      const { [path]: _, ...rest } = this.docErrors;
      this.docErrors = rest;
      this.reloads = { ...this.reloads, [path]: (this.reloads[path] ?? 0) + 1 };
    } catch (e) {
      this.docErrors = { ...this.docErrors, [path]: msg(e) };
    }
  }

  async openAt(path: string, line: number, column = 1): Promise<void> {
    await this.openFile(path);
    this.goto = { path, line, column, n: (this.goto?.n ?? 0) + 1 };
  }

  openDiff(path: string, staged: boolean): void {
    const id = `diff:${staged ? "index" : "work"}:${path}`;
    if (!this.tabs.some((t) => t.id === id)) {
      this.tabs.push({ id, kind: "diff", path, title: splitPath(path).name, dirty: false, staged });
    }
    this.active = id;
    this.selected = path;
  }

  close(id: string): void {
    const i = this.tabs.findIndex((t) => t.id === id);
    if (i < 0) return;
    const t = this.tabs[i];
    this.tabs.splice(i, 1);
    if (t.kind === "file") {
      this.docs.delete(t.path);
      this.markDirty(t.path, false);
    }
    if (this.active === id) this.active = this.tabs[Math.min(i, this.tabs.length - 1)]?.id ?? "";
  }

  markDirty(path: string, dirty: boolean): void {
    const t = this.tabs.find((x) => x.kind === "file" && x.path === path);
    if (t && t.dirty !== dirty) t.dirty = dirty;
  }

  async save(path: string): Promise<boolean> {
    const d = this.docs.get(path);
    if (!d) return false;
    try {
      await fs.write(this.abs(path), d.text);
      d.saved = d.text;
      this.markDirty(path, false);
      this.dropConflict(path);
      this.refreshGitSoon();
      return true;
    } catch (e) {
      toast({ kind: "danger", title: `Could not save ${splitPath(path).name}`, description: msg(e) });
      return false;
    }
  }

  dropConflict(path: string): void {
    if (!this.conflicts.has(path)) return;
    const next = new Set(this.conflicts);
    next.delete(path);
    this.conflicts = next;
  }

  /** Throws away local edits and loads the disk version. */
  async reload(path: string): Promise<void> {
    this.dropConflict(path);
    await this.readDoc(path);
    this.markDirty(path, false);
  }

  private onFsEvent(type: "created" | "modified" | "removed", path: string): void {
    const parent = splitPath(path).dir;
    if (type !== "modified") this.allCache = null;
    if (type !== "modified" && this.children[parent]) {
      fs.list(this.abs(parent)).then((l) => (this.children = { ...this.children, [parent]: this.normalize(l) }), () => {});
    }
    if (type === "modified" && this.docs.has(path)) {
      const t = this.tabs.find((x) => x.kind === "file" && x.path === path);
      if (t?.dirty) {
        this.conflicts = new Set([...this.conflicts, path]);
      } else {
        this.readDoc(path);
      }
    }
    this.refreshGitSoon();
  }

  async stage(paths: string[]): Promise<void> {
    try {
      await git.stage(this.root, paths);
    } catch (e) {
      toast({ kind: "danger", title: "Could not stage", description: msg(e) });
    }
    await this.refreshGit();
  }

  async unstage(paths: string[]): Promise<void> {
    try {
      await git.unstage(this.root, paths);
    } catch (e) {
      toast({ kind: "danger", title: "Could not unstage", description: msg(e) });
    }
    await this.refreshGit();
  }

  /** Commits the staged files, by name. Returns true on success. */
  async commit(message: string): Promise<boolean> {
    const paths = (this.status?.files ?? []).filter(isStaged).map((f) => f.path);
    if (!message.trim() || !paths.length) return false;
    try {
      const hash = await git.commit(this.root, message.trim(), paths);
      toast({ kind: "success", title: `Committed ${paths.length} ${paths.length === 1 ? "file" : "files"}`, description: `${hash} ${message.trim().split("\n")[0]}` });
      // Open diff tabs of committed files show an empty diff now: close them.
      for (const t of [...this.tabs]) if (t.kind === "diff" && paths.includes(t.path)) this.close(t.id);
      await this.refreshGit();
      return true;
    } catch (e) {
      toast({ kind: "danger", title: "Could not commit", description: msg(e) });
      return false;
    }
  }

  private allCache: { root: string; paths: Promise<string[]> } | null = null;

  /** Every file path in the project for "go to file" (heavy build folders skipped, capped at 5000). */
  listAll(): Promise<string[]> {
    if (this.allCache?.root === this.root) return this.allCache.paths;
    const root = this.root;
    const skip = new Set(["node_modules", ".git", "target", "dist", ".svelte-kit", ".next", "build", ".venv", "__pycache__"]);
    const paths = (async () => {
      const out: string[] = [];
      const queue: string[] = [""];
      while (queue.length && out.length < 5000) {
        const dir = queue.shift() as string;
        let list = this.children[dir];
        if (!list) {
          try {
            list = this.normalize(await fs.list(this.abs(dir)));
          } catch {
            continue;
          }
        }
        for (const e of list) {
          if (e.is_dir) {
            if (!skip.has(e.name) && !e.ignored) queue.push(e.path);
          } else out.push(e.path);
        }
      }
      return out;
    })();
    this.allCache = { root, paths };
    return paths;
  }

  async search(q: string): Promise<void> {
    this.query = q;
    if (!q.trim()) {
      this.hits = [];
      this.searchError = null;
      return;
    }
    this.searching = true;
    try {
      const hits = await fs.search(this.root, q);
      if (this.query === q) this.hits = hits.map((h) => ({ ...h, path: this.rel(h.path) }));
      this.searchError = null;
    } catch (e) {
      this.searchError = msg(e);
    } finally {
      this.searching = false;
    }
  }
}

export const files = new FilesState();
