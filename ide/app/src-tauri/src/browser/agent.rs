//! Claude uses the browser pane: who may drive which pane, which sites it may open, and what each
//! `browser_*` tool does. The HTTP and JSON-RPC side is in [`super::mcp`]; the web view side is behind
//! [`PageDriver`] so the tests need no real web view.
//!
//! Rules
//! - Opt in per chat: [`AgentHub::grant`] makes a random bearer token for one chat and one pane label. The
//!   chat's Claude Code gets it through `--mcp-config` ([`AgentHub::cli_args`]) on its next start. Stop
//!   ([`AgentHub::revoke`]) deletes the token: every later call is refused with 401.
//! - Sites: http and https only, plus `file:` inside the chat's project folder. Local servers (localhost,
//!   127.x, [::1], *.localhost) are allowed without asking. Any other site is asked about once per chat
//!   ([`decide`]): Allow once, Allow for this chat, or Deny (remembered for the chat). The check runs on the
//!   address Claude asks for AND on the page that shows before every other tool, so a link Claude clicked to
//!   another site cannot be read until the person allowed that site.
//! - At most [`RATE_PER_SEC`] calls a second per chat.
//! - No raw script tool: the page helper (`page.js`) has a fixed list of operations.
//! - Nothing from the page is logged: only tool names.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::Url;

use super::page::{self, Clip};

/// The MCP server name in the CLI config; tools show as `mcp__longhaul-browser__browser_navigate`.
pub const SERVER_NAME: &str = "longhaul-browser";
/// The allow rule for every tool of the server (Claude Code permission syntax `mcp__<server>__*`).
pub const ALLOW_RULE: &str = "mcp__longhaul-browser__*";
/// Calls a second per chat.
pub const RATE_PER_SEC: usize = 5;
/// Widest screenshot sent to Claude.
pub const MAX_SHOT_WIDTH: u32 = 1280;
/// Longest wait `browser_wait_for` accepts.
pub const MAX_WAIT_MS: u64 = 15_000;

/// A boxed future, so the driver traits stay object safe.
pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// ------------------------------------------------------------------------------------------------
// Sites
// ------------------------------------------------------------------------------------------------

/// The person's answer to "Claude wants to open example.com".
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AskAnswer {
    Once,
    Chat,
    Deny,
}

/// What may happen with an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// Ask the person first; the value is the site (origin) to name.
    Ask(String),
    /// Refused, with a plain reason for Claude.
    Deny(String),
}

/// The sites one chat may use.
#[derive(Clone, Debug, Default)]
pub struct SitePolicy {
    /// The chat's project folder: `file:` addresses must be inside it.
    pub project: Option<PathBuf>,
    /// Allowed for the whole chat.
    pub allowed: HashSet<String>,
    /// Allowed once: until the chat goes to another site.
    pub once: Option<String>,
    /// The person said no.
    pub denied: HashSet<String>,
}

impl SitePolicy {
    /// Record an answer for `origin`.
    pub fn answer(&mut self, origin: &str, answer: AskAnswer) {
        match answer {
            AskAnswer::Once => self.once = Some(origin.to_string()),
            AskAnswer::Chat => {
                self.allowed.insert(origin.to_string());
            }
            AskAnswer::Deny => {
                self.denied.insert(origin.to_string());
            }
        }
    }

    /// The chat moved to `url`: an "Allow once" for another site ends.
    pub fn moved_to(&mut self, url: &Url) {
        if self.once.as_deref().is_some_and(|o| o != origin_of(url)) {
            self.once = None;
        }
    }
}

/// `scheme://host[:port]`, lower case. For `file:` addresses: `file://`.
pub fn origin_of(url: &Url) -> String {
    match url.scheme() {
        "http" | "https" => {
            let host = url.host_str().unwrap_or("").to_ascii_lowercase();
            match url.port() {
                Some(p) => format!("{}://{host}:{p}", url.scheme()),
                None => format!("{}://{host}", url.scheme()),
            }
        }
        other => format!("{other}://"),
    }
}

/// The site name shown to the person: the host, with the port when there is one.
pub fn site_name(url: &Url) -> String {
    let host = url.host_str().unwrap_or("").to_string();
    match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host,
    }
}

