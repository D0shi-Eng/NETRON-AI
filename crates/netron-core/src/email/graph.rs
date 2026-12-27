//! بريد Outlook.com / Microsoft 365 عبر Microsoft Graph.
//! Outlook الجديد لا يقدّم واجهة COM، وIMAP بكلمة مرور مُلغى لحسابات مايكروسوفت،
//! فالطريق الرسمي: تسجيل دخول برمز الجهاز (OAuth 2.0 device code) بصلاحيتي القراءة والإرسال (Mail.Read وMail.Send).
//! معرّف التطبيق (client id) من تسجيل تطبيق مجاني في Azure يملكه المستخدم.

use serde_json::Value;

use super::Message;

const AUTHORITY: &str = "https://login.microsoftonline.com/common/oauth2/v2.0";
/// Mail.Send: الإرسال الفعلي (كان البريد مسودة فقط فاستحال «أرسل له»). الحسابات القديمة تُعاد ربطها مرة.
pub const SCOPES: &str = "offline_access User.Read Mail.Read Mail.Send";

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub message: String,
    pub interval: u64,
    pub expires_in: u64,
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build().unwrap_or_default()
}

fn oauth_error(body: &Value) -> String {
    body["error_description"].as_str().or(body["error"].as_str()).unwrap_or("unknown error").lines().next().unwrap_or("").to_string()
}

pub async fn start_device_code(client_id: &str) -> Result<DeviceCode, String> {
    let body: Value = client()
        .post(format!("{AUTHORITY}/devicecode"))
        .form(&[("client_id", client_id), ("scope", SCOPES)])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if body["device_code"].is_null() {
        return Err(format!("Microsoft sign-in could not start: {}", oauth_error(&body)));
    }
    Ok(DeviceCode {
        device_code: body["device_code"].as_str().unwrap_or("").into(),
        user_code: body["user_code"].as_str().unwrap_or("").into(),
        verification_uri: body["verification_uri"].as_str().unwrap_or("https://microsoft.com/devicelogin").into(),
        message: body["message"].as_str().unwrap_or("").into(),
        interval: body["interval"].as_u64().unwrap_or(5).max(1),
        expires_in: body["expires_in"].as_u64().unwrap_or(900),
    })
}

/// نتيجة محاولة استلام الرمز.
pub enum Poll {
    Pending,
    Done { refresh_token: String, access_token: String },
}

pub async fn poll_token(client_id: &str, device_code: &str) -> Result<Poll, String> {
    let body: Value = client()
        .post(format!("{AUTHORITY}/token"))
        .form(&[("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", client_id), ("device_code", device_code)])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    match body["error"].as_str() {
        Some("authorization_pending") | Some("slow_down") => Ok(Poll::Pending),
        Some(_) => Err(format!("Microsoft sign-in failed: {}", oauth_error(&body))),
        None => Ok(Poll::Done {
            refresh_token: body["refresh_token"].as_str().unwrap_or("").into(),
            access_token: body["access_token"].as_str().unwrap_or("").into(),
        }),
    }
}

/// رمز وصول جديد من رمز التحديث. يعيد (وصول، تحديث جديد إن أُعطي).
pub async fn refresh(client_id: &str, refresh_token: &str) -> Result<(String, Option<String>), String> {
    let body: Value = client()
        .post(format!("{AUTHORITY}/token"))
        .form(&[("grant_type", "refresh_token"), ("client_id", client_id), ("refresh_token", refresh_token), ("scope", SCOPES)])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let access = body["access_token"].as_str().ok_or_else(|| format!("Microsoft sign-in expired, connect the account again: {}", oauth_error(&body)))?;
    Ok((access.to_string(), body["refresh_token"].as_str().map(String::from)))
}

pub async fn me(access: &str) -> Result<String, String> {
    let body: Value = client().get("https://graph.microsoft.com/v1.0/me").bearer_auth(access).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    body["mail"].as_str().or(body["userPrincipalName"].as_str()).map(String::from).ok_or_else(|| "Could not read the Microsoft account address.".into())
}

fn to_message(item: &Value, full: bool) -> Message {
    let from = &item["from"]["emailAddress"];
    let name = from["name"].as_str().unwrap_or("");
    let address = from["address"].as_str().unwrap_or("");
    let text = if full {
        let content = item["body"]["content"].as_str().unwrap_or("");
        if item["body"]["contentType"].as_str() == Some("html") { super::mime::html_to_text(content) } else { content.trim().to_string() }
    } else {
        item["bodyPreview"].as_str().unwrap_or("").to_string()
    };
    Message {
        id: item["id"].as_str().unwrap_or("").into(),
        from: if name.is_empty() { address.into() } else { format!("{name} <{address}>") },
        subject: item["subject"].as_str().unwrap_or("").into(),
        date: item["receivedDateTime"].as_str().unwrap_or("").into(),
        unread: item["isRead"].as_bool() == Some(false),
        text,
    }
}

