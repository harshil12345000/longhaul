//! The in app browser pane: a Tauri child webview laid over a placeholder `<div>`.
//!
//! Public API
//! - [`logic`]: the pure rules, tested in `tests/browser_logic.rs` (address normalization and search,
//!   scheme blocking, label allow list, bounds to physical pixels, toolbar action scripts, navigation state).
//! - [`guard`]: who may call app commands. No command of this app answers a webview whose label starts with
//!   `browser-`.
//! - [`BrowserState`] (Tauri managed state, `BrowserState::default()`): what is known about each open pane.
//! - Commands (register in `lib.rs`): `browser_open`, `browser_set_bounds`, `browser_navigate`,
//!   `browser_action`, `browser_show`, `browser_eval`, `browser_close`. Each takes the caller's webview and
//!   refuses calls from a browser pane, and refuses any `label` that is not `browser-...`.
//!
//! Behavior
//! - Panes are created on the main window (`main`), after it exists, with `Window::add_child`. They use
//!   their OWN data folder (`<data dir>/browser-profile`): cookies and storage of pages in the pane
//!   are kept apart from the app's own webview, and so from anything Claude can reach through the pane.
//! - Claude can drive a pane ([`agent`], [`mcp`], [`native`]): opt in per chat with
//!   `browser_agent_set`, sites asked about through the `browser://agent-ask` event and
//!   `browser_agent_answer`. The picker and the screenshots for quoting use `browser_page` (a fixed list of
//!   page operations, [`page::UI_OPS`]) and `browser_capture`.
//! - Only `http` and `https` addresses (and `about:blank`) load, plus local files the person asked for
//!   (a drive path or `file:///` address, which must exist) and the local files a local page links to: a
//!   web page can never send the pane to a file. Files on another computer, `data:` and anything else are
//!   cancelled. `window.open` and `target=_blank` load in the same pane. Downloads are
//!   cancelled: saving a file is the person's decision, made in the system browser.
//! - The event `browser://nav` ([`BrowserNav`](crate::dto::BrowserNav)) is emitted when a navigation starts,
//!   when a page starts and finishes loading, and when the title changes.
//! - Page coordinates are logical pixels; they are converted to physical pixels with the window's scale
//!   factor right before they reach the web view.

pub mod agent;
pub mod guard;
pub mod logic;
pub mod mcp;
pub mod native;
pub mod page;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, Rect, Size, State, Url, Webview, WebviewUrl};

use crate::dto::{Bounds, BrowserAction, BrowserNav};
use crate::settings::SettingsState;
use guard::ensure_trusted;
use logic::{BrowserError, NavUpdate, PaneState};

/// The event the UI listens to for address, title and loading state.
pub const NAV_EVENT: &str = "browser://nav";
/// The window panes are added to.
pub const MAIN_WINDOW: &str = "main";
/// At most this many panes at once.
pub const MAX_PANES: usize = 8;

/// What is known about each open pane. Cheap to clone; clones share the table.
#[derive(Clone, Default)]
pub struct BrowserState {
    panes: Arc<Mutex<HashMap<String, PaneState>>>,
}

impl BrowserState {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, PaneState>> {
        self.panes.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Merge an update and return the complete state to send to the UI.
    pub fn update(&self, label: &str, update: NavUpdate) -> BrowserNav {
        self.lock().entry(label.to_string()).or_default().apply(label, update)
    }

    /// Record that the person asked pane `label` to load `url`.
    pub fn request(&self, label: &str, url: &str) {
        self.lock().entry(label.to_string()).or_default().request(url);
    }

    /// True when pane `label` may navigate to `url` (see [`PaneState::allows`]).
    pub fn allows(&self, label: &str, url: &Url) -> bool {
        self.lock().get(label).is_some_and(|p| p.allows(url)) || (url.scheme() != "file" && logic::is_allowed_navigation(url))
    }

    fn forget(&self, label: &str) {
        self.lock().remove(label);
    }

