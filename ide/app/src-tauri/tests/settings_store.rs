//! P7.4: the settings store. Every test uses its own temp folder, never the real app data dir.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use longhaul_app_lib::dto::Settings;
use longhaul_app_lib::settings::{
    default_keybindings, default_settings, resolve_data_dir, SettingsStore, SETTINGS_FILE,
};
use serde_json::{json, Value};

fn store(dir: &Path) -> SettingsStore {
    SettingsStore::open(dir)
}

fn settings_json(s: &Settings) -> Value {
    serde_json::to_value(s).expect("settings serialize")
}

fn on_disk(dir: &Path) -> Value {
    let text = fs::read_to_string(dir.join(SETTINGS_FILE)).expect("settings.json exists");
    serde_json::from_str(&text).expect("settings.json is valid json")
}

#[test]
fn defaults_have_the_agreed_run_caps() {
    let d = default_settings();
    assert_eq!(d.runs.max_episodes, 40);
    assert_eq!(d.runs.max_tokens, 3_000_000);
    assert_eq!(d.runs.max_wall_minutes, 300);
    assert_eq!(d.runs.attempts_per_obligation, 3);
    assert_eq!(d.runs.escalations_per_obligation, 1);
    assert_eq!(d.runs.reopens_per_obligation, 2);
    assert_eq!(d.runs.steer_fuel, 6);
}

#[test]
fn defaults_fill_every_field_with_a_sensible_value() {
    let d = default_settings();
    assert_eq!(d.appearance.theme, "dark");
    assert_eq!(d.appearance.density, "comfortable");
    assert!(d.appearance.ui_font_size >= 11.0 && d.appearance.ui_font_size <= 16.0);
    assert!(d.appearance.zoom > 0.9 && d.appearance.zoom < 1.1);
    assert_eq!(d.terminal.scrollback, 2000);
    assert!(d.browser.home_url.starts_with("https://"));
    assert!(d.browser.search_url.contains("{query}"));
    assert!(d.providers.default_permission_mode != "bypassPermissions");
    assert!(!d.runs.planner_model.is_empty());
    assert!(!d.runs.builder_model.is_empty());
    assert!(!d.runs.reviewer_model.is_empty());
    assert!(!d.runs.judge_models.is_empty());
    assert!(!d.runs.allowed_commands.is_empty());
    assert!(d.storage.blob_gc_days >= 1);
    assert_eq!(d.storage.log_level, "info");
    // Every field is present in the JSON form too (nothing is skipped or null).
    fn no_nulls(v: &Value, path: &str) {
        match v {
            Value::Null => panic!("null default at {path}"),
            Value::Object(m) => m.iter().for_each(|(k, x)| no_nulls(x, &format!("{path}.{k}"))),
            Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| no_nulls(x, &format!("{path}[{i}]"))),
            _ => {}
        }
    }
    no_nulls(&settings_json(&d), "settings");
}

#[test]
fn default_keybindings_cover_the_agreed_table() {
    let table = default_keybindings();
    let get = |action: &str| table.iter().find(|k| k.action == action).map(|k| k.keys.clone());
    assert_eq!(get("palette.open").as_deref(), Some("Ctrl+K"));
    assert_eq!(get("goto.open").as_deref(), Some("Ctrl+P"));
    for (n, view) in ["chat", "runs", "parley", "review", "taste", "files"].iter().enumerate() {
        assert_eq!(get(&format!("view.{view}")).unwrap(), format!("Ctrl+{}", n + 1), "view {view}");
    }
    assert_eq!(get("sidebar.toggle").as_deref(), Some("Ctrl+B"));
    assert_eq!(get("inspector.toggle").as_deref(), Some("Ctrl+Alt+B"));
    assert_eq!(get("terminal.toggle").as_deref(), Some("Ctrl+Backtick"));
    assert_eq!(get("diff.toggle").as_deref(), Some("Ctrl+Shift+D"));
    assert_eq!(get("shortcuts.open").as_deref(), Some("Ctrl+Slash"));
    assert_eq!(get("run.pause").as_deref(), Some("Ctrl+."));
    assert_eq!(get("replay.back").as_deref(), Some("Alt+Left"));
    assert_eq!(get("replay.forward").as_deref(), Some("Alt+Right"));
    // No two actions share a key and no action is listed twice.
    let actions: HashSet<_> = table.iter().map(|k| k.action.clone()).collect();
    let keys: HashSet<_> = table.iter().map(|k| k.keys.clone()).collect();
    assert_eq!(actions.len(), table.len(), "duplicate action in the default table");
    assert_eq!(keys.len(), table.len(), "duplicate key combo in the default table");
    assert_eq!(default_settings().keybindings.len(), table.len());
}

