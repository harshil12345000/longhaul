//! The pure rules of the browser pane: what an address bar entry means, which schemes may load, which labels
//! may be used, how page coordinates become pixels and how navigation events add up. Nothing here needs a
//! window, so all of it is tested in `tests/browser_logic.rs`.

use tauri::Url;

use super::guard::{is_browser_label, BROWSER_LABEL_PREFIX};
use crate::dto::{Bounds, BrowserAction, BrowserNav};

/// Longest address (or search URL) accepted.
pub const MAX_URL_LEN: usize = 2048;
/// Longest script `browser_eval` runs.
pub const MAX_EVAL_LEN: usize = 256 * 1024;
/// Longest label after the `browser-` prefix.
pub const MAX_LABEL_TAIL: usize = 40;

/// Why a browser call was refused. `Display` is a plain sentence for the person.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BrowserError {
    /// Nothing was typed.
    #[error("Type a web address or something to search for.")]
    Empty,
    /// A scheme that never loads in the pane (`file`, `data`, `javascript` ...).
    #[error("The browser pane only opens web addresses that start with http or https, not {0}:.")]
    Blocked(String),
    /// The text is not a usable address.
    #[error("That is not a web address I can open: {0}")]
    Invalid(String),
    /// The search address in the settings has no place for the search text.
    #[error("The search address in Settings must be an http or https address that contains {{query}}.")]
    BadSearchTemplate,
    /// The label does not belong to a browser pane.
    #[error("Browser pane names start with \"browser-\" and use only letters, digits, dashes and underscores.")]
    BadLabel,
    /// The pane does not exist.
    #[error("That browser pane is not open.")]
    NoSuchPane,
    /// The main window is missing.
    #[error("The app window is not ready yet.")]
    NoMainWindow,
    /// Too many panes.
    #[error("Too many browser panes are open ({0} at most).")]
    TooManyPanes(usize),
    /// Position or size is not a finite number.
    #[error("The size of the browser pane is not valid.")]
    BadBounds,
    /// The script is empty or too long.
    #[error("The script is empty or longer than 256 KB.")]
    BadScript,
    /// A local file address that names no file on this computer.
    #[error("There is no file at {0}.")]
    NoFile(String),
    /// The web view reported an error.
    #[error("{0}")]
    Webview(String),
}

// ------------------------------------------------------------------------------------------------
// Labels
// ------------------------------------------------------------------------------------------------

/// Check a pane label: `browser-` followed by 1 to 40 letters, digits, dashes or underscores. Everything
/// else, in particular `main`, is refused, so a command that takes a label can never reach the app's own
/// webview.
pub fn check_label(label: &str) -> Result<(), BrowserError> {
    let ok = is_browser_label(label)
        && label[BROWSER_LABEL_PREFIX.len()..].len().checked_sub(1).is_some_and(|n| n < MAX_LABEL_TAIL)
        && label[BROWSER_LABEL_PREFIX.len()..].chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok { Ok(()) } else { Err(BrowserError::BadLabel) }
}

// ------------------------------------------------------------------------------------------------
// Addresses
// ------------------------------------------------------------------------------------------------

/// What the address bar text turned into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Navigation {
    /// The absolute `http` or `https` address to load.
    pub url: String,
    /// True when the text was a search, not an address.
    pub is_search: bool,
}

/// Schemes (and scheme like prefixes) that never load. The check ignores letter case and the tabs and line
/// breaks a browser would strip, so `Java\nScript:` does not slip through.
const BLOCKED_SCHEMES: &[&str] = &[
    "file", "data", "javascript", "vbscript", "blob", "about", "view-source", "chrome", "edge", "chrome-extension", "ftp", "ws", "wss", "mailto", "tel", "sms", "intent", "ms-appinstaller", "search-ms", "ms-msdt",
];

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// True when `template` is an http or https address with a `{query}` (or `%s`) placeholder.
pub fn valid_search_template(template: &str) -> bool {
    (template.contains("{query}") || template.contains("%s"))
        && template.len() <= MAX_URL_LEN
        && matches!(Url::parse(&template.replace("{query}", "x").replace("%s", "x")), Ok(u) if matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}

/// Put `text` into the search address.
pub fn search_url(template: &str, text: &str) -> Result<String, BrowserError> {
    if !valid_search_template(template) {
        return Err(BrowserError::BadSearchTemplate);
    }
    let encoded = percent_encode(text);
    let url = template.replace("{query}", &encoded).replace("%s", &encoded);
    check_web_url(&url)
}

/// The scheme named at the start of `text`, if it starts like `scheme:`.
fn leading_scheme(text: &str) -> Option<&str> {
    let end = text.find(':')?;
    let scheme = &text[..end];
    let mut chars = scheme.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic());
    (first_ok && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))).then_some(scheme)
}

