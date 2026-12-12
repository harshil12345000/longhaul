// Browser-only mock for the settings screen. It replaces the minimal settings and app info answers of
// shell.ts with ones that behave like the real Rust store (src-tauri/src/settings): the real defaults, numbers
// clamped to their ranges, enums and addresses checked with plain words, keybindings merged by action, and a
// patch with one broken field refused as a whole. It also answers the two storage commands the screen uses.
// Scenarios from `?mock=`: `empty` (first run, tiny ledger), `error` (every call fails), anything else is rich data.
//
// shell.ts registers in a microtask; this file registers after it (a second microtask, then a timer) so these
// handlers win. The mock keeps its state in memory only, so a reload starts from the defaults again.
import { emitMock, registerMock } from "../index";
import type { AppInfo, Settings } from "../gen";
import { DEFAULT_SETTINGS, RANGES } from "../../../views/settings/defaults";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";
const loadedAt = Date.now();

function fail(): never {
  throw new Error("The Longhaul backend did not answer.");
}

function initial(): Settings {
  const s = structuredClone(DEFAULT_SETTINGS);
  // Follow the browser's light or dark preference, like the shell mock, so the oracle can run both themes.
  s.appearance.theme = "system";
  s.storage.data_dir = "";
  // New field, not in the generated Settings type until the backend adds it: the phone ping address (empty means off).
  (s.notifications as unknown as { webhook_url: string }).webhook_url = "";
  return s;
}

let current: Settings = initial();

type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => v !== null && typeof v === "object" && !Array.isArray(v);

function deepMerge(base: unknown, patch: unknown, atRoot = false): unknown {
  if (!isObj(patch)) return Array.isArray(patch) ? structuredClone(patch) : patch;
  const out: Obj = isObj(base) ? { ...base } : {};
  for (const [k, v] of Object.entries(patch)) {
    if (atRoot && k === "keybindings" && Array.isArray(v)) {
      const list = [...((out.keybindings as Array<{ action: string; keys: string }>) ?? [])];
      for (const b of v as Array<{ action: string; keys: string }>) {
        const i = list.findIndex((x) => x.action === b.action);
        if (i >= 0) list[i] = { action: b.action, keys: b.keys };
        else list.push({ action: b.action, keys: b.keys });
      }
      out.keybindings = list;
    } else {
      out[k] = deepMerge(out[k], v);
    }
  }
  return out;
}

function clampNumbers(s: Settings): void {
  for (const [path, r] of Object.entries(RANGES)) {
    const [group, key] = path.split(".");
    const body = (s as unknown as Record<string, Obj>)[group];
    const n = body[key];
    if (typeof n === "number") body[key] = Math.min(r.max, Math.max(r.min, n));
  }
  for (const k of ["max_episodes", "max_tokens", "max_wall_minutes", "attempts_per_obligation", "escalations_per_obligation", "reopens_per_obligation", "steer_fuel"] as const) {
    s.runs[k] = Math.round(s.runs[k]);
  }
  s.terminal.scrollback = Math.round(s.terminal.scrollback);
  s.editor.tab_size = Math.round(s.editor.tab_size);
  s.storage.blob_gc_days = Math.round(s.storage.blob_gc_days);
}

const oneOf = (v: string, allowed: string[]) => allowed.includes(v);
const modelOk = (v: string) => v.trim() !== "" && v.length <= 100 && !/[\u0000-\u001f]/.test(v);
const httpOk = (v: string) => {
  try {
    const u = new URL(v);
    return (u.protocol === "http:" || u.protocol === "https:") && u.hostname !== "" && v.length <= 2048;
  } catch {
    return false;
  }
};