#[test]
fn fresh_folder_gives_defaults_and_writes_nothing_until_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    assert_eq!(settings_json(&s.get()), settings_json(&default_settings()));
    assert!(!dir.path().join(SETTINGS_FILE).exists(), "reading must not create a file");
}

#[test]
fn set_deep_merges_a_partial_patch_and_persists_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let before = s.get();
    let after = s.set(json!({ "appearance": { "theme": "light" }, "runs": { "max_episodes": 12 } })).unwrap();
    assert_eq!(after.appearance.theme, "light");
    assert_eq!(after.runs.max_episodes, 12);
    // Siblings of the changed keys are untouched.
    assert_eq!(after.appearance.density, before.appearance.density);
    assert_eq!(after.appearance.ui_font_size, before.appearance.ui_font_size);
    assert_eq!(after.runs.max_tokens, before.runs.max_tokens);
    assert_eq!(after.terminal.scrollback, before.terminal.scrollback);
    // The file holds the full document and a new store reads it back.
    let disk = on_disk(dir.path());
    assert_eq!(disk["appearance"]["theme"], "light");
    assert_eq!(disk["runs"]["max_tokens"], 3_000_000);
    let reopened = store(dir.path());
    assert_eq!(settings_json(&reopened.get()), settings_json(&after));
}

#[test]
fn set_clamps_numbers_to_sane_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let a = s
        .set(json!({
            "appearance": { "ui_font_size": 400.0, "code_font_size": -3.0, "zoom": 50.0, "accent_hue": 999.0 },
            "runs": { "max_episodes": 0, "max_tokens": 18446744073709551615u64, "steer_fuel": 99999, "attempts_per_obligation": 0 },
            "terminal": { "scrollback": 4000000000u64, "font_size": 1.0 },
            "editor": { "tab_size": 64, "font_size": 100.0 },
            "storage": { "blob_gc_days": 0 }
        }))
        .unwrap();
    assert!(a.appearance.ui_font_size <= 20.0 && a.appearance.ui_font_size >= 11.0);
    assert!(a.appearance.code_font_size >= 9.0);
    assert!(a.appearance.zoom <= 2.0 && a.appearance.zoom >= 0.5);
    assert!(a.appearance.accent_hue <= 360.0 && a.appearance.accent_hue >= 0.0);
    assert!(a.runs.max_episodes >= 1);
    assert!(a.runs.max_tokens <= 1_000_000_000);
    assert!(a.runs.steer_fuel <= 100);
    assert!(a.runs.attempts_per_obligation >= 1);
    assert!(a.terminal.scrollback <= 100_000);
    assert!(a.terminal.font_size >= 8.0);
    assert!(a.editor.tab_size <= 8 && a.editor.tab_size >= 1);
    assert!(a.editor.font_size <= 32.0);
    assert!(a.storage.blob_gc_days >= 1);
    // Clamping is what gets stored.
    let disk = on_disk(dir.path());
    assert_eq!(disk["runs"]["max_episodes"], a.runs.max_episodes);
}

#[test]
fn set_rejects_unknown_enum_values_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    s.set(json!({ "appearance": { "theme": "light" } })).unwrap();
    let kept = settings_json(&s.get());
    let disk_before = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
    for bad in [
        json!({ "appearance": { "theme": "neon" } }),
        json!({ "appearance": { "density": "huge" } }),
        json!({ "providers": { "default_permission_mode": "bypassPermissions" } }),
        json!({ "providers": { "default_effort": "ludicrous" } }),
        json!({ "storage": { "log_level": "shout" } }),
    ] {
        let err = s.set(bad.clone()).expect_err(&format!("{bad} must be rejected"));
        assert!(!err.to_string().is_empty());
    }
    assert_eq!(settings_json(&s.get()), kept);
    assert_eq!(fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap(), disk_before);
}

