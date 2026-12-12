//! Longhaul desktop backend. Modules are added by their owners (see ide/CONTRACT.md); this file wires
//! them together (unit P7.8): plugins, managed state, every command the frontend calls, the tray, and
//! cleanup on exit.
//!
//! Environment:
//! - `LONGHAUL_DATA_DIR` replaces the app data folder. The single instance lock is keyed on it (the app
//!   identifier gets a suffix derived from the folder), so a test instance can run beside the owner's.
//! - `LONGHAUL_E2E` turns off the single instance lock and window state restore (scripts start their own
//!   instance with a predictable window).
//! - `LONGHAUL_CLAUDE_HOME`, `LONGHAUL_CLAUDE_BIN`: see `system::paths` and `system::proc`.

pub mod dto;

pub mod accounts;
pub mod browser;
pub mod chat;
pub mod files;
pub mod git;
pub mod kernel_bridge;
pub mod library;
pub mod memory;
pub mod pty;
pub mod settings;
pub mod ship;
pub mod system;

use chat::{ChatConfig, ChatManager};
use kernel_bridge::KernelBridge;
use longhaul_core::api::{Command, RunStatus};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use system::SystemState;
use system::usage::UsageStore;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent};

/// Set by test scripts: no single instance lock, no window state restore.
pub const E2E_ENV: &str = "LONGHAUL_E2E";