    /// How many panes are known.
    pub fn count(&self) -> usize {
        self.lock().len()
    }
}

fn plain(e: BrowserError) -> String {
    e.to_string()
}

fn webview_error(e: tauri::Error) -> String {
    BrowserError::Webview(format!("The browser pane failed: {e}")).to_string()
}

fn emit_nav(app: &AppHandle, nav: BrowserNav) {
    if let Err(e) = app.emit(NAV_EVENT, nav) {
        tracing::warn!("browser: could not emit {NAV_EVENT}: {e}");
    }
}

fn rect(r: logic::PhysicalRect) -> Rect {
    Rect { position: Position::Physical(PhysicalPosition::new(r.x, r.y)), size: Size::Physical(PhysicalSize::new(r.width, r.height)) }
}

/// The address to load for `input`, using the search address from the settings.
async fn resolve(settings: &SettingsState, input: String) -> Result<Url, String> {
    let settings = settings.clone();
    let search_template = tokio::task::spawn_blocking(move || settings.store().get().browser.search_url)
        .await
        .map_err(|e| format!("settings task failed: {e}"))?;
    let nav = logic::normalize(&input, &search_template).map_err(plain)?;
    let url = Url::parse(&nav.url).map_err(|e| plain(BrowserError::Invalid(e.to_string())))?;
    logic::check_local_file(&url).map_err(plain)?;
    Ok(url)
}

fn pane(app: &AppHandle, label: &str) -> Result<Webview, String> {
    logic::check_label(label).map_err(plain)?;
    app.get_webview(label).ok_or_else(|| plain(BrowserError::NoSuchPane))
}

/// `browser_open(label, url, bounds)`: create the pane (or, if it exists, point it at `url` and move it).
#[tauri::command]
pub async fn browser_open(
    caller: Webview,
    app: AppHandle,
    settings: State<'_, SettingsState>,
    panes: State<'_, BrowserState>,
    label: String,
    url: String,
    bounds: Bounds,
) -> Result<(), String> {
    ensure_trusted(&caller)?;
    logic::check_label(&label).map_err(plain)?;
    let target = resolve(settings.inner(), url).await?;
    let window = app.get_window(MAIN_WINDOW).ok_or_else(|| plain(BrowserError::NoMainWindow))?;
    let placed = logic::to_physical(&bounds, window.scale_factor().map_err(webview_error)?).map_err(plain)?;

    if let Some(existing) = app.get_webview(&label) {
        panes.request(&label, target.as_str());
        existing.set_bounds(rect(placed)).map_err(webview_error)?;
        existing.show().map_err(webview_error)?;
        existing.navigate(target).map_err(webview_error)?;
        return Ok(());
    }
    if panes.count() >= MAX_PANES {
        return Err(plain(BrowserError::TooManyPanes(MAX_PANES)));
    }
    panes.request(&label, target.as_str());

    let state = panes.inner().clone();
    let builder = {
        let (app_nav, state_nav, label_nav) = (app.clone(), state.clone(), label.clone());
        let (app_load, state_load, label_load) = (app.clone(), state.clone(), label.clone());
        let (app_title, state_title, label_title) = (app.clone(), state.clone(), label.clone());
        let (app_window, label_window) = (app.clone(), label.clone());
        WebviewBuilder::new(&label, WebviewUrl::External(target.clone()))
            .data_directory(profile_dir(&app))
            .initialization_script(page::init_script())
            .on_navigation(move |url| {
                let allowed = state_nav.allows(&label_nav, url);
                if allowed {
                    emit_nav(&app_nav, state_nav.update(&label_nav, NavUpdate::Navigating(url.to_string())));
                }
                allowed
            })
            .on_page_load(move |_, payload| {
                let url = payload.url().to_string();
                let update = match payload.event() {
                    PageLoadEvent::Started => NavUpdate::LoadStarted(url),
                    PageLoadEvent::Finished => NavUpdate::LoadFinished(url),
                };
                emit_nav(&app_load, state_load.update(&label_load, update));
            })
            .on_document_title_changed(move |_, title| {
                emit_nav(&app_title, state_title.update(&label_title, NavUpdate::Title(title)));
            })
            .on_new_window(move |url, _| {
                // A link that wants a new window loads in this pane instead, if it is a web address.
                if logic::is_allowed_navigation(&url)
                    && let Some(pane) = app_window.get_webview(&label_window)
                {
                    let _ = pane.navigate(url);
                }
                NewWindowResponse::Deny
            })
            .on_download(|_, _| false)
    };

    // `add_child` waits for the main thread, so it must not run on it: async commands run on the runtime.
    window
        .add_child(builder, PhysicalPosition::new(placed.x, placed.y), PhysicalSize::new(placed.width, placed.height))
        .map_err(webview_error)?;
    emit_nav(&app, state.update(&label, NavUpdate::Navigating(target.to_string())));
    Ok(())
}

/// `browser_set_bounds(label, bounds)`: move and resize the pane (logical pixels in, physical pixels out).
#[tauri::command]
pub async fn browser_set_bounds(caller: Webview, app: AppHandle, label: String, bounds: Bounds) -> Result<(), String> {
    ensure_trusted(&caller)?;
    let pane = pane(&app, &label)?;
    let window = app.get_window(MAIN_WINDOW).ok_or_else(|| plain(BrowserError::NoMainWindow))?;
    let placed = logic::to_physical(&bounds, window.scale_factor().map_err(webview_error)?).map_err(plain)?;
    pane.set_bounds(rect(placed)).map_err(webview_error)
}

/// `browser_navigate(label, url)`: load an address, or search for the text (see [`logic::normalize`]).
#[tauri::command]
pub async fn browser_navigate(
    caller: Webview,
    app: AppHandle,
    settings: State<'_, SettingsState>,
    panes: State<'_, BrowserState>,
    label: String,
    url: String,
) -> Result<(), String> {
    ensure_trusted(&caller)?;
    let pane = pane(&app, &label)?;
    let target = resolve(settings.inner(), url).await?;
    panes.request(&label, target.as_str());
    pane.navigate(target).map_err(webview_error)
}

/// `browser_action(label, action)`: back, forward, reload or stop.
#[tauri::command]
pub async fn browser_action(caller: Webview, app: AppHandle, label: String, action: BrowserAction) -> Result<(), String> {
    ensure_trusted(&caller)?;
    pane(&app, &label)?.eval(logic::action_script(action)).map_err(webview_error)
}

/// `browser_show(label, visible)`: hide the pane while a menu, dialog or the palette is open (a native
/// child webview always draws above the page), show it again afterwards.
#[tauri::command]
pub async fn browser_show(caller: Webview, app: AppHandle, label: String, visible: bool) -> Result<(), String> {
    ensure_trusted(&caller)?;
    let pane = pane(&app, &label)?;
    if visible { pane.show() } else { pane.hide() }.map_err(webview_error)
}

/// `browser_eval(label, js)`: run a script in the page (the Taste Lab injects CSS variables this way).
#[tauri::command]
pub async fn browser_eval(caller: Webview, app: AppHandle, label: String, js: String) -> Result<(), String> {
    ensure_trusted(&caller)?;
    logic::check_script(&js).map_err(plain)?;
    pane(&app, &label)?.eval(js).map_err(webview_error)
}

/// `browser_close(label)`: remove the pane. Closing a pane that is not open is fine.
#[tauri::command]
pub async fn browser_close(caller: Webview, app: AppHandle, panes: State<'_, BrowserState>, label: String) -> Result<(), String> {
    ensure_trusted(&caller)?;
    logic::check_label(&label).map_err(plain)?;
    panes.forget(&label);
    match app.get_webview(&label) {
        Some(pane) => pane.close().map_err(webview_error),
        None => Ok(()),
    }
}

// ------------------------------------------------------------------------------------------------
// Claude uses the pane; pick and capture for quoting
// ------------------------------------------------------------------------------------------------

/// The folder of the panes' own WebView2 profile.
pub fn profile_dir(app: &AppHandle) -> std::path::PathBuf {
    crate::system::paths::data_dir(app.path().app_data_dir().ok()).join("browser-profile")
}

/// Tauri managed state: every chat's permission to drive a pane (one MCP server per app run).
#[derive(Clone, Default)]
pub struct AgentState(pub Arc<agent::AgentHub>);

/// Start the MCP server once (first chat that turns the switch on).
async fn ensure_server(app: &AppHandle, hub: &Arc<agent::AgentHub>) -> Result<u16, String> {
    static START: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _once = START.lock().await;
    if let Some(port) = hub.port() {
        return Ok(port);
    }
    let server = Arc::new(mcp::Server {
        hub: hub.clone(),
        driver: Arc::new(native::WebviewDriver { app: app.clone() }),
        asker: Arc::new(native::AppAsker { app: app.clone(), hub: hub.clone() }),
    });
    mcp::start(server).await.map_err(|e| format!("Could not start the local browser server for Claude: {e}"))
}

/// `browser_agent_set(chat_key, label, on)`: the "Let Claude use this browser" switch of one chat. On: a new
/// token for the chat and pane (used from the chat's next message on). Off (and Stop): the token is deleted
/// at once. Returns whether the chat may drive the pane now.
#[tauri::command]
pub async fn browser_agent_set(caller: Webview, app: AppHandle, agents: State<'_, AgentState>, chat_key: String, label: String, on: bool) -> Result<bool, String> {
    ensure_trusted(&caller)?;
    logic::check_label(&label).map_err(plain)?;
    let key = chat_key.trim();
    if key.is_empty() || key.len() > 200 {
        return Err("That chat is not valid.".into());
    }
    let hub = agents.0.clone();
    if !on {
        hub.revoke(key);
        return Ok(false);
    }
    ensure_server(&app, &hub).await?;
    hub.grant(key, &label);
    Ok(true)
}

/// `browser_agent_answer(id, answer)`: the person's answer to "Claude wants to open ...".
#[tauri::command]
pub async fn browser_agent_answer(caller: Webview, agents: State<'_, AgentState>, id: String, answer: agent::AskAnswer) -> Result<bool, String> {
    ensure_trusted(&caller)?;
    Ok(agents.0.resolve_ask(&id, answer))
}

/// `browser_page(label, op, args)`: a fixed page operation for the app UI (the element picker, the viewport,
/// an element's box). Returns the operation's value; refuses any other operation.
#[tauri::command]
pub async fn browser_page(caller: Webview, app: AppHandle, label: String, op: String, args: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    ensure_trusted(&caller)?;
    if !page::UI_OPS.contains(&op.as_str()) {
        return Err("That page operation is not available.".into());
    }
    let raw = native::eval_json(&app, &label, page::script(&op, &args.unwrap_or(serde_json::Value::Null))).await?;
    page::unwrap(raw)
}

/// `browser_capture(label, clip, max_width)`: a PNG (base64) of what the pane shows, or of `clip` (CSS
/// pixels), at most `max_width` pixels wide (default 1280).
#[tauri::command]
pub async fn browser_capture(caller: Webview, app: AppHandle, label: String, clip: Option<page::Clip>, max_width: Option<u32>) -> Result<String, String> {
    use base64::Engine as _;
    ensure_trusted(&caller)?;
    let driver = native::WebviewDriver { app: app.clone() };
    let v = agent::page_op(&driver, &label, "viewport", serde_json::json!({})).await?;
    let full = page::Clip { x: 0.0, y: 0.0, width: v["width"].as_f64().unwrap_or(1280.0), height: v["height"].as_f64().unwrap_or(800.0) };
    let clip = clip.unwrap_or(full);
    let max = max_width.unwrap_or(agent::MAX_SHOT_WIDTH).clamp(64, 4096);
    let png = agent::capture_bounded(&driver, &label, clip, v["dpr"].as_f64().unwrap_or(1.0), max).await?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}