#[test]
fn set_rejects_wrong_types_and_bad_urls() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let kept = settings_json(&s.get());
    for bad in [
        json!({ "runs": { "max_episodes": "many" } }),
        json!({ "general": { "tray_icon": "yes" } }),
        json!({ "appearance": { "reduce_motion": null } }),
        json!({ "browser": { "home_url": "file:///c:/secret.txt" } }),
        json!({ "browser": { "home_url": "javascript:alert(1)" } }),
        json!({ "browser": { "search_url": "https://example.com/search" } }),
        json!({ "browser": { "search_url": "ftp://example.com/?q={query}" } }),
        json!({ "runs": { "judge_models": [] } }),
        json!({ "runs": { "planner_model": "" } }),
    ] {
        assert!(s.set(bad.clone()).is_err(), "{bad} must be rejected");
    }
    assert_eq!(settings_json(&s.get()), kept);
    assert!(!dir.path().join(SETTINGS_FILE).exists(), "a rejected patch must not create a file");
}

#[test]
fn browser_urls_accept_http_and_both_query_placeholders() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let a = s
        .set(json!({ "browser": { "home_url": "http://localhost:5173/", "search_url": "https://www.bing.com/search?q=%s" } }))
        .unwrap();
    assert_eq!(a.browser.home_url, "http://localhost:5173/");
    assert_eq!(a.browser.search_url, "https://www.bing.com/search?q=%s");
}

#[test]
fn keybindings_merge_by_action_and_allow_custom_actions() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let n = default_keybindings().len();
    let a = s
        .set(json!({ "keybindings": [
            { "action": "palette.open", "keys": "Ctrl+Shift+P" },
            { "action": "custom.thing", "keys": "Ctrl+Alt+T" },
        ] }))
        .unwrap();
    assert_eq!(a.keybindings.len(), n + 1);
    let get = |action: &str| a.keybindings.iter().find(|k| k.action == action).map(|k| k.keys.clone());
    assert_eq!(get("palette.open").as_deref(), Some("Ctrl+Shift+P"));
    assert_eq!(get("custom.thing").as_deref(), Some("Ctrl+Alt+T"));
    assert_eq!(get("goto.open").as_deref(), Some("Ctrl+P"), "untouched actions keep their keys");
    // An unbound action is an empty string, not a missing row.
    let b = s.set(json!({ "keybindings": [{ "action": "goto.open", "keys": "" }] })).unwrap();
    assert_eq!(b.keybindings.iter().find(|k| k.action == "goto.open").unwrap().keys, "");
    // Rows with an empty action or absurd keys are refused.
    assert!(s.set(json!({ "keybindings": [{ "action": "", "keys": "Ctrl+X" }] })).is_err());
    assert!(s.set(json!({ "keybindings": [{ "action": "x", "keys": "a".repeat(200) }] })).is_err());
}

#[test]
fn list_fields_are_replaced_not_merged() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let a = s.set(json!({ "runs": { "judge_models": ["haiku"], "allowed_commands": ["cargo test*"] } })).unwrap();
    assert_eq!(a.runs.judge_models, vec!["haiku".to_string()]);
    assert_eq!(a.runs.allowed_commands, vec!["cargo test*".to_string()]);
}

#[test]
fn a_set_that_changes_nothing_reports_no_change_and_does_not_write() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let (_, changed) = s.apply(json!({ "appearance": { "theme": "dark" } })).unwrap();
    assert!(!changed, "dark is already the default");
    assert!(!dir.path().join(SETTINGS_FILE).exists());
    let (_, changed) = s.apply(json!({ "appearance": { "theme": "light" } })).unwrap();
    assert!(changed);
    let (_, changed) = s.apply(json!({ "appearance": { "theme": "light" } })).unwrap();
    assert!(!changed);
}