/// رابط قائمة الوارد (الأحدث أولاً).
pub fn list_url(limit: usize, unread_only: bool, query: Option<&str>) -> String {
    let top = limit.clamp(1, 25);
    let select = "$select=id,subject,from,receivedDateTime,isRead,bodyPreview";
    match query {
        // $search لا يقبل $orderby في Graph
        Some(q) if !q.trim().is_empty() => format!("https://graph.microsoft.com/v1.0/me/messages?$top={top}&{select}&$search={}", urlencoding::encode(&format!("\"{}\"", q.trim().replace('"', "")))),
        _ if unread_only => format!("https://graph.microsoft.com/v1.0/me/mailFolders/inbox/messages?$top={top}&{select}&$filter=isRead%20eq%20false&$orderby=receivedDateTime%20desc"),
        _ => format!("https://graph.microsoft.com/v1.0/me/mailFolders/inbox/messages?$top={top}&{select}&$orderby=receivedDateTime%20desc"),
    }
}

async fn get(access: &str, url: &str) -> Result<Value, String> {
    let response = client().get(url).bearer_auth(access).header("Prefer", "outlook.body-content-type=\"text\"").send().await.map_err(|e| e.to_string())?;
    let status = response.status();
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("Microsoft Graph {status}: {}", body["error"]["message"].as_str().unwrap_or("request failed")));
    }
    Ok(body)
}

pub async fn list(access: &str, limit: usize, unread_only: bool, query: Option<&str>) -> Result<Vec<Message>, String> {
    let body = get(access, &list_url(limit, unread_only, query)).await?;
    Ok(body["value"].as_array().map(|items| items.iter().map(|i| to_message(i, false)).collect()).unwrap_or_default())
}

/// جسم طلب sendMail: نص عادي، مستلم أو أكثر (مفصولة بفاصلة أو فاصلة منقوطة)، ويُحفظ في «المرسل».
pub fn send_body(to: &str, subject: &str, body: &str) -> Value {
    let recipients: Vec<Value> = to
        .split([',', ';'])
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(|a| serde_json::json!({ "emailAddress": { "address": a } }))
        .collect();
    serde_json::json!({
        "message": {
            "subject": subject,
            "body": { "contentType": "Text", "content": body },
            "toRecipients": recipients
        },
        "saveToSentItems": true
    })
}

/// يرسل فعلاً. Graph يعيد 202 Accepted بلا جسم عند النجاح.
pub async fn send(access: &str, to: &str, subject: &str, body: &str) -> Result<(), String> {
    let response = client()
        .post("https://graph.microsoft.com/v1.0/me/sendMail")
        .bearer_auth(access)
        .json(&send_body(to, subject, body))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let detail: Value = response.json().await.unwrap_or(Value::Null);
    let message = detail["error"]["message"].as_str().unwrap_or("request failed");
    if status.as_u16() == 403 {
        return Err(format!("Microsoft Graph 403: this account was connected without send permission ({message}). Reconnect it once in Extensions → Outlook Mail to allow sending."));
    }
    Err(format!("Microsoft Graph {status}: {message}"))
}

pub async fn read(access: &str, id: &str) -> Result<Message, String> {
    let url = format!("https://graph.microsoft.com/v1.0/me/messages/{}?$select=id,subject,from,receivedDateTime,isRead,body", urlencoding::encode(id));
    Ok(to_message(&get(access, &url).await?, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_body_has_every_recipient_subject_and_plain_text() {
        let b = send_body("a@b.com; c@d.com,", "السلام عليكم", "السلام عليكم");
        assert_eq!(b["message"]["toRecipients"].as_array().unwrap().len(), 2);
        assert_eq!(b["message"]["toRecipients"][1]["emailAddress"]["address"], "c@d.com");
        assert_eq!(b["message"]["subject"], "السلام عليكم");
        assert_eq!(b["message"]["body"]["contentType"], "Text");
        assert_eq!(b["saveToSentItems"], true);
        assert!(SCOPES.contains("Mail.Send"));
    }

    #[test]
    fn list_urls_are_read_only_inbox_queries() {
        assert!(list_url(5, true, None).contains("isRead%20eq%20false"));
        assert!(list_url(99, false, None).contains("$top=25"));
        let search = list_url(5, false, Some("فاتورة"));
        assert!(search.contains("$search=") && !search.contains("$orderby"));
    }

    #[test]
    fn graph_items_become_messages() {
        let item = serde_json::json!({"id":"AAM","subject":"Invoice","isRead":false,"receivedDateTime":"2026-11-19T08:00:00Z",
            "from":{"emailAddress":{"name":"Bank","address":"no-reply@bank.sa"}},"bodyPreview":"Your invoice","body":{"contentType":"html","content":"<p>Total <b>5</b></p>"}});
        let short = to_message(&item, false);
        assert_eq!((short.from.as_str(), short.unread, short.text.as_str()), ("Bank <no-reply@bank.sa>", true, "Your invoice"));
        assert_eq!(to_message(&item, true).text, "Total 5");
    }
}