/// localhost, *.localhost, 127.0.0.0/8 and [::1].
pub fn is_local_server(url: &Url) -> bool {
    let Some(host) = url.host_str() else { return false };
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    match bare.parse::<std::net::IpAddr>() {
        Ok(ip) => ip.is_loopback(),
        Err(_) => {
            let d = host.to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost")
        }
    }
}

/// Lexically clean a path (drop `.`, apply `..`) so `C:\p\..\secret` cannot pass a prefix check.
fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// True when `file` is inside `folder`. Both are canonicalized when they exist (symlinks and 8.3 names),
/// lexically cleaned otherwise; Windows paths compare without regard to letter case.
pub fn inside(folder: &Path, file: &Path) -> bool {
    let f = std::fs::canonicalize(folder).unwrap_or_else(|_| clean(folder));
    let p = std::fs::canonicalize(file).unwrap_or_else(|_| clean(file));
    if cfg!(windows) {
        let lower = |x: &Path| PathBuf::from(x.to_string_lossy().to_lowercase());
        lower(&p).starts_with(lower(&f))
    } else {
        p.starts_with(f)
    }
}

/// The ask first decision table for one address.
///
/// | address | decision |
/// |---|---|
/// | `about:blank` | allow |
/// | http(s) on a local server | allow |
/// | http(s), site denied in this chat | deny |
/// | http(s), site allowed for the chat or once | allow |
/// | any other http(s) site | ask |
/// | `file:` inside the project folder | allow |
/// | `file:` outside it, or the chat has no project | deny |
/// | any other scheme | deny |
pub fn decide(url: &Url, policy: &SitePolicy) -> Decision {
    match url.scheme() {
        "about" if url.as_str() == "about:blank" => Decision::Allow,
        "http" | "https" => {
            if url.host_str().is_none_or(str::is_empty) {
                return Decision::Deny("That address has no host name.".into());
            }
            if is_local_server(url) {
                return Decision::Allow;
            }
            let origin = origin_of(url);
            if policy.denied.contains(&origin) {
                return Decision::Deny(format!("The person did not allow Claude to open {}. Do not try again; ask them instead.", site_name(url)));
            }
            if policy.allowed.contains(&origin) || policy.once.as_deref() == Some(origin.as_str()) {
                return Decision::Allow;
            }
            Decision::Ask(origin)
        }
        "file" => {
            let Some(project) = &policy.project else {
                return Decision::Deny("Local files open only inside the chat's project folder, and this chat has none.".into());
            };
            if !super::logic::is_local_file_url(url) {
                return Decision::Deny("Files on another computer never open here.".into());
            }
            match url.to_file_path() {
                Ok(path) if inside(project, &path) => Decision::Allow,
                _ => Decision::Deny("Claude may open local files only inside this chat's project folder.".into()),
            }
        }
        other => Decision::Deny(format!("Claude may open only http and https addresses and project files, not {other}: addresses.")),
    }
}

// ------------------------------------------------------------------------------------------------
// Rate limit
// ------------------------------------------------------------------------------------------------

/// At most `per_sec` calls in any one second window.
#[derive(Debug, Clone)]
pub struct RateLimiter {
    per_sec: usize,
    recent: VecDeque<Instant>,
}

impl RateLimiter {
    pub fn new(per_sec: usize) -> Self {
        Self { per_sec, recent: VecDeque::new() }
    }

    /// True (and the call is counted) when a call at `now` is allowed.
    pub fn check(&mut self, now: Instant) -> bool {
        while self.recent.front().is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(1)) {
            self.recent.pop_front();
        }
        if self.recent.len() >= self.per_sec {
            return false;
        }
        self.recent.push_back(now);
        true
    }
}

// ------------------------------------------------------------------------------------------------
// Grants
// ------------------------------------------------------------------------------------------------

struct Grant {
    chat_key: String,
    label: String,
    policy: SitePolicy,
    limiter: RateLimiter,
}

/// The chat and pane a token belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub chat_key: String,
    pub label: String,
}

#[derive(Default)]
struct HubInner {
    /// sha256(token) -> grant. Tokens themselves are never stored, so a lookup leaks no timing about them.
    grants: HashMap<String, Grant>,
    /// chat key -> sha256(token)
    by_chat: HashMap<String, String>,
    /// chat key -> token, kept only to hand the config to the chat's next start.
    tokens: HashMap<String, String>,
    /// chat key -> project folder (set when the chat starts, may come before the grant).
    projects: HashMap<String, PathBuf>,
}

