// The words of the settings screen in one place: every group, every row, and what a search matches.
// Erasable TypeScript only (no enums), tested by settings.logic.test.ts. The `id` of a row is the dotted
// path of the field in `Settings` (for example "appearance.theme") or the name of a block ("providers.list").
// Copy rules: plain words, sentence case, no dashes as punctuation.

import { ACTION_LABELS } from "./keybindings.logic.ts";

export type GroupId =
  | "general" | "appearance" | "providers" | "runs" | "terminal" | "browser"
  | "editor" | "notifications" | "voice" | "keybindings" | "storage" | "about";

export interface GroupDef {
  id: GroupId;
  label: string;
  /** One quiet line next to the group title. */
  blurb: string;
}

export const GROUPS: GroupDef[] = [
  { id: "general", label: "General", blurb: "How Longhaul starts, stays awake and quits." },
  { id: "appearance", label: "Appearance", blurb: "Theme, density, text size and motion." },
  { id: "providers", label: "Providers", blurb: "The agents Longhaul can use, and where each one is on." },
  { id: "runs", label: "Autopilot", blurb: "Job budgets, models by role and the commands agents may run." },
  { id: "terminal", label: "Terminal", blurb: "The shell and the look of the terminal." },
  { id: "browser", label: "Browser", blurb: "Where the built in browser starts and searches." },
  { id: "editor", label: "Editor", blurb: "How code is shown and edited." },
  { id: "notifications", label: "Notifications", blurb: "When Longhaul gets your attention." },
  { id: "voice", label: "Voice", blurb: "Talk instead of typing. Your voice stays on this computer." },
  { id: "keybindings", label: "Keybindings", blurb: "Click a shortcut, then press the keys you want." },
  { id: "storage", label: "Storage", blurb: "Where Longhaul keeps its data, and how much." },
  { id: "about", label: "About", blurb: "Version and how much of this computer Longhaul uses." },
];

export interface Entry {
  id: string;
  group: GroupId;
  label: string;
  /** A sentence or two in plain words. Shown under the label and searched. */
  desc?: string;
  /** Extra words people might type. */
  keywords?: string[];
}