#[test]
fn reset_restores_defaults_and_persists_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    s.set(json!({ "appearance": { "theme": "light" }, "runs": { "max_episodes": 3 } })).unwrap();
    let r = s.reset().unwrap();
    assert_eq!(settings_json(&r), settings_json(&default_settings()));
    assert_eq!(on_disk(dir.path())["appearance"]["theme"], "dark");
    assert_eq!(settings_json(&store(dir.path()).get()), settings_json(&default_settings()));
}

#[test]
fn a_corrupt_file_is_backed_up_once_and_defaults_come_back() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(SETTINGS_FILE), "{ this is not json").unwrap();
    let s = store(dir.path());
    assert_eq!(settings_json(&s.get()), settings_json(&default_settings()));
    let bak = dir.path().join(format!("{SETTINGS_FILE}.bak"));
    assert_eq!(fs::read_to_string(&bak).unwrap(), "{ this is not json");
    // The live file is valid again.
    assert_eq!(on_disk(dir.path())["appearance"]["theme"], "dark");
    // A second corruption replaces the backup: exactly one .bak is kept.
    fs::write(dir.path().join(SETTINGS_FILE), "[1, 2").unwrap();
    let _ = store(dir.path());
    assert_eq!(fs::read_to_string(&bak).unwrap(), "[1, 2");
    let baks = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".bak"))
        .count();
    assert_eq!(baks, 1);
}

#[test]
fn a_file_with_the_wrong_shape_counts_as_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(SETTINGS_FILE), r#"{"runs": {"max_episodes": "lots"}}"#).unwrap();
    let s = store(dir.path());
    assert_eq!(s.get().runs.max_episodes, 40);
    assert!(dir.path().join(format!("{SETTINGS_FILE}.bak")).exists());
}

#[test]
fn an_older_file_with_missing_fields_is_filled_from_defaults_without_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join(SETTINGS_FILE),
        r#"{"appearance": {"theme": "light"}, "something_from_the_future": {"x": 1}}"#,
    )
    .unwrap();
    let s = store(dir.path());
    let got = s.get();
    assert_eq!(got.appearance.theme, "light");
    assert_eq!(got.appearance.density, "comfortable");
    assert_eq!(got.runs.max_episodes, 40);
    assert!(!got.keybindings.is_empty());
    assert!(!dir.path().join(format!("{SETTINGS_FILE}.bak")).exists());
}

#[test]
fn bad_values_in_the_file_are_repaired_on_load() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join(SETTINGS_FILE),
        r#"{"appearance": {"theme": "neon", "ui_font_size": 900}, "runs": {"max_episodes": 0}, "browser": {"home_url": "file:///x"}}"#,
    )
    .unwrap();
    let got = store(dir.path()).get();
    assert_eq!(got.appearance.theme, "dark");
    assert!(got.appearance.ui_font_size <= 20.0);
    assert!(got.runs.max_episodes >= 1);
    assert!(got.browser.home_url.starts_with("https://"));
}

#[test]
fn writes_are_atomic_and_leave_no_temp_files() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    for i in 1..=5 {
        s.set(json!({ "runs": { "max_episodes": i } })).unwrap();
        let _ = on_disk(dir.path()); // always whole, valid json between writes
    }
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec![SETTINGS_FILE.to_string()], "only settings.json may remain: {names:?}");
}