/// True for `host:port` forms such as `localhost:3000/app`, which look like a scheme but are not one.
fn is_host_and_port(text: &str) -> bool {
    let Some((_, rest)) = text.split_once(':') else { return false };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && matches!(rest[digits..].chars().next(), None | Some('/' | '?' | '#'))
}

/// The host part of an address typed without a scheme.
fn bare_host(text: &str) -> &str {
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let authority = &text[..end];
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    if authority.starts_with('[') {
        return authority.split_once(']').map_or(authority, |(h, _)| &authority[..h.len() + 1]);
    }
    authority.split(':').next().unwrap_or(authority)
}

/// Hosts that are normally served over plain http while developing: `localhost`, `*.localhost`, IPv4
/// addresses and IPv6 addresses in brackets.
fn is_local_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "localhost"
        || lower.ends_with(".localhost")
        || (lower.starts_with('[') && lower.ends_with(']'))
        || (lower.split('.').count() == 4 && lower.split('.').all(|part| !part.is_empty() && part.len() <= 3 && part.chars().all(|c| c.is_ascii_digit())))
}

/// Parse `text` and accept it only if it is a short http or https address with a host.
fn check_web_url(text: &str) -> Result<String, BrowserError> {
    if text.len() > MAX_URL_LEN {
        return Err(BrowserError::Invalid("the address is too long".into()));
    }
    let url = Url::parse(text).map_err(|e| BrowserError::Invalid(e.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(BrowserError::Blocked(url.scheme().to_string()));
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(BrowserError::Invalid("it has no host name".into()));
    }
    Ok(url.to_string())
}

/// True for a `file:` address of a file on this computer (no host, or `localhost`, and not a `//server`
/// path). Files on another computer never load: opening one would send the Windows login to it.
pub fn is_local_file_url(url: &Url) -> bool {
    url.scheme() == "file"
        && url.host_str().is_none_or(|h| h.is_empty() || h.eq_ignore_ascii_case("localhost"))
        && !url.path().starts_with("//")
        // On Windows a local file starts with a drive (`/C:/...`); anything else may be read as a share.
        && (!cfg!(windows) || url.path().get(1..).is_some_and(|p| is_drive_path(p) || (p.len() == 2 && p.ends_with(':'))))
}

/// A drive path such as `C:\site\index.html` or `C:/site/index.html`.
fn is_drive_path(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/')
}

/// The `file:///` address for a typed drive path or file address, `None` when `text` is neither.
fn local_file(text: &str) -> Result<Option<String>, BrowserError> {
    let mut url = if is_drive_path(text) {
        #[cfg(windows)]
        let parsed = Url::from_file_path(text).map_err(|()| BrowserError::Invalid("it is not a usable file path".into()))?;
        #[cfg(not(windows))]
        let parsed = Url::parse(&format!("file:///{}", text.replace('\\', "/"))).map_err(|e| BrowserError::Invalid(e.to_string()))?;
        parsed
    } else if text.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")) {
        Url::parse(text).map_err(|e| BrowserError::Invalid(e.to_string()))?
    } else {
        return Ok(None);
    };
    if !is_local_file_url(&url) {
        return Err(BrowserError::Blocked("file".into()));
    }
    if url.host_str().is_some_and(|h| !h.is_empty()) {
        url.set_host(None).map_err(|e| BrowserError::Invalid(e.to_string()))?;
    }
    if url.as_str().len() > MAX_URL_LEN {
        return Err(BrowserError::Invalid("the address is too long".into()));
    }
    Ok(Some(url.to_string()))
}

