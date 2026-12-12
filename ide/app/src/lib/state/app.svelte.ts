// Global app state, owned by the shell. Other views READ it and call its methods; they do not
// add fields to it (put view local state in the view's own `*.svelte.ts`).
// Large arrays use $state.raw (no deep proxies).

import { git, kernel, settings as settingsApi, system } from "../ipc/api";
import { isTauri } from "../ipc/index";
import type { KernelEvent, ProviderState, Record as LedgerRecord, RunId, RunSummary, RunView } from "../ipc/gen";
import type { AppInfo, Settings } from "../ipc/gen";
import { viewById, views } from "../shell/registry";
import { storageKey } from "./storageKey";
import { toast } from "../ui/toast.svelte";
import { fs as files } from "../ipc/api";

export type KernelState = "starting" | "ready" | "offline";
export type Theme = "dark" | "light";

const RECENT_KEY = storageKey("recentProjects");
const LAYOUT_KEY = storageKey("layout");
const LOG_LIMIT = 300;

function readJson<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}

const layout = readJson(LAYOUT_KEY, { sidebarOpen: true, sidebarWidth: 248, dockHeight: 240 });

/** The project folder does not exist any more (moved or deleted). */
export class FolderGoneError extends Error {
  readonly path: string;
  constructor(path: string) {
    super(`${path} does not exist`);
    this.path = path;
  }
}

/** The kernel refused or failed to open a folder that does exist. */
export class ProjectOpenError extends Error {
  constructor(path: string, cause: unknown) {
    super(`Could not open ${path}: ${cause instanceof Error ? cause.message : String(cause)}`);
  }
}

class AppState {
  /** The repository folder everything is relative to. Empty until a project is chosen. */
  cwd = $state("");
  settings = $state.raw<Settings | null>(null);
  appInfo = $state.raw<AppInfo | null>(null);
  runs = $state.raw<RunSummary[]>([]);
  activeRun = $state<RunId | null>(null);
  /** Latest projection of the active run (coalesced by the kernel to at most 10 per second). */
  runView = $state.raw<RunView | null>(null);
  providers = $state.raw<ProviderState[]>([]);
  /** The main tab that is showing (a ViewDef id). */
  activeView = $state("chat");
  /** Main views open as tabs, in order. */
  openTabs = $state<string[]>([]);
  /** The dock tab that is showing, or "" when the dock is closed. */
  dockView = $state("");
  /** Last dock tab, so Ctrl+Backtick reopens it. */
  lastDockView = $state("log");
  paletteOpen = $state(false);
  shortcutsOpen = $state(false);
  ready = $state(false);

  kernelState = $state<KernelState>("starting");
  /** Plain words for the last boot failure, or null. */
  bootError = $state<string | null>(null);
  /** The theme actually applied ("system" resolved). */
  theme = $state<Theme>("dark");
  /** Recent ledger records for the live log, newest last. */
  records = $state.raw<LedgerRecord[]>([]);
  /** Retired steps seen this session; the wheel mark turns one detent per retire. */
  retires = $state(0);
  /** Current git branch of the project folder, when known. */
  branch = $state<string | null>(null);
  recentProjects = $state<string[]>(readJson<string[]>(RECENT_KEY, []));
  /** Rail badges per view id. Views set them with setBadge. */
  badges = $state<Record<string, number>>({});

  sidebarOpen = $state<boolean>(layout.sidebarOpen);
  sidebarWidth = $state<number>(layout.sidebarWidth);
  dockHeight = $state<number>(layout.dockHeight);

  get projectName(): string {
    return this.cwd.split(/[\\/]/).filter(Boolean).pop() ?? "";
  }

  get activeRunSummary(): RunSummary | null {
    return this.runs.find((r) => r.run === this.activeRun) ?? null;
  }

  /** Shows a main view (adds a tab) or a dock view (opens the dock). Also updates the URL hash. */
  open(viewId: string): void {
    const v = viewById(viewId);
    if (v?.placement === "dock") {
      this.openDock(viewId);
      return;
    }
    if (!this.openTabs.includes(viewId)) this.openTabs = [...this.openTabs, viewId];
    this.activeView = viewId;
    if (typeof location !== "undefined" && location.hash.split("?")[0] !== `#${viewId}`) history.replaceState(null, "", `#${viewId}`);
  }

  closeTab(viewId: string): void {
    const i = this.openTabs.indexOf(viewId);
    if (i < 0) return;
    const next = this.openTabs.filter((t) => t !== viewId);
    this.openTabs = next;
    if (this.activeView === viewId) {
      const fallback = next[Math.max(0, i - 1)] ?? this.defaultView();
      this.open(fallback);
    }
  }

