//! The real page side: a browser pane (Tauri child webview, WebView2 on Windows) driven through its native
//! hooks. `Webview::with_webview` hands the WebView2 controller to the main thread; `ExecuteScript` returns
//! the script's value as JSON through its completion handler, and the DevTools method
//! `Page.captureScreenshot` returns a PNG of any part of the page at any scale (the crop and the 1280 px
//! bound need no image crate). Nothing here can reach the app's own webview: every label goes through
//! `logic::check_label` (`browser-...` only).

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Url};

use super::agent::{AgentHub, AskAnswer, Asker, BoxFut, PageDriver};
use super::page::{self, Clip};
use super::{BrowserState, logic};
use crate::settings::SettingsState;

/// Longest a page script or a capture may take.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the person has to answer "Claude wants to open ...".
pub const ASK_TIMEOUT: Duration = Duration::from_secs(120);
/// Event: Claude asks to open a site (`AgentAsk`).
pub const ASK_EVENT: &str = "browser://agent-ask";
/// Event: Claude used a tool (`AgentActivity`).
pub const ACTIVITY_EVENT: &str = "browser://agent-activity";

/// "Claude wants to open example.com".
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct AgentAsk {
    pub id: String,
    pub chat_key: String,
    /// The site, like `example.com` or `example.com:8443`.
    pub site: String,
    pub url: String,
}

/// Claude used a tool in a chat.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct AgentActivity {
    pub chat_key: String,
    pub tool: String,
}

fn webview(app: &AppHandle, label: &str) -> Result<tauri::Webview, String> {
    logic::check_label(label).map_err(|e| e.to_string())?;
    app.get_webview(label).ok_or_else(|| "The browser pane for this chat is closed. Ask the person to open the Preview tab of this chat.".to_string())
}

/// Run `js` in pane `label` and return the JSON value it evaluates to (WebView2 `ExecuteScript`).
pub async fn eval_json(app: &AppHandle, label: &str, js: String) -> Result<Value, String> {
    let wv = webview(app, label)?;
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
    run_script(&wv, js, tx)?;
    let raw = tokio::time::timeout(CALL_TIMEOUT, rx)
        .await
        .map_err(|_| "The page took too long to answer.".to_string())?
        .map_err(|_| "The page did not answer.".to_string())??;
    serde_json::from_str(&raw).map_err(|_| "The page sent back something unreadable.".to_string())
}

/// A PNG of `clip` (CSS pixels) of pane `label`, scaled by `scale` (DevTools `Page.captureScreenshot`).
pub async fn capture_png(app: &AppHandle, label: &str, clip: Clip, scale: f64) -> Result<Vec<u8>, String> {
    use base64::Engine as _;
    let wv = webview(app, label)?;
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
    devtools_call(&wv, "Page.captureScreenshot", page::capture_params(clip, scale).to_string(), tx)?;
    let raw = tokio::time::timeout(CALL_TIMEOUT, rx)
        .await
        .map_err(|_| "The screenshot took too long.".to_string())?
        .map_err(|_| "The screenshot did not come back.".to_string())??;
    let v: Value = serde_json::from_str(&raw).map_err(|_| "The screenshot came back unreadable.".to_string())?;
    let data = v["data"].as_str().ok_or("The screenshot came back empty.")?;
    base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| "The screenshot came back unreadable.".to_string())
}

#[cfg(windows)]
fn run_script(wv: &tauri::Webview, js: String, tx: tokio::sync::oneshot::Sender<Result<String, String>>) -> Result<(), String> {
    wv.with_webview(move |pw| {
        use webview2_com::ExecuteScriptCompletedHandler;
        use windows::core::HSTRING;
        let controller = pw.controller();
        // `tx` moves into the handler; if ExecuteScript fails the handler is dropped and the caller hears
        // "did not answer".
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
            let _ = tx.send(result.map(|()| json).map_err(|e| format!("The page refused the script: {e}")));
            Ok(())
        }));
        // SAFETY: called on the main thread (with_webview), with a live controller and handler.
        let _ = unsafe { controller.CoreWebView2().and_then(|core| core.ExecuteScript(&HSTRING::from(js), &handler)) };
    })
    .map_err(|e| format!("The browser pane failed: {e}"))
}