/// Every chat's permission to drive a browser pane. Cheap to share (`Arc`).
#[derive(Default)]
pub struct AgentHub {
    inner: Mutex<HubInner>,
    port: OnceLock<u16>,
    asks: Mutex<HashMap<String, tokio::sync::oneshot::Sender<AskAnswer>>>,
}

fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn new_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

impl AgentHub {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, HubInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The port of the running MCP server, once it is bound.
    pub fn port(&self) -> Option<u16> {
        self.port.get().copied()
    }

    /// Record the server's port (first call wins).
    pub fn set_port(&self, port: u16) {
        let _ = self.port.set(port);
    }

    /// Let chat `chat_key` drive pane `label`. A new token replaces an older one for the chat; the sites the
    /// person already answered for this chat are kept.
    pub fn grant(&self, chat_key: &str, label: &str) -> String {
        let token = new_token();
        let mut inner = self.lock();
        let old = inner.by_chat.remove(chat_key).and_then(|h| inner.grants.remove(&h));
        let mut policy = old.map(|g| g.policy).unwrap_or_default();
        if let Some(p) = inner.projects.get(chat_key) {
            policy.project = Some(p.clone());
        }
        let h = hash(&token);
        inner.grants.insert(h.clone(), Grant { chat_key: chat_key.into(), label: label.into(), policy, limiter: RateLimiter::new(RATE_PER_SEC) });
        inner.by_chat.insert(chat_key.into(), h);
        inner.tokens.insert(chat_key.into(), token.clone());
        token
    }

    /// Stop: the chat's token stops working at once. True when there was one.
    pub fn revoke(&self, chat_key: &str) -> bool {
        let mut inner = self.lock();
        inner.tokens.remove(chat_key);
        match inner.by_chat.remove(chat_key) {
            Some(h) => inner.grants.remove(&h).is_some(),
            None => false,
        }
    }

    /// True when the chat may drive a pane now.
    pub fn is_on(&self, chat_key: &str) -> bool {
        self.lock().by_chat.contains_key(chat_key)
    }

    /// The chat's project folder (`file:` addresses must be inside it).
    pub fn set_project(&self, chat_key: &str, folder: &Path) {
        let mut inner = self.lock();
        inner.projects.insert(chat_key.into(), folder.to_path_buf());
        if let Some(h) = inner.by_chat.get(chat_key).cloned()
            && let Some(g) = inner.grants.get_mut(&h)
        {
            g.policy.project = Some(folder.to_path_buf());
        }
    }

    /// Who a bearer token belongs to.
    pub fn caller(&self, token: &str) -> Option<Caller> {
        self.lock().grants.get(&hash(token)).map(|g| Caller { chat_key: g.chat_key.clone(), label: g.label.clone() })
    }

    /// Count a call; false when the chat is over the rate limit (or the token is gone).
    pub fn admit(&self, token: &str, now: Instant) -> bool {
        self.lock().grants.get_mut(&hash(token)).is_some_and(|g| g.limiter.check(now))
    }

    /// The decision for `url` under the token's chat.
    pub fn decide(&self, token: &str, url: &Url) -> Decision {
        match self.lock().grants.get(&hash(token)) {
            Some(g) => decide(url, &g.policy),
            None => Decision::Deny("Claude's access to this browser was stopped.".into()),
        }
    }

    /// Record an answer for the token's chat.
    pub fn answer(&self, token: &str, origin: &str, answer: AskAnswer) {
        if let Some(g) = self.lock().grants.get_mut(&hash(token)) {
            g.policy.answer(origin, answer);
        }
    }

    fn moved_to(&self, token: &str, url: &Url) {
        if let Some(g) = self.lock().grants.get_mut(&hash(token)) {
            g.policy.moved_to(url);
        }
    }

    /// The `--mcp-config` value for the chat's Claude Code (None while it has no grant or no server).
    pub fn mcp_config(&self, chat_key: &str) -> Option<String> {
        let port = self.port()?;
        let token = self.lock().tokens.get(chat_key)?.clone();
        Some(mcp_config_json(port, &token))
    }

    /// Extra CLI arguments for the chat's next start: `--mcp-config <json>`, or nothing.
    pub fn cli_args(&self, chat_key: &str) -> Vec<String> {
        match self.mcp_config(chat_key) {
            Some(cfg) => vec!["--mcp-config".into(), cfg],
            None => Vec::new(),
        }
    }

