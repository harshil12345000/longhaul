// State of the Memory page: the facts from the backend, the search, what waits for your OK, and the actions.
// It also tells the rail whether Memory earns its place (`useful`, memory.logic memoryUseful) and keeps the rail
// badge at the number of things waiting. It loads by itself when the project changes, so the rail knows
// without the page being opened.
import { untrack } from "svelte";
import { app } from "../../lib/state/app.svelte";
import { toast } from "../../lib/ui";
import { NotConnected, memoryApi } from "./memory.ipc";
import type { MemoryPatch } from "./memory.ipc";
import { NO_FILTERS, filterIds, memoryUseful, rank } from "./memory.logic";
import type { Filters, MemoryGraph, MemoryItem, MemoryType } from "./memory.logic";

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

class MemoryStore {
  graph = $state.raw<MemoryGraph | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  /** The real app has no memory backend yet: say so instead of showing anything made up. */
  unavailable = $state(false);
  filters = $state.raw<Filters>(NO_FILTERS);
  busy = $state(false);
  now = $state(Date.now());
  /** Desktop: the ids the backend's full text search found for the query, best first (null: no query). */
  hits = $state.raw<string[] | null>(null);
  /** The desktop app never confirms what a chat learned on its own. */
  readonly real = memoryApi.real;

  readonly items = $derived(this.graph?.items ?? []);
  readonly pending = $derived(this.graph?.pending ?? []);
  readonly shown = $derived.by(() => {
    if (!this.hits) {
      const ok = filterIds(this.items, this.filters, this.now);
      return rank(this.items).filter((i) => ok.has(i.id));
    }
    const byId = new Map(this.items.map((i) => [i.id, i]));
    return this.hits.map((id) => byId.get(id)).filter((i): i is MemoryItem => !!i);
  });
  /** The rail shows Memory only when this is true (or while the page is open). */
  readonly useful = $derived(memoryUseful({ items: this.items.length, pending: this.pending.length, unavailable: this.unavailable, error: !!this.error }));

  private loaded = "";
  private searchTimer: ReturnType<typeof setTimeout> | undefined;
  private searchSeq = 0;

  constructor() {
    // Load when the project changes, and keep the rail badge at the number waiting for your OK.
    $effect.root(() => {
      $effect(() => {
        void app.cwd;
        void app.projectName;
        if (!app.ready) return;
        untrack(() => void this.load());
      });
      $effect(() => {
        const n = this.pending.length;
        untrack(() => app.setBadge("memory", n));
      });
    });
  }

  async load(force = false): Promise<void> {
    const project = app.projectName || "my-project";
    const key = this.real ? (app.cwd ?? "") : project;
    if (!force && (this.loading || this.loaded === key)) return;
    this.loading = true;
    this.error = null;
    try {
      const g = await memoryApi.graph(project);
      this.now = Date.now();
      this.graph = g;
      this.unavailable = false;
      this.loaded = key;
    } catch (e) {
      if (e instanceof NotConnected) this.unavailable = true;
      else this.error = msg(e);
    } finally {
      this.loading = false;
    }
  }

  setQuery(query: string): void {
    this.filters = { ...this.filters, query };
    if (this.real) this.search(query);
  }

  /** Desktop: ask the backend's full text search (ranked), a moment after typing stops. */
  private search(query: string): void {
    clearTimeout(this.searchTimer);
    const seq = ++this.searchSeq;
    if (!query.trim()) {
      this.hits = null;
      return;
    }
    this.searchTimer = setTimeout(async () => {
      try {
        const ids = await memoryApi.search(query);
        if (seq === this.searchSeq) this.hits = ids;
      } catch {
        if (seq === this.searchSeq) this.hits = null; // fall back to the page's own word match
      }
    }, 150);
  }

  private replace(item: MemoryItem): void {
    if (!this.graph) return;
    this.graph = { ...this.graph, items: this.graph.items.map((i) => (i.id === item.id ? item : i)) };
  }

  async update(id: string, patch: MemoryPatch, done: string): Promise<boolean> {
    try {
      const item = await memoryApi.update(id, patch);
      this.replace(item);
      toast({ kind: "success", title: done });
      return true;
    } catch (e) {
      toast({ kind: "danger", title: "That did not save", description: msg(e) });
      return false;
    }
  }

  async forget(id: string): Promise<void> {
    const g = this.graph;
    if (!g) return;
    try {
      await memoryApi.forget(id);
      this.graph = { ...g, items: g.items.filter((i) => i.id !== id), links: g.links.filter((l) => l.from !== id && l.to !== id) };
      toast({ title: "Forgotten", description: "Agents no longer get it." });
    } catch (e) {
      toast({ kind: "danger", title: "Could not forget that", description: msg(e) });
    }
  }

  async add(type: MemoryType, title: string, text: string): Promise<boolean> {
    const g = this.graph;
    if (!g) return false;
    try {
      const it = await memoryApi.add(type, title, text);
      this.graph = { ...g, items: [...g.items, it] };
      toast({ kind: "success", title: "Remembered", description: "Agents in this project get it from their next turn." });
      return true;
    } catch (e) {
      toast({ kind: "danger", title: "Could not add that", description: msg(e) });
      return false;
    }
  }

  async approve(ids: string[]): Promise<void> {
    const g = this.graph;
    if (!g || ids.length === 0) return;
    this.busy = true;
    try {
      const moved = await memoryApi.approve(ids);
      const set = new Set(ids);
      this.graph = { ...g, items: [...g.items, ...moved], pending: g.pending.filter((p) => !set.has(p.id)) };
      toast({ kind: "success", title: moved.length === 1 ? "1 thing added to memory" : `${moved.length} things added to memory` });
    } catch (e) {
      toast({ kind: "danger", title: "Could not keep that", description: msg(e) });
    } finally {
      this.busy = false;
    }
  }

  async dismiss(ids: string[]): Promise<void> {
    const g = this.graph;
    if (!g) return;
    try {
      await memoryApi.dismiss(ids);
      const set = new Set(ids);
      this.graph = { ...g, pending: g.pending.filter((p) => !set.has(p.id)) };
    } catch (e) {
      toast({ kind: "danger", title: "Could not forget that", description: msg(e) });
    }
  }
}

export const memory = new MemoryStore();