#[test]
fn concurrent_sets_do_not_lose_updates() {
    let dir = tempfile::tempdir().unwrap();
    let s = Arc::new(store(dir.path()));
    let mut handles = Vec::new();
    for i in 0..8u32 {
        let s = s.clone();
        handles.push(std::thread::spawn(move || {
            s.set(json!({ "keybindings": [{ "action": format!("custom.{i}"), "keys": format!("Ctrl+Alt+{i}") }] })).unwrap();
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let n = default_keybindings().len();
    assert_eq!(s.get().keybindings.len(), n + 8);
    assert_eq!(store(dir.path()).get().keybindings.len(), n + 8);
}

#[test]
fn the_data_dir_override_wins_and_empty_is_ignored() {
    let fallback = Path::new("C:/fallback/longhaul");
    assert_eq!(resolve_data_dir(Some("D:/tmp/longhaul-test".as_ref()), fallback), Path::new("D:/tmp/longhaul-test"));
    assert_eq!(resolve_data_dir(Some("".as_ref()), fallback), fallback);
    assert_eq!(resolve_data_dir(None, fallback), fallback);
}

#[test]
fn the_data_dir_comes_from_the_environment_variable() {
    let dir = tempfile::tempdir().unwrap();
    // This is the only test in this binary that touches the environment.
    // SAFETY: no other thread in this test binary reads or writes the environment at this moment.
    unsafe { std::env::set_var("LONGHAUL_DATA_DIR", dir.path()) };
    let resolved = longhaul_app_lib::settings::data_dir();
    unsafe { std::env::remove_var("LONGHAUL_DATA_DIR") };
    assert_eq!(resolved, dir.path());
}

#[test]
fn the_state_wrapper_uses_the_given_folder() {
    let dir = tempfile::tempdir().unwrap();
    let state = longhaul_app_lib::settings::SettingsState::with_dir(dir.path());
    state.store().set(json!({ "appearance": { "theme": "light" } })).unwrap();
    assert_eq!(on_disk(dir.path())["appearance"]["theme"], "light");
}

/// Compile check: the three commands have signatures Tauri can register.
#[test]
fn the_commands_fit_the_tauri_handler() {
    fn accepts_handler(_: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static) {}
    accepts_handler(tauri::generate_handler![
        longhaul_app_lib::settings::settings_get,
        longhaul_app_lib::settings::settings_set,
        longhaul_app_lib::settings::settings_reset,
    ]);
}

// ------------------------------------------------------------------------------------------------
// notifications.webhook_url (phone ping)
// ------------------------------------------------------------------------------------------------

#[test]
fn the_webhook_is_off_by_default() {
    let d = default_settings();
    assert_eq!(d.notifications.webhook_url, "");
    assert_eq!(settings_json(&d)["notifications"]["webhook_url"], "", "the key is always present in the file");
}

#[test]
fn a_webhook_address_is_saved_and_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let url = "https://ntfy.example.com/longhaul-7f3a?priority=high";
    let saved = s.set(json!({ "notifications": { "webhook_url": url } })).unwrap();
    assert_eq!(saved.notifications.webhook_url, url);
    // The sibling switches were not touched.
    assert!(saved.notifications.needs_you && saved.notifications.run_finished && saved.notifications.provider_limit);
    assert_eq!(on_disk(dir.path())["notifications"]["webhook_url"], url);
    // A new store (a restart) reads it back.
    assert_eq!(store(dir.path()).get().notifications.webhook_url, url);
    // Plain http works too (a server on the home network), and empty switches it off again.
    let http = s.set(json!({ "notifications": { "webhook_url": "http://192.168.1.20:8080/hook" } })).unwrap();
    assert_eq!(http.notifications.webhook_url, "http://192.168.1.20:8080/hook");
    let off = s.set(json!({ "notifications": { "webhook_url": "" } })).unwrap();
    assert_eq!(off.notifications.webhook_url, "");
    assert_eq!(store(dir.path()).get().notifications.webhook_url, "");
}

#[test]
fn a_webhook_address_with_stray_spaces_around_it_is_trimmed() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let saved = s.set(json!({ "notifications": { "webhook_url": "  https://example.com/hook\n" } })).unwrap();
    assert_eq!(saved.notifications.webhook_url, "https://example.com/hook");
}

#[test]
fn a_webhook_address_must_be_a_short_web_address_without_spaces() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let kept = settings_json(&s.get());
    let too_long = format!("https://example.com/{}", "a".repeat(2048));
    for bad in [
        "ftp://example.com/hook",
        "file:///C:/secret.txt",
        "javascript:alert(1)",
        "data:text/plain,hello",
        "mailto:me@example.com",
        "example.com/hook",
        "not a url",
        "https://example.com/a b",
        "https://example.com/a\tb",
        "https://",
        "https:///hook",
        "http://:8080/",
        "https://exa\u{0}mple.com/",
        too_long.as_str(),
    ] {
        let err = s.set(json!({ "notifications": { "webhook_url": bad } })).expect_err(&format!("{bad:?} must be refused"));
        let text = err.to_string();
        assert!(text.starts_with("notifications.webhook_url"), "the error names the field: {text}");
        assert!(text.contains("http or https") && text.contains("2048"), "the error says what is allowed: {text}");
    }
    assert!(s.set(json!({ "notifications": { "webhook_url": 5 } })).is_err(), "a number is not an address");
    assert_eq!(settings_json(&s.get()), kept, "a refused patch changes nothing");
    assert!(!dir.path().join(SETTINGS_FILE).exists(), "and writes nothing");
}

#[test]
fn a_webhook_address_of_exactly_2048_characters_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let prefix = "https://example.com/";
    let url = format!("{prefix}{}", "a".repeat(2048 - prefix.len()));
    assert_eq!(url.len(), 2048);
    assert_eq!(s.set(json!({ "notifications": { "webhook_url": url } })).unwrap().notifications.webhook_url, url);
}