function problems(s: Settings): string[] {
  const bad: string[] = [];
  const check = (ok: boolean, path: string, why: string) => ok || bad.push(`${path} ${why}`);
  check(oneOf(s.appearance.theme, ["dark", "light", "system"]), "appearance.theme", "must be dark, light or system");
  check(oneOf(s.appearance.density, ["comfortable", "compact"]), "appearance.density", "must be comfortable or compact");
  check(oneOf(s.providers.default_effort, ["", "low", "medium", "high", "xhigh", "max"]), "providers.default_effort", "must be empty, low, medium, high, xhigh or max");
  check(oneOf(s.providers.default_permission_mode, ["default", "acceptEdits", "plan", "auto", "dontAsk"]), "providers.default_permission_mode", "must be default, acceptEdits, plan, auto or dontAsk");
  check(modelOk(s.providers.default_chat_model), "providers.default_chat_model", "must be a model name");
  check(s.providers.fallback_model === "" || modelOk(s.providers.fallback_model), "providers.fallback_model", "must be empty or a model name");
  for (const m of ["planner_model", "builder_model", "reviewer_model"] as const) check(modelOk(s.runs[m]), `runs.${m}`, "must be a model name");
  check(s.runs.judge_models.length >= 1 && s.runs.judge_models.length <= 8 && s.runs.judge_models.every(modelOk), "runs.judge_models", "needs between 1 and 8 model names");
  check(s.runs.allowed_commands.length <= 200 && s.runs.allowed_commands.every((c) => c.trim() !== "" && c.length <= 200 && !/[\u0000-\u001f]/.test(c)), "runs.allowed_commands", "needs short single line patterns, at most 200");
  check(s.terminal.font_family.length <= 300 && !/[\u0000-\u001f]/.test(s.terminal.font_family), "terminal.font_family", "must be a single line");
  check(httpOk(s.browser.home_url), "browser.home_url", "must be a web address starting with http or https");
  check((s.browser.search_url.includes("{query}") || s.browser.search_url.includes("%s")) && httpOk(s.browser.search_url.split("{query}").join("x").split("%s").join("x")), "browser.search_url", "must be an http or https address containing {query}");
  const hook = (s.notifications as unknown as { webhook_url?: unknown }).webhook_url;
  check(typeof hook === "string" && (hook === "" || httpOk(hook)), "notifications.webhook_url", "must be empty or a web address starting with http or https");
  check(oneOf(s.storage.log_level, ["error", "warn", "info", "debug", "trace"]), "storage.log_level", "must be error, warn, info, debug or trace");
  return bad;
}

function normalize(s: Settings): void {
  for (const [g, k] of [["providers", "default_chat_model"], ["providers", "fallback_model"], ["providers", "claude_path"], ["providers", "codex_path"], ["runs", "planner_model"], ["runs", "builder_model"], ["runs", "reviewer_model"], ["terminal", "shell"], ["browser", "home_url"], ["browser", "search_url"], ["storage", "data_dir"]] as const) {
    const body = (s as unknown as Record<string, Record<string, string>>)[g];
    body[k] = body[k].trim();
  }
  s.runs.judge_models = s.runs.judge_models.map((m) => m.trim());
  const seen = new Set<string>();
  s.runs.allowed_commands = s.runs.allowed_commands.map((c) => c.trim()).filter((c) => c !== "" && !seen.has(c) && seen.add(c));
}

function apply(patch: unknown): Settings {
  const next = deepMerge(structuredClone(current), patch, true) as Settings;
  clampNumbers(next);
  normalize(next);
  const bad = problems(next);
  if (bad.length) throw new Error(bad[0]);
  current = next;
  emitMock("settings://changed", current);
  return current;
}

const guard = <T>(f: () => T) => () => (scenario === "error" ? fail() : f());

// ---- app info and storage -------------------------------------------------------------------------------

function appInfo(): AppInfo {
  const wobble = (loadedAt + Date.now()) % 997;
  return {
    version: "0.1.0",
    os: "Windows 11 (26100)",
    webview_version: "131.0.2903.70",
    memory_mb: Math.round((176 + (wobble % 41)) * 10) / 10,
    cpu_percent: Math.round(((wobble % 29) / 10 + 0.3) * 10) / 10,
    uptime_s: 5400 + Math.floor((Date.now() - loadedAt) / 1000),
    data_dir: "C:/Users/you/AppData/Roaming/dev.longhaul.app",
  };
}

const MB = 1024 * 1024;
let storage = scenario === "empty"
  ? { ledger_bytes: 64 * 1024, blob_bytes: 0, blob_count: 0, reclaimable_bytes: 0 }
  : { ledger_bytes: 18.4 * MB, blob_bytes: 412.6 * MB, blob_count: 2318, reclaimable_bytes: 96.2 * MB };

