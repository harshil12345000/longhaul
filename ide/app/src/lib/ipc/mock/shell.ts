// Browser-only mocks for the shell: settings, app info, providers, dialogs, and fallback kernel handlers so
// every view can boot `pnpm dev` before the kernel mock exists. Scenarios come from `?mock=`:
// `empty` (first run, nothing exists yet), `error` (every backend call fails), anything else is rich data.
//
// Registration is deferred to a microtask: ../index.ts imports this file while it is still evaluating, so
// calling registerMock synchronously would touch its map before it exists. Do the same in your mocks.
import { call, emitMock, registerMock, MockChannel } from "../index";
import type { AppInfo, KernelEvent, KernelInfo, ProviderInfo, ProviderState, QuotaSample, RunSummary, Settings } from "../gen";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";
const now = () => Math.floor(Date.now() / 1000);
// The demo workspace is the made up Tideline habit tracker. Every mock (chat, kernel, files, terminal,
// library) reads its project path from here.
export const MOCK_REPO = "C:/dev/tideline";
export const MOCK_MOBILE = "C:/dev/tideline-mobile";
export const MOCK_WEB = "C:/dev/tideline-web";
/** A remembered folder that no longer exists, to show the "This folder is gone" path. */
export const MOCK_GONE = "C:/dev/old-prototype";

// Seed the recent projects list the shell restores on start (synchronous: the app state reads it at import).
try {
  // Browser-only keys (see state/storageKey.ts); the real app reads longhaul.app.* and never sees these.
  if (scenario === "empty") {
    localStorage.removeItem("longhaul.browser.recentProjects");
    localStorage.removeItem("longhaul.browser.projects");
  } else if (!localStorage.getItem("longhaul.browser.recentProjects")) {
    localStorage.setItem("longhaul.browser.recentProjects", JSON.stringify([MOCK_REPO, MOCK_MOBILE, MOCK_WEB]));
  }
  // The demo project: the mock runs and chats live under one entry with a Demo chip, unless removed.
  if (scenario !== "empty" && !localStorage.getItem("longhaul.browser.projects")) {
    const hide = JSON.parse(localStorage.getItem("longhaul.browser.prefs") ?? "{}").hideDemo === true;
    const entry = (path: string, name: string, glyph: string, hue: number, demo = false) =>
      ({ id: path.toLowerCase(), path, name, icon: { kind: "glyph", glyph, hue }, ...(demo ? { demo: true } : {}) });
    const list = [
      ...(hide ? [] : [entry(MOCK_REPO, "tideline", "MessagesSquare", 30, true)]),
      entry(MOCK_MOBILE, "tideline-mobile", "LayoutDashboard", 180),
      entry(MOCK_WEB, "tideline-web", "Globe", 210),
    ];
    localStorage.setItem("longhaul.browser.projects", JSON.stringify({ projects: list, active: list[0].id }));
  }
} catch {
  /* storage blocked */
}

function fail(): never {
  throw new Error("The Longhaul backend did not answer.");
}

const defaults: Settings = {
  general: { restore_session: true, confirm_quit_with_run: true, keep_awake_while_running: true, tray_icon: true, check_providers_on_start: true },
  appearance: { theme: "system", density: "comfortable", ui_font_size: 13, code_font_size: 13, reduce_motion: false, accent_hue: 88, zoom: 1 },
  providers: { claude_path: "", codex_path: "", default_chat_model: "sonnet", default_effort: "medium", default_permission_mode: "ask", fallback_model: "haiku" },
  runs: {
    max_episodes: 60, max_tokens: 4_000_000, max_wall_minutes: 480, attempts_per_obligation: 3, escalations_per_obligation: 2,
    reopens_per_obligation: 2, steer_fuel: 12, planner_model: "opus", builder_model: "sonnet", reviewer_model: "opus",
    judge_models: ["sonnet", "haiku"], allowed_commands: ["pnpm test", "pnpm build", "cargo test"],
  },
  terminal: { shell: "pwsh", font_family: "Commit Mono", font_size: 13, scrollback: 10000, cursor_blink: false },
  browser: { home_url: "http://localhost:5173", search_url: "https://duckduckgo.com/?q=%s" },
  editor: { font_size: 13, tab_size: 2, word_wrap: false, minimap: false, line_numbers: true },
  notifications: { needs_you: true, run_finished: true, provider_limit: true, sound: false, webhook_url: "" },
  keybindings: [
    { action: "palette.open", keys: "Ctrl+K" },
    { action: "shortcuts.open", keys: "Ctrl+Slash" },
    { action: "terminal.toggle", keys: "Ctrl+Backtick" },
    { action: "sidebar.toggle", keys: "Ctrl+B" },
  ],
  storage: { data_dir: "C:/Users/you/AppData/Roaming/longhaul", blob_gc_days: 30, log_level: "info" },
};

let current: Settings = structuredClone(defaults);

function merge<T>(base: T, patch: unknown): T {
  if (patch === null || typeof patch !== "object" || Array.isArray(patch)) return patch as T;
  const out = { ...(base as Record<string, unknown>) };
  for (const [k, v] of Object.entries(patch as Record<string, unknown>)) out[k] = merge(out[k], v);
  return out as T;
}

