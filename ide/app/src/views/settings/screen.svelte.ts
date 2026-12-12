// State of the settings screen: the search box, the group in view, the "Saved" flash, the undo toast, and the
// agent check. The settings themselves live in `app.settings` (the shell keeps them current); every change goes
// through `sv.change(patch)`, which writes through the backend, confirms, and offers Undo.

import { app } from "../../lib/state/app.svelte";
import { settings as settingsApi, system } from "../../lib/ipc/api";
import type { DeepPartial } from "../../lib/ipc/api";
import type { ProviderInfo, Settings } from "../../lib/ipc/gen";
import { dismiss, toast } from "../../lib/ui";
import { isNoop, inversePatch, search, summarize } from "./settings.logic";
import type { GroupId } from "./catalog";

type Patch = DeepPartial<Settings>;

const SAVED_MS = 2200;

/** Turns "appearance.theme" and "dark" into { appearance: { theme: "dark" } }. */
export function patchFor(path: string, value: unknown): Patch {
  const keys = path.split(".");
  let out: unknown = value;
  for (let i = keys.length - 1; i >= 0; i--) out = { [keys[i]]: out };
  return out as Patch;
}

export function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

class SettingsScreen {
  /** What the person typed in the search box. */
  query = $state("");
  /** The group the nav shows as current. */
  active = $state<GroupId>("general");
  /** Shows the "Saved" confirmation next to the search box. */
  savedVisible = $state(false);
  savedLabel = $state("Saved");
  /** Bumped when a change is refused, so controls drop their local state and show the stored value again. */
  rev = $state(0);
  /** Values being dragged on a slider, by path, so the previews follow the thumb before the value is saved. */
  live = $state<Record<string, number>>({});

  providers = $state.raw<ProviderInfo[] | null>(null);
  providersError = $state<string | null>(null);
  checking = $state(false);

  /** Memory and CPU: when they were last measured. */
  measuredAt = $state<number | null>(null);
  measuring = $state(false);

  result = $derived(search(this.query));

  #savedTimer: ReturnType<typeof setTimeout> | null = null;
  #toastId = 0;

  get searching(): boolean {
    return this.query.trim() !== "";
  }

  /** True when the catalog entry matches the search (always true without a search). */
  visible(id: string): boolean {
    return this.result.ids.has(id);
  }

  /** True when at least one of the entries matches the search. */
  any(...ids: string[]): boolean {
    return ids.some((id) => this.result.ids.has(id));
  }

  groupVisible(id: GroupId): boolean {
    return this.result.perGroup[id] > 0;
  }

  /** The value of a numeric field: the slider position while dragging, else the stored value. */
  num(path: string, stored: number): number {
    return this.live[path] ?? stored;
  }

  setLive(path: string, v: number): void {
    this.live = { ...this.live, [path]: v };
  }

  clearLive(path: string): void {
    if (!(path in this.live)) return;
    const { [path]: _gone, ...rest } = this.live;
    this.live = rest;
  }

  /** Applies a patch right away. Returns true when it was saved (or changed nothing). */
  async change(patch: Patch): Promise<boolean> {
    const before = app.settings;
    if (!before) return false;
    if (isNoop(before, patch)) return true;
    const inverse = inversePatch(before, patch) as Patch;
    try {
      await app.setSettings(patch);
    } catch (e) {
      this.#refused(e);
      return false;
    }
    this.flash("Saved");
    this.offerUndo(summarize(patch), inverse);
    return true;
  }

  /** `change` for one field by its dotted path. */
  set(path: string, value: unknown): Promise<boolean> {
    return this.change(patchFor(path, value));
  }

  #refused(e: unknown): void {
    this.rev++;
    toast({ kind: "danger", title: "That change was not saved", description: messageOf(e) });
  }

  flash(label: string): void {
    this.savedLabel = label;
    this.savedVisible = true;
    if (this.#savedTimer) clearTimeout(this.#savedTimer);
    this.#savedTimer = setTimeout(() => (this.savedVisible = false), SAVED_MS);
  }

  offerUndo(title: string, inverse: Patch): void {
    this.offerAction(title, () => void this.undo(inverse));
  }

  /** One Undo toast at a time, with any action behind the button. */
  offerAction(title: string, undo: () => void): void {
    if (this.#toastId) dismiss(this.#toastId);
    this.#toastId = toast({ kind: "success", title, duration: 6000, action: { label: "Undo", run: undo } });
  }

  /** Takes the last Undo toast away (a dialog is about to open where it could sit on a button). */
  clearToast(): void {
    if (this.#toastId) dismiss(this.#toastId);
    this.#toastId = 0;
  }

  /** Confirms a change that is not a backend setting (a provider, a local preference): the Saved note and an Undo toast. */
  saved(title: string, undo: () => void): void {
    this.flash("Saved");
    this.offerAction(title, () => {
      undo();
      this.rev++;
      this.flash("Undone");
    });
  }

  async undo(inverse: Patch): Promise<void> {
    try {
      await app.setSettings(inverse);
      this.rev++;
      this.flash("Undone");
    } catch (e) {
      this.#refused(e);
    }
  }

  /** Puts every setting back to its default, and offers Undo. */
  async resetAll(): Promise<boolean> {
    const before = app.settings;
    try {
      const next = await settingsApi.reset();
      app.settings = next;
      app.applyAppearance();
      this.rev++;
    } catch (e) {
      this.#refused(e);
      return false;
    }
    this.flash("Saved");
    if (before) this.offerUndo("Settings reset to their defaults", before as Patch);
    return true;
  }

  /** Reads the settings again after a failed start. */
  async reload(): Promise<void> {
    const s = await settingsApi.get();
    app.settings = s;
    app.applyAppearance();
    app.bootError = null;
    system.appInfo().then((i) => (app.appInfo = i), () => {});
    void this.recheck();
  }

  /** Looks for Claude Code and Codex again. */
  async recheck(): Promise<void> {
    this.checking = true;
    this.providersError = null;
    try {
      this.providers = await system.providers();
    } catch (e) {
      this.providersError = messageOf(e);
    } finally {
      this.checking = false;
    }
  }

  /** Measures memory and CPU of the process tree now. Only ever called by a person pressing Refresh. */
  async measure(): Promise<void> {
    this.measuring = true;
    try {
      app.appInfo = await system.appInfo();
      this.measuredAt = Date.now();
    } catch (e) {
      toast({ kind: "danger", title: "Could not measure", description: messageOf(e) });
    } finally {
      this.measuring = false;
    }
  }
}

export const sv = new SettingsScreen();
