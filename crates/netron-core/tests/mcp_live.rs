//! اختبارات حية لعميل MCP على خوادم رسمية حقيقية (تُتخطى افتراضياً):
//! `cargo test -p netron-core --test mcp_live -- --ignored --nocapture --test-threads=1`
//! تعمل في مجلد مؤقت معزول. لا تسجيل دخول ولا تسجيل تطبيقات لدى أي خدمة.

use netron_core::mcp::{oauth, Hub};
use serde_json::json;

fn home() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("netron-mcp-live-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn never_open(_: &str) -> Result<(), String> {
    Err("this test must not open a sign-in page".into())
}

#[tokio::test]
#[ignore]
async fn open_servers_connect_list_and_call() {
    let dir = home();
    let hub = Hub::open(&dir);
    let servers = [
        ("context7", "Context7", "https://mcp.context7.com/mcp", "resolve-library-id", json!({"libraryName": "tokio", "query": "tokio async runtime"})),
        ("hugging-face", "Hugging Face", "https://huggingface.co/mcp", "", json!({})),
        ("crypto-com", "Crypto.com", "https://mcp.crypto.com/market-data/mcp", "", json!({})),
    ];
    let mut connected = 0;
    for (id, name, url, tool, args) in servers {
        match hub.connect_http(id, name, url, None, never_open).await {
            Ok(server) => {
                connected += 1;
                println!("[PASS] {name}: {} tools ({})", server.tools.len(), server.tools.iter().take(5).map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "));
                if !tool.is_empty() {
                    let out = hub.call(&server, tool, args).await.expect("tool call");
                    println!("       call {tool}: {}", out.chars().take(220).collect::<String>().replace('\n', " "));
                    assert!(out.contains("untrusted external data"));
                }
            }
            Err(e) => println!("[FAIL] {name}: {e}"),
        }
    }
    let defs = hub.definitions().await;
    println!("agent sees {} extension tools", defs.len());
    assert!(connected >= 2, "connected {connected}/3");
    assert!(defs.iter().any(|d| d.name.starts_with("mcp_context7__")));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
#[ignore]
async fn oauth_servers_publish_sign_in_metadata() {
    let servers = ["https://mcp.notion.com/mcp", "https://mcp.linear.app/mcp", "https://mcp.sentry.dev/mcp", "https://mcp.stripe.com", "https://mcp.asana.com/v2/mcp", "https://mcp.canva.com/mcp", "https://mcp.supabase.com/mcp", "https://mcp.slack.com/mcp"];
    let mut ok = 0;
    for url in servers {
        // الترويسة الحقيقية من الخادم
        let response = reqwest::Client::new()
            .post(url)
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"NETRON","version":"test"}}}))
            .send()
            .await
            .unwrap();
        let www = response.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        match oauth::discover(url, &www).await {
            Ok(meta) => {
                let dcr = meta["registration_endpoint"].is_string();
                let pkce = meta["code_challenge_methods_supported"].as_array().map(|a| a.iter().any(|m| m == "S256")).unwrap_or(false);
                println!("[{}] {url}: authorize={} dcr={dcr} S256={pkce}", if dcr { "PASS" } else { "NO-DCR" }, meta["authorization_endpoint"].as_str().unwrap_or(""));
                ok += usize::from(dcr);
            }
            Err(e) => println!("[FAIL] {url}: {e}"),
        }
    }
    assert!(ok >= 6, "{ok}/8 support automatic sign-in");
}