    /// Register a question waiting for the person; the answer comes through [`AgentHub::resolve_ask`].
    pub fn open_ask(&self) -> (String, tokio::sync::oneshot::Receiver<AskAnswer>) {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.asks.lock().unwrap_or_else(|p| p.into_inner()).insert(id.clone(), tx);
        (id, rx)
    }

    /// The person answered question `id`. False when nobody waits for it any more.
    pub fn resolve_ask(&self, id: &str, answer: AskAnswer) -> bool {
        match self.asks.lock().unwrap_or_else(|p| p.into_inner()).remove(id) {
            Some(tx) => tx.send(answer).is_ok(),
            None => false,
        }
    }

    /// Forget a question (timed out).
    pub fn drop_ask(&self, id: &str) {
        self.asks.lock().unwrap_or_else(|p| p.into_inner()).remove(id);
    }
}

/// What a chat start gets for the browser: when `browser_chat` names a chat with a grant, the project folder
/// is recorded, the server's tools are pre-allowed (the switch is the person's consent; sites are still asked
/// about) and `--mcp-config` is appended. Otherwise `opts` is unchanged and nothing is appended.
pub fn chat_extras(hub: &AgentHub, browser_chat: Option<&str>, mut opts: crate::dto::ChatStartOpts) -> (crate::dto::ChatStartOpts, Vec<String>) {
    let Some(key) = browser_chat.map(str::trim).filter(|k| !k.is_empty()) else { return (opts, Vec::new()) };
    if !opts.cwd.trim().is_empty() {
        hub.set_project(key, Path::new(opts.cwd.trim()));
    }
    let extra = hub.cli_args(key);
    if !extra.is_empty() && !opts.allowed_tools.iter().any(|t| t == ALLOW_RULE) {
        opts.allowed_tools.push(ALLOW_RULE.to_string());
    }
    (opts, extra)
}

/// The JSON Claude Code reads for one http MCP server (schema checked against `claude --help` and the MCP
/// docs: `{"mcpServers": {name: {"type": "http", "url", "headers"}}}`).
pub fn mcp_config_json(port: u16, token: &str) -> String {
    json!({
        "mcpServers": {
            SERVER_NAME: {
                "type": "http",
                "url": format!("http://127.0.0.1:{port}/mcp"),
                "headers": { "Authorization": format!("Bearer {token}") },
            }
        }
    })
    .to_string()
}

// ------------------------------------------------------------------------------------------------
// The page side
// ------------------------------------------------------------------------------------------------

/// What the tools need from a browser pane. The real one drives a WebView2 child webview
/// (`native.rs`); the tests use a fake.
pub trait PageDriver: Send + Sync {
    /// Turn what Claude typed into an address (same rules as the address bar).
    fn resolve(&self, input: String) -> Result<Url, String>;
    /// The address the pane shows now (None when the pane is not open).
    fn current_url(&self, label: String) -> Option<Url>;
    /// Load `url` in the pane.
    fn navigate(&self, label: String, url: Url) -> BoxFut<'_, Result<(), String>>;
    /// Run a fixed page script (see [`page::script`]) and return the value it evaluates to.
    fn eval(&self, label: String, js: String) -> BoxFut<'_, Result<Value, String>>;
    /// A PNG of `clip` (CSS pixels), scaled by `scale`.
    fn capture(&self, label: String, clip: Clip, scale: f64) -> BoxFut<'_, Result<Vec<u8>, String>>;
}

/// How the person is asked, and told what Claude does.
pub trait Asker: Send + Sync {
    /// Ask "Claude wants to open <site>" and wait for the answer.
    fn ask(&self, chat_key: String, origin: String, url: String) -> BoxFut<'_, AskAnswer>;
    /// Claude just used a tool in chat `chat_key` (shows the "Claude is using this browser" banner).
    fn activity(&self, _chat_key: &str, _tool: &str) {}
}

/// Run a page operation and read its answer.
pub async fn page_op(driver: &dyn PageDriver, label: &str, op: &str, args: Value) -> Result<Value, String> {
    let raw = driver.eval(label.to_string(), page::script(op, &args)).await?;
    page::unwrap(raw)
}

