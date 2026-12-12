// The customizable layout: the order of projects, of chats inside a project, of the right panel tabs and
// of the rail, plus hidden tabs and rail items and how each project sorts its chats. Pure rules live in
// layout.logic.ts.
//
// Saved in localStorage only (`longhaul.app.layout` in the real app, `longhaul.browser.layout` in a plain
// browser): the backend settings file is typed and has no free slot for it. Chat order is per project; the panel
// tab order and the rail are the same everywhere.
//
//   import { layout } from "../../lib/state/layout.svelte";
//   layout.projectsInOrder(projects.list); layout.moveProject(id, 2); layout.hideTab("terminal"); layout.reset();

import { storageKey } from "./storageKey";
import { type ChatSort, type Layout, RAIL_LOCKED, applyOrder, emptyLayout, hide, parseLayout, reorder, show, shownTabs, sortChats } from "./layout.logic";
import {
  type GroupBy, type ProjectView, type ShowOpts, type SortDir, addSection, defaultView, deleteSection, isDefaultView, moveSection, naturalDir,
  pruneMembers, renameSection, resetView, setSection,
} from "./chatView.logic";

const KEY = storageKey("layout");
const DEFAULT_VIEW: ProjectView = defaultView();

function read(): Layout {
  try {
    return parseLayout(localStorage.getItem(KEY));
  } catch {
    return emptyLayout();
  }
}

class LayoutStore {
  state = $state.raw<Layout>(read());

  private set(patch: Partial<Layout>): void {
    this.state = { ...this.state, ...patch };
    try {
      localStorage.setItem(KEY, JSON.stringify(this.state));
    } catch {
      /* not remembered */
    }
  }

  // ---------------------------------------------------------------- projects
  projectsInOrder<T extends { id: string }>(list: T[]): T[] {
    return applyOrder(list, (p) => p.id, this.state.projects, "end");
  }
  /** Moves a project to index `to` of the list as shown. */
  moveProject(shown: string[], id: string, to: number): void {
    this.set({ projects: reorder(this.state.projects, shown, id, to) });
  }

  // ---------------------------------------------------------------- chats inside a project
  sortOf(projectId: string): ChatSort {
    return this.state.sort[projectId] ?? "recent";
  }
  /** Picks a sort; the direction starts at that sort's natural one (newest first, or A to Z for names). */
  setSort(projectId: string, mode: ChatSort): void {
    const v = this.viewOf(projectId);
    this.set({ sort: { ...this.state.sort, [projectId]: mode }, views: { ...this.state.views, [projectId]: { ...v, dir: naturalDir(mode) } } });
  }

