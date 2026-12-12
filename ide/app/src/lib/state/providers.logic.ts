// Pure logic of the provider list: the data model, defaults, and every change as a function from one state to the
// next. `providers.svelte.ts` wraps it with reactivity and localStorage (key `longhaul.providers`). Erasable
// TypeScript only, tested by providers.logic.test.ts.
//
// Longhaul never stores API keys. An "OpenAI compatible API" provider holds the NAME of the environment variable
// that carries the key (`api.keyEnv`), nothing else about the secret.

export type ProviderType = "claude" | "codex" | "cli" | "api";
export type Role = "chat" | "planner" | "builder" | "reviewer" | "judge";

export const ROLES: Array<{ id: Role; label: string }> = [
  { id: "chat", label: "New chats" },
  { id: "planner", label: "Planner" },
  { id: "builder", label: "Builder" },
  { id: "reviewer", label: "Reviewer" },
  { id: "judge", label: "Judges" },
];

export interface ModelEntry {
  id: string;
  label: string;
  /** One line for the model picker card. */
  tagline?: string;
}

/** Another command line agent: the prompt goes in on standard input or as an argument, text comes out. */
export interface CliSpec {
  command: string;
  promptVia: "stdin" | "arg";
  /** "project" runs in the project folder, "fixed" in `cwdPath`. */
  cwd: "project" | "fixed";
  cwdPath: string;
  /** For example "--model". Empty when the command takes no model. */
  modelFlag: string;
}

/** An OpenAI compatible API. `keyEnv` is the NAME of the environment variable that holds the key. */
export interface ApiSpec {
  baseUrl: string;
  keyEnv: string;
}

export interface TestRecord {
  ok: boolean;
  /** Epoch milliseconds. */
  at: number;
  /** The short reply, or the reason it failed. */
  message?: string;
}

export interface ProviderEntry {
  /** Stable id: "claude", "codex", or a slug of the name for the others. */
  id: string;
  type: ProviderType;
  name: string;
  /** Switched off everywhere. */
  enabled: boolean;
  /** Project ids where it is switched off even though it is enabled. */
  offIn: string[];
  defaultModel: string;
  models: ModelEntry[];
  cli?: CliSpec;
  api?: ApiSpec;
  lastTest?: TestRecord;
}

export interface ProviderState {
  providers: ProviderEntry[];
  /** Which provider is the default for each role. */
  roles: Partial<Record<Role, string>>;
}

export const CLAUDE_MODELS: ModelEntry[] = [
  { id: "opus", label: "Opus", tagline: "Thorough, slower, uses the most usage" },
  { id: "sonnet", label: "Sonnet", tagline: "Balanced, a good everyday choice" },
  { id: "haiku", label: "Haiku", tagline: "Fast and light" },
  { id: "fable", label: "Fable", tagline: "Strongest judgment" },
];
export const CODEX_MODELS: ModelEntry[] = [{ id: "default", label: "Codex default", tagline: "Whatever Codex picks for you" }];

export function claudeEntry(): ProviderEntry {
  return { id: "claude", type: "claude", name: "Claude Code", enabled: true, offIn: [], defaultModel: "sonnet", models: CLAUDE_MODELS.map((m) => ({ ...m })) };
}
export function codexEntry(): ProviderEntry {
  return { id: "codex", type: "codex", name: "Codex", enabled: true, offIn: [], defaultModel: "default", models: CODEX_MODELS.map((m) => ({ ...m })) };
}

/** What a first run starts with: the two agents Longhaul finds on its own, and Claude Code for new chats. */
export function defaultState(): ProviderState {
  return { providers: [claudeEntry(), codexEntry()], roles: { chat: "claude" } };
}

// ---------------------------------------------------------------------------------------------------------
// Reading what was saved
// ---------------------------------------------------------------------------------------------------------

const isObj = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);
const str = (v: unknown, fallback = ""): string => (typeof v === "string" ? v : fallback);
const TYPES: ProviderType[] = ["claude", "codex", "cli", "api"];
const ROLE_IDS = ROLES.map((r) => r.id);

