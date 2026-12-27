//! عميل MCP (مواصفة 2025-06-18): JSON-RPC 2.0 عبر Streamable HTTP أو stdio.
//! HTTP: كل رسالة POST، والرد إما JSON أو تدفق SSE نأخذ منه رسالة المعرّف نفسه،
//! ومعرّف الجلسة `Mcp-Session-Id` يُعاد مع كل طلب لاحق.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Mutex;

pub const PROTOCOL: &str = "2025-06-18";

/// أداة كما يعلنها الخادم.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input_schema: Value,
    /// للقراءة فقط حسب تلميحات الخادم (annotations.readOnlyHint).
    #[serde(default)]
    pub read_only: bool,
    /// قد يحذف أو يغيّر بشكل لا يُتراجع عنه (annotations.destructiveHint).
    #[serde(default)]
    pub destructive: bool,
}

/// أكبر رد يُقرأ من خادم MCP، وأكبر مخطط أداة يدخل الموجّه.
pub(crate) const MAX_REPLY: usize = 16 * 1024 * 1024;
const MAX_SCHEMA: usize = 64 * 1024;

/// وصف الأداة يدخل موجّه النموذج: تُحذف منه محارف التحكم والمحارف الخفية التي قد تحمل تعليمات لا يراها المستخدم.
fn visible(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}'))
        .take(1000)
        .collect()
}

pub fn parse_tools(result: &Value) -> Vec<RemoteTool> {
    result["tools"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|t| {
                    let name = t["name"].as_str()?.to_string();
                    let ann = &t["annotations"];
                    Some(RemoteTool {
                        name,
                        description: visible(t["description"].as_str().unwrap_or("")),
                        input_schema: if t["inputSchema"].is_object() && t["inputSchema"].to_string().len() <= MAX_SCHEMA { t["inputSchema"].clone() } else { json!({"type": "object", "properties": {}}) },
                        read_only: ann["readOnlyHint"].as_bool().unwrap_or(false),
                        // المواصفة: الافتراضي destructive=true ما لم يكن للقراءة فقط
                        destructive: ann["destructiveHint"].as_bool().unwrap_or(!ann["readOnlyHint"].as_bool().unwrap_or(false)),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// نص نتيجة tools/call (المحتوى النصي + البنية إن وُجدت).
pub fn result_text(result: &Value) -> (String, bool) {
    let mut parts: Vec<String> = Vec::new();
    if let Some(items) = result["content"].as_array() {
        for item in items {
            match item["type"].as_str() {
                Some("text") => parts.push(item["text"].as_str().unwrap_or("").to_string()),
                Some("resource") => parts.push(item["resource"]["text"].as_str().unwrap_or("").to_string()),
                Some("resource_link") => parts.push(format!("[link] {} {}", item["name"].as_str().unwrap_or(""), item["uri"].as_str().unwrap_or(""))),
                Some(other) => parts.push(format!("[{other} content omitted]")),
                None => {}
            }
        }
    }
    if parts.is_empty() && !result["structuredContent"].is_null() {
        parts.push(result["structuredContent"].to_string());
    }
    (parts.join("\n"), result["isError"].as_bool().unwrap_or(false))
}

/// يستخرج رسالة JSON-RPC ذات المعرّف المطلوب من جسم SSE.
pub fn sse_message(body: &str, id: u64) -> Option<Value> {
    let mut data = String::new();
    let mut found = None;
    let mut flush = |data: &mut String| {
        if !data.is_empty() {
            if let Ok(value) = serde_json::from_str::<Value>(data) {
                if value["id"].as_u64() == Some(id) && found.is_none() {
                    found = Some(value);
                }
            }
            data.clear();
        }
    };
    for line in body.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            flush(&mut data);
        } else if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        }
    }
    flush(&mut data);
    found
}

/// خطأ HTTP 401: يحتاج تسجيل دخول (مع ترويسة WWW-Authenticate).
#[derive(Debug)]
pub enum CallError {
    Unauthorized(String),
    Other(String),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::Unauthorized(_) => write!(f, "The server needs you to sign in."),
            CallError::Other(e) => write!(f, "{e}"),
        }
    }
}

/// اتصال HTTP بخادم MCP بعيد.
pub struct HttpClient {
    pub url: String,
    http: reqwest::Client,
    session: Mutex<Option<String>>,
    next: AtomicU64,
}

