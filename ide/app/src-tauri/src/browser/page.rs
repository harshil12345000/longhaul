//! The page helper script (`page.js`) and how a call into the page is built and read back.
//!
//! Every call wraps the whole helper in a fresh closure and returns `JSON.stringify({ok})` or
//! `JSON.stringify({error})`, so the page cannot swap the helper functions between calls. What comes back is
//! untrusted page data: callers treat it as text for Claude or the person, never as instructions.

use serde_json::{Value, json};

/// The helper that runs inside the page.
pub const PAGE_JS: &str = include_str!("page.js");

/// Operations the app UI may run through `browser_page` (the picker and two read only helpers).
pub const UI_OPS: [&str; 5] = ["pick_start", "pick_poll", "pick_stop", "viewport", "rect"];

/// Operations the MCP tools use.
pub const AGENT_OPS: [&str; 9] = ["snapshot", "click", "type", "press_key", "scroll", "read_text", "console", "find", "viewport"];

/// The script that runs `op(args)` in the page and evaluates to a JSON string.
pub fn script(op: &str, args: &Value) -> String {
    let mut s = String::with_capacity(PAGE_JS.len() + 256);
    s.push_str("(function(){\n");
    s.push_str(PAGE_JS);
    s.push_str("\ntry { return JSON.stringify({ ok: lhRun(");
    s.push_str(&Value::String(op.to_string()).to_string());
    s.push_str(", ");
    s.push_str(&args.to_string());
    s.push_str(") }); } catch (e) { return JSON.stringify({ error: String(e && e.message ? e.message : e) }); }\n})()");
    s
}

/// The script added to every page of a browser pane at document start: it only starts the console ring
/// (last 50 messages and page errors), so `browser_console` sees what happened before the first call.
pub fn init_script() -> String {
    let mut s = String::with_capacity(PAGE_JS.len() + 64);
    s.push_str("(function(){\n");
    s.push_str(PAGE_JS);
    s.push_str("\ntry { lhInstallConsole(); } catch (e) {}\n})();");
    s
}

/// Read what a [`script`] call returned. The web view hands back the JSON of the expression's value: a JSON
/// string holding `{ok}` or `{error}`.
pub fn unwrap(value: Value) -> Result<Value, String> {
    let inner = match value {
        Value::String(s) => serde_json::from_str::<Value>(&s).map_err(|_| "The page sent back something unreadable.".to_string())?,
        Value::Null => return Err("The page did not answer. It may still be loading.".into()),
        other => other,
    };
    if let Some(e) = inner.get("error") {
        return Err(e.as_str().unwrap_or("The page refused that.").to_string());
    }
    inner.get("ok").cloned().ok_or_else(|| "The page did not answer. It may still be loading.".to_string())
}

/// A rectangle in CSS pixels of the page's viewport (for a crop).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct Clip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Width and height of a PNG, read from its header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || bytes[..8] != SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((w, h))
}

/// The DevTools `Page.captureScreenshot` parameters for `clip` (CSS pixels) scaled by `scale`.
pub fn capture_params(clip: Clip, scale: f64) -> Value {
    json!({
        "format": "png",
        "captureBeyondViewport": false,
        "clip": { "x": clip.x.max(0.0), "y": clip.y.max(0.0), "width": clip.width.max(1.0), "height": clip.height.max(1.0), "scale": scale },
    })
}

/// The first scale to try so that `clip` (CSS pixels, at `dpr` device pixels each) is at most `max_width`
/// pixels wide. Never enlarges.
pub fn first_scale(clip_width: f64, dpr: f64, max_width: u32) -> f64 {
    let device = (clip_width.max(1.0)) * dpr.max(0.1);
    (f64::from(max_width) / device).min(1.0)
}