  openDock(viewId = this.lastDockView): void {
    this.dockView = viewId;
    this.lastDockView = viewId;
  }

  toggleDock(): void {
    if (this.dockView) this.dockView = "";
    else this.openDock();
  }

  toggleSidebar(): void {
    this.sidebarOpen = !this.sidebarOpen;
    this.saveLayout();
  }

  saveLayout(): void {
    try {
      localStorage.setItem(LAYOUT_KEY, JSON.stringify({ sidebarOpen: this.sidebarOpen, sidebarWidth: this.sidebarWidth, dockHeight: this.dockHeight }));
    } catch {
      /* storage full or blocked: layout just is not remembered */
    }
  }

  setBadge(viewId: string, count: number): void {
    if ((this.badges[viewId] ?? 0) === count) return;
    this.badges = { ...this.badges, [viewId]: count };
  }

  /** The view to show when nothing else is asked for: welcome without a project, else chat or the first main view. */
  defaultView(): string {
    if (!this.cwd && viewById("welcome")) return "welcome";
    const main = views.filter((v) => v.placement === "main" && v.id !== "welcome");
    return (viewById("chat") ? "chat" : main[0]?.id) ?? "welcome";
  }

  private viewListeners = new Set<(v: RunView) => void>();

  /** Every view the kernel pushes, for any run (the jobs store keeps all of them). Returns unsubscribe. */
  onView(fn: (v: RunView) => void): () => void {
    this.viewListeners.add(fn);
    return () => this.viewListeners.delete(fn);
  }

  handleKernelEvent(e: KernelEvent): void {
    if (e.type === "view") for (const fn of this.viewListeners) fn(e.view);
    if (e.type === "view" && (this.activeRun === null || e.view.summary.run === this.activeRun)) {
      this.activeRun = e.view.summary.run;
      this.runView = e.view;
      // The Inbox badge is the jobs store's Needs you count (one count per fact); the shell writes it.
      const i = this.runs.findIndex((r) => r.run === e.view.summary.run);
      if (i >= 0) this.runs = this.runs.map((r, k) => (k === i ? e.view.summary : r));
    } else if (e.type === "providers") {
      this.providers = e.providers;
    } else if (e.type === "view") {
      // A view of another run (a second job of this project): keep its summary current in the run list.
      const i = this.runs.findIndex((r) => r.run === e.view.summary.run);
      if (i >= 0 && this.runs[i].status !== e.view.summary.status) this.runs = this.runs.map((r, k) => (k === i ? e.view.summary : r));
    } else if (e.type === "record") {
      const next = this.records.length >= LOG_LIMIT ? this.records.slice(-LOG_LIMIT + 1) : this.records.slice();
      next.push(e.record);
      this.records = next;
      if (e.record.event.type === "retire_commit") this.retires++;
    }
  }

  /** Applies theme, density, motion, font size and zoom to <html>. */
  applyAppearance(s: Settings | null = this.settings): void {
    if (typeof document === "undefined") return;
    const a = s?.appearance;
    const prefersLight = typeof matchMedia !== "undefined" && matchMedia("(prefers-color-scheme: light)").matches;
    const theme: Theme = a?.theme === "light" || a?.theme === "dark" ? a.theme : prefersLight ? "light" : "dark";
    this.theme = theme;
    const html = document.documentElement;
    html.dataset.theme = theme;
    html.dataset.density = a?.density === "compact" ? "compact" : "comfortable";
    if (a?.reduce_motion) html.dataset.motion = "reduce";
    else delete html.dataset.motion;
    html.style.fontSize = a && a.ui_font_size !== 13 ? `${(a.ui_font_size / 13) * 16}px` : "";
    html.style.setProperty("zoom", a && a.zoom && a.zoom !== 1 ? String(a.zoom) : "");
    // Accent hue: tokens.css derives --accent, --accent-ink and --accent-wash from it per theme.
    const hue = a && Number.isFinite(a.accent_hue) ? ((a.accent_hue % 360) + 360) % 360 : 88;
    if (hue === 88) html.style.removeProperty("--accent-hue");
    else html.style.setProperty("--accent-hue", String(hue));
  }

  /** Writes a settings patch through the backend and applies the result. */
  async setSettings(patch: Parameters<typeof settingsApi.set>[0]): Promise<void> {
    this.settings = await settingsApi.set(patch);
    this.applyAppearance();
  }