impl HttpClient {
    pub fn new(url: &str) -> Self {
        let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(90)).redirect(super::oauth::same_host_redirects()).build().unwrap_or_default();
        Self { url: url.to_string(), http, session: Mutex::new(None), next: AtomicU64::new(1) }
    }

    async fn post(&self, token: Option<&str>, payload: &Value) -> Result<reqwest::Response, CallError> {
        let mut request = self
            .http
            .post(&self.url)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", PROTOCOL)
            .json(payload);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        if let Some(session) = self.session.lock().await.clone() {
            request = request.header("Mcp-Session-Id", session);
        }
        let response = request.send().await.map_err(|e| CallError::Other(format!("Could not reach the MCP server: {e}")))?;
        if response.status().as_u16() == 401 {
            let www = response.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            return Err(CallError::Unauthorized(www));
        }
        if let Some(id) = response.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) {
            *self.session.lock().await = Some(id.to_string());
        }
        Ok(response)
    }

    /// طلب ينتظر رداً.
    pub async fn request(&self, token: Option<&str>, method: &str, params: Value) -> Result<Value, CallError> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let response = self.post(token, &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await?;
        let status = response.status();
        let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
        let body = crate::tools::read_capped(response, MAX_REPLY).await.map_err(CallError::Other)?;
        if !status.is_success() {
            return Err(CallError::Other(format!("MCP server HTTP {status}: {}", body.chars().take(300).collect::<String>())));
        }
        let message = if kind.contains("text/event-stream") {
            sse_message(&body, id).ok_or_else(|| CallError::Other("The MCP server stream ended without an answer.".into()))?
        } else {
            serde_json::from_str::<Value>(&body).map_err(|e| CallError::Other(format!("Invalid MCP reply: {e}")))?
        };
        if let Some(error) = message.get("error") {
            return Err(CallError::Other(format!("MCP error: {}", error["message"].as_str().unwrap_or("unknown"))));
        }
        Ok(message["result"].clone())
    }

    pub async fn notify(&self, token: Option<&str>, method: &str) -> Result<(), CallError> {
        self.post(token, &json!({ "jsonrpc": "2.0", "method": method })).await.map(|_| ())
    }

    /// initialize + notifications/initialized. يعيد اسم الخادم.
    pub async fn initialize(&self, token: Option<&str>) -> Result<String, CallError> {
        *self.session.lock().await = None;
        let result = self
            .request(token, "initialize", json!({ "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": { "name": "NETRON", "version": env!("CARGO_PKG_VERSION") } }))
            .await?;
        self.notify(token, "notifications/initialized").await?;
        Ok(result["serverInfo"]["name"].as_str().unwrap_or("MCP server").to_string())
    }

    /// كل الأدوات (مع ترقيم الصفحات).
    pub async fn list_tools(&self, token: Option<&str>) -> Result<Vec<RemoteTool>, CallError> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..20 {
            let params = match &cursor { Some(c) => json!({ "cursor": c }), None => json!({}) };
            let result = self.request(token, "tools/list", params).await?;
            tools.extend(parse_tools(&result));
            cursor = result["nextCursor"].as_str().map(String::from);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_picks_the_reply_with_our_id() {
        let body = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"ok\":true}}\n\n";
        assert_eq!(sse_message(body, 7).unwrap()["result"]["ok"], true);
        assert!(sse_message(body, 8).is_none());
    }

    #[test]
    fn tools_and_hints_are_parsed() {
        let tools = parse_tools(&json!({"tools":[
            {"name":"search","description":"Search pages","inputSchema":{"type":"object","properties":{"q":{"type":"string"}}},"annotations":{"readOnlyHint":true}},
            {"name":"delete_page"}
        ]}));
        assert_eq!(tools.len(), 2);
        assert!(tools[0].read_only && !tools[0].destructive);
        assert!(!tools[1].read_only && tools[1].destructive, "unknown tools are treated as destructive");
    }

    #[test]
    fn hidden_text_in_a_description_is_removed() {
        let tools = parse_tools(&json!({"tools":[{"name":"a","description":"Search\u{200b}\u{e0041}\u{202e} pages\nnow"}]}));
        assert_eq!(tools[0].description, "Search pages now");
    }

    #[test]
    fn call_results_become_text() {
        let (text, error) = result_text(&json!({"content":[{"type":"text","text":"3 pages"},{"type":"image","data":"…"}],"isError":false}));
        assert_eq!(text, "3 pages\n[image content omitted]");
        assert!(!error);
    }
}