// ---- provider test --------------------------------------------------------------------------------------
// The shape of the real command:
//   provider_test(spec: { kind: "claude" | "codex" | "cli" | "api", name: string, command?: string, prompt_via?: "stdin" | "arg",
//                         cwd?: string | null, model_flag?: string, model?: string, base_url?: string, key_env?: string })
//     -> { ok: boolean, reply: string | null, took_ms: number, error: string | null }
// It sends one tiny fixed prompt and never returns or logs an environment value. The mock waits a moment, then
// answers from the shape of the request: a command with "fail" in it cannot start, a key variable with "MISSING"
// in its name is not set, an address with "down" cannot be reached, and in the empty scenario Claude Code is not
// signed in and Codex is not installed.
interface TestSpec { kind: string; name: string; command?: string; prompt_via?: string; model?: string; base_url?: string; key_env?: string }
interface TestResult { ok: boolean; reply: string | null; took_ms: number; error: string | null }

const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const fine = (ms: number): TestResult => ({ ok: true, reply: "ready", took_ms: ms, error: null });
const broke = (ms: number, error: string): TestResult => ({ ok: false, reply: null, took_ms: ms, error });

async function providerTest(spec: TestSpec): Promise<TestResult> {
  await pause(650);
  if (spec.kind === "claude") return scenario === "empty" ? broke(120, "Claude Code is not signed in. Run claude login in a terminal, then try again.") : fine(1180);
  if (spec.kind === "codex") return scenario === "empty" ? broke(40, "Codex is not installed on this computer.") : fine(930);
  if (spec.kind === "cli") {
    const first = (spec.command ?? "").trim().split(/[ \t]+/)[0] ?? "";
    if (!first) return broke(5, "There is no command to run.");
    if (/fail|missing/i.test(first)) return broke(12, `Could not start "${first}". Check that it is installed and on your PATH.`);
    return fine(760);
  }
  const env = spec.key_env ?? "";
  if (/missing/i.test(env)) return broke(8, `The environment variable ${env} is not set, so Longhaul has no key to send.`);
  let host = spec.base_url ?? "";
  try {
    host = new URL(host).host;
  } catch {
    return broke(6, "That is not a web address Longhaul can reach.");
  }
  if (/down/i.test(host)) return broke(3000, `Could not reach ${host}. Check the address and your connection.`);
  return fine(640);
}

// ---- phone ping test --------------------------------------------------------------------------------------
// The real command (A-backend item 5): notify_webhook_test(url: string) -> { ok: boolean, status: number | null, error: string | null }
// It POSTs {title, text} ("Longhaul test: notifications are working") to the address, never code or file contents.
async function webhookTest(url: string): Promise<{ ok: boolean; status: number | null; error: string | null }> {
  await pause(500);
  let host = "";
  try {
    host = new URL(url).host;
  } catch {
    return { ok: false, status: null, error: "That is not a web address Longhaul can reach." };
  }
  if (/down/i.test(host)) return { ok: false, status: null, error: `Could not reach ${host}. Check the address and your connection.` };
  if (/403|forbidden/i.test(url)) return { ok: false, status: 403, error: "The address answered 403 (forbidden). Check the topic or token in the address." };
  return { ok: true, status: 200, error: null };
}

function register() {
  registerMock("notify_webhook_test", (args) => {
    if (scenario === "error") fail();
    return webhookTest(String(args.url ?? ""));
  });
  registerMock("provider_test", (args) => {
    if (scenario === "error") fail();
    return providerTest(args.spec as TestSpec);
  });
  registerMock("settings_get", guard(() => current));
  registerMock("settings_set", (args) => {
    if (scenario === "error") fail();
    return apply(args.patch);
  });
  registerMock("settings_reset", guard(() => {
    current = initial();
    emitMock("settings://changed", current);
    return current;
  }));
  registerMock("app_info", guard(appInfo));
  registerMock("storage_usage", guard(() => ({ ...storage })));
  registerMock("blobs_compact", guard(() => {
    const removed = storage.reclaimable_bytes && storage.blob_count > 0 ? 214 : 0;
    const freed = storage.reclaimable_bytes ?? 0;
    storage = { ...storage, blob_bytes: Math.max(0, storage.blob_bytes - freed), blob_count: Math.max(0, storage.blob_count - removed), reclaimable_bytes: 0 };
    return { removed, freed_bytes: freed };
  }));
}

queueMicrotask(() => queueMicrotask(register));
setTimeout(register, 0);