  rememberProject(path: string): void {
    const list = [path, ...this.recentProjects.filter((p) => p !== path)].slice(0, 8);
    this.recentProjects = list;
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(list));
    } catch {
      /* not remembered */
    }
  }

  /** Asks for a folder and opens it as the project. Returns false when the person cancelled. */
  async chooseProject(): Promise<boolean> {
    const path = await system.pickFolder();
    if (!path) return false;
    await this.openProject(path);
    return true;
  }

  /**
   * Opens a folder as the project. A folder that no longer exists is not an error of Longhaul: it shows
   * "This folder is gone" with Remove from list, and the app stays on Home. Other failures throw.
   */
  async openProject(path: string): Promise<void> {
    const previous = this.cwd;
    this.cwd = path;
    try {
      await this.connectKernel(path);
    } catch (e) {
      if (e instanceof FolderGoneError) {
        this.cwd = previous === path ? "" : previous;
        this.reportGone(path);
        return;
      }
      throw e;
    }
    this.rememberProject(path);
    if (this.activeView === "welcome") this.open(this.defaultView());
  }

  /** Projects whose folder was found missing this session (views may show them dimmed). */
  goneFolders = $state<string[]>([]);

  private reportGone(path: string): void {
    if (!this.goneFolders.includes(path)) this.goneFolders = [...this.goneFolders, path];
    this.kernelState = "ready";
    if (this.activeView !== "welcome" && !this.cwd) this.open("welcome");
    toast({
      kind: "danger",
      title: "This folder is gone",
      description: `${path} was moved or deleted. Pick it again from its new place, or remove it from the list.`,
      duration: 0,
      action: { label: "Remove from list", run: () => void this.forgetFolder(path) },
    });
  }

  /** Removes a folder from the recent list and the project list. Never touches files. */
  async forgetFolder(path: string): Promise<void> {
    const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
    this.recentProjects = this.recentProjects.filter((p) => norm(p) !== norm(path));
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(this.recentProjects));
    } catch {
      /* not remembered */
    }
    // Dynamic import: projects.svelte.ts imports this file.
    const { projects } = await import("./projects.svelte");
    const p = projects.byPath(path);
    if (p) projects.remove(p.id);
    this.goneFolders = this.goneFolders.filter((g) => g !== path);
  }

  private subscribed = false;

  private async connectKernel(cwd: string): Promise<void> {
    this.kernelState = "starting";
    // Check the folder first, so a moved or deleted folder is not reported as a backend failure.
    try {
      await files.list(cwd);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      if (/does not exist|not found|cannot find/i.test(msg)) throw new FolderGoneError(cwd);
      // Any other answer (for example access denied) still lets the kernel give the real reason below.
    }
    try {
      await kernel.open(cwd);
      if (!this.subscribed) {
        await kernel.subscribe((e) => this.handleKernelEvent(e));
        this.subscribed = true;
      }
      this.runs = await kernel.runs();
      const live = this.runs.find((r) => r.status === "running");
      if (this.activeRun === null && live) this.activeRun = live.run;
      this.kernelState = "ready";
    } catch (e) {
      this.kernelState = "offline";
      throw new ProjectOpenError(cwd, e);
    }
    git.status(cwd).then((s) => (this.branch = s.branch), () => (this.branch = null));
  }

  /** Plain words for the last failure to open the project (not a backend outage), or null. */
  projectError = $state<string | null>(null);

  /**
   * Loads settings and app info, applies the appearance, opens the last project and subscribes to the kernel.
   * Never throws. Three kinds of trouble are kept apart: the backend did not answer (`bootError`), the
   * remembered folder is gone (a "This folder is gone" toast, Home stays open), and the project could not be
   * opened for another reason (`projectError`). Without a project the start page is Home.
   */
  async boot(cwd?: string): Promise<void> {
    // Browser mocks register in a microtask after the module graph runs; let them land first.
    if (!isTauri) await new Promise((r) => setTimeout(r, 0));
    this.bootError = null;
    this.projectError = null;
    this.applyAppearance(null);
    try {
      this.settings = await settingsApi.get();
      this.applyAppearance();
      this.appInfo = await system.appInfo();
    } catch (e) {
      this.bootError = e instanceof Error ? e.message : String(e);
      this.kernelState = "offline";
      this.ready = true;
      return;
    }
    const restore = this.settings.general.restore_session;
    const target = cwd ?? (restore ? (this.recentProjects[0] ?? "") : "");
    if (!target) {
      this.kernelState = "ready";
      this.ready = true;
      return;
    }
    this.cwd = target;
    try {
      await this.connectKernel(target);
    } catch (e) {
      this.cwd = "";
      if (e instanceof FolderGoneError) this.reportGone(target);
      else this.projectError = e instanceof ProjectOpenError ? e.message : String(e);
    } finally {
      this.ready = true;
    }
  }
}

export const app = new AppState();
