//! The local MCP server that lets a chat's Claude Code drive the browser pane. A real TCP server
//! on 127.0.0.1 with a fake page driver and a fake "ask the person", so no web view is needed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use longhaul_app_lib::browser::agent::{
    self, AgentHub, AskAnswer, Asker, BoxFut, Decision, PageDriver, RateLimiter, SitePolicy, chat_extras, decide, mcp_config_json, tool_names,
};
use longhaul_app_lib::browser::mcp::{self, Server};
use longhaul_app_lib::browser::page::{self, Clip};
use longhaul_app_lib::dto::ChatStartOpts;
use serde_json::{Value, json};
use tauri::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ------------------------------------------------------------------------------------------------
// Fakes
// ------------------------------------------------------------------------------------------------

#[derive(Default)]
struct FakeDriver {
    current: Mutex<Option<Url>>,
    navigations: Mutex<Vec<String>>,
    ops: Mutex<Vec<String>>,
    dpr: f64,
}

fn fake_png(width: u32, height: u32) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&width.to_be_bytes());
    v.extend_from_slice(&height.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v
}

impl PageDriver for FakeDriver {
    fn resolve(&self, input: String) -> Result<Url, String> {
        let nav = longhaul_app_lib::browser::logic::normalize(&input, "https://search.test/?q={query}").map_err(|e| e.to_string())?;
        Url::parse(&nav.url).map_err(|e| e.to_string())
    }
    fn current_url(&self, _label: String) -> Option<Url> {
        self.current.lock().unwrap().clone()
    }
    fn navigate(&self, _label: String, url: Url) -> BoxFut<'_, Result<(), String>> {
        Box::pin(async move {
            self.navigations.lock().unwrap().push(url.to_string());
            *self.current.lock().unwrap() = Some(url);
            Ok(())
        })
    }
    fn eval(&self, _label: String, js: String) -> BoxFut<'_, Result<Value, String>> {
        Box::pin(async move {
            // The page script ends with lhRun("<op>", <args>).
            let op = js.rsplit("lhRun(").next().and_then(|t| t.split('"').nth(1)).unwrap_or("").to_string();
            self.ops.lock().unwrap().push(op.clone());
            let url = self.current.lock().unwrap().as_ref().map(|u| u.to_string()).unwrap_or_default();
            let ok = match op.as_str() {
                "viewport" => json!({ "width": 1000, "height": 700, "dpr": self.dpr.max(1.0), "url": url, "title": "Test page", "ready": "complete" }),
                "snapshot" => json!(format!("Page: Test page\nAddress: {url}\n- button \"Start\" [ref=e1]")),
                "find" => json!(true),
                "console" => json!([{ "level": "error", "text": "boom", "at": 1 }]),
                _ => json!(format!("did {op}")),
            };
            Ok(Value::String(json!({ "ok": ok }).to_string()))
        })
    }
    fn capture(&self, _label: String, clip: Clip, scale: f64) -> BoxFut<'_, Result<Vec<u8>, String>> {
        let dpr = self.dpr.max(1.0);
        Box::pin(async move { Ok(fake_png((clip.width * scale * dpr).round() as u32, (clip.height * scale * dpr).round() as u32)) })
    }
}

struct FakeAsker {
    answer: Mutex<AskAnswer>,
    asked: AtomicUsize,
    sites: Mutex<Vec<String>>,
}

impl FakeAsker {
    fn new(answer: AskAnswer) -> Self {
        Self { answer: Mutex::new(answer), asked: AtomicUsize::new(0), sites: Mutex::new(Vec::new()) }
    }
}

impl Asker for FakeAsker {
    fn ask(&self, _chat_key: String, origin: String, _url: String) -> BoxFut<'_, AskAnswer> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.sites.lock().unwrap().push(origin);
        let a = *self.answer.lock().unwrap();
        Box::pin(async move { a })
    }
}

struct Rig {
    port: u16,
    token: String,
    hub: Arc<AgentHub>,
    driver: Arc<FakeDriver>,
    asker: Arc<FakeAsker>,
}

async fn rig(answer: AskAnswer) -> Rig {
    rig_with(answer, 1.0).await
}

async fn rig_with(answer: AskAnswer, dpr: f64) -> Rig {
    let hub = Arc::new(AgentHub::new());
    let driver = Arc::new(FakeDriver { dpr, ..Default::default() });
    *driver.current.lock().unwrap() = Some(Url::parse("http://localhost:5173/").unwrap());
    let asker = Arc::new(FakeAsker::new(answer));
    let port = mcp::start(Arc::new(Server { hub: hub.clone(), driver: driver.clone(), asker: asker.clone() })).await.unwrap();
    let token = hub.grant("chat-1", "browser-p-1");
    Rig { port, token, hub, driver, asker }
}