#[test]
fn an_old_settings_file_without_the_webhook_key_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    // What an older build wrote: the notifications group has no webhook_url.
    fs::write(
        dir.path().join(SETTINGS_FILE),
        r#"{"appearance": {"theme": "light"}, "notifications": {"needs_you": false, "run_finished": true, "provider_limit": true, "sound": true}}"#,
    )
    .unwrap();
    let got = store(dir.path()).get();
    assert_eq!(got.notifications.webhook_url, "", "a missing key means off");
    assert!(!got.notifications.needs_you && got.notifications.sound, "the other values of the old file are kept");
    assert_eq!(got.appearance.theme, "light");
    assert!(!dir.path().join(format!("{SETTINGS_FILE}.bak")).exists(), "an old file is not a broken file");
    // The key is added the next time the file is written, and a set after that keeps it.
    let s = store(dir.path());
    s.set(json!({ "notifications": { "webhook_url": "https://example.com/hook" } })).unwrap();
    assert_eq!(on_disk(dir.path())["notifications"]["needs_you"], false);
    assert_eq!(store(dir.path()).get().notifications.webhook_url, "https://example.com/hook");
}

#[test]
fn the_dto_fills_a_missing_webhook_key_by_itself() {
    // The type itself (not only the store) accepts the old shape: this is the `serde(default)` on the field.
    let old = json!({ "needs_you": true, "run_finished": false, "provider_limit": true, "sound": false });
    let parsed: longhaul_app_lib::dto::NotificationSettings = serde_json::from_value(old).unwrap();
    assert_eq!(parsed.webhook_url, "");
    assert!(!parsed.run_finished);
    // A whole old Settings document, with the key missing deep inside, also parses.
    let mut doc = settings_json(&default_settings());
    doc["notifications"].as_object_mut().unwrap().remove("webhook_url");
    let all: Settings = serde_json::from_value(doc).unwrap();
    assert_eq!(all.notifications.webhook_url, "");
}

#[test]
fn a_bad_webhook_in_the_file_is_switched_off_and_the_rest_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join(SETTINGS_FILE),
        r#"{"notifications": {"webhook_url": "javascript:alert(1)", "sound": true}, "runs": {"max_episodes": 7}}"#,
    )
    .unwrap();
    let got = store(dir.path()).get();
    assert_eq!(got.notifications.webhook_url, "", "a hand edited bad address becomes off");
    assert!(got.notifications.sound);
    assert_eq!(got.runs.max_episodes, 7);
    assert!(!dir.path().join(format!("{SETTINGS_FILE}.bak")).exists());
}

#[test]
fn reset_switches_the_webhook_off() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    s.set(json!({ "notifications": { "webhook_url": "https://example.com/hook" } })).unwrap();
    assert_eq!(s.reset().unwrap().notifications.webhook_url, "");
    assert_eq!(on_disk(dir.path())["notifications"]["webhook_url"], "");
}