/// For a `file:` address: the file must exist (a folder is not a page). Other addresses pass.
pub fn check_local_file(url: &Url) -> Result<(), BrowserError> {
    if url.scheme() != "file" {
        return Ok(());
    }
    let path = url.to_file_path().map_err(|()| BrowserError::NoFile(url.to_string()))?;
    if path.is_file() { Ok(()) } else { Err(BrowserError::NoFile(path.display().to_string())) }
}

/// Turn what was typed in the address bar into the address to load.
///
/// - `https://` and `http://` addresses are used as they are.
/// - `localhost`, `*.localhost`, IPv4 and `[IPv6]` hosts, with or without a port, get `http://`.
/// - A drive path (`C:\site\index.html`, also in quotes) or a `file:///` address becomes a `file:///`
///   address. Files on another computer (`file://server/...`, `\\server\...`) are refused.
/// - `about:blank` is the empty page the pane starts on.
/// - Text with a space, or without a dot, is a search through `search_template` (the setting
///   `browser.search_url`, where `{query}` or `%s` is replaced by the encoded text).
/// - Any other text with a dot gets `https://`.
/// - `data:`, `javascript:` and every other scheme are refused.
pub fn normalize(input: &str, search_template: &str) -> Result<Navigation, BrowserError> {
    // A browser drops tabs and line breaks anywhere in an address: so must the checks.
    let cleaned: String = input.trim().chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let text = cleaned.trim();
    if text.is_empty() {
        return Err(BrowserError::Empty);
    }
    if text.chars().any(|c| c == '\0' || (c.is_control() && c != ' ')) {
        return Err(BrowserError::Invalid("it has control characters".into()));
    }
    // Windows "Copy as path" puts the path in quotes.
    let text = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).map_or(text, str::trim);
    if text.eq_ignore_ascii_case("about:blank") {
        return Ok(Navigation { url: "about:blank".into(), is_search: false });
    }
    if let Some(url) = local_file(text)? {
        return Ok(Navigation { url, is_search: false });
    }

    let lower = text.to_ascii_lowercase();
    if let Some(scheme) = leading_scheme(&lower) {
        let is_web = lower.starts_with("http://") || lower.starts_with("https://");
        if !is_web && !is_host_and_port(&lower) {
            let single_letter = scheme.len() == 1; // a drive letter: C:\Users\...
            if BLOCKED_SCHEMES.contains(&scheme) || single_letter || lower[scheme.len() + 1..].starts_with("//") {
                return Err(BrowserError::Blocked(scheme.to_string()));
            }
            // Something like "rust: the book" is a search, as long as it is not a scheme we know.
            if !text.contains(' ') {
                return Err(BrowserError::Blocked(scheme.to_string()));
            }
        }
        if is_web {
            return Ok(Navigation { url: check_web_url(text)?, is_search: false });
        }
    }
    if text.starts_with("\\\\") || text.starts_with("//") {
        return Err(BrowserError::Blocked("file".into()));
    }

    let host = bare_host(text);
    let has_space = text.contains(char::is_whitespace);
    if is_local_host(host) && !has_space {
        return Ok(Navigation { url: check_web_url(&format!("http://{text}"))?, is_search: false });
    }
    if has_space || !host.contains('.') {
        return Ok(Navigation { url: search_url(search_template, text)?, is_search: true });
    }
    Ok(Navigation { url: check_web_url(&format!("https://{text}"))?, is_search: false })
}

/// True when a page may navigate to `url`: http, https, and the blank page.
pub fn is_allowed_navigation(url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => url.host_str().is_some_and(|h| !h.is_empty()),
        "about" => url.as_str() == "about:blank",
        _ => false,
    }
}

// ------------------------------------------------------------------------------------------------
// Pixels
// ------------------------------------------------------------------------------------------------

/// A rectangle in physical pixels, relative to the window's client area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalRect {
    /// Distance from the left edge of the window's client area.
    pub x: i32,
    /// Distance from the top edge of the window's client area.
    pub y: i32,
    /// Width, at least 1.
    pub width: u32,
    /// Height, at least 1.
    pub height: u32,
}

