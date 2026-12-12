//! Who may call app commands. Pages shown in the browser pane are untrusted web content: they must never
//! reach a command, whatever the capability files say. Every command takes the calling `Webview` and starts
//! with [`ensure_trusted`].

/// Labels of browser pane webviews start with this.
pub const BROWSER_LABEL_PREFIX: &str = "browser-";

/// True for the label of a browser pane webview (any letter case).
pub fn is_browser_label(label: &str) -> bool {
    label.get(..BROWSER_LABEL_PREFIX.len()).is_some_and(|head| head.eq_ignore_ascii_case(BROWSER_LABEL_PREFIX))
}

/// Refuse labels that belong to the browser pane.
pub fn ensure_trusted_label(label: &str) -> Result<(), String> {
    if is_browser_label(label) {
        Err("web pages in the browser pane cannot use app commands".into())
    } else {
        Ok(())
    }
}

/// Refuse a command call that comes from a browser pane webview.
pub fn ensure_trusted(webview: &tauri::Webview) -> Result<(), String> {
    ensure_trusted_label(webview.label())
}
