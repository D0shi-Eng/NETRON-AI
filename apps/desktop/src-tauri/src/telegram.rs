//! بوت تيليجرام: محادثات خاصة من معرفات مسموحة فقط، محادثة نترون واحدة لكل مستخدم،
//! وبطاقات الموافقة تصل إلى المستخدم الذي بدأ المهمة بأزرار سماح/رفض.

use netron_core::telegram::{next_updates, parse_callback, send_message, Update};
use netron_core::Runtime;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// حد رسالة تيليجرام في النواة 3800 حرف: ما فوقه يُقسَّم ولا يُقص بصمت.
const PART_CHARS: usize = 3_500;
/// موافقة أطول من هذا لا تُعرض كاملة في الهاتف: تُراجع على الحاسوب ولا تُرسل لها أزرار.
const MAX_APPROVAL_PARTS: usize = 4;
/// رد أسرع من هذا على أول طلب بعد التفعيل = رسائل تراكمت وهو معطّل، لا رسالة وصلت الآن.
const BACKLOG_REPLY: Duration = Duration::from_secs(2);

/// حالة البوت المشتركة بين المحادثات الجارية.
struct Bot {
    app: AppHandle,
    runtime: Arc<Runtime>,
    /// معرّف المحادثة لكل مستخدم (يُحفظ حتى تستمر بعد إعادة التشغيل).
    sessions: Mutex<HashMap<i64, String>>,
    store: PathBuf,
    /// الموافقات المرسلة: لا يقرر إلا من أُرسلت إليه.
    cards: Mutex<HashMap<String, i64>>,
    /// دور واحد في كل محادثة: الرسالة الثانية تنتظر الأولى ولا تتداخل معها.
    turns: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
}

fn guard<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// محادثة خاصة من معرف مسموح: في تيليجرام معرف المحادثة الخاصة هو معرف المستخدم نفسه.
fn may_talk(user_id: i64, chat_id: i64, allowed: &[i64]) -> bool {
    user_id == chat_id && allowed.contains(&user_id)
}

/// يقسم النص الطويل عند حدود الأسطر ما أمكن.
fn parts(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest: Vec<char> = text.chars().collect();
    while rest.len() > PART_CHARS {
        let cut = rest[..PART_CHARS].iter().rposition(|c| *c == '\n').filter(|at| *at > PART_CHARS / 2).map_or(PART_CHARS, |at| at + 1);
        let tail = rest.split_off(cut);
        out.push(rest.iter().collect());
        rest = tail;
    }
    if !rest.is_empty() {
        out.push(rest.into_iter().collect());
    }
    out
}

pub async fn run(app: AppHandle, runtime: Arc<Runtime>) {
    let store = runtime.home.join("telegram-chats.json");
    let sessions = std::fs::read_to_string(&store).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let bot = Arc::new(Bot { app, runtime, sessions: Mutex::new(sessions), store, cards: Mutex::default(), turns: Mutex::default() });
    // رسائل ما قبل التشغيل تستبعدها النواة بتاريخها؛ None = عاد البوت للعمل بعد تعطيله أثناء التشغيل
    let mut offset: Option<i64> = Some(0);
    loop {
        if !bot.runtime.settings().await.integrations.telegram_enabled {
            offset = None;
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        }
        let Some(token) = bot.runtime.telegram_token().await else {
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        };
        // ‎-1 يعيد آخر رسالة فقط ويُسقط ما قبلها: أمر أُرسل والبوت معطّل لا يُنفَّذ عند تفعيله
        let asked = Instant::now();
        match next_updates(&token, offset.unwrap_or(-1)).await {
            Ok((next, updates)) => {
                let backlog = offset.is_none() && asked.elapsed() < BACKLOG_REPLY;
                offset = Some(next.max(0));
                if !backlog {
                    for update in updates {
                        bot.clone().handle(&token, update).await;
                    }
                }
            }
            Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
        }
    }
}

impl Bot {
    /// لا ينتظر المحادثة: الحلقة تبقى تقرأ ضغطات الموافقة التي تنتظرها المهمة نفسها.
    async fn handle(self: Arc<Self>, token: &str, update: Update) {
        // القائمة تُقرأ لحظة الرسالة: من أُزيل منها يتوقف وصوله فوراً
        let allowed = self.runtime.settings().await.integrations.telegram_allowed_user_ids;
        match update {
            Update::Callback { user_id, data } => {
                let Some((allow, id)) = parse_callback(&data).filter(|_| allowed.contains(&user_id)) else { return };
                let mine = {
                    let mut cards = guard(&self.cards);
                    let mine = cards.get(&id) == Some(&user_id);
                    if mine {
                        cards.remove(&id);
                    }
                    mine
                };
                let answer = match mine && self.runtime.resolve(&id, allow).await {
                    true if allow => "Allowed.",
                    true => "Denied.",
                    false => "This request is no longer waiting.",
                };
                // البطاقة نفسها معروضة في التطبيق: تُزال منه بعد القرار من الهاتف
                let _ = self.app.emit("agent", serde_json::json!({ "type": "approval_expired", "id": id }));
                let _ = send_message(token, user_id, answer, None).await;
            }
            Update::Text { user_id, chat_id, text } if may_talk(user_id, chat_id, &allowed) => {
                let token = token.to_string();
                tauri::async_runtime::spawn(async move { self.chat(&token, chat_id, &text).await });
            }
            // مجموعة أو مستخدم غير مسموح: رفض في الخاص فقط، وصمت في المجموعات
            Update::Text { user_id, chat_id, .. } if user_id == chat_id => {
                let _ = send_message(token, chat_id, "NETRON refuses this account.", None).await;
            }
            Update::Text { .. } => {}
        }
    }

