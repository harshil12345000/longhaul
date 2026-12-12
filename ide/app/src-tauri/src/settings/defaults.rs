//! Default settings and the default keybinding table.

use crate::dto::{
    AppearanceSettings, BrowserSettings, EditorSettings, GeneralSettings, Keybinding, NotificationSettings,
    ProviderSettings, RunSettings, Settings, StorageSettings, TerminalSettings,
};

/// The default keybinding table. Key names are spelled the way the shortcut sheet shows them:
/// `Ctrl+Backtick`, `Ctrl+Slash`, `Ctrl+.`, `Alt+Left`. An empty `keys` string means "unbound".
pub fn default_keybindings() -> Vec<Keybinding> {
    let rows: [(&str, &str); 19] = [
        ("palette.open", "Ctrl+K"),
        ("goto.open", "Ctrl+P"),
        ("view.chat", "Ctrl+1"),
        ("view.runs", "Ctrl+2"),
        ("view.parley", "Ctrl+3"),
        ("view.review", "Ctrl+4"),
        ("view.taste", "Ctrl+5"),
        ("view.files", "Ctrl+6"),
        ("sidebar.toggle", "Ctrl+B"),
        ("inspector.toggle", "Ctrl+Alt+B"),
        ("terminal.toggle", "Ctrl+Backtick"),
        ("diff.toggle", "Ctrl+Shift+D"),
        ("shortcuts.open", "Ctrl+Slash"),
        ("run.pause", "Ctrl+."),
        ("replay.back", "Alt+Left"),
        ("replay.forward", "Alt+Right"),
        ("file.save", "Ctrl+S"),
        ("file.close", "Ctrl+W"),
        ("search.files", "Ctrl+Shift+F"),
    ];
    rows.iter().map(|(a, k)| Keybinding { action: (*a).to_string(), keys: (*k).to_string() }).collect()
}

/// Sensible defaults for every field of [`Settings`].
pub fn default_settings() -> Settings {
    let strings = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    Settings {
        general: GeneralSettings {
            restore_session: true,
            confirm_quit_with_run: true,
            keep_awake_while_running: true,
            tray_icon: true,
            check_providers_on_start: true,
        },
        appearance: AppearanceSettings {
            theme: "dark".into(),
            density: "comfortable".into(),
            ui_font_size: 13.0,
            code_font_size: 13.0,
            reduce_motion: false,
            // The brass accent of the design tokens is oklch hue 88.
            accent_hue: 88.0,
            // A scale factor: 1.0 is 100 percent.
            zoom: 1.0,
        },
        providers: ProviderSettings {
            // Empty means "find it on PATH".
            claude_path: String::new(),
            codex_path: String::new(),
            default_chat_model: "sonnet".into(),
            default_effort: "medium".into(),
            default_permission_mode: "default".into(),
            // Empty means no fallback model.
            fallback_model: String::new(),
            // Chats load the owner's whole Claude setup unless Slim startup is on.
            slim_startup: false,
            smart_startup: true,
            // The default login of each CLI is not stored; added accounts are.
            accounts: Vec::new(),
        },
        runs: RunSettings {
            max_episodes: 40,
            max_tokens: 3_000_000,
            max_wall_minutes: 300,
            attempts_per_obligation: 3,
            escalations_per_obligation: 1,
            reopens_per_obligation: 2,
            steer_fuel: 6,
            planner_model: "opus".into(),
            builder_model: "sonnet".into(),
            reviewer_model: "opus".into(),
            judge_models: strings(&["opus", "sonnet"]),
            allowed_commands: strings(&[
                "cargo test*",
                "cargo check*",
                "cargo clippy*",
                "cargo build*",
                "npm test*",
                "pnpm test*",
                "pnpm run *",
                "npx vitest*",
                "node --test*",
                "git status*",
                "git diff*",
                "git log*",
            ]),
        },
        terminal: TerminalSettings {
            // Empty means the default shell (pwsh, then powershell, then cmd).
            shell: String::new(),
            font_family: "Commit Mono, Cascadia Mono, Consolas, monospace".into(),
            font_size: 13.0,
            scrollback: 2000,
            cursor_blink: true,
        },
        browser: BrowserSettings {
            home_url: "https://duckduckgo.com/".into(),
            // `{query}` is replaced by the percent encoded search text.
            search_url: "https://duckduckgo.com/?q={query}".into(),
        },
        editor: EditorSettings { font_size: 13.0, tab_size: 4, word_wrap: false, minimap: false, line_numbers: true },
        notifications: NotificationSettings { needs_you: true, run_finished: true, provider_limit: true, sound: false, webhook_url: String::new() },
        keybindings: default_keybindings(),
        storage: StorageSettings {
            // Empty means the standard app data folder (or LONGHAUL_DATA_DIR when that is set).
            data_dir: String::new(),
            blob_gc_days: 30,
            log_level: "info".into(),
        },
    }
}
