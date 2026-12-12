// The provider list: Claude Code, Codex, other command line agents and OpenAI compatible APIs, with which are on,
// where, their default model, and which is the default for each role. Settings edits it; the model
// picker reads it. Persisted in localStorage `longhaul.providers` for now (a backend field comes later).
// Longhaul never stores API keys: an API provider only holds the NAME of the environment variable.
//
//   import { providers } from "../state/providers.svelte";
//   providers.list                       every provider, in order (reactive)
//   providers.get(id)                    one provider or null
//   providers.enabled(projectId?)        providers that are on, for a project when given
//   providers.add(entry)                 adds one (returns the stored entry, with its final id)
//   providers.remove(id)                 removes one and clears its roles; `restore(snapshot)` undoes it
//   providers.enable(id, on, projectId?) on or off everywhere, or only for one project
//   providers.isEnabled(id, projectId?)
//   providers.setDefaultModel(id, model), providers.setRole(role, id | null), providers.roleProvider(role)
//   providers.recordTest(id, { ok, at, message }), providers.onChange(fn) -> unsubscribe
//
// Pure logic and tests: ./providers.logic.ts.

import {
  addProvider, defaultState, enableEverywhere, enabledProviders, isEnabled, normalize, recordTest, removeProvider, rolesOf, setDefaultModel,
  setEnabled, setEnabledIn, setRole,
} from "./providers.logic";
import type { ProviderEntry, ProviderState, Role, TestRecord } from "./providers.logic";

export type { ApiSpec, CliSpec, ModelEntry, ProviderEntry, ProviderType, Role, TestRecord } from "./providers.logic";
export { ROLES, typeLabel } from "./providers.logic";

const KEY = "longhaul.providers";

function load(): ProviderState {
  try {
    const v = localStorage.getItem(KEY);
    return v ? normalize(JSON.parse(v)) : defaultState();
  } catch {
    return defaultState();
  }
}

class ProviderStore {
  #s = $state.raw<ProviderState>(load());
  #listeners = new Set<() => void>();

  get list(): ProviderEntry[] {
    return this.#s.providers;
  }

  /** The default provider for each role, by id. */
  get roles(): Partial<Record<Role, string>> {
    return this.#s.roles;
  }

  get(id: string): ProviderEntry | null {
    return this.#s.providers.find((p) => p.id === id) ?? null;
  }

  /** Providers that are switched on, for one project when `projectId` is given. */
  enabled(projectId?: string | null): ProviderEntry[] {
    return enabledProviders(this.#s, projectId);
  }

  isEnabled(id: string, projectId?: string | null): boolean {
    return isEnabled(this.#s, id, projectId);
  }

  rolesOf(id: string): Role[] {
    return rolesOf(this.#s, id);
  }

  /** The provider that is the default for a role, if it still exists. */
  roleProvider(role: Role): ProviderEntry | null {
    const id = this.#s.roles[role];
    return id ? this.get(id) : null;
  }

  add(entry: ProviderEntry): ProviderEntry {
    const r = addProvider(this.#s, entry);
    this.#commit(r.state);
    return r.entry;
  }

  remove(id: string): void {
    this.#commit(removeProvider(this.#s, id));
  }

  /** Puts back a state saved before a removal (for undo). */
  snapshot(): ProviderState {
    return this.#s;
  }
  restore(state: ProviderState): void {
    this.#commit(state);
  }

  /** On or off everywhere, or (with a project id) only for that project. Turning a project back on also needs the provider enabled. */
  enable(id: string, on: boolean, projectId?: string | null): void {
    this.#commit(projectId ? setEnabledIn(this.#s, id, projectId, on) : on ? enableEverywhere(setEnabled(this.#s, id, true), id) : setEnabled(this.#s, id, false));
  }

  setDefaultModel(id: string, model: string): void {
    this.#commit(setDefaultModel(this.#s, id, model));
  }

  setRole(role: Role, id: string | null): void {
    this.#commit(setRole(this.#s, role, id));
  }

  recordTest(id: string, rec: TestRecord): void {
    this.#commit(recordTest(this.#s, id, rec));
  }

  /** Calls `fn` after every change. Returns the unsubscribe function. */
  onChange(fn: () => void): () => void {
    this.#listeners.add(fn);
    return () => this.#listeners.delete(fn);
  }

  #commit(next: ProviderState): void {
    if (next === this.#s) return;
    this.#s = next;
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {
      /* storage full or blocked: the list is just not remembered */
    }
    for (const fn of this.#listeners) fn();
  }
}

export const providers = new ProviderStore();