/// A PNG of `clip` at most `max_width` pixels wide (one retry when the device scale was guessed wrong).
pub async fn capture_bounded(driver: &dyn PageDriver, label: &str, clip: Clip, dpr: f64, max_width: u32) -> Result<Vec<u8>, String> {
    let mut scale = page::first_scale(clip.width, dpr, max_width);
    let mut png = driver.capture(label.to_string(), clip, scale).await?;
    if let Some((w, _)) = page::png_size(&png)
        && w > max_width + max_width / 50
    {
        scale *= f64::from(max_width) / f64::from(w);
        png = driver.capture(label.to_string(), clip, scale).await?;
    }
    Ok(png)
}

// ------------------------------------------------------------------------------------------------
// Tools
// ------------------------------------------------------------------------------------------------

fn target_props() -> Value {
    json!({
        "ref": { "type": "string", "description": "An element ref from browser_snapshot, like e12." },
        "selector": { "type": "string", "description": "A CSS selector, used when there is no ref." },
    })
}

fn schema(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

/// The tool list for `tools/list`.
pub fn tool_list() -> Value {
    let mut target_type = target_props();
    target_type["text"] = json!({ "type": "string", "description": "The text to type." });
    target_type["submit"] = json!({ "type": "boolean", "description": "Press Enter afterwards." });
    target_type["clear"] = json!({ "type": "boolean", "description": "Replace what is in the field (default true)." });
    let mut target_scroll = target_props();
    target_scroll["dy"] = json!({ "type": "number", "description": "Pixels down (negative: up). Default: most of a screen." });
    target_scroll["dx"] = json!({ "type": "number", "description": "Pixels right." });
    target_scroll["to"] = json!({ "type": "string", "enum": ["top", "bottom"] });
    let tools = [
        ("browser_navigate", "Open an address in the Longhaul browser pane the person opened for this chat. Local servers open at once; other sites are asked about first.", schema(json!({ "url": { "type": "string", "description": "An http or https address, localhost:5173, or a file inside the project." } }), &["url"])),
        ("browser_back", "Go back one page.", schema(json!({}), &[])),
        ("browser_reload", "Reload the page.", schema(json!({}), &[])),
        ("browser_snapshot", "A text outline of the page: role, name, text and a ref per element (use the ref with click, type, read_text). About 20,000 characters at most.", schema(json!({}), &[])),
        ("browser_click", "Click an element (by ref from the snapshot, or a CSS selector).", schema(target_props(), &[])),
        ("browser_type", "Type text into a field (by ref or selector), optionally pressing Enter.", schema(target_type, &["text"])),
        ("browser_press_key", "Press a key on the focused element, for example Enter, Tab, Escape or ArrowDown.", schema(json!({ "key": { "type": "string" } }), &["key"])),
        ("browser_scroll", "Scroll the page, or scroll an element into view.", schema(target_scroll, &[])),
        ("browser_read_text", "The visible text of the page or of one element (by ref or selector). About 20,000 characters at most.", schema(target_props(), &[])),
        ("browser_screenshot", "A PNG picture of what the pane shows now, at most 1280 pixels wide.", schema(json!({}), &[])),
        ("browser_console", "The last 50 console messages and page errors.", schema(json!({}), &[])),
        ("browser_wait_for", "Wait until some text or a CSS selector shows on the page (at most 15 seconds).", schema(json!({
            "text": { "type": "string" }, "selector": { "type": "string" },
            "timeout_ms": { "type": "number", "description": "Default 5000, at most 15000." },
        }), &[])),
    ];
    Value::Array(tools.into_iter().map(|(name, description, input_schema)| json!({ "name": name, "description": description, "inputSchema": input_schema })).collect())
}

/// Names of every tool.
pub fn tool_names() -> Vec<String> {
    tool_list().as_array().map(|a| a.iter().filter_map(|t| t["name"].as_str().map(String::from)).collect()).unwrap_or_default()
}

/// A tool's result: MCP content blocks, or an error the model should read.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolOutcome {
    Text(String),
    Image { png_base64: String, caption: String },
    Error(String),
}

impl ToolOutcome {
    /// The `tools/call` result object.
    pub fn to_json(&self) -> Value {
        match self {
            ToolOutcome::Text(t) => json!({ "content": [{ "type": "text", "text": t }], "isError": false }),
            ToolOutcome::Image { png_base64, caption } => json!({
                "content": [{ "type": "image", "data": png_base64, "mimeType": "image/png" }, { "type": "text", "text": caption }],
                "isError": false,
            }),
            ToolOutcome::Error(t) => json!({ "content": [{ "type": "text", "text": t }], "isError": true }),
        }
    }
}