function readModels(v: unknown): ModelEntry[] {
  if (!Array.isArray(v)) return [];
  const out: ModelEntry[] = [];
  for (const m of v) {
    if (!isObj(m) || typeof m.id !== "string" || m.id.trim() === "") continue;
    const entry: ModelEntry = { id: m.id, label: str(m.label, m.id) || m.id };
    if (typeof m.tagline === "string") entry.tagline = m.tagline;
    out.push(entry);
  }
  return out;
}

function readEntry(v: unknown): ProviderEntry | null {
  if (!isObj(v) || typeof v.id !== "string" || v.id === "" || !TYPES.includes(v.type as ProviderType)) return null;
  const type = v.type as ProviderType;
  const base = type === "claude" ? claudeEntry() : type === "codex" ? codexEntry() : null;
  const models = readModels(v.models);
  const e: ProviderEntry = {
    id: v.id,
    type,
    name: str(v.name, base?.name ?? v.id) || v.id,
    enabled: v.enabled !== false,
    offIn: Array.isArray(v.offIn) ? v.offIn.filter((x): x is string => typeof x === "string") : [],
    defaultModel: str(v.defaultModel, base?.defaultModel ?? models[0]?.id ?? ""),
    models: models.length > 0 ? models : (base?.models ?? []),
  };
  if (type === "cli" && isObj(v.cli)) {
    e.cli = {
      command: str(v.cli.command),
      promptVia: v.cli.promptVia === "arg" ? "arg" : "stdin",
      cwd: v.cli.cwd === "fixed" ? "fixed" : "project",
      cwdPath: str(v.cli.cwdPath),
      modelFlag: str(v.cli.modelFlag),
    };
  }
  if (type === "api" && isObj(v.api)) e.api = { baseUrl: str(v.api.baseUrl), keyEnv: str(v.api.keyEnv) };
  if ((type === "cli" && !e.cli) || (type === "api" && !e.api)) return null;
  if (isObj(v.lastTest) && typeof v.lastTest.ok === "boolean") {
    e.lastTest = { ok: v.lastTest.ok, at: typeof v.lastTest.at === "number" ? v.lastTest.at : 0 };
    if (typeof v.lastTest.message === "string") e.lastTest.message = v.lastTest.message;
  }
  return e;
}

/** Turns whatever was saved into a valid state. Nothing saved (null) means a first run. Bad entries are dropped. */
export function normalize(raw: unknown): ProviderState {
  if (!isObj(raw) || !Array.isArray(raw.providers)) return defaultState();
  const seen = new Set<string>();
  const providers: ProviderEntry[] = [];
  for (const item of raw.providers) {
    const e = readEntry(item);
    if (!e || seen.has(e.id)) continue;
    seen.add(e.id);
    providers.push(e);
  }
  const roles: Partial<Record<Role, string>> = {};
  if (isObj(raw.roles)) {
    for (const r of ROLE_IDS) {
      const id = raw.roles[r];
      if (typeof id === "string" && seen.has(id)) roles[r] = id;
    }
  }
  return { providers, roles };
}

// ---------------------------------------------------------------------------------------------------------
// Changes
// ---------------------------------------------------------------------------------------------------------

/** "Team Llama 3" becomes "team-llama-3". */
export function slug(name: string): string {
  const s = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 32).replace(/-+$/g, "");
  return s || "agent";
}

export function uniqueId(list: ProviderEntry[], base: string): string {
  const taken = new Set(list.map((p) => p.id));
  if (!taken.has(base)) return base;
  for (let n = 2; ; n++) if (!taken.has(`${base}-${n}`)) return `${base}-${n}`;
}

const patch = (s: ProviderState, id: string, f: (e: ProviderEntry) => ProviderEntry): ProviderState => ({
  ...s,
  providers: s.providers.map((p) => (p.id === id ? f(p) : p)),
});

/** Adds a provider (its id is made unique). A built in kind is not added twice: the existing entry is returned unchanged. */
export function addProvider(s: ProviderState, entry: ProviderEntry): { state: ProviderState; entry: ProviderEntry } {
  if ((entry.type === "claude" || entry.type === "codex") && s.providers.some((p) => p.type === entry.type)) {
    return { state: s, entry: s.providers.find((p) => p.type === entry.type) as ProviderEntry };
  }
  const id = uniqueId(s.providers, entry.type === "claude" || entry.type === "codex" ? entry.type : slug(entry.name));
  const added = { ...entry, id };
  return { state: { ...s, providers: [...s.providers, added] }, entry: added };
}

