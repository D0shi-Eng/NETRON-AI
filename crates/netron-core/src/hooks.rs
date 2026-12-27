//! خطّافات دورة الحياة (design inspired by jcode, MIT): برامج خارجية يضبطها المستخدم
//! تُخبَر بما يحدث داخل الوكيل أو تحكم على استدعاء أداة قبل تنفيذه. **معطّلة افتراضياً** (أوامر فارغة).
//! - المراقِبة (turn_start / turn_end / post_tool): تُشغَّل ولا يُنتظر قرارها؛ فشلها لا يوقف شيئاً.
//! - البوابة (pre_tool): رمز خروج 0 = اسمح، غيره = ارفض والسبب من stdout. الفشل أو انتهاء المهلة = رفض
//!   (البوابة الأمنية تفشل مغلقة؛ ومن لم يضبطها لا يتأثر).
//!
//! الحدث يصل JSON عبر stdin، وفي متغير البيئة NETRON_HOOK_EVENT إن كان أقصر من حد ويندوز للمتغيرات.
//! الحدث يحوي نصاً يكتبه النموذج: اقرأه من stdin، ولا تضع ‎%NETRON_HOOK_EVENT%‎ في سطر cmd (يُنفَّذ ما فيه).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HookSettings {
    pub turn_start: String,
    pub turn_end: String,
    pub pre_tool: String,
    pub post_tool: String,
    pub timeout_ms: u64,
}

impl Default for HookSettings {
    fn default() -> Self {
        Self { turn_start: String::new(), turn_end: String::new(), pre_tool: String::new(), post_tool: String::new(), timeout_ms: 5_000 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Gate {
    Allow,
    Deny(String),
}

/// أطول حدث يوضع في متغير بيئة: ويندوز يرفض إنشاء عملية ببيئة تتجاوز 32767 حرفاً.
const MAX_ENV_EVENT: usize = 16_000;

async fn run(command: &str, event: &Value, timeout_ms: u64) -> Result<(i32, String), String> {
    let payload = event.to_string();
    let mut child = if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd");
        c.args(["/C", command]);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.args(["-c", command]);
        c
    };
    child
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    if payload.len() <= MAX_ENV_EVENT {
        child.env("NETRON_HOOK_EVENT", &payload);
    }
    #[cfg(windows)]
    child.creation_flags(0x0800_0000);
    let mut process = child.spawn().map_err(|err| format!("hook failed to start: {err}"))?;
    // الكتابة ضمن المهلة وبالتوازي مع القراءة: خطّاف لا يقرأ stdin كان يعلّق الوكيل بلا حد
    let stdin = process.stdin.take();
    let feed = async {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(payload.as_bytes()).await;
        }
    };
    let output = tokio::time::timeout(Duration::from_millis(timeout_ms.clamp(100, 60_000)), async { tokio::join!(feed, process.wait_with_output()).1 })
        .await
        .map_err(|_| "hook timed out".to_string())?
        .map_err(|err| err.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout).trim().chars().take(400).collect();
    Ok((output.status.code().unwrap_or(1), text))
}

/// خطّاف مراقب: يُشغَّل في الخلفية ولا يؤخر الوكيل.
pub fn observe(command: &str, event: Value, timeout_ms: u64) {
    if command.trim().is_empty() {
        return;
    }
    let command = command.to_string();
    tokio::spawn(async move {
        let _ = run(&command, &event, timeout_ms).await;
    });
}

/// بوابة قبل الأداة. أمر فارغ = اسمح دون تشغيل أي شيء.
pub async fn gate(command: &str, event: &Value, timeout_ms: u64) -> Gate {
    if command.trim().is_empty() {
        return Gate::Allow;
    }
    match run(command, event, timeout_ms).await {
        Ok((0, _)) => Gate::Allow,
        Ok((code, text)) => Gate::Deny(if text.is_empty() { format!("blocked by pre_tool hook (exit {code})") } else { text }),
        Err(err) => Gate::Deny(format!("pre_tool hook {err}; the tool was not run")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn empty_hooks_do_nothing() {
        assert_eq!(gate("", &json!({}), 1000).await, Gate::Allow);
        assert_eq!(HookSettings::default().pre_tool, "", "off by default");
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn a_large_event_still_reaches_the_gate_and_a_deaf_hook_times_out() {
        let event = json!({ "tool": "write_file", "arguments": { "content": "x".repeat(400_000) } });
        assert_eq!(gate("grep -q write_file && exit 3", &event, 5000).await, Gate::Deny("blocked by pre_tool hook (exit 3)".into()));
        assert!(matches!(gate("sleep 3", &event, 300).await, Gate::Deny(reason) if reason.contains("timed out")));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn gate_follows_exit_code_and_fails_closed() {
        assert_eq!(gate("exit /b 0", &json!({"tool": "shell"}), 5000).await, Gate::Allow);
        assert_eq!(gate("echo no shell today& exit /b 2", &json!({"tool": "shell"}), 5000).await, Gate::Deny("no shell today".into()));
        // البوابة تستلم الحدث عبر stdin وفي متغير البيئة
        assert_eq!(gate("findstr /C:shell >nul && exit /b 3", &json!({"tool": "shell"}), 5000).await, Gate::Deny("blocked by pre_tool hook (exit 3)".into()));
        assert_eq!(gate("if defined NETRON_HOOK_EVENT exit /b 4", &json!({"tool": "x"}), 5000).await, Gate::Deny("blocked by pre_tool hook (exit 4)".into()));
        // مهلة: يُرفض بدل السماح
        match gate("ping -n 4 127.0.0.1 >nul", &json!({}), 300).await {
            Gate::Deny(reason) => assert!(reason.contains("timed out"), "{reason}"),
            Gate::Allow => panic!("timeout must fail closed"),
        }
    }
}