/// A raw HTTP/1.1 request; returns (status, headers, body).
async fn http(port: u16, method: &str, headers: &[(&str, String)], body: &str) -> (u16, String, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} /mcp HTTP/1.1\r\nContent-Length: {}\r\n", body.len());
    for (n, v) in headers {
        req.push_str(&format!("{n}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap_or((&out, ""));
    let status = head.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, head.to_string(), body.to_string())
}

fn std_headers(r: &Rig) -> Vec<(&'static str, String)> {
    vec![
        ("Host", format!("127.0.0.1:{}", r.port)),
        ("Authorization", format!("Bearer {}", r.token)),
        ("Content-Type", "application/json".into()),
        ("Accept", "application/json, text/event-stream".into()),
    ]
}

async fn rpc(r: &Rig, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }).to_string();
    let (status, _, text) = http(r.port, "POST", &std_headers(r), &body).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn call(r: &Rig, name: &str, args: Value) -> Value {
    rpc(r, "tools/call", json!({ "name": name, "arguments": args })).await["result"].clone()
}

fn text_of(result: &Value) -> String {
    result["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
}

// ------------------------------------------------------------------------------------------------
// JSON-RPC conformance
// ------------------------------------------------------------------------------------------------

#[tokio::test]
async fn initialize_echoes_a_known_protocol_version_and_names_the_server() {
    let r = rig(AskAnswer::Deny).await;
    let v = rpc(&r, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } })).await;
    assert_eq!(v["jsonrpc"], "2.0");
    assert_eq!(v["id"], 7);
    assert_eq!(v["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(v["result"]["serverInfo"]["name"], "longhaul-browser");
    assert!(v["result"]["capabilities"]["tools"].is_object());
    let unknown = rpc(&r, "initialize", json!({ "protocolVersion": "1999-01-01" })).await;
    assert_eq!(unknown["result"]["protocolVersion"], mcp::PROTOCOL_VERSIONS[0]);
}

#[tokio::test]
async fn notifications_get_202_without_a_body_and_ping_answers() {
    let r = rig(AskAnswer::Deny).await;
    let body = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
    let (status, _, text) = http(r.port, "POST", &std_headers(&r), &body).await;
    assert_eq!(status, 202);
    assert!(text.is_empty());
    assert_eq!(rpc(&r, "ping", json!({})).await["result"], json!({}));
}

#[tokio::test]
async fn tools_list_returns_every_browser_tool_with_a_json_schema() {
    let r = rig(AskAnswer::Deny).await;
    let v = rpc(&r, "tools/list", json!({})).await;
    let tools = v["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for want in [
        "browser_navigate", "browser_back", "browser_reload", "browser_snapshot", "browser_click", "browser_type", "browser_press_key",
        "browser_scroll", "browser_read_text", "browser_screenshot", "browser_console", "browser_wait_for",
    ] {
        assert!(names.contains(&want), "missing {want}");
    }
    assert!(!names.iter().any(|n| n.contains("eval") || n.contains("script")), "no raw script tool");
    for t in tools {
        assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        assert!(t["description"].as_str().is_some_and(|d| !d.is_empty()));
    }
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["url"]));
}

#[tokio::test]
async fn a_missing_wrong_or_stopped_token_gets_401() {
    let r = rig(AskAnswer::Deny).await;
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string();
    let host = ("Host", format!("127.0.0.1:{}", r.port));
    let (none, _, _) = http(r.port, "POST", std::slice::from_ref(&host), &body).await;
    assert_eq!(none, 401);
    let (wrong, _, _) = http(r.port, "POST", &[host.clone(), ("Authorization", "Bearer nope".into())], &body).await;
    assert_eq!(wrong, 401);
    let (ok, _, _) = http(r.port, "POST", &std_headers(&r), &body).await;
    assert_eq!(ok, 200);
    assert!(r.hub.revoke("chat-1"));
    let (stopped, _, _) = http(r.port, "POST", &std_headers(&r), &body).await;
    assert_eq!(stopped, 401, "Stop revokes the token at once");
}