    async fn chat(self: Arc<Self>, token: &str, chat_id: i64, text: &str) {
        let request = format!("telegram:{chat_id}");
        // الانتظار داخل العمل المسجَّل: الإيقاف الطارئ يلغي الرسائل المنتظرة أيضاً
        let reply = self.runtime.track(&request, self.clone().answer(token, chat_id, text)).await.unwrap_or_else(|| "Stopped by the user.".into());
        for part in parts(&reply) {
            let _ = send_message(token, chat_id, &part, None).await;
        }
    }

    async fn answer(self: Arc<Self>, token: &str, chat_id: i64, text: &str) -> String {
        let turn = guard(&self.turns).entry(chat_id).or_default().clone();
        let _turn = turn.lock().await;
        let known = guard(&self.sessions).get(&chat_id).cloned();
        let session = match known {
            Some(id) => Some(id),
            None => self.runtime.conversation_new(None, "Telegram").await["id"].as_str().map(String::from),
        };
        let (bot, card_token) = (self.clone(), token.to_string());
        self.runtime.chat(text, session, move |event| bot.forward(&card_token, chat_id, event)).await
    }

    /// أحداث الدورة: الموافقات إلى الهاتف والتطبيق معاً، ومعرّف المحادثة يُحفظ.
    fn forward(self: &Arc<Self>, token: &str, chat_id: i64, event: Value) {
        match event["type"].as_str().unwrap_or("") {
            "session" => {
                if let Some(id) = event["sessionId"].as_str() {
                    self.remember(chat_id, id);
                }
            }
            "approval" => {
                let _ = self.app.emit("agent", event.clone());
                let (bot, token) = (self.clone(), token.to_string());
                tauri::async_runtime::spawn(async move { bot.send_card(&token, chat_id, &event).await });
            }
            "approval_expired" | "changed" => {
                if let Some(id) = event["id"].as_str() {
                    guard(&self.cards).remove(id);
                }
                let _ = self.app.emit("agent", event);
            }
            _ => {}
        }
    }

    fn remember(&self, chat_id: i64, session: &str) {
        let mut sessions = guard(&self.sessions);
        if sessions.get(&chat_id).map(String::as_str) != Some(session) {
            sessions.insert(chat_id, session.to_string());
            if let Ok(text) = serde_json::to_string(&*sessions) {
                let _ = std::fs::write(&self.store, text);
            }
        }
    }

    /// النص الكامل يُعرض قبل الأزرار: لا موافقة على ما لم يُرَ.
    async fn send_card(&self, token: &str, chat_id: i64, event: &Value) {
        let field = |name: &str| event[name].as_str().unwrap_or("").to_string();
        let id = field("id");
        let detail = if field("detail").is_empty() { field("summary") } else { field("detail") };
        let body = parts(&format!("NETRON asks for permission\n{} · {}\n\n{detail}", field("tool"), field("risk")));
        // «blocked» إعلام لا طلب
        if id == "blocked" || body.len() > MAX_APPROVAL_PARTS {
            let note = if id == "blocked" { "NETRON's strict mode blocked an action." } else { "NETRON asks for permission, but the request is too long to show here. Review it on the computer." };
            let _ = send_message(token, chat_id, note, None).await;
            return;
        }
        guard(&self.cards).insert(id.clone(), chat_id);
        let last = body.len().saturating_sub(1);
        for (i, part) in body.iter().enumerate() {
            // جزء لم يصل = لا أزرار لما لم يُعرض كاملاً
            if send_message(token, chat_id, part, (i == last).then_some(id.as_str())).await.is_err() {
                guard(&self.cards).remove(&id);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_chats_of_allowed_users_may_talk() {
        assert!(may_talk(42, 42, &[42]));
        assert!(!may_talk(42, -100, &[42]), "an allowed user in a group is not a private chat");
        assert!(!may_talk(7, 7, &[42]));
        assert!(!may_talk(7, 7, &[]));
    }

    #[test]
    fn long_text_is_split_without_losing_a_character() {
        let text = "سطر من النص\n".repeat(1_000);
        let split = parts(&text);
        assert!(split.len() > 1 && split.iter().all(|p| p.chars().count() <= PART_CHARS));
        assert_eq!(split.concat(), text);
        assert_eq!(parts("x".repeat(PART_CHARS * 2).as_str()).len(), 2);
        assert!(parts("").is_empty());
    }
}