const MAX_COORD: f64 = 100_000.0;
const MAX_SIDE: f64 = 32_768.0;

/// Convert page (logical, CSS pixel) bounds to physical pixels with the window's scale factor. Positions are
/// rounded to the nearest pixel and kept within ±100,000; sizes are at least 1 and at most 32,768, so a
/// placeholder that has collapsed to nothing never asks the web view for a zero size.
pub fn to_physical(bounds: &Bounds, scale: f64) -> Result<PhysicalRect, BrowserError> {
    if ![bounds.x, bounds.y, bounds.width, bounds.height, scale].iter().all(|v| v.is_finite()) || scale <= 0.0 || scale > 16.0 {
        return Err(BrowserError::BadBounds);
    }
    let position = |v: f64| (v * scale).round().clamp(-MAX_COORD, MAX_COORD) as i32;
    let side = |v: f64| (v * scale).round().clamp(1.0, MAX_SIDE) as u32;
    Ok(PhysicalRect { x: position(bounds.x), y: position(bounds.y), width: side(bounds.width), height: side(bounds.height) })
}

// ------------------------------------------------------------------------------------------------
// Page actions
// ------------------------------------------------------------------------------------------------

/// The script that carries out a toolbar action in the page.
pub fn action_script(action: BrowserAction) -> &'static str {
    match action {
        BrowserAction::Back => "history.back()",
        BrowserAction::Forward => "history.forward()",
        BrowserAction::Reload => "location.reload()",
        BrowserAction::Stop => "window.stop()",
    }
}

/// Check a script for `browser_eval`.
pub fn check_script(js: &str) -> Result<(), BrowserError> {
    if js.trim().is_empty() || js.len() > MAX_EVAL_LEN { Err(BrowserError::BadScript) } else { Ok(()) }
}

// ------------------------------------------------------------------------------------------------
// Navigation state
// ------------------------------------------------------------------------------------------------

/// One thing the web view told us about a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavUpdate {
    /// The pane is about to navigate to this address.
    Navigating(String),
    /// The page started to load.
    LoadStarted(String),
    /// The page finished loading.
    LoadFinished(String),
    /// The page title changed.
    Title(String),
}

/// What is known about the page in one pane. Updates arrive from several callbacks, each knowing only
/// part of the picture; this merges them into complete [`BrowserNav`] values.
#[derive(Clone, Debug, Default)]
pub struct PaneState {
    url: String,
    title: Option<String>,
    loading: bool,
    /// The last address the person asked for (address bar, a link in the app).
    requested: Option<String>,
}

impl PaneState {
    /// Record that the person asked for `url` (call before navigating to it).
    pub fn request(&mut self, url: &str) {
        self.requested = Some(url.to_string());
    }

    /// True when the pane may navigate to `url`. Web pages and the blank page follow
    /// [`is_allowed_navigation`]. A local file loads only when the person asked for that file, or from a
    /// local page that shows now (its links to the files beside it), so a web page can never open one.
    pub fn allows(&self, url: &Url) -> bool {
        if url.scheme() != "file" {
            return is_allowed_navigation(url);
        }
        if !is_local_file_url(url) {
            return false;
        }
        let asked = self.requested.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(url.as_str()));
        asked || self.url.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:"))
    }

    /// Merge `update` and return the full state to send to the UI.
    pub fn apply(&mut self, label: &str, update: NavUpdate) -> BrowserNav {
        match update {
            NavUpdate::Navigating(url) | NavUpdate::LoadStarted(url) => {
                if self.url != url {
                    // The old title belongs to the old page.
                    self.title = None;
                }
                self.url = url;
                self.loading = true;
            }
            NavUpdate::LoadFinished(url) => {
                if self.url != url {
                    self.title = None;
                }
                self.url = url;
                self.loading = false;
            }
            NavUpdate::Title(title) => {
                self.title = Some(title).filter(|t| !t.trim().is_empty());
            }
        }
        BrowserNav { label: label.to_string(), url: self.url.clone(), title: self.title.clone(), loading: self.loading }
    }
}