#[tokio::test]
async fn a_foreign_host_or_any_origin_header_gets_403() {
    let r = rig(AskAnswer::Deny).await;
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string();
    let auth = ("Authorization", format!("Bearer {}", r.token));
    let (bad_host, _, _) = http(r.port, "POST", &[("Host", format!("evil.test:{}", r.port)), auth.clone()], &body).await;
    assert_eq!(bad_host, 403);
    let (wrong_port, _, _) = http(r.port, "POST", &[("Host", "127.0.0.1:1".into()), auth.clone()], &body).await;
    assert_eq!(wrong_port, 403);
    let mut with_origin = std_headers(&r);
    with_origin.push(("Origin", format!("http://127.0.0.1:{}", r.port)));
    let (origin, _, _) = http(r.port, "POST", &with_origin, &body).await;
    assert_eq!(origin, 403);
    let localhost = vec![("Host", format!("localhost:{}", r.port)), auth];
    let (ok, _, _) = http(r.port, "POST", &localhost, &body).await;
    assert_eq!(ok, 200);
}

#[tokio::test]
async fn get_is_405_and_batches_and_bad_json_are_400() {
    let r = rig(AskAnswer::Deny).await;
    let (get, head, _) = http(r.port, "GET", &std_headers(&r), "").await;
    assert_eq!(get, 405);
    assert!(head.contains("Allow: POST"));
    let (batch, _, _) = http(r.port, "POST", &std_headers(&r), "[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}]").await;
    assert_eq!(batch, 400);
    let (bad, _, text) = http(r.port, "POST", &std_headers(&r), "{nope").await;
    assert_eq!(bad, 400);
    assert!(text.contains("-32700"));
}

#[tokio::test]
async fn unknown_tool_and_unknown_method_are_json_rpc_errors() {
    let r = rig(AskAnswer::Deny).await;
    let v = rpc(&r, "tools/call", json!({ "name": "browser_eval", "arguments": { "js": "1" } })).await;
    assert_eq!(v["error"]["code"], -32602);
    let m = rpc(&r, "resources/list", json!({})).await;
    assert_eq!(m["error"]["code"], -32601);
}

// ------------------------------------------------------------------------------------------------
// Sites
// ------------------------------------------------------------------------------------------------

#[tokio::test]
async fn navigate_to_a_local_server_runs_without_asking() {
    let r = rig(AskAnswer::Deny).await;
    let res = call(&r, "browser_navigate", json!({ "url": "localhost:5173/pricing" })).await;
    assert_eq!(res["isError"], false, "{res}");
    assert_eq!(r.asker.asked.load(Ordering::SeqCst), 0);
    assert_eq!(r.driver.navigations.lock().unwrap().as_slice(), ["http://localhost:5173/pricing"]);
    assert!(text_of(&res).contains("Test page"));
}

#[tokio::test]
async fn a_denied_site_is_refused_and_not_asked_again() {
    let r = rig(AskAnswer::Deny).await;
    let res = call(&r, "browser_navigate", json!({ "url": "https://example.com/" })).await;
    assert_eq!(res["isError"], true);
    assert!(text_of(&res).contains("did not allow"), "{res}");
    assert!(r.driver.navigations.lock().unwrap().is_empty(), "nothing loads before the yes");
    assert_eq!(r.asker.sites.lock().unwrap().as_slice(), ["https://example.com"]);
    let again = call(&r, "browser_navigate", json!({ "url": "https://example.com/other" })).await;
    assert_eq!(again["isError"], true);
    assert_eq!(r.asker.asked.load(Ordering::SeqCst), 1, "a no is remembered for the chat");
}