  // ---------------------------------------------------------------- how a project's chats are shown
  viewOf(projectId: string): ProjectView {
    return this.state.views[projectId] ?? DEFAULT_VIEW;
  }
  private setView(projectId: string, next: ProjectView): void {
    if (next === this.viewOf(projectId)) return;
    this.set({ views: { ...this.state.views, [projectId]: next } });
  }
  setGroup(projectId: string, group: GroupBy): void {
    this.setView(projectId, { ...this.viewOf(projectId), group });
  }
  setDir(projectId: string, dir: SortDir): void {
    this.setView(projectId, { ...this.viewOf(projectId), dir });
  }
  setShow(projectId: string, key: keyof ShowOpts, on: boolean): void {
    const v = this.viewOf(projectId);
    this.setView(projectId, { ...v, show: { ...v.show, [key]: on } });
  }
  /** Folds a group shut or opens it (keys from buildView). */
  toggleGroup(projectId: string, key: string): void {
    const v = this.viewOf(projectId);
    this.setView(projectId, { ...v, collapsed: v.collapsed.includes(key) ? v.collapsed.filter((k) => k !== key) : [...v.collapsed, key] });
  }
  /** True when group by, sort, direction, show and folds are all at their default. */
  isDefaultView(projectId: string): boolean {
    return isDefaultView(this.viewOf(projectId), this.state.sort[projectId]);
  }
  /** Back to the default view options; sections and the manual order stay. */
  resetView(projectId: string): void {
    const sort = { ...this.state.sort };
    delete sort[projectId];
    this.set({ sort, views: { ...this.state.views, [projectId]: resetView(this.viewOf(projectId)) } });
  }
  /** Adds a section and returns its id. */
  addSection(projectId: string, name: string): string {
    const id = `s${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
    this.setView(projectId, addSection(this.viewOf(projectId), id, name));
    return id;
  }
  renameSection(projectId: string, id: string, name: string): void {
    this.setView(projectId, renameSection(this.viewOf(projectId), id, name));
  }
  moveSection(projectId: string, id: string, dir: -1 | 1): void {
    this.setView(projectId, moveSection(this.viewOf(projectId), id, dir));
  }
  deleteSection(projectId: string, id: string): void {
    this.setView(projectId, deleteSection(this.viewOf(projectId), id));
  }
  setSection(projectId: string, sessionId: string, sectionId: string | null): void {
    this.setView(projectId, setSection(this.viewOf(projectId), sessionId, sectionId));
  }
  /** Forgets section entries of chats the project no longer has. */
  pruneSections(projectId: string, known: ReadonlySet<string>): void {
    const v = this.state.views[projectId];
    if (v) this.setView(projectId, pruneMembers(v, known));
  }
  chatsInOrder<T>(projectId: string, items: T[], idOf: (t: T) => string, nameOf: (t: T) => string): T[] {
    return sortChats(items, idOf, nameOf, this.state.sort[projectId], this.state.chats[projectId]);
  }
  /** Moves a chat inside its group (`shown`: the group's chat ids as shown; `all`: every chat id of the project as
   *  shown, the starting order when the project was not in its own order yet). The project switches to its own order. */
  moveChat(projectId: string, shown: string[], id: string, to: number, all: string[] = shown): void {
    const base = this.sortOf(projectId) === "manual" ? (this.state.chats[projectId] ?? all) : all;
    this.set({
      chats: { ...this.state.chats, [projectId]: reorder(base, shown, id, to).slice(0, 500) },
      sort: { ...this.state.sort, [projectId]: "manual" },
    });
  }

  // ---------------------------------------------------------------- right panel tabs
  tabsInOrder<T>(tabs: T[], idOf: (t: T) => string, current?: string | null): T[] {
    return shownTabs(tabs, idOf, this.state.panelTabs, this.state.panelHidden, current);
  }
  hiddenTabs<T>(tabs: T[], idOf: (t: T) => string): T[] {
    return applyOrder(tabs, idOf, this.state.panelTabs, "end").filter((t) => this.state.panelHidden.includes(idOf(t)));
  }
  moveTab(shown: string[], id: string, to: number): void {
    this.set({ panelTabs: reorder(this.state.panelTabs, shown, id, to) });
  }
  /** Hides a tab (never the last one shown). `all`: the tabs this chat has. */
  hideTab(id: string, all: string[]): boolean {
    const next = hide(this.state.panelHidden, id, all);
    if (next.length === this.state.panelHidden.length) return false;
    this.set({ panelHidden: next });
    return true;
  }
  showTab(id: string): void {
    this.set({ panelHidden: show(this.state.panelHidden, id) });
  }

  // ---------------------------------------------------------------- rail
  railInOrder<T extends { id: string }>(items: T[]): T[] {
    return applyOrder(items, (r) => r.id, this.state.rail, "end").filter((r) => !this.state.railHidden.includes(r.id));
  }
  /** Every top rail item in order, hidden ones included (Settings, General, Layout). */
  railAll<T extends { id: string }>(items: T[]): T[] {
    return applyOrder(items, (r) => r.id, this.state.rail, "end");
  }
  railHidden(id: string): boolean {
    return this.state.railHidden.includes(id);
  }
  canHideRail(id: string): boolean {
    return !(RAIL_LOCKED as readonly string[]).includes(id);
  }
  moveRail(shown: string[], id: string, to: number): void {
    this.set({ rail: reorder(this.state.rail, shown, id, to) });
  }
  setRailHidden(id: string, hidden: boolean, all: string[]): void {
    this.set({ railHidden: hidden ? hide(this.state.railHidden, id, all, RAIL_LOCKED) : show(this.state.railHidden, id) });
  }

  /** True when anything differs from the default. */
  get custom(): boolean {
    // Sections do not count: Reset layout keeps them.
    const views = Object.values(this.state.views).some((v) => !isDefaultView(v, undefined));
    return views || JSON.stringify({ ...this.state, views: {} }) !== JSON.stringify(emptyLayout());
  }
  /** Back to the default layout. Returns the old one, for undo. */
  reset(): Layout {
    const old = this.state;
    // Sections are the owner's own content, not layout: they stay (with their chats) when the layout resets.
    const views: Record<string, ProjectView> = {};
    for (const [pid, v] of Object.entries(old.views)) if (v.sections.length) views[pid] = { ...defaultView(), sections: v.sections, members: v.members };
    this.set({ ...emptyLayout(), views });
    return old;
  }
  restore(l: Layout): void {
    this.set(l);
  }
}

export const layout = new LayoutStore();
