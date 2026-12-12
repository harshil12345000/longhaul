// Pure logic of the Add provider wizard: the form, what is wrong with it in plain words, the provider it makes,
// and the request for the test. Erasable TypeScript only, tested by wizard.logic.test.ts.
//
// Longhaul never stores keys. The API form asks for the NAME of the environment variable and refuses anything
// that looks like a key.

import type { ModelEntry, ProviderEntry, ProviderType } from "../../lib/state/providers.logic.ts";
import { CLAUDE_MODELS, CODEX_MODELS } from "../../lib/state/providers.logic.ts";
import { validateHttpUrl, validateLine } from "./settings.logic.ts";

export interface WizardForm {
  kind: ProviderType;
  name: string;
  // command line agent
  command: string;
  promptVia: "stdin" | "arg";
  cwd: "project" | "fixed";
  cwdPath: string;
  modelFlag: string;
  // API
  baseUrl: string;
  keyEnv: string;
  /** One model name per line (or separated by commas). */
  modelNames: string;
}

export function emptyForm(kind: ProviderType): WizardForm {
  return { kind, name: "", command: "", promptVia: "stdin", cwd: "project", cwdPath: "", modelFlag: "", baseUrl: "", keyEnv: "", modelNames: "" };
}

export type Problems = Partial<Record<keyof WizardForm, string>>;

/** Names split on new lines and commas, trimmed, without repeats. Model ids may contain slashes, colons and dots. */
export function parseModelNames(text: string): string[] {
  const out: string[] = [];
  for (const part of text.split(/[\n,]+/)) {
    const t = part.trim();
    if (t && !out.includes(t)) out.push(t);
  }
  return out.slice(0, 20);
}

/** An environment variable name: letters, digits and underscores, not starting with a digit. */
export function validateEnvName(v: string): string | null {
  const t = v.trim();
  if (!t) return "Type the name of the environment variable that holds the key, for example OPENAI_API_KEY.";
  if (looksLikeSecret(t)) return "That looks like the key itself. Longhaul never stores keys: type only the name of the variable, and keep the key in your environment.";
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(t)) return "Use letters, digits and underscores only, and do not start with a digit.";
  if (t.length > 64) return "That name is too long.";
  return null;
}

/** True for text shaped like an API key rather than a variable name. */
export function looksLikeSecret(v: string): boolean {
  const t = v.trim();
  if (/^(sk|pk|rk|key|tok|ghp|gho|xox[a-z])[-_][A-Za-z0-9_-]{8,}$/.test(t)) return true;
  if (/^[A-Za-z0-9+/_-]{32,}$/.test(t) && /[a-z]/.test(t) && /[A-Z0-9]/.test(t)) return true;
  return false;
}

export function validateName(v: string, taken: string[]): string | null {
  const t = v.trim();
  if (!t) return "Give it a name you will recognise.";
  if (t.length > 40) return "Keep the name under 40 characters.";
  const line = validateLine(t, 40);
  if (line) return line;
  if (taken.some((n) => n.trim().toLowerCase() === t.toLowerCase())) return "A provider with that name already exists.";
  return null;
}

export function validateCommand(v: string): string | null {
  const t = v.trim();
  if (!t) return "Type the command that starts the agent, for example my-agent --quiet.";
  return validateLine(t, 1024);
}

/** What is wrong with the form for its kind, by field. Empty means it can go on to the test. */
export function validateForm(f: WizardForm, takenNames: string[]): Problems {
  const p: Problems = {};
  if (f.kind === "claude" || f.kind === "codex") return p;
  const name = validateName(f.name, takenNames);
  if (name) p.name = name;
  if (f.kind === "cli") {
    const c = validateCommand(f.command);
    if (c) p.command = c;
    if (f.cwd === "fixed") {
      const w = f.cwdPath.trim() ? validateLine(f.cwdPath.trim(), 1024) : "Type the folder the command should run in.";
      if (w) p.cwdPath = w;
    }
    if (f.modelFlag.trim()) {
      const m = validateLine(f.modelFlag.trim(), 60) ?? (/\s/.test(f.modelFlag.trim()) ? "The flag is one word, for example --model." : null);
      if (m) p.modelFlag = m;
    }
  } else {
    const u = validateHttpUrl(f.baseUrl);
    if (u) p.baseUrl = u;
    if (parseModelNames(f.modelNames).length === 0) p.modelNames = "Add at least one model name, one per line.";
    const k = validateEnvName(f.keyEnv);
    if (k) p.keyEnv = k;
  }
  return p;
}