const providersInfo = (): ProviderInfo[] =>
  scenario === "empty"
    ? [
        { kind: "claude", path: "C:/Users/you/.local/bin/claude.exe", version: "2.1.37", logged_in: false, detail: "Run claude login in a terminal." },
        { kind: "codex", path: null, version: null, logged_in: null, detail: "Not found on PATH." },
      ]
    : [
        { kind: "claude", path: "C:/Users/you/.local/bin/claude.exe", version: "2.1.37", logged_in: true, detail: null },
        { kind: "codex", path: "C:/Users/you/AppData/Roaming/npm/codex.cmd", version: "0.71.0", logged_in: true, detail: null },
      ];

function quota(): QuotaSample[] {
  const t = now();
  return [
    { provider: "claude", window: "five_hour", utilization: 0.62, resets_at: t + 72 * 60 + 20, status: "allowed", source: "observed", at: t },
    { provider: "claude", window: "seven_day", utilization: 0.41, resets_at: t + 3 * 86400 + 5 * 3600, status: "allowed", source: "observed", at: t },
    { provider: "codex", window: "five_hour", utilization: 0.3, resets_at: t + 3 * 3600 + 10 * 60, status: "allowed", source: "estimated", at: t },
  ];
}

function providerStates(): ProviderState[] {
  if (scenario === "empty") {
    return [
      { provider: "claude", health: { type: "needs_login" }, version: "2.1.37", quota: [] },
      { provider: "codex", health: { type: "missing" }, version: null, quota: [] },
    ];
  }
  const q = quota();
  return [
    { provider: "claude", health: { type: "ready" }, version: "2.1.37", quota: q.filter((s) => s.provider === "claude") },
    { provider: "codex", health: { type: "ready" }, version: "0.71.0", quota: q.filter((s) => s.provider === "codex") },
  ];
}

function runs(): RunSummary[] {
  if (scenario === "empty") return [];
  const t = Date.now();
  const base = { repo_path: MOCK_REPO, base_commit: "4be1c09", created: 0, started: null, updated: 0 };
  return [
    { ...base, run: "night-run-12", goal: "Streaks should survive a change of time zone", status: "running", branch: "longhaul/night-run-12", head_commit: "77c02ab", created: t - 3 * 3600e3, started: t - 3 * 3600e3 + 60e3, updated: t - 40e3 },
    { ...base, run: "night-run-11", goal: "The reminder is sent once on the first day", status: "finished", branch: "longhaul/night-run-11", head_commit: "5a1e0c2", created: t - 26 * 3600e3, started: t - 26 * 3600e3, updated: t - 19 * 3600e3 },
    { ...base, run: "plan-cart-badges", goal: "Add a weekly summary page", status: "plan_review", branch: "longhaul/plan-cart-badges", head_commit: "4be1c09", created: t - 50 * 60e3, updated: t - 48 * 60e3 },
  ];
}

const appInfo = (): AppInfo => ({
  version: "0.1.0", os: "Windows 11 (26100)", webview_version: "131.0.2903.70", memory_mb: 184, cpu_percent: 0.4, uptime_s: 5400,
  data_dir: current.storage.data_dir,
});

function guard<T>(f: () => T): () => T {
  return () => (scenario === "error" ? fail() : f());
}

function registerShell() {
  registerMock("settings_get", guard(() => current));
  registerMock("settings_set", (args) => {
    if (scenario === "error") fail();
    current = merge(current, args.patch);
    emitMock("settings://changed", current);
    return current;
  });
  registerMock("settings_reset", guard(() => {
    current = structuredClone(defaults);
    emitMock("settings://changed", current);
    return current;
  }));
  registerMock("app_info", guard(appInfo));
  registerMock("providers_detect", guard(providersInfo));
  registerMock("pick_folder", guard(() => MOCK_REPO));
  registerMock("open_external", (args) => {
    window.open(String(args.url), "_blank", "noopener");
  });
  registerMock("reveal_path", () => undefined);
  registerMock("notify", () => undefined);
  registerMock("keep_awake_set", () => undefined);
}

// Kernel fallbacks: registered only when no other mock (kernel.ts) answers `kernel_runs`.
function registerKernelFallbacks() {
  registerMock("kernel_open", (args): KernelInfo => {
    if (scenario === "error") fail();
    return { repo_path: String(args.repoPath ?? MOCK_REPO), data_dir: current.storage.data_dir, runs: runs().length };
  });
  registerMock("kernel_subscribe", (args) => {
    if (scenario === "error") fail();
    const ch = args.onEvent as MockChannel<KernelEvent>;
    setTimeout(() => ch.send({ type: "providers", providers: providerStates() }), 0);
  });
  registerMock("kernel_runs", guard(runs));
  registerMock("usage_get", guard(() => (scenario === "empty" ? [] : quota())));
  registerMock("kernel_command", guard(() => undefined));
}

queueMicrotask(registerShell);
// Ask only after every mock file has registered (they register in microtasks; a timer runs after all of them),
// so the fallbacks install only when no kernel mock exists, and never over kernel.ts.
setTimeout(() => {
  call("kernel_runs").catch((e: unknown) => {
    if (String(e).includes("no mock registered")) registerKernelFallbacks();
  });
}, 0);
