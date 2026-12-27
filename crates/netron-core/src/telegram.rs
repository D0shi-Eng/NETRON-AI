/**
 * بوت تيليجرام بالاقتراع الطويل، مقيّد بقائمة معرفات.
 */
use serde_json::{json, Value};

/// رمز البوت جزء من الرابط، ورسالة reqwest تتضمن الرابط كاملاً: يُحذف قبل أن تصل للواجهة أو السجل.
fn net_error(err: reqwest::Error) -> String {
    err.without_url().to_string()
}

pub async fn get_me(token: &str) -> Result<String, String> {
    let url = format!("https://api.telegram.org/bot{token}/getMe");
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(8)).build().map_err(|err| err.to_string())?;
    let payload: Value = client.get(url).send().await.map_err(net_error)?.json().await.map_err(net_error)?;
    if payload["ok"] == true {
        Ok(payload["result"]["username"].as_str().unwrap_or("").to_string())
    } else {
        Err(payload["description"].as_str().unwrap_or("telegram failed").into())
    }
}

pub async fn send_message(token: &str, chat_id: i64, text: &str, approval_id: Option<&str>) -> Result<(), String> {
    let url = format!("https://api.telegram.org/bot{token}/sendMessage");
    let mut body = json!({ "chat_id": chat_id, "text": text.chars().take(3800).collect::<String>() });
    if let Some(id) = approval_id {
        body["reply_markup"] = json!({ "inline_keyboard": [[
            { "text": "Allow", "callback_data": format!("apr:allow:{id}") },
            { "text": "Deny", "callback_data": format!("apr:deny:{id}") }
        ]]});
    }
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build().map_err(|err| err.to_string())?;
    let response = client.post(url).json(&body).send().await.map_err(net_error)?;
    if response.status().is_success() { Ok(()) } else { Err(format!("HTTP {}", response.status())) }
}

#[derive(Debug)]
pub enum Update {
    Text { user_id: i64, chat_id: i64, text: String },
    Callback { user_id: i64, data: String },
}

pub async fn next_updates(token: &str, offset: i64) -> Result<(i64, Vec<Update>), String> {
    let url = format!("https://api.telegram.org/bot{token}/getUpdates?timeout=20&offset={offset}");
    started_at();
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build().map_err(|err| err.to_string())?;
    let payload: Value = client.get(url).send().await.map_err(net_error)?.json().await.map_err(net_error)?;
    if payload["ok"] != true {
        return Err(payload["description"].as_str().unwrap_or("getUpdates failed").into());
    }
    Ok(parse_updates(&payload, offset, started_at()))
}

/// لحظة بدء الاقتراع (ثوانٍ منذ 1970) بسماح دقيقة لفرق الساعات.
fn started_at() -> i64 {
    static START: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *START.get_or_init(|| chrono::Utc::now().timestamp() - 60)
}

/// يستخرج التحديثات. رسائل المجموعات تُتجاهل (الرد يذهب إلى المجموعة كلها فيراه غير المسموح لهم)،
/// وكذلك ما أُرسل قبل `since`: أمر قديم انتظر والتطبيق مغلق لا يُنفَّذ عند تشغيله.
fn parse_updates(payload: &Value, offset: i64, since: i64) -> (i64, Vec<Update>) {
    let mut next = offset;
    let mut updates = Vec::new();
    for item in payload["result"].as_array().into_iter().flatten() {
        if let Some(id) = item["update_id"].as_i64() {
            next = next.max(id + 1);
        }
        if let Some(message) = item.get("message").filter(|m| m["chat"]["type"] == "private" && m["date"].as_i64().is_some_and(|at| at >= since)) {
            if let (Some(user_id), Some(chat_id), Some(text)) = (
                message["from"]["id"].as_i64(),
                message["chat"]["id"].as_i64(),
                message["text"].as_str(),
            ) {
                updates.push(Update::Text { user_id, chat_id, text: text.to_string() });
            }
        }
        if let Some(query) = item.get("callback_query") {
            if let (Some(user_id), Some(data)) = (query["from"]["id"].as_i64(), query["data"].as_str()) {
                updates.push(Update::Callback { user_id, data: data.to_string() });
            }
        }
    }
    (next, updates)
}

pub fn parse_callback(data: &str) -> Option<(bool, String)> {
    let mut parts = data.split(':');
    if parts.next()? != "apr" { return None; }
    let allow = parts.next()? == "allow";
    let id = parts.next()?.to_string();
    if id.is_empty() { None } else { Some((allow, id)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn network_errors_never_contain_the_bot_token() {
        let err = reqwest::Client::new().get("http://127.0.0.1:1/bot123:secret-token/getMe").send().await.unwrap_err();
        assert!(err.to_string().contains("secret-token"), "the raw error is what leaks");
        let shown = net_error(err);
        assert!(!shown.contains("secret-token") && !shown.is_empty(), "{shown}");
    }

    #[test]
    fn only_fresh_private_messages_become_commands() {
        let message = |id: i64, kind: &str, date: i64| json!({ "update_id": id, "message": { "date": date, "text": "hi", "from": { "id": 7 }, "chat": { "id": 9, "type": kind } } });
        let payload = json!({ "ok": true, "result": [message(1, "private", 50), message(2, "supergroup", 200), message(3, "private", 200)] });
        let (next, updates) = parse_updates(&payload, 0, 100);
        assert_eq!(next, 4, "skipped updates are still acknowledged");
        assert!(matches!(updates.as_slice(), [Update::Text { user_id: 7, chat_id: 9, .. }]), "{updates:?}");
    }

    #[test]
    fn parses_approval_callbacks() {
        assert_eq!(parse_callback("apr:allow:apr_1").unwrap(), (true, "apr_1".into()));
        assert!(!parse_callback("apr:deny:apr_1").unwrap().0);
        assert!(parse_callback("nope").is_none());
    }
}