fn env_set(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

/// The identifier the single instance lock uses: the app's own, or with a suffix for an overridden data
/// folder so each data folder has its own instance.
pub fn instance_identifier(base: &str, data_dir_override: Option<&std::ffi::OsStr>) -> String {
    match data_dir_override {
        None => base.to_string(),
        Some(dir) => {
            let key = dir.to_string_lossy().replace('\\', "/").to_lowercase();
            let hash = hex::encode(Sha256::digest(key.as_bytes()));
            format!("{base}.i{}", &hash[..10])
        }
    }
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Pauses every live run that is running (replays cannot be paused this way; they are read only).
fn pause_running(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let bridge = app.state::<KernelBridge>();
        for run in bridge.runs().await.into_iter().filter(|r| r.status == RunStatus::Running) {
            if bridge.replays().is_replay(&run.run) {
                continue;
            }
            if let Err(e) = bridge.command(Command::Pause { run: run.run.clone(), reason: "Paused from the tray".into() }).await {
                tracing::warn!("tray pause of {} refused: {e}", run.run);
            }
        }
    });
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Longhaul", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause run", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &pause, &separator, &quit])?;
    let mut tray = TrayIconBuilder::with_id("longhaul")
        .tooltip("Longhaul")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "pause" => pause_running(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Webhook settings are read from the settings store on every event, so a change applies at once.
/// `notifications.webhook_url` is read by name so it works as soon as the settings carry the field.
fn webhook_notifier(app: AppHandle) -> system::webhook::Notifier {
    system::webhook::Notifier::new(Arc::new(move || {
        let Some(state) = app.try_state::<settings::SettingsState>() else { return Default::default() };
        let n = serde_json::to_value(state.store().get()).ok().and_then(|v| v.get("notifications").cloned()).unwrap_or_default();
        system::webhook::WebhookCfg {
            url: n.get("webhook_url").and_then(|u| u.as_str()).unwrap_or_default().trim().to_string(),
            needs_you: n.get("needs_you").and_then(|b| b.as_bool()).unwrap_or(false),
            run_finished: n.get("run_finished").and_then(|b| b.as_bool()).unwrap_or(false),
        }
    }))
}

/// Stops child processes and releases keep awake. Runs once on exit.
fn cleanup(app: &AppHandle) {
    if let Some(chat) = app.try_state::<ChatManager>() {
        chat.close_all();
    }
    if let Some(pty) = app.try_state::<pty::PtyState>() {
        pty.close_all();
    }
    if let Some(watch) = app.try_state::<files::WatchState>() {
        watch.unwatch_all();
    }
    if let Some(system) = app.try_state::<SystemState>() {
        let _ = system.keep_awake(false);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into())).try_init();

    let mut context = tauri::generate_context!();
    let data_override = env_set(system::paths::DATA_DIR_ENV);
    if data_override.is_none() {
        // The app was called Ratchet: move its data (Roaming) and web view (Local) folders to the new name once.
        for root in [dirs::data_dir(), dirs::data_local_dir()].into_iter().flatten() {
            match system::paths::adopt_legacy_app_dir(&root) {
                Ok(Some(line)) => tracing::warn!("{line}"),
                Ok(None) => {}
                Err(e) => tracing::warn!("could not move the old app data folder in {}: {e}", root.display()),
            }
        }
    }
    let e2e = env_set(E2E_ENV).is_some();
    let identifier = instance_identifier(&context.config().identifier, data_override.as_deref());
    context.config_mut().identifier = identifier;

    let mut builder = tauri::Builder::default();
    if !e2e {
        // Must be the first plugin. A second start focuses the running window instead.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)));
        builder = builder.plugin(tauri_plugin_window_state::Builder::default().build());
    }
    let app = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // No shortcut is registered: global shortcuts are off by default (the palette keys work inside
        // the window). Registering one is left to a setting.
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(pty::PtyState::default())
        .manage(files::WatchState::default())
        .manage(browser::BrowserState::default())
        .manage(browser::AgentState::default())
        .setup(|app| {
            let usage = Arc::new(UsageStore::new());
            let data_dir = system::paths::data_dir(app.path().app_data_dir().ok());
            let settings = settings::SettingsState::with_dir(data_dir.clone());
            let tray_on = settings.store().get().general.tray_icon;
            let accounts = accounts::AccountsState::new(accounts::AccountsCore::new(data_dir.clone()), settings.clone(), Arc::default());
            app.manage(settings);
            app.manage(SystemState::new(data_dir.clone(), usage.clone()));
            app.manage(library::LibraryState::from_env_in(data_dir.clone()));
            app.manage(ship::ShipState::new(None));
            let notifier = webhook_notifier(app.handle().clone());
            let context = memory::ProjectContext::new(data_dir.clone(), system::paths::claude_home());
            let mut chats = ChatManager::new(ChatConfig::from_env())
                .with_usage(usage.clone())
                .with_notifier(notifier.clone())
                .with_accounts(accounts.resolver(), accounts.usage.clone())
                .with_sign_in_check(accounts.core.sign_in_check());
            if let Some(m) = context.memory() {
                chats = chats.with_memory(m);
            }
            app.manage(chats);
            app.manage(chat::manage::ChatManage::open(&data_dir));
            app.manage(context);
            app.manage(accounts);
            let bridge = KernelBridge::live(data_dir, Some(usage));
            bridge.set_notifier(notifier);
            {
                // A job holds the machine awake from its start until it ends, if the setting allows.
                let handle = app.handle().clone();
                bridge.set_keep_awake(Arc::new(move |on| {
                    let allowed = handle.try_state::<settings::SettingsState>().is_none_or(|s| s.store().get().general.keep_awake_while_running);
                    if let Some(system) = handle.try_state::<SystemState>()
                        && let Err(e) = system.keep_awake_for_jobs(on && allowed)
                    {
                        tracing::warn!("keep awake for a job: {e}");
                    }
                }));
            }
            app.manage(bridge);
            {
                use tauri::Emitter;
                use tauri_plugin_notification::NotificationExt;
                let handle = app.handle().clone();
                app.notification().on_action(move |action| {
                    let target = action.notification().and_then(|n| handle.state::<SystemState>().notify_targets.target(n.id()));
                    show_main(&handle);
                    if let Some(target) = target {
                        let _ = handle.emit(system::NOTIFICATION_CLICK_EVENT, target);
                    }
                })?;
            }
            if tray_on {
                build_tray(app)?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // chat
            chat::chat_start,
            chat::chat_send,
            chat::chat_interrupt,
            chat::chat_permission,
            chat::chat_close,
            chat::chat_sessions,
            chat::chat_history,
            chat::chat_rewind_files,
            chat::chat_continue_on,
            chat::fork::chat_fork,
            chat::fork::chat_fork_undo,
            // chat management
            chat::manage::chat_marks,
            chat::manage::chat_rename,
            chat::manage::chat_pin,
            chat::manage::chat_archive,
            chat::manage::chat_set_unread,
            chat::manage::chat_read_all,
            chat::manage::chat_delete,
            chat::manage::chat_restore,
            chat::manage::chat_trash_list,
            chat::manage::chat_trash_purge_old,
            chat::manage::chat_transcript_path,
            chat::assets::chat_image,
            // on demand context: a skill's SKILL.md for the composer's skill chip
            chat::ondemand::chat_skill_body,
            // project context: memory and style
            memory::memory_list,
            memory::memory_search,
            memory::memory_add,
            memory::memory_update,
            memory::memory_remove,
            memory::memory_confirm,
            memory::style_get,
            memory::style_set,
            memory::style_brief,
            chat::search::chat_search,
            // provider accounts
            accounts::accounts_list,
            accounts::account_add,
            accounts::account_rename,
            accounts::account_remove,
            accounts::account_status,
            accounts::account_login,
            accounts::accounts_usage,
            // system
            system::app_info,
            system::providers_detect,
            system::keep_awake_set,
            system::notify,
            system::pick_folder,
            system::open_external,
            system::reveal_path,
            system::usage_get,
            system::notify_webhook_test,
            system::provider_test::provider_test,
            // kernel bridge
            kernel_bridge::kernel_open,
            kernel_bridge::kernel_subscribe,
            kernel_bridge::kernel_command,
            kernel_bridge::kernel_runs,
            kernel_bridge::kernel_view,
            kernel_bridge::kernel_records,
            kernel_bridge::kernel_digest,
            kernel_bridge::kernel_chat_run,
            kernel_bridge::kernel_test_checks,
            kernel_bridge::kernel_waive_check,
            kernel_bridge::replay_open,
            kernel_bridge::replay_seek,
            kernel_bridge::replay_play,
            kernel_bridge::replay_pause,
            // library
            library::library_list,
            library::library_check_connectors,
            library::library_check_connector,
            library::library_set_enabled,
            library::library_new_skill,
            // end of a job
            ship::git_push_branch,
            ship::gh_detect,
            ship::git_pr_create,
            ship::git_pr_status,
            ship::git_branch_delete,
            // terminals
            pty::term_open,
            pty::term_write,
            pty::term_resize,
            pty::term_ack,
            pty::term_close,
            // browser pane
            browser::browser_open,
            browser::browser_set_bounds,
            browser::browser_navigate,
            browser::browser_action,
            browser::browser_show,
            browser::browser_eval,
            browser::browser_close,
            // Claude uses the browser pane, pick and capture for quoting
            browser::browser_agent_set,
            browser::browser_agent_answer,
            browser::browser_page,
            browser::browser_capture,
            // files
            files::fs_list,
            files::fs_read,
            files::fs_write,
            files::fs_search,
            files::fs_watch,
            files::fs_unwatch,
            // git
            git::git_status,
            git::git_diff,
            git::git_log,
            git::git_branches,
            git::git_stage,
            git::git_unstage,
            git::git_commit,
            // settings
            settings::settings_get,
            settings::settings_set,
            settings::settings_reset,
        ])
        .build(context);
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            eprintln!("Longhaul could not start: {e}");
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            cleanup(app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_data_folder_gets_its_own_instance_lock() {
        assert_eq!(instance_identifier("dev.longhaul.app", None), "dev.longhaul.app");
        let a = instance_identifier("dev.longhaul.app", Some(std::ffi::OsStr::new("C:\\tmp\\a")));
        let a2 = instance_identifier("dev.longhaul.app", Some(std::ffi::OsStr::new("c:/TMP/a")));
        let b = instance_identifier("dev.longhaul.app", Some(std::ffi::OsStr::new("C:\\tmp\\b")));
        assert_eq!(a, a2, "same folder, same lock");
        assert_ne!(a, b);
        assert!(a.starts_with("dev.longhaul.app.i"));
    }
}