export const ENTRIES: Entry[] = [
  // General
  { id: "general.show_advanced", group: "general", label: "Show advanced detail", desc: "Shows tries left, ids and other detail in the views. Off keeps screens simple.", keywords: ["advanced", "tiers", "ids", "details", "developer", "tries left", "raw", "simple"] },
  { id: "general.long_horizon_default", group: "general", label: "New chats start with Long-horizon on", desc: "Longhaul plans first, then offers to run big work as a checked job. Turning it on or off in a chat changes this too.", keywords: ["long horizon", "long-horizon", "plan", "plan first", "job", "checked job", "new chat", "default", "autopilot", "overnight"] },
  { id: "general.context_strip", group: "general", label: "Show the context strip", desc: "The thin strip beside a chat's scroll bar. Each mark is a message; brighter marks use more of the context window.", keywords: ["context strip", "heat", "strip", "minimap", "tokens", "trim", "context window", "scroll bar"] },
  { id: "general.layout", group: "general", label: "Layout", desc: "Put the rail in your own order and hide what you do not use. Drag a row or press Alt+Up and Alt+Down. Projects, chats and panel tabs reorder where they are.", keywords: ["layout", "reorder", "order", "rail", "hide", "customize", "customise", "move", "drag", "panel tabs", "reset layout", "sidebar"] },
  { id: "general.restore_session", group: "general", label: "Reopen your last project", desc: "Start where you left off, with the same project open.", keywords: ["startup", "launch", "session"] },
  { id: "general.confirm_quit_with_run", group: "general", label: "Ask before quitting during a job", desc: "Closing Longhaul while a job is working asks you first, so nothing stops by accident.", keywords: ["close", "exit", "confirm", "run"] },
  { id: "general.keep_awake_while_running", group: "general", label: "Keep this computer awake during jobs", desc: "Stops Windows from going to sleep while a job is working. Normal sleep returns when it finishes.", keywords: ["sleep", "power", "idle", "run"] },
  { id: "general.tray_icon", group: "general", label: "Show the tray icon", desc: "Keeps a Longhaul icon in the notification area, with Show, Pause and Quit.", keywords: ["notification area", "system tray", "taskbar"] },
  { id: "general.check_providers_on_start", group: "general", label: "Check your agents at start", desc: "Looks for Claude Code and Codex when Longhaul opens, and tells you if one needs attention.", keywords: ["providers", "detect", "login", "startup"] },

  // Appearance
  { id: "appearance.preview", group: "appearance", label: "Preview", desc: "A small copy of the app that follows the choices below.", keywords: ["live", "sample"] },
  { id: "appearance.theme", group: "appearance", label: "Theme", desc: "Match Windows, or always use dark or light.", keywords: ["dark", "light", "system", "color", "mode"] },
  { id: "appearance.density", group: "appearance", label: "Density", desc: "Comfortable gives rows room. Compact fits more on screen.", keywords: ["compact", "spacing", "rows", "size"] },
  { id: "appearance.accent_hue", group: "appearance", label: "Accent color", desc: "The tone used for focus and the main button. Brass is the default.", keywords: ["hue", "brass", "color", "highlight"] },
  { id: "appearance.ui_font_size", group: "appearance", label: "Interface text size", desc: "The size of menus, labels and lists.", keywords: ["font", "type", "text"] },
  { id: "appearance.code_font_size", group: "appearance", label: "Code text size", desc: "The size of code in chat and diffs.", keywords: ["font", "mono", "monospace"] },
  { id: "appearance.zoom", group: "appearance", label: "Zoom", desc: "Makes the whole window larger or smaller.", keywords: ["scale", "magnify", "size"] },
  { id: "appearance.reduce_motion", group: "appearance", label: "Reduce motion", desc: "Turns off animations and transitions. Longhaul also follows the Windows setting.", keywords: ["animation", "accessibility", "transitions"] },

  // Providers
  { id: "providers.list", group: "providers", label: "Providers", desc: "The agents Longhaul can use, with their status, default model and how much usage is left. Add another command line agent or an API.", keywords: ["claude code", "codex", "login", "signed in", "version", "recheck", "detect", "add provider", "wizard", "openai", "command line", "api", "default model", "usage left", "enabled", "project", "role", "default for", "agents"] },
  { id: "providers.accounts", group: "providers", label: "Accounts", desc: "Several sign ins of the same provider, for example a work and a personal Claude account. Each chat runs on one account.", keywords: ["account", "accounts", "sign in", "login", "work", "personal", "switch account", "second account", "claude", "codex", "continue on"] },
  { id: "providers.claude_path", group: "providers", label: "Claude Code location", desc: "Leave empty to find it automatically.", keywords: ["path", "executable", "binary", "claude.exe"] },
  { id: "providers.codex_path", group: "providers", label: "Codex location", desc: "Leave empty to find it automatically.", keywords: ["path", "executable", "binary", "codex.cmd"] },
  { id: "providers.default_chat_model", group: "providers", label: "Model for new chats", desc: "What a new chat starts with. You can change it in the chat.", keywords: ["claude", "opus", "sonnet", "haiku", "default"] },
  { id: "providers.default_effort", group: "providers", label: "Effort for new chats", desc: "How hard the model thinks. Higher effort is slower and uses more of your usage.", keywords: ["thinking", "reasoning", "tokens", "low", "high", "max", "quota"] },
  { id: "providers.default_permission_mode", group: "providers", label: "Permissions for new chats", desc: "What Claude may do without asking you first.", keywords: ["ask", "plan", "accept edits", "allow", "approval", "safety"] },
  { id: "providers.fallback_model", group: "providers", label: "Backup model", desc: "Used automatically when the main model is overloaded. Leave on none to wait instead.", keywords: ["fallback", "overloaded", "outage"] },
  { id: "providers.smart_startup", group: "providers", label: "Smart startup", desc: "Chats start small. Your MCP servers and skills load when a chat needs or calls them.", keywords: ["context", "tokens", "lazy", "on demand", "mcp", "skills", "plugins", "startup", "cost", "fast", "smart"] },
  { id: "providers.slim_startup", group: "providers", label: "Slim startup", desc: "Stronger: skips your global MCP servers, skills, plugins and hooks. Smallest start, but your own tools and hook checks are off.", keywords: ["context", "tokens", "lean", "mcp", "skills", "plugins", "hooks", "startup", "cost", "fast"] },

  // Runs
  { id: "runs.caps_note", group: "runs", label: "Budget", desc: "A job that has started can only get a smaller budget, never a bigger one. Changes here apply to the next job you start.", keywords: ["caps", "budget", "limits", "tighten", "runs", "run", "fuel", "quota"] },
  { id: "runs.max_episodes", group: "runs", label: "Most steps per job", desc: "One step is one agent session working on one task. A job stops when it reaches this number.", keywords: ["episodes", "attempts", "cap", "limit", "run"] },
  { id: "runs.max_tokens", group: "runs", label: "Usage budget per job", desc: "Everything the agents read and write counts, measured in tokens. A job stops when it reaches this number.", keywords: ["budget", "cap", "limit", "usage", "fuel", "quota", "run"] },
  { id: "runs.max_wall_minutes", group: "runs", label: "Longest job time", desc: "A job that goes past this pauses and waits for you.", keywords: ["minutes", "hours", "time", "wall clock", "cap", "run"] },
  { id: "runs.attempts_per_obligation", group: "runs", label: "Tries per task", desc: "How many times an agent may try one task before it is handed to a stronger model.", keywords: ["attempts", "obligation", "retry", "tries left", "run"] },
  { id: "runs.escalations_per_obligation", group: "runs", label: "Stronger model hand offs per task", desc: "How many times one task may move up to a stronger model.", keywords: ["escalations", "obligation", "ladder", "tries left", "run"] },
  { id: "runs.reopens_per_obligation", group: "runs", label: "Reopens per task", desc: "How often a task marked done may be opened again when a later check fails.", keywords: ["reopen", "obligation", "retire", "tries left", "run"] },
  { id: "runs.steer_fuel", group: "runs", label: "Course corrections per job", desc: "How many times Longhaul may change its own plan in the middle of a job.", keywords: ["steering", "steer", "fuel", "replan", "run"] },
  { id: "runs.planner_model", group: "runs", label: "Planner", desc: "Turns your goal into tasks.", keywords: ["model", "routing", "role", "opus"] },
  { id: "runs.builder_model", group: "runs", label: "Builder", desc: "Writes the code for each task.", keywords: ["model", "routing", "role", "sonnet"] },
  { id: "runs.reviewer_model", group: "runs", label: "Reviewer", desc: "Checks what the builder did.", keywords: ["model", "routing", "role", "critic"] },
  { id: "runs.judge_models", group: "runs", label: "Judges", desc: "These models vote on close calls. Use at least one and at most eight.", keywords: ["model", "routing", "role", "panel", "vote"] },
  { id: "runs.allowed_commands", group: "runs", label: "Commands agents may run", desc: "Agents run these on your computer without asking. Use * to match the rest of a command.", keywords: ["allowlist", "bash", "shell", "patterns", "permissions", "safety", "whitelist"] },

  // Terminal
  { id: "terminal.shell", group: "terminal", label: "Shell", desc: "Leave empty to use PowerShell 7, then Windows PowerShell, then Command Prompt.", keywords: ["pwsh", "powershell", "cmd", "bash", "program"] },
  { id: "terminal.font_family", group: "terminal", label: "Font", desc: "A list of fonts, tried in order. Use a monospace font.", keywords: ["typeface", "mono", "commit mono", "cascadia"] },
  { id: "terminal.font_size", group: "terminal", label: "Text size", desc: "The size of text in the terminal.", keywords: ["font"] },
  { id: "terminal.scrollback", group: "terminal", label: "Lines kept", desc: "How far back you can scroll in a terminal. More lines use more memory.", keywords: ["scrollback", "history", "buffer"] },
  { id: "terminal.cursor_blink", group: "terminal", label: "Blinking cursor", desc: "Makes the cursor blink while the terminal has focus.", keywords: ["caret"] },

  // Browser
  { id: "browser.home_url", group: "browser", label: "Home page", desc: "The page a new browser tab opens. It must start with http or https.", keywords: ["start", "url", "address", "new tab"] },
  { id: "browser.search_url", group: "browser", label: "Search address", desc: "What the address bar uses for searches. Put {query} where the search words go.", keywords: ["search engine", "google", "duckduckgo", "bing", "url"] },

  // Editor
  { id: "editor.preview", group: "editor", label: "Preview", desc: "A few lines of code that follow the choices below.", keywords: ["sample", "live"] },
  { id: "editor.font_size", group: "editor", label: "Text size", desc: "The size of code in the editor.", keywords: ["font"] },
  { id: "editor.tab_size", group: "editor", label: "Tab width", desc: "How many spaces a tab is shown as.", keywords: ["indent", "indentation", "spaces"] },
  { id: "editor.word_wrap", group: "editor", label: "Wrap long lines", desc: "Long lines fold onto the next line instead of running off the side.", keywords: ["soft wrap", "overflow"] },
  { id: "editor.minimap", group: "editor", label: "Show the minimap", desc: "A tiny overview of the file on the right edge.", keywords: ["overview", "scroll"] },
  { id: "editor.line_numbers", group: "editor", label: "Show line numbers", desc: "Numbers the lines down the left edge.", keywords: ["gutter"] },

  // Notifications
  { id: "notifications.needs_you", group: "notifications", label: "When a chat or job needs you", desc: "A question, a permission or a task is waiting on your decision.", keywords: ["question", "review", "waiting", "inbox", "run", "chat", "permission"] },
  { id: "notifications.run_finished", group: "notifications", label: "When a job finishes", desc: "Everything is done and checked, or the job stopped.", keywords: ["complete", "done", "end", "run"] },
  { id: "notifications.provider_limit", group: "notifications", label: "When an agent runs out of usage", desc: "Claude Code or Codex has no usage left and the job is waiting.", keywords: ["quota", "rate limit", "limit"] },
  { id: "notifications.sound", group: "notifications", label: "Play a sound", desc: "Adds a short sound to each notification.", keywords: ["audio", "chime", "beep"] },
  { id: "notifications.webhook_url", group: "notifications", label: "Phone ping (webhook)", desc: "Longhaul posts a short message here. No code or file contents are sent.", keywords: ["ntfy", "slack", "discord", "phone", "push", "url", "away", "webhook", "message", "reach me"] },
  { id: "notifications.test", group: "notifications", label: "Desktop notification", desc: "Shows one notification now, so you can see how it looks.", keywords: ["test", "send"] },

  // Voice (dictation in the chat box)
  { id: "voice.enabled", group: "voice", label: "Dictation", desc: "Shows a microphone in the chat box. Click it, or hold the talk key, and speak.", keywords: ["voice", "speech", "speech to text", "stt", "transcribe", "microphone", "mic", "talk", "dictate"] },
  { id: "voice.model", group: "voice", label: "Voice model", desc: "Turns speech into text on this computer. Nothing you say is sent anywhere.", keywords: ["download", "remove", "delete", "moonshine", "offline", "size", "disk", "model"] },
  { id: "voice.language", group: "voice", label: "Language", desc: "The language you speak. This model knows English.", keywords: ["english", "locale", "language"] },
  { id: "voice.key", group: "voice", label: "Hold to talk", desc: "Hold these keys to talk and let go to stop. Tap twice quickly to keep listening. Esc throws the words away.", keywords: ["push to talk", "shortcut", "hotkey", "ctrl space", "key"] },
  { id: "voice.send_after", group: "voice", label: "Send after dictation", desc: "Sends the message as soon as you stop talking. Off means you read it first and press Enter.", keywords: ["auto send", "submit", "enter"] },
  { id: "voice.mic", group: "voice", label: "Microphone", desc: "Which microphone to use. The Windows default is used unless you pick one.", keywords: ["input", "device", "headset", "microphone"] },

  // Keybindings
  { id: "keybindings.table", group: "keybindings", label: "Shortcuts", desc: "Click a shortcut, then press the keys you want. Backspace removes it. Escape cancels.", keywords: ["keys", "hotkeys", "record", "shortcut", "conflict", "reset", "bind", ...Object.values(ACTION_LABELS)] },

  // Storage
  { id: "storage.location", group: "storage", label: "Data folder", desc: "Where history, saved files and settings live.", keywords: ["path", "folder", "directory", "appdata", "reveal", "explorer", "ledger"] },
  { id: "storage.data_dir", group: "storage", label: "Use another folder", desc: "Takes effect the next time Longhaul starts. Data that is already saved is not moved.", keywords: ["move", "change", "directory", "data dir"] },
  { id: "storage.usage", group: "storage", label: "Disk use", desc: "How much space history and saved files take.", keywords: ["size", "ledger", "blobs", "compact", "space", "disk", "clean up"] },
  { id: "storage.blob_gc_days", group: "storage", label: "Keep unused files for", desc: "Saved files that nothing refers to anymore are removed after this many days, when you clean up.", keywords: ["blob", "gc", "garbage", "cleanup", "days", "retention", "compact"] },
  { id: "storage.log_level", group: "storage", label: "Log detail", desc: "More detail makes the log bigger and helps when something goes wrong.", keywords: ["logging", "debug", "trace", "verbose"] },
  { id: "storage.reset", group: "storage", label: "Reset all settings", desc: "Puts every setting back to its default. Your projects and jobs are not touched.", keywords: ["defaults", "restore", "clear", "factory"] },

  // About
  { id: "about.info", group: "about", label: "About Longhaul", desc: "Version, WebView2 and how much of this computer Longhaul uses.", keywords: ["version", "webview", "memory", "cpu", "process", "ram", "update"] },
];

const byId = new Map(ENTRIES.map((e) => [e.id, e]));

/** The catalog entry for a row id. Throws for an unknown id so a typo shows up in development. */
export function entry(id: string): Entry {
  const e = byId.get(id);
  if (!e) throw new Error(`settings catalog has no entry "${id}"`);
  return e;
}

export function groupById(id: GroupId): GroupDef {
  const g = GROUPS.find((x) => x.id === id);
  if (!g) throw new Error(`settings catalog has no group "${id}"`);
  return g;
}

/** Everything a search looks at for one entry, lower case. The group label is included so "terminal" shows the whole group. */
export function haystack(e: Entry): string {
  return `${groupById(e.group).label} ${e.label} ${e.desc ?? ""} ${(e.keywords ?? []).join(" ")}`.toLowerCase();
}
