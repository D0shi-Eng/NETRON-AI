//! ربط حسابات البريد من الواجهة (صفحة الإضافات).

use serde_json::{json, Value};

use super::Runtime;
use crate::email;

impl Runtime {
    pub fn email_accounts(&self) -> Value {
        json!(email::accounts(&self.home))
    }

    pub async fn email_add_imap(&self, address: &str, host: &str, port: u16, password: &str) -> Result<Value, String> {
        email::add_imap(&self.home, address, host, port, password).await.map(|a| json!(a))
    }

    pub async fn email_ms_start(&self, client_id: &str) -> Result<Value, String> {
        if client_id.trim().len() < 8 {
            return Err("Paste the Application (client) ID from your Azure app registration.".into());
        }
        email::graph::start_device_code(client_id.trim()).await.map(|c| json!(c))
    }

    pub async fn email_ms_finish(&self, client_id: &str, code: Value) -> Result<Value, String> {
        let code = email::graph::DeviceCode {
            device_code: code["deviceCode"].as_str().unwrap_or("").into(),
            user_code: code["userCode"].as_str().unwrap_or("").into(),
            verification_uri: code["verificationUri"].as_str().unwrap_or("").into(),
            message: String::new(),
            interval: code["interval"].as_u64().unwrap_or(5),
            expires_in: code["expiresIn"].as_u64().unwrap_or(900),
        };
        email::finish_microsoft(&self.home, client_id, &code).await.map(|a| json!(a))
    }

    pub fn email_remove(&self, id: &str) -> Result<(), String> {
        email::remove(&self.home, id)
    }

    /// زر «اختبار» في الواجهة: آخر 3 رسائل من الحساب.
    pub async fn email_test(&self, id: &str) -> Result<Value, String> {
        let results = email::list(&self.home, Some(id), 3, false, None).await?;
        let (_, result) = results.into_iter().next().ok_or("No account.")?;
        result.map(|m| json!(m.iter().map(|x| json!({ "subject": x.subject, "from": x.from, "date": x.date })).collect::<Vec<_>>()))
    }
}