/** Removes a provider and every role that pointed at it. */
export function removeProvider(s: ProviderState, id: string): ProviderState {
  const roles: Partial<Record<Role, string>> = {};
  for (const r of ROLE_IDS) if (s.roles[r] && s.roles[r] !== id) roles[r] = s.roles[r];
  return { providers: s.providers.filter((p) => p.id !== id), roles };
}

export function setEnabled(s: ProviderState, id: string, on: boolean): ProviderState {
  return patch(s, id, (e) => ({ ...e, enabled: on }));
}

/** Switches a provider on or off for one project (it stays enabled everywhere else). */
export function setEnabledIn(s: ProviderState, id: string, projectId: string, on: boolean): ProviderState {
  return patch(s, id, (e) => ({ ...e, offIn: on ? e.offIn.filter((p) => p !== projectId) : e.offIn.includes(projectId) ? e.offIn : [...e.offIn, projectId] }));
}

/** On for every project again. */
export function enableEverywhere(s: ProviderState, id: string): ProviderState {
  return patch(s, id, (e) => ({ ...e, offIn: [] }));
}

export function isEnabled(s: ProviderState, id: string, projectId?: string | null): boolean {
  const e = s.providers.find((p) => p.id === id);
  if (!e || !e.enabled) return false;
  return !projectId || !e.offIn.includes(projectId);
}

export function enabledProviders(s: ProviderState, projectId?: string | null): ProviderEntry[] {
  return s.providers.filter((p) => isEnabled(s, p.id, projectId));
}

export function setDefaultModel(s: ProviderState, id: string, model: string): ProviderState {
  return patch(s, id, (e) => ({ ...e, defaultModel: model }));
}

export function recordTest(s: ProviderState, id: string, rec: TestRecord): ProviderState {
  return patch(s, id, (e) => ({ ...e, lastTest: rec }));
}

/** Makes `id` the default for a role, or clears the role when `id` is null. */
export function setRole(s: ProviderState, role: Role, id: string | null): ProviderState {
  const roles = { ...s.roles };
  if (id === null) delete roles[role];
  else roles[role] = id;
  return { ...s, roles };
}

export function rolesOf(s: ProviderState, id: string): Role[] {
  return ROLES.map((r) => r.id).filter((r) => s.roles[r] === id);
}

// ---------------------------------------------------------------------------------------------------------
// Words and numbers for the list
// ---------------------------------------------------------------------------------------------------------

export interface UsageSample {
  utilization: number | null;
  resets_at: number | null;
  source: string;
}

/** The usage that is left on the tightest window (0..1), when the provider reports it. */
export function usageLeft(samples: UsageSample[]): { left: number; resetsAt: number | null; estimated: boolean } | null {
  let worst: UsageSample | null = null;
  for (const s of samples) if (s.utilization !== null && (worst === null || s.utilization > (worst.utilization ?? -1))) worst = s;
  if (!worst || worst.utilization === null) return null;
  return { left: Math.max(0, Math.min(1, 1 - worst.utilization)), resetsAt: worst.resets_at, estimated: worst.source === "estimated" };
}

export interface EntryStatus {
  glyph: "retired" | "failed" | "pending";
  words: string;
  tone: "ok" | "bad" | "neutral";
}

/** State of a provider Longhaul cannot detect by itself (a command line agent or an API), from its last test. */
export function customStatus(e: ProviderEntry): EntryStatus {
  if (!e.lastTest) return { glyph: "pending", words: "Not tested", tone: "neutral" };
  return e.lastTest.ok ? { glyph: "retired", words: "Ready", tone: "ok" } : { glyph: "failed", words: "Test failed", tone: "bad" };
}

/** The kind of provider in words. */
export function typeLabel(t: ProviderType): string {
  return t === "claude" ? "Claude Code" : t === "codex" ? "Codex" : t === "cli" ? "Command line agent" : "OpenAI compatible API";
}