const KIND_NAMES: Record<ProviderType, string> = { claude: "Claude Code", codex: "Codex", cli: "Command line agent", api: "OpenAI compatible API" };

/** The request for the test: what the backend needs to send one tiny prompt. No secrets, only names. */
export interface TestSpec {
  kind: ProviderType;
  name: string;
  command?: string;
  prompt_via?: "stdin" | "arg";
  cwd?: string | null;
  model_flag?: string;
  model?: string;
  base_url?: string;
  key_env?: string;
}

export function toTestSpec(f: WizardForm): TestSpec {
  const names = parseModelNames(f.modelNames);
  if (f.kind === "cli") {
    return {
      kind: "cli", name: f.name.trim(), command: f.command.trim(), prompt_via: f.promptVia,
      cwd: f.cwd === "fixed" ? f.cwdPath.trim() : null, model_flag: f.modelFlag.trim() || undefined, model: f.modelFlag.trim() ? names[0] : undefined,
    };
  }
  if (f.kind === "api") return { kind: "api", name: f.name.trim(), base_url: f.baseUrl.trim(), key_env: f.keyEnv.trim(), model: names[0] };
  return { kind: f.kind, name: KIND_NAMES[f.kind] };
}

/** The provider the form makes. The id is made unique when it is added. */
export function toEntry(f: WizardForm): ProviderEntry {
  const names = parseModelNames(f.modelNames);
  const models: ModelEntry[] = names.map((id) => ({ id, label: id }));
  if (f.kind === "claude") return { id: "claude", type: "claude", name: "Claude Code", enabled: true, offIn: [], defaultModel: "sonnet", models: CLAUDE_MODELS.map((m) => ({ ...m })) };
  if (f.kind === "codex") return { id: "codex", type: "codex", name: "Codex", enabled: true, offIn: [], defaultModel: "default", models: CODEX_MODELS.map((m) => ({ ...m })) };
  if (f.kind === "cli") {
    const flag = f.modelFlag.trim();
    return {
      id: f.name.trim(), type: "cli", name: f.name.trim(), enabled: true, offIn: [], defaultModel: flag ? (names[0] ?? "") : "", models: flag ? models : [],
      cli: { command: f.command.trim(), promptVia: f.promptVia, cwd: f.cwd, cwdPath: f.cwd === "fixed" ? f.cwdPath.trim() : "", modelFlag: flag },
    };
  }
  return {
    id: f.name.trim(), type: "api", name: f.name.trim(), enabled: true, offIn: [], defaultModel: names[0] ?? "", models,
    api: { baseUrl: f.baseUrl.trim(), keyEnv: f.keyEnv.trim() },
  };
}

/** The test request for a provider already in the list. */
export function specForEntry(e: ProviderEntry): TestSpec {
  if (e.type === "cli" && e.cli) {
    return {
      kind: "cli", name: e.name, command: e.cli.command, prompt_via: e.cli.promptVia, cwd: e.cli.cwd === "fixed" ? e.cli.cwdPath : null,
      model_flag: e.cli.modelFlag || undefined, model: e.cli.modelFlag ? e.defaultModel || undefined : undefined,
    };
  }
  if (e.type === "api" && e.api) return { kind: "api", name: e.name, base_url: e.api.baseUrl, key_env: e.api.keyEnv, model: e.defaultModel || undefined };
  return { kind: e.type, name: e.name };
}

export const KIND_CARDS: Array<{ kind: ProviderType; title: string; body: string }> = [
  { kind: "claude", title: "Claude Code", body: "Found on this computer. Uses your Claude sign in." },
  { kind: "codex", title: "Codex", body: "Found on this computer. Uses your OpenAI sign in." },
  { kind: "cli", title: "Another command line agent", body: "Any program that takes a prompt and prints text." },
  { kind: "api", title: "An OpenAI compatible API", body: "A hosted or local model behind a web address." },
];