#[tokio::test]
async fn allow_for_this_chat_is_asked_once() {
    let r = rig(AskAnswer::Chat).await;
    assert_eq!(call(&r, "browser_navigate", json!({ "url": "https://example.com/a" })).await["isError"], false);
    assert_eq!(call(&r, "browser_snapshot", json!({})).await["isError"], false);
    assert_eq!(call(&r, "browser_navigate", json!({ "url": "https://example.com/b" })).await["isError"], false);
    assert_eq!(r.asker.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn allow_once_ends_when_the_chat_goes_to_another_site() {
    let r = rig(AskAnswer::Once).await;
    assert_eq!(call(&r, "browser_navigate", json!({ "url": "https://example.com/a" })).await["isError"], false);
    assert_eq!(call(&r, "browser_read_text", json!({})).await["isError"], false);
    assert_eq!(r.asker.asked.load(Ordering::SeqCst), 1);
    assert_eq!(call(&r, "browser_navigate", json!({ "url": "http://localhost:5173/" })).await["isError"], false);
    assert_eq!(call(&r, "browser_navigate", json!({ "url": "https://example.com/a" })).await["isError"], false);
    assert_eq!(r.asker.asked.load(Ordering::SeqCst), 2, "once means once");
}

#[tokio::test]
async fn a_page_claude_clicked_its_way_to_is_asked_about_before_it_is_read() {
    let r = rig(AskAnswer::Deny).await;
    *r.driver.current.lock().unwrap() = Some(Url::parse("https://tracker.example/x").unwrap());
    let res = call(&r, "browser_snapshot", json!({})).await;
    assert_eq!(res["isError"], true);
    assert_eq!(r.asker.asked.load(Ordering::SeqCst), 1);
    assert!(!r.driver.ops.lock().unwrap().contains(&"snapshot".to_string()), "nothing was read from that page");
}

#[tokio::test]
async fn javascript_and_data_addresses_are_refused() {
    let r = rig(AskAnswer::Chat).await;
    for bad in ["javascript:alert(1)", "data:text/html,hi", "file://server/share/x.html"] {
        let res = call(&r, "browser_navigate", json!({ "url": bad })).await;
        assert_eq!(res["isError"], true, "{bad}");
    }
    assert!(r.driver.navigations.lock().unwrap().is_empty());
    assert_eq!(r.asker.asked.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_sixth_call_in_a_second_is_refused() {
    let r = rig(AskAnswer::Deny).await;
    let mut refused = 0;
    for _ in 0..6 {
        let res = call(&r, "browser_console", json!({})).await;
        if text_of(&res).contains("Too many browser calls") {
            refused += 1;
        }
    }
    assert_eq!(refused, 1);
}

#[tokio::test]
async fn screenshot_is_an_image_block_at_most_1280_wide() {
    let r = rig_with(AskAnswer::Deny, 2.0).await;
    let res = call(&r, "browser_screenshot", json!({})).await;
    assert_eq!(res["isError"], false, "{res}");
    let img = &res["content"][0];
    assert_eq!(img["type"], "image");
    assert_eq!(img["mimeType"], "image/png");
    use base64::Engine as _;
    let png = base64::engine::general_purpose::STANDARD.decode(img["data"].as_str().unwrap()).unwrap();
    let (w, _) = page::png_size(&png).unwrap();
    assert!((1200..=1280).contains(&w), "width {w}");
}

#[tokio::test]
async fn console_and_snapshot_return_the_page_text() {
    let r = rig(AskAnswer::Deny).await;
    assert!(text_of(&call(&r, "browser_console", json!({})).await).contains("[error] boom"));
    assert!(text_of(&call(&r, "browser_snapshot", json!({})).await).contains("[ref=e1]"));
    let wait = call(&r, "browser_wait_for", json!({ "text": "Start", "timeout_ms": 500 })).await;
    assert_eq!(wait["isError"], false);
}

// ------------------------------------------------------------------------------------------------
// Pure rules
// ------------------------------------------------------------------------------------------------

fn u(s: &str) -> Url {
    Url::parse(s).unwrap()
}

#[test]
fn the_origin_decision_table() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(project.join("site")).unwrap();
    std::fs::write(project.join("site/index.html"), "<p>hi</p>").unwrap();
    std::fs::write(dir.path().join("secret.html"), "x").unwrap();
    let mut p = SitePolicy { project: Some(project.clone()), ..Default::default() };
    p.allowed.insert("https://allowed.test".into());
    p.denied.insert("https://denied.test".into());
    p.once = Some("https://once.test:8443".into());

    assert_eq!(decide(&u("about:blank"), &p), Decision::Allow);
    for local in ["http://localhost:3000/", "http://127.0.0.1:8765/", "http://[::1]:5173/", "http://app.localhost/", "http://127.4.5.6/"] {
        assert_eq!(decide(&u(local), &p), Decision::Allow, "{local}");
    }
    assert_eq!(decide(&u("https://allowed.test/x"), &p), Decision::Allow);
    assert_eq!(decide(&u("https://once.test:8443/y"), &p), Decision::Allow);
    assert!(matches!(decide(&u("https://denied.test/"), &p), Decision::Deny(_)));
    assert_eq!(decide(&u("https://example.com/a?b"), &p), Decision::Ask("https://example.com".into()));
    assert_eq!(decide(&u("http://example.com:8080/"), &p), Decision::Ask("http://example.com:8080".into()));
    assert!(matches!(decide(&u("https://once.test/"), &p), Decision::Ask(_)), "another port is another site");
    assert!(matches!(decide(&u("http://localhost.evil.test/"), &p), Decision::Ask(_)));

    let inside = Url::from_file_path(project.join("site/index.html")).unwrap();
    assert_eq!(decide(&inside, &p), Decision::Allow);
    let outside = Url::from_file_path(dir.path().join("secret.html")).unwrap();
    assert!(matches!(decide(&outside, &p), Decision::Deny(_)));
    let sneaky = Url::parse(&format!("{}/../secret.html", Url::from_file_path(&project).unwrap())).unwrap();
    assert!(matches!(decide(&sneaky, &p), Decision::Deny(_)), "{sneaky}");
    let none = SitePolicy::default();
    assert!(matches!(decide(&inside, &none), Decision::Deny(_)), "no project, no files");

    for bad in ["javascript:alert(1)", "data:text/html,x", "ftp://a.test/", "chrome://settings", "blob:https://a.test/1"] {
        assert!(matches!(decide(&u(bad), &p), Decision::Deny(_)), "{bad}");
    }
}

#[test]
fn rate_limiter_allows_five_a_second() {
    let mut r = RateLimiter::new(5);
    let t0 = Instant::now();
    for i in 0..5 {
        assert!(r.check(t0 + Duration::from_millis(i * 10)));
    }
    assert!(!r.check(t0 + Duration::from_millis(100)));
    assert!(r.check(t0 + Duration::from_millis(1001)));
}

#[test]
fn the_cli_config_is_an_http_server_with_the_bearer_header() {
    let v: Value = serde_json::from_str(&mcp_config_json(4321, "tok")).unwrap();
    let s = &v["mcpServers"]["longhaul-browser"];
    assert_eq!(s["type"], "http");
    assert_eq!(s["url"], "http://127.0.0.1:4321/mcp");
    assert_eq!(s["headers"]["Authorization"], "Bearer tok");
}

fn opts(cwd: &str) -> ChatStartOpts {
    serde_json::from_value(json!({
        "cwd": cwd, "model": null, "effort": null, "permission_mode": null, "resume_session": null,
        "append_system_prompt": null, "allowed_tools": [], "add_dirs": [], "lean": false,
    }))
    .unwrap()
}

#[test]
fn a_chat_gets_the_config_only_while_its_switch_is_on() {
    let hub = AgentHub::new();
    hub.set_port(4000);
    let (o, extra) = chat_extras(&hub, Some("chat-9"), opts("C:/p"));
    assert!(extra.is_empty() && o.allowed_tools.is_empty(), "off by default");
    let (o, extra) = chat_extras(&hub, None, opts("C:/p"));
    assert!(extra.is_empty() && o.allowed_tools.is_empty());

    let token = hub.grant("chat-9", "browser-p-1");
    let (o, extra) = chat_extras(&hub, Some("chat-9"), opts("C:/p"));
    assert_eq!(extra[0], "--mcp-config");
    assert!(extra[1].contains(&token));
    assert_eq!(o.allowed_tools, vec![agent::ALLOW_RULE.to_string()]);
    let (_, other) = chat_extras(&hub, Some("chat-10"), opts("C:/p"));
    assert!(other.is_empty(), "another chat gets nothing");

    hub.revoke("chat-9");
    let (_, extra) = chat_extras(&hub, Some("chat-9"), opts("C:/p"));
    assert!(extra.is_empty());
}

#[test]
fn page_scripts_wrap_the_helper_and_unwrap_answers() {
    let js = page::script("snapshot", &json!({ "a": 1 }));
    assert!(js.starts_with("(function(){") && js.contains("lhRun(\"snapshot\", {\"a\":1})"));
    assert_eq!(page::unwrap(Value::String("{\"ok\":3}".into())).unwrap(), json!(3));
    assert_eq!(page::unwrap(Value::String("{\"error\":\"no\"}".into())).unwrap_err(), "no");
    assert!(page::unwrap(Value::Null).is_err());
    assert_eq!(page::png_size(&fake_png(640, 480)), Some((640, 480)));
    assert_eq!(page::png_size(b"not a png at all, sorry!"), None);
    assert!((page::first_scale(1000.0, 2.0, 1280) - 0.64).abs() < 1e-9);
    assert_eq!(page::first_scale(500.0, 1.0, 1280), 1.0, "never enlarges");
    assert_eq!(tool_names().len(), 12);
    assert!(page::UI_OPS.iter().all(|op| page::PAGE_JS.contains(&format!("case \"{op}\""))));
}
