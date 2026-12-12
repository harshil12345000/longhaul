// The project list: folders the person works in, with display names. The title bar
// switcher and the welcome screen read it. Persisted in localStorage `longhaul.app.projects` in the real app and
// `longhaul.browser.projects` in a plain browser (mock data), see storageKey.ts.
// Removing a project only forgets it: files are never touched.
//
//   import { projects } from "../state/projects.svelte";
//   projects.list, projects.active, projects.add(path), projects.remove(id), projects.rename(id, name),
//   projects.select(id), projects.onChange(fn) -> unsubscribe
import { untrack } from "svelte";
import { app } from "./app.svelte";

export interface Project {
  /** Stable id, derived from the normalized path. */
  id: string;
  /** Folder path, forward slashes. */
  path: string;
  /** Display name: the folder name unless renamed. */
  name: string;
  /** The project icon. Missing means "auto": initials on a stable color. */
  icon?: ProjectIconSpec;
  /** The demo project (mock data and the recorded demo). Shown with a "Demo" chip; "Remove demo" hides it. */
  demo?: boolean;
}

/** How a project icon is drawn. Images are resized to 128 px and stored as a data URL in the record. */
export type ProjectIconSpec =
  | { kind: "auto" }
  | { kind: "emoji"; emoji: string }
  | { kind: "image"; dataUrl: string }
  | { kind: "glyph"; glyph: string; hue: number };

import { storageKey } from "./storageKey";

const KEY = storageKey("projects");

export function normalizePath(p: string): string {
  return p.replace(/\\/g, "/").replace(/\/+$/, "");
}
export function projectId(path: string): string {
  return normalizePath(path).toLowerCase();
}
export function folderName(path: string): string {
  return normalizePath(path).split("/").filter(Boolean).pop() ?? path;
}

interface Saved { projects: Project[]; active: string | null }

function load(): Saved | null {
  try {
    const v = localStorage.getItem(KEY);
    if (!v) return null;
    const s = JSON.parse(v) as Saved;
    return Array.isArray(s.projects) ? s : null;
  } catch {
    return null;
  }
}

class Projects {
  list = $state.raw<Project[]>([]);
  activeId = $state<string | null>(null);
  private listeners = new Set<() => void>();
  /** True once the saved list was read (Home shows a skeleton before, never "No recent projects"). */
  loaded = $state(false);

  get active(): Project | null {
    return this.list.find((p) => p.id === this.activeId) ?? null;
  }

  byPath(path: string): Project | null {
    const id = projectId(path);
    return this.list.find((p) => p.id === id) ?? null;
  }

  /** Reads the saved list, or seeds it from the open folder and the recent projects the first time. */
  ensureLoaded(): void {
    if (untrack(() => this.loaded)) return;
    this.loaded = true;
    const saved = load();
    if (saved) {
      this.list = saved.projects;
      this.activeId = saved.active;
    } else {
      const seen = new Set<string>();
      const seed: Project[] = [];
      for (const p of [app.cwd, ...app.recentProjects]) {
        if (!p || seen.has(projectId(p))) continue;
        seen.add(projectId(p));
        seed.push({ id: projectId(p), path: normalizePath(p), name: folderName(p) });
      }
      this.list = seed;
      this.activeId = seed[0]?.id ?? null;
    }
    if (app.cwd) {
      const cur = this.byPath(app.cwd);
      if (cur) this.activeId = cur.id;
    }
    this.save();
  }

  /** Adds a folder (or finds it when already listed) and returns it. Does not select it. */
  add(path: string): Project {
    this.ensureLoaded();
    const found = this.byPath(path);
    if (found) return found;
    const p: Project = { id: projectId(path), path: normalizePath(path), name: folderName(path) };
    this.list = [...this.list, p];
    this.changed();
    return p;
  }

  /** Forgets a project. Never deletes files. */
  remove(id: string): Project | null {
    const p = this.list.find((x) => x.id === id) ?? null;
    if (!p) return null;
    this.list = this.list.filter((x) => x.id !== id);
    if (this.activeId === id) this.activeId = this.list[0]?.id ?? null;
    this.changed();
    return p;
  }

  /** Puts a removed project back where it was (for undo). */
  restore(p: Project, index: number): void {
    if (this.byPath(p.path)) return;
    const next = this.list.slice();
    next.splice(Math.min(index, next.length), 0, p);
    this.list = next;
    this.changed();
  }

  /** Sets or clears (kind "auto") the icon of a project. */
  setIcon(id: string, icon: ProjectIconSpec): void {
    this.list = this.list.map((p) => (p.id === id ? { ...p, icon: icon.kind === "auto" ? undefined : icon } : p));
    this.changed();
  }

  rename(id: string, name: string): void {
    const n = name.trim();
    this.list = this.list.map((p) => (p.id === id ? { ...p, name: n || folderName(p.path) } : p));
    this.changed();
  }

  /** Makes the project active and points the app (terminal, files, git) at its folder. */
  async select(id: string): Promise<void> {
    const p = this.list.find((x) => x.id === id);
    if (!p) return;
    const switching = this.activeId !== id || projectId(app.cwd) !== id;
    this.activeId = id;
    this.changed();
    if (switching) {
      try {
        await app.openProject(p.path);
      } catch {
        // The kernel may be offline; the folder is still the working folder for chat, files and terminal.
        app.cwd = p.path;
      }
    }
  }

  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  private save(): void {
    try {
      localStorage.setItem(KEY, JSON.stringify({ projects: this.list, active: this.activeId } satisfies Saved));
    } catch {
      /* not remembered */
    }
  }

  private changed(): void {
    this.save();
    this.listeners.forEach((f) => f());
  }
}

export const projects = new Projects();
