//! نقل stdio لخوادم MCP المحلية: عملية فرعية بلا صدفة (لا cmd.exe)، رسالة JSON في كل سطر.

use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::Mutex;

const PROVIDER_KEYS: &[&str] = &[
    "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GEMINI_API_KEY", "GOOGLE_API_KEY", "DEEPSEEK_API_KEY", "XAI_API_KEY", "GROQ_API_KEY",
    "OPENROUTER_API_KEY", "ELEVENLABS_API_KEY", "DEEPGRAM_API_KEY",
];

pub struct StdioClient {
    _child: Child,
    stdin: Mutex<ChildStdin>,
    stdout: Mutex<BufReader<ChildStdout>>,
    next: AtomicU64,
}

impl StdioClient {
    pub fn spawn(command: &str, args: &[String]) -> Result<Self, String> {
        let mut cmd = tokio::process::Command::new(command);
        cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        // خادم طرف ثالث لا يرث مفاتيح مزوّدي النماذج الموجودة في بيئة المستخدم
        for name in PROVIDER_KEYS {
            cmd.env_remove(name);
        }
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("Could not start {command}: {e}"))?;
        crate::job::adopt(child.id());
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        Ok(Self { _child: child, stdin: Mutex::new(stdin), stdout: Mutex::new(BufReader::new(stdout)), next: AtomicU64::new(1) })
    }

    async fn send(&self, message: &Value) -> Result<(), String> {
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(format!("{message}\n").as_bytes()).await.map_err(|e| e.to_string())?;
        stdin.flush().await.map_err(|e| e.to_string())
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await?;
        let mut stdout = self.stdout.lock().await;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(90);
        loop {
            let mut line = String::new();
            let read = tokio::time::timeout_at(deadline, (&mut *stdout).take(super::client::MAX_REPLY as u64).read_line(&mut line)).await.map_err(|_| "The local MCP server did not answer in time.".to_string())?.map_err(|e| e.to_string())?;
            if read == 0 {
                return Err("The local MCP server exited.".into());
            }
            if read >= super::client::MAX_REPLY {
                return Err("The local MCP server sent a reply that is too large.".into());
            }
            let Ok(message) = serde_json::from_str::<Value>(line.trim()) else { continue };
            if message["id"].as_u64() != Some(id) {
                continue;
            }
            if let Some(error) = message.get("error") {
                return Err(format!("MCP error: {}", error["message"].as_str().unwrap_or("unknown")));
            }
            return Ok(message["result"].clone());
        }
    }

    pub async fn initialize(&self) -> Result<String, String> {
        let result = self
            .request("initialize", json!({ "protocolVersion": super::client::PROTOCOL, "capabilities": {}, "clientInfo": { "name": "NETRON", "version": env!("CARGO_PKG_VERSION") } }))
            .await?;
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await?;
        Ok(result["serverInfo"]["name"].as_str().unwrap_or("MCP server").to_string())
    }
}

#[cfg(all(test, unix))]
mod tests {
    #[tokio::test]
    async fn a_local_server_does_not_inherit_provider_keys() {
        // الاسم وحده يكفي للفحص: أمر الإزالة مسجَّل على العملية أياً كانت بيئة الاختبار
        let script = r#"read line; printf '{"id":1,"result":{"key":"%s","path":"%s"}}\n' "${OPENAI_API_KEY-none}" "${PATH:+set}""#;
        let client = super::StdioClient::spawn("sh", &["-c".into(), script.into()]).unwrap();
        let reply = client.request("x", serde_json::json!({})).await.unwrap();
        assert_eq!((reply["key"].as_str(), reply["path"].as_str()), (Some("none"), Some("set")));
    }
}