/// Why `tools/call` was refused before any tool ran (JSON-RPC error, not a tool error).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    UnknownTool(String),
}

/// Everything a tool call needs.
pub struct ToolCtx<'a> {
    pub hub: &'a AgentHub,
    pub driver: &'a dyn PageDriver,
    pub asker: &'a dyn Asker,
    pub token: &'a str,
}

fn s(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(String::from)
}

fn target_args(args: &Value) -> Value {
    json!({ "ref": s(args, "ref"), "selector": s(args, "selector") })
}

impl ToolCtx<'_> {
    /// Allowed to use `url`? Asks the person when needed.
    async fn gate(&self, caller: &Caller, url: &Url) -> Result<(), String> {
        match self.hub.decide(self.token, url) {
            Decision::Allow => Ok(()),
            Decision::Deny(why) => Err(why),
            Decision::Ask(origin) => {
                let answer = self.asker.ask(caller.chat_key.clone(), origin.clone(), url.to_string()).await;
                self.hub.answer(self.token, &origin, answer);
                if answer == AskAnswer::Deny {
                    Err(format!("The person did not allow Claude to open {}. Do not try again; ask them instead.", site_name(url)))
                } else {
                    Ok(())
                }
            }
        }
    }

    /// The page that shows now must be allowed too (Claude may have clicked its way to another site).
    async fn gate_current(&self, caller: &Caller) -> Result<(), String> {
        match self.driver.current_url(caller.label.clone()) {
            None => Err("The browser pane for this chat is closed. Ask the person to open the Preview tab of this chat.".into()),
            Some(url) => self.gate(caller, &url).await,
        }
    }

    async fn op(&self, caller: &Caller, op: &str, args: Value) -> Result<Value, String> {
        page_op(self.driver, &caller.label, op, args).await
    }

    /// Wait (at most `ms`) until the page has loaded, then say where it is.
    async fn settle(&self, caller: &Caller, ms: u64) -> String {
        let deadline = Instant::now() + Duration::from_millis(ms);
        loop {
            if let Ok(v) = self.op(caller, "viewport", json!({})).await
                && (v["ready"] == "complete" || Instant::now() >= deadline)
            {
                if let Some(url) = v["url"].as_str().and_then(|u| Url::parse(u).ok()) {
                    self.hub.moved_to(self.token, &url);
                }
                let title = v["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("(no title)");
                return format!("The page is now \"{title}\" at {}.", v["url"].as_str().unwrap_or(""));
            }
            if Instant::now() >= deadline {
                return "The page is still loading.".into();
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }

    async fn run(&self, caller: &Caller, name: &str, args: &Value) -> Result<ToolOutcome, String> {
        match name {
            "browser_navigate" => {
                let input = s(args, "url").ok_or("Give the address to open.")?;
                let url = self.driver.resolve(input)?;
                self.gate(caller, &url).await?;
                self.driver.navigate(caller.label.clone(), url.clone()).await?;
                self.hub.moved_to(self.token, &url);
                tokio::time::sleep(Duration::from_millis(100)).await;
                Ok(ToolOutcome::Text(format!("Opened {url}. {}", self.settle(caller, 10_000).await)))
            }
            _ => {
                self.gate_current(caller).await?;
                self.run_on_page(caller, name, args).await
            }
        }
    }

    async fn run_on_page(&self, caller: &Caller, name: &str, args: &Value) -> Result<ToolOutcome, String> {
        let text = |v: Value| v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
        Ok(match name {
            "browser_back" => {
                self.driver.eval(caller.label.clone(), "history.back(); true".into()).await?;
                tokio::time::sleep(Duration::from_millis(250)).await;
                ToolOutcome::Text(format!("Went back. {}", self.settle(caller, 8_000).await))
            }
            "browser_reload" => {
                self.driver.eval(caller.label.clone(), "location.reload(); true".into()).await?;
                tokio::time::sleep(Duration::from_millis(250)).await;
                ToolOutcome::Text(format!("Reloaded. {}", self.settle(caller, 10_000).await))
            }
            "browser_snapshot" => ToolOutcome::Text(text(self.op(caller, "snapshot", json!({})).await?)),
            "browser_read_text" => ToolOutcome::Text(text(self.op(caller, "read_text", target_args(args)).await?)),
            "browser_click" | "browser_type" | "browser_press_key" => {
                let (op, a) = match name {
                    "browser_click" => ("click", target_args(args)),
                    "browser_type" => {
                        let mut a = target_args(args);
                        a["text"] = args.get("text").cloned().unwrap_or(Value::Null);
                        a["submit"] = args.get("submit").cloned().unwrap_or(Value::Bool(false));
                        a["clear"] = args.get("clear").cloned().unwrap_or(Value::Bool(true));
                        ("type", a)
                    }
                    _ => ("press_key", json!({ "key": s(args, "key") })),
                };
                let did = text(self.op(caller, op, a).await?);
                tokio::time::sleep(Duration::from_millis(200)).await;
                ToolOutcome::Text(format!("{did} {}", self.settle(caller, 5_000).await))
            }
            "browser_scroll" => {
                let mut a = target_args(args);
                for k in ["dy", "dx", "to"] {
                    if let Some(v) = args.get(k) {
                        a[k] = v.clone();
                    }
                }
                ToolOutcome::Text(text(self.op(caller, "scroll", a).await?))
            }
            "browser_console" => {
                let list = self.op(caller, "console", json!({})).await?;
                let lines: Vec<String> = list
                    .as_array()
                    .map(|a| a.iter().map(|m| format!("[{}] {}", m["level"].as_str().unwrap_or("log"), m["text"].as_str().unwrap_or(""))).collect())
                    .unwrap_or_default();
                ToolOutcome::Text(if lines.is_empty() { "No console messages or page errors.".into() } else { lines.join("\n") })
            }
            "browser_wait_for" => {
                let want = json!({ "text": s(args, "text"), "selector": s(args, "selector") });
                if want["text"].is_null() && want["selector"].is_null() {
                    return Err("Give the text or a CSS selector to wait for.".into());
                }
                let ms = args.get("timeout_ms").and_then(Value::as_f64).map_or(5_000, |v| v.clamp(0.0, MAX_WAIT_MS as f64) as u64);
                let deadline = Instant::now() + Duration::from_millis(ms);
                loop {
                    if self.op(caller, "find", want.clone()).await? == Value::Bool(true) {
                        break ToolOutcome::Text("It shows on the page now.".into());
                    }
                    if Instant::now() >= deadline {
                        break ToolOutcome::Error(format!("It did not show within {ms} ms."));
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
            "browser_screenshot" => {
                let v = self.op(caller, "viewport", json!({})).await?;
                let clip = Clip { x: 0.0, y: 0.0, width: v["width"].as_f64().unwrap_or(1280.0), height: v["height"].as_f64().unwrap_or(800.0) };
                let png = capture_bounded(self.driver, &caller.label, clip, v["dpr"].as_f64().unwrap_or(1.0), MAX_SHOT_WIDTH).await?;
                let (w, h) = page::png_size(&png).unwrap_or((0, 0));
                ToolOutcome::Image {
                    png_base64: base64::engine::general_purpose::STANDARD.encode(&png),
                    caption: format!("Screenshot of \"{}\" ({w}×{h} pixels).", v["title"].as_str().unwrap_or("")),
                }
            }
            other => return Err(format!("Unknown tool {other}.")),
        })
    }
}

/// Run one `tools/call` for the chat behind `token`. Tool failures come back as [`ToolOutcome::Error`]
/// (the model reads them); only an unknown tool name is a protocol error.
pub async fn call_tool(ctx: &ToolCtx<'_>, name: &str, args: &Value) -> Result<ToolOutcome, CallError> {
    if !tool_names().iter().any(|n| n == name) {
        return Err(CallError::UnknownTool(name.to_string()));
    }
    let Some(caller) = ctx.hub.caller(ctx.token) else {
        return Ok(ToolOutcome::Error("Claude's access to this browser was stopped by the person.".into()));
    };
    if !ctx.hub.admit(ctx.token, Instant::now()) {
        return Ok(ToolOutcome::Error(format!("Too many browser calls: at most {RATE_PER_SEC} a second. Wait a moment and try again.")));
    }
    ctx.asker.activity(&caller.chat_key, name);
    tracing::debug!("browser agent: {name}");
    Ok(ctx.run(&caller, name, args).await.unwrap_or_else(ToolOutcome::Error))
}
