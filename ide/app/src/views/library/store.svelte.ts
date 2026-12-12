// State of the Library page: the four lists, the active tab, search, connector checks (on demand, never in the
// first paint), and the two write actions (a toggle that changes only the project's settings file, after a
// confirm, and New skill).
//
// The page called `library_list` with arguments the backend did not take (`project` instead of `cwd`, no
// `refresh`), so the real app always showed the error, and the backend waited for `claude mcp list` (every MCP
// server started) before answering. Now the list answers from files and caches in milliseconds; states load on
// the Connectors tab, under a time budget, with progress.
import { app } from "../../lib/state/app.svelte";
import { toast } from "../../lib/ui";
import { NotConnected, libraryApi } from "./library.ipc";
import { KIND_WORD, TAB_KIND, matchesQuery, plainError, rowFromRust, toPageLibrary } from "./library.logic";
import type { LibItem, Library, TabId } from "./library.logic";

const TAB_KEY = "longhaul.library.tab";
const LIST: Record<LibItem["kind"], TabId> = { skill: "skills", plugin: "plugins", connector: "connectors", agent: "agents" };

class LibraryStore {
  lib = $state.raw<Library | null>(null);
  /** The real reason the list did not load (plain words). */
  error = $state<string | null>(null);
  /** An older backend without the command: show what would be read instead of fake data. */
  unavailable = $state(false);
  loading = $state(false);
  /** A connector state check is running (all servers). */
  checking = $state(false);
  /** Connector names with a one server check in flight. */
  checkingOne = $state.raw<ReadonlySet<string>>(new Set());
  tab = $state<TabId>(readTab());
  query = $state("");
  /** Ids with a toggle in flight. */
  pending = $state.raw<ReadonlySet<string>>(new Set());
  /** How long the last list took in the page (ms), for the report and the footer. */
  paintMs = $state<number | null>(null);

  readonly items = $derived(this.lib ? this.lib[this.tab] : []);
  readonly shown = $derived(this.items.filter((i) => matchesQuery(i, this.query)));
  readonly total = $derived(this.lib ? this.lib.skills.length + this.lib.plugins.length + this.lib.connectors.length + this.lib.agents.length : 0);

  private loaded = "";
  private checkedFor = "";

  private get cwd(): string {
    return app.cwd;
  }
  private get project(): string {
    return app.projectName || "my-project";
  }

  async load(force = false): Promise<void> {
    const key = this.cwd || this.project;
    if (!force && (this.loading || this.loaded === key)) return;
    if (this.loaded !== key) this.lib = null;
    this.loading = true;
    this.error = null;
    const t = performance.now();
    try {
      this.lib = toPageLibrary(await libraryApi.list(this.cwd, this.project, force), this.project);
      this.paintMs = Math.round(performance.now() - t);
      this.unavailable = false;
      this.loaded = key;
      if (this.tab === "connectors") void this.checkConnectors();
    } catch (e) {
      if (e instanceof NotConnected) this.unavailable = true;
      else this.error = plainError(e);
    } finally {
      this.loading = false;
    }
  }

  setTab(t: TabId): void {
    this.tab = t;
    try {
      localStorage.setItem(TAB_KEY, t);
    } catch {
      /* fine */
    }
    if (t === "connectors") void this.checkConnectors();
  }

  /** States of every server. On its own only when none were ever checked (a check starts every server); after
   *  that the remembered states show with their age and "Check states" runs it again. The list stays usable. */
  async checkConnectors(force = false): Promise<void> {
    const key = this.cwd || this.project;
    if (!this.lib || this.checking || (!force && (this.checkedFor === key || this.lib.connectorsChecked || !!this.lib.checkedMs))) return;
    if (!this.lib.connectors.length && !force) return;
    this.checking = true;
    this.checkedFor = key;
    try {
      const next = toPageLibrary(await libraryApi.checkConnectors(this.cwd), this.project);
      if ((this.cwd || this.project) === key) this.lib = next;
      const note = next.notes?.[0];
      if (note) toast({ kind: "info", title: "Some connector states were not checked", description: note });
    } catch (e) {
      toast({ kind: "danger", title: "Could not check the connectors", description: plainError(e) });
    } finally {
      this.checking = false;
    }
  }

  /** One server's state (`claude mcp get`). */
  async checkOne(it: LibItem): Promise<void> {
    if (!this.lib || this.checkingOne.has(it.id)) return;
    this.checkingOne = new Set([...this.checkingOne, it.id]);
    try {
      const raw = (await libraryApi.checkConnector(this.cwd, it.id)) as Record<string, unknown>;
      const next = rowFromRust(raw) ?? it;
      const lib = this.lib;
      this.lib = { ...lib, connectors: lib.connectors.map((c) => (c.id === it.id ? { ...c, status: next.status } : c)) };
    } catch (e) {
      toast({ kind: "danger", title: `Could not check ${it.name}`, description: plainError(e) });
    } finally {
      const s = new Set(this.checkingOne);
      s.delete(it.id);
      this.checkingOne = s;
    }
  }

  /** Writes one line to the project's .claude/settings.local.json (the view asks first). `undo` marks the reverse step. */
  async setEnabled(it: LibItem, on: boolean, undo = false): Promise<void> {
    if (!this.lib) return;
    this.pending = new Set([...this.pending, it.id]);
    try {
      const raw = (await libraryApi.setEnabled(this.cwd, it.kind, it.id, on)) as Record<string, unknown>;
      const next = { ...it, ...(rowFromRust(raw) ?? {}), enabled: on };
      const key = LIST[it.kind];
      const lib = this.lib;
      this.lib = { ...lib, [key]: lib[key].map((i) => (i.id === it.id && i.kind === it.kind ? { ...i, enabled: next.enabled } : i)) };
      toast({
        kind: "success",
        title: `${it.name} is ${on ? "on" : "off"} for ${lib.project}`,
        description: undo ? "Put back as it was." : "Saved for you in .claude/settings.local.json.",
        action: undo ? undefined : { label: "Undo", run: () => void this.setEnabled({ ...it, enabled: on }, !on, true) },
      });
    } catch (e) {
      toast({ kind: "danger", title: `Could not turn ${on ? "on" : "off"} that ${KIND_WORD[it.kind]}`, description: plainError(e) });
    } finally {
      const p = new Set(this.pending);
      p.delete(it.id);
      this.pending = p;
    }
  }

  async newSkill(scope: "project" | "user", name: string, description: string, body: string): Promise<LibItem | null> {
    if (!this.lib) return null;
    try {
      const raw = (await libraryApi.newSkill(this.cwd, scope, name, description, body)) as Record<string, unknown>;
      const it = rowFromRust(raw);
      if (!it) throw new Error("The skill was written but could not be read back.");
      this.lib = { ...this.lib, skills: [...this.lib.skills, it] };
      this.setTab("skills");
      this.query = "";
      return it;
    } catch (e) {
      toast({ kind: "danger", title: "Could not create the skill", description: plainError(e) });
      return null;
    }
  }
}

function readTab(): TabId {
  try {
    const t = localStorage.getItem(TAB_KEY);
    return t && t in TAB_KIND ? (t as TabId) : "skills";
  } catch {
    return "skills";
  }
}

export const library = new LibraryStore();
