// Defaults and limits that mirror the Rust settings store (src-tauri/src/settings/defaults.rs and rules.rs).
// The UI uses them for "back to default" buttons, for slider and field limits, and the browser mock uses them
// to behave like the real store. Keep this file in step with the Rust side. Erasable TypeScript only.

import type { Settings } from "../../lib/ipc/gen/Settings.ts";
import type { Keybinding } from "../../lib/ipc/gen/Keybinding.ts";

/** The default keybinding table. Key names are spelled the way the Rust store spells them. */
export const DEFAULT_KEYBINDINGS: Keybinding[] = [
  { action: "palette.open", keys: "Ctrl+K" },
  { action: "goto.open", keys: "Ctrl+P" },
  { action: "view.chat", keys: "Ctrl+1" },
  { action: "view.runs", keys: "Ctrl+2" },
  { action: "view.parley", keys: "Ctrl+3" },
  { action: "view.review", keys: "Ctrl+4" },
  { action: "view.taste", keys: "Ctrl+5" },
  { action: "view.files", keys: "Ctrl+6" },
  { action: "sidebar.toggle", keys: "Ctrl+B" },
  { action: "inspector.toggle", keys: "Ctrl+Alt+B" },
  { action: "terminal.toggle", keys: "Ctrl+Backtick" },
  { action: "diff.toggle", keys: "Ctrl+Shift+D" },
  { action: "shortcuts.open", keys: "Ctrl+Slash" },
  { action: "run.pause", keys: "Ctrl+." },
  { action: "replay.back", keys: "Alt+Left" },
  { action: "replay.forward", keys: "Alt+Right" },
  { action: "file.save", keys: "Ctrl+S" },
  { action: "file.close", keys: "Ctrl+W" },
  { action: "search.files", keys: "Ctrl+Shift+F" },
];

export const DEFAULT_SETTINGS: Settings = {
  general: { restore_session: true, confirm_quit_with_run: true, keep_awake_while_running: true, tray_icon: true, check_providers_on_start: true },
  appearance: { theme: "dark", density: "comfortable", ui_font_size: 13, code_font_size: 13, reduce_motion: false, accent_hue: 88, zoom: 1 },
  providers: { claude_path: "", codex_path: "", default_chat_model: "sonnet", default_effort: "medium", default_permission_mode: "default", fallback_model: "", smart_startup: true },
  runs: {
    max_episodes: 40, max_tokens: 3_000_000, max_wall_minutes: 300, attempts_per_obligation: 3, escalations_per_obligation: 1,
    reopens_per_obligation: 2, steer_fuel: 6, planner_model: "opus", builder_model: "sonnet", reviewer_model: "opus",
    judge_models: ["opus", "sonnet"],
    allowed_commands: [
      "cargo test*", "cargo check*", "cargo clippy*", "cargo build*", "npm test*", "pnpm test*", "pnpm run *",
      "npx vitest*", "node --test*", "git status*", "git diff*", "git log*",
    ],
  },
  terminal: { shell: "", font_family: "Commit Mono, Cascadia Mono, Consolas, monospace", font_size: 13, scrollback: 2000, cursor_blink: true },
  browser: { home_url: "https://duckduckgo.com/", search_url: "https://duckduckgo.com/?q={query}" },
  editor: { font_size: 13, tab_size: 4, word_wrap: false, minimap: false, line_numbers: true },
  notifications: { needs_you: true, run_finished: true, provider_limit: true, sound: false, webhook_url: "" },
  keybindings: DEFAULT_KEYBINDINGS,
  storage: { data_dir: "", blob_gc_days: 30, log_level: "info" },
};

export interface Range { min: number; max: number }

/** Clamp ranges of numeric fields, by dotted path (rules.rs RANGES). */
export const RANGES: Record<string, Range> = {
  "appearance.ui_font_size": { min: 11, max: 20 },
  "appearance.code_font_size": { min: 9, max: 28 },
  "appearance.accent_hue": { min: 0, max: 360 },
  "appearance.zoom": { min: 0.5, max: 2 },
  "runs.max_episodes": { min: 1, max: 10_000 },
  "runs.max_tokens": { min: 10_000, max: 1_000_000_000 },
  "runs.max_wall_minutes": { min: 1, max: 10_080 },
  "runs.attempts_per_obligation": { min: 1, max: 10 },
  "runs.escalations_per_obligation": { min: 0, max: 5 },
  "runs.reopens_per_obligation": { min: 0, max: 10 },
  "runs.steer_fuel": { min: 0, max: 100 },
  "terminal.font_size": { min: 8, max: 32 },
  "terminal.scrollback": { min: 100, max: 100_000 },
  "editor.font_size": { min: 9, max: 32 },
  "editor.tab_size": { min: 1, max: 8 },
  "storage.blob_gc_days": { min: 1, max: 3650 },
};

/** Value at a dotted path, for example `getPath(settings, "appearance.theme")`. */
export function getPath(obj: unknown, path: string): unknown {
  let cur: unknown = obj;
  for (const k of path.split(".")) {
    if (cur === null || typeof cur !== "object") return undefined;
    cur = (cur as Record<string, unknown>)[k];
  }
  return cur;
}

/** Every dotted path of a settings object that holds a value (lists count as one value, `keybindings` is skipped). */
export function settingPaths(s: Settings): string[] {
  const out: string[] = [];
  for (const [group, body] of Object.entries(s)) {
    if (group === "keybindings") continue;
    for (const key of Object.keys(body as Record<string, unknown>)) out.push(`${group}.${key}`);
  }
  return out;
}