#[cfg(windows)]
fn devtools_call(wv: &tauri::Webview, method: &'static str, params: String, tx: tokio::sync::oneshot::Sender<Result<String, String>>) -> Result<(), String> {
    wv.with_webview(move |pw| {
        use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
        use windows::core::HSTRING;
        let controller = pw.controller();
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
            let _ = tx.send(result.map(|()| json).map_err(|e| format!("The browser refused: {e}")));
            Ok(())
        }));
        // SAFETY: as above.
        let _ = unsafe { controller.CoreWebView2().and_then(|core| core.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params), &handler)) };
    })
    .map_err(|e| format!("The browser pane failed: {e}"))
}

#[cfg(not(windows))]
fn run_script(_: &tauri::Webview, _: String, _: tokio::sync::oneshot::Sender<Result<String, String>>) -> Result<(), String> {
    Err("Claude can drive the browser pane on Windows only for now.".into())
}

#[cfg(not(windows))]
fn devtools_call(_: &tauri::Webview, _: &'static str, _: String, _: tokio::sync::oneshot::Sender<Result<String, String>>) -> Result<(), String> {
    Err("Screenshots of the browser pane work on Windows only for now.".into())
}

/// The real [`PageDriver`].
pub struct WebviewDriver {
    pub app: AppHandle,
}

impl PageDriver for WebviewDriver {
    fn resolve(&self, input: String) -> Result<Url, String> {
        let template = self.app.try_state::<SettingsState>().map(|s| s.store().get().browser.search_url).unwrap_or_else(|| "https://duckduckgo.com/?q={query}".into());
        let nav = logic::normalize(&input, &template).map_err(|e| e.to_string())?;
        let url = Url::parse(&nav.url).map_err(|e| e.to_string())?;
        logic::check_local_file(&url).map_err(|e| e.to_string())?;
        Ok(url)
    }

    fn current_url(&self, label: String) -> Option<Url> {
        webview(&self.app, &label).ok()?.url().ok()
    }

    fn navigate(&self, label: String, url: Url) -> BoxFut<'_, Result<(), String>> {
        Box::pin(async move {
            let wv = webview(&self.app, &label)?;
            if let Some(state) = self.app.try_state::<BrowserState>() {
                state.request(&label, url.as_str());
            }
            wv.navigate(url).map_err(|e| format!("The browser pane failed: {e}"))
        })
    }

    fn eval(&self, label: String, js: String) -> BoxFut<'_, Result<Value, String>> {
        Box::pin(async move { eval_json(&self.app, &label, js).await })
    }

    fn capture(&self, label: String, clip: Clip, scale: f64) -> BoxFut<'_, Result<Vec<u8>, String>> {
        Box::pin(async move { capture_png(&self.app, &label, clip, scale).await })
    }
}

/// The real [`Asker`]: an event to the app UI, the answer through `browser_agent_answer`.
pub struct AppAsker {
    pub app: AppHandle,
    pub hub: Arc<AgentHub>,
}

impl Asker for AppAsker {
    fn ask(&self, chat_key: String, origin: String, url: String) -> BoxFut<'_, AskAnswer> {
        Box::pin(async move {
            let (id, rx) = self.hub.open_ask();
            let site = Url::parse(&url).map(|u| super::agent::site_name(&u)).unwrap_or(origin);
            if self.app.emit(ASK_EVENT, AgentAsk { id: id.clone(), chat_key, site, url }).is_err() {
                self.hub.drop_ask(&id);
                return AskAnswer::Deny;
            }
            match tokio::time::timeout(ASK_TIMEOUT, rx).await {
                Ok(Ok(answer)) => answer,
                _ => {
                    self.hub.drop_ask(&id);
                    AskAnswer::Deny
                }
            }
        })
    }

    fn activity(&self, chat_key: &str, tool: &str) {
        let _ = self.app.emit(ACTIVITY_EVENT, AgentActivity { chat_key: chat_key.into(), tool: tool.into() });
    }
}
