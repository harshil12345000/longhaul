//! Notification webhooks: POST `{title, text}` to the owner's webhook on "needs you" and "finished",
//! never code or file contents, only to http(s) URLs, and a test send for the settings button.

use longhaul_app_lib::dto::ChatEvent;
use longhaul_app_lib::system::webhook::{Notifier, WebhookCfg, send, test, validate_webhook_url};
use longhaul_core::api::KernelEvent;
use longhaul_core::{Event, Record};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A one thread HTTP server that records each request body and answers 200 (or `status`).
fn server(status: u16) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://127.0.0.1:{}/hook", listener.local_addr().expect("addr").port());
    let got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut len = 0usize;
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            let _ = reader.read_exact(&mut body);
            g.lock().expect("lock").push(serde_json::from_slice(&body).unwrap_or(Value::Null));
            let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    (url, got)
}

async fn wait_for(got: &Arc<Mutex<Vec<Value>>>, n: usize) -> Vec<Value> {
    for _ in 0..200 {
        if got.lock().expect("lock").len() >= n {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    got.lock().expect("lock").clone()
}

#[test]
fn only_http_and_https_webhooks_are_used() {
    for ok in ["https://hooks.example.com/x", "http://127.0.0.1:9/x", "http://localhost/x", "https://ntfy.sh/topic"] {
        assert!(validate_webhook_url(ok).is_ok(), "{ok}");
    }
    for bad in ["", "file:///C:/x", "ftp://x", "javascript:alert(1)", "https://", "https://a b", "-K/etc/passwd", "http://example.com/x"] {
        assert!(validate_webhook_url(bad).is_err(), "{bad:?}");
    }
}

#[tokio::test]
async fn send_posts_title_and_text_as_json() {
    let (url, got) = server(200);
    send(&url, "Longhaul test", "If you can read this, notifications work.").await.expect("send");
    let bodies = wait_for(&got, 1).await;
    assert_eq!(bodies[0], json!({"title": "Longhaul test", "text": "If you can read this, notifications work."}));

    let (bad_url, _) = server(500);
    assert!(send(&bad_url, "t", "x").await.is_err(), "a server error is reported");
    assert!(send("http://127.0.0.1:1/nothing", "t", "x").await.is_err(), "an unreachable hook is reported");

    let ok = test(&url).await;
    assert!(ok.ok && ok.status == Some(200) && ok.error.is_none(), "{ok:?}");
    let refused = test(&bad_url).await;
    assert_eq!((refused.ok, refused.status), (false, Some(500)));
    let gone = test("http://127.0.0.1:1/nothing").await;
    assert!(!gone.ok && gone.status.is_none() && gone.error.is_some());
    let bad = test("ftp://x").await;
    assert!(!bad.ok && bad.error.is_some());
}

#[tokio::test]
async fn needs_you_and_finished_send_plain_words_only() {
    let (url, got) = server(200);
    let cfg = Arc::new(Mutex::new(WebhookCfg { url: url.clone(), needs_you: true, run_finished: true }));
    let c = cfg.clone();
    let notifier = Notifier::new(Arc::new(move || c.lock().expect("lock").clone()));

    notifier.observe_chat(
        "chat-1",
        &ChatEvent::PermissionRequest {
            request_id: "r1".into(),
            tool_id: None,
            tool_name: "Bash".into(),
            input: json!({"command": "cat secrets.env && rm -rf src"}),
            suggestions: vec![],
        },
    );
    notifier.observe_chat("chat-1", &ChatEvent::TextDelta { message_id: "m".into(), text: "fn main() {}".into() });
    let finished = Record { seq: 4, ts: 1, prev: String::new(), event: Event::RunFinished { summary: "Edited src/lib.rs: fn main() {}".into() }, hash: String::new() };
    notifier.observe_kernel(&KernelEvent::Record { record: finished });

    let bodies = wait_for(&got, 2).await;
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    assert_eq!(bodies[0]["title"], "Longhaul needs you");
    assert!(bodies[0]["text"].as_str().expect("text").contains("Bash"));
    assert_eq!(bodies[1]["title"], "Longhaul run finished");
    let all = serde_json::to_string(&bodies).expect("json");
    for leak in ["secrets.env", "rm -rf", "fn main", "src/lib.rs"] {
        assert!(!all.contains(leak), "{leak} leaked: {all}");
    }

    cfg.lock().expect("lock").needs_you = false;
    notifier.observe_chat("chat-1", &ChatEvent::PermissionRequest { request_id: "r2".into(), tool_id: None, tool_name: "Edit".into(), input: json!({}), suggestions: vec![] });
    cfg.lock().expect("lock").url = String::new();
    let finished = Record { seq: 5, ts: 2, prev: String::new(), event: Event::RunFinished { summary: "x".into() }, hash: String::new() };
    notifier.observe_kernel(&KernelEvent::Record { record: finished });
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(got.lock().expect("lock").len(), 2, "switched off or no URL: nothing is sent");
}
