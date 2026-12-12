// The view registry. A view is a folder `src/views/<id>/` whose `index.ts` default-exports a ViewDef.
// The shell finds them with import.meta.glob, so adding a view never edits a shared file.
//
// Views load LAZILY and independently (each index.ts is its own chunk). `loadViews()` runs once before the
// app mounts and uses Promise.allSettled, so a half finished view (a link error such as "does not provide an
// export named ...") fails alone: it is listed in `viewState.failed`, the main area shows an error card with
// Retry, and every other view keeps working.

import type { Component } from "svelte";
import { viewState } from "./viewState.svelte";
import type { FailedView } from "./viewState.svelte";

export interface PaletteCommand {
  id: string;
  title: string;
  /** Group heading in the palette, for example "Run" or "Terminal". */
  section: string;
  hint?: string;
  /** Display only, for example "Ctrl+Shift+D". The shell owns key handling through `shortcut` on views. */
  keys?: string;
  run: () => void | Promise<void>;
}

export interface ViewDef {
  /** Stable id, also the folder name. */
  id: string;
  title: string;
  /** Lucide icon name in PascalCase, for example "MessageSquare". */
  icon: string;
  /** Position in the rail, ascending. */
  order: number;
  /** Where the shell mounts it: a main tab, the bottom dock, or only reachable from the palette. */
  placement: "main" | "dock" | "palette";
  /** Ctrl+<digit> or similar, for example "Ctrl+1". */
  shortcut?: string;
  keywords?: string[];
  component: Component<any>;
  /** Commands this view adds to the command palette. */
  commands?: PaletteCommand[];
}

/** A rail destination. Static, so the rail paints every icon on the first frame, before the view chunks load. */
export interface RailEntry {
  id: string;
  title: string;
  icon: string;
  shortcut?: string;
  /** Bottom group (Settings, Home). */
  bottom?: boolean;
}

/**
 * The rail, in order (LONG-HORIZON-IN-CHAT.md): Chats, Inbox, Memory, Style, Library; Settings and Home at the
 * bottom. Long-horizon jobs live in their chats, so there is no Autopilot destination; the `runs` view stays
 * registered only as the `#runs` deep link to one job.
 */
export const RAIL: RailEntry[] = [
  { id: "chat", title: "Chats", icon: "MessageSquare", shortcut: "Ctrl+1" },
  { id: "review", title: "Inbox", icon: "Inbox" },
  { id: "memory", title: "Memory", icon: "Brain" },
  { id: "taste", title: "Style", icon: "Palette" },
  { id: "library", title: "Library", icon: "Library" },
  { id: "settings", title: "Settings", icon: "Settings", bottom: true },
  { id: "welcome", title: "Home", icon: "House", bottom: true },
];

type Loader = () => Promise<{ default: ViewDef }>;
const loaders = import.meta.glob("../../views/*/index.ts") as Record<string, Loader>;

const idOf = (path: string) => path.split("/").slice(-2, -1)[0] ?? path;
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Every view that loaded, sorted by `order`. The array is updated in place, so module level references stay valid. */
export const views: ViewDef[] = [];

function publish(): void {
  views.sort((a, b) => a.order - b.order);
  viewState.list = [...views];
}

function accept(path: string, mod: { default?: ViewDef } | undefined): void {
  const def = mod?.default;
  if (!def || typeof def !== "object" || !def.id || !def.component) {
    throw new Error(`src/views/${idOf(path)}/index.ts does not default-export a ViewDef`);
  }
  const i = views.findIndex((v) => v.id === def.id);
  if (i >= 0) views[i] = def;
  else views.push(def);
}

let loading: Promise<void> | null = null;
const single = new Map<string, Promise<boolean>>();

/**
 * Loads one view early (for example the one in the URL hash) so the shell can show it before the other
 * chunks arrive. Returns true when it loaded. loadViews() later reuses the same module.
 */
export function loadView(id: string): Promise<boolean> {
  const path = Object.keys(loaders).find((p) => idOf(p) === id);
  if (!path) return Promise.resolve(false);
  let p = single.get(id);
  if (!p) {
    p = loaders[path]().then(
      (mod) => {
        try {
          accept(path, mod);
          publish();
          return true;
        } catch {
          return false;
        }
      },
      () => false,
    );
    single.set(id, p);
  }
  return p;
}

/** Loads every view once. Never throws: failures land in `viewState.failed`. */
export function loadViews(): Promise<void> {
  loading ??= (async () => {
    const paths = Object.keys(loaders);
    const results = await Promise.allSettled(paths.map((p) => loaders[p]()));
    const failed: FailedView[] = [];
    results.forEach((r, k) => {
      const path = paths[k];
      try {
        if (r.status === "rejected") throw r.reason;
        accept(path, r.value);
      } catch (e) {
        failed.push({ id: idOf(path), error: message(e) });
        console.warn(`[longhaul] view "${idOf(path)}" did not load:`, e);
      }
    });
    publish();
    viewState.failed = failed;
    viewState.loaded = true;
  })();
  return loading;
}

/**
 * Imports one failed view again. In dev the URL gets a cache-busting query, because a browser remembers a
 * failed module. Returns true when it loaded.
 */
export async function retryView(id: string): Promise<boolean> {
  const path = Object.keys(loaders).find((p) => idOf(p) === id);
  if (!path) return false;
  try {
    let mod: { default?: ViewDef };
    if (import.meta.env.DEV) {
      const url = new URL(path, import.meta.url);
      url.searchParams.set("t", String(Date.now()));
      mod = await import(/* @vite-ignore */ url.href);
    } else {
      mod = await loaders[path]();
    }
    accept(path, mod);
    publish();
    viewState.failed = viewState.failed.filter((f) => f.id !== id);
    return true;
  } catch (e) {
    viewState.failed = viewState.failed.map((f) => (f.id === id ? { id, error: message(e) } : f));
    return false;
  }
}

export function viewById(id: string): ViewDef | undefined {
  return views.find((v) => v.id === id);
}

export function failedView(id: string): FailedView | undefined {
  return viewState.failed.find((f) => f.id === id);
}
