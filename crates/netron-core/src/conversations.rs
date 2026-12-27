/**
 * مخزن المحادثات: كل محادثة لها عنوان ومشروع اختياري (مجلد عمل) وسجل رسائل.
 * متوافق مع الملف القديم `sessions.json` ({id, messages}).
 * قص السجل حسب ميزانية الأحرف (تصميم مستوحى من jcode، رخصة MIT): نحتفظ بالأحدث
 * ونبدأ دائماً من رسالة مستخدم حتى لا تبقى نتيجة أداة يتيمة.
 */
use crate::providers::ChatMessage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// محادثات المهام والروتينات تُنشأ تلقائياً فلها حد؛ محادثات المستخدم لا تُحذف إلا بأمره.
const MAX_AUTOMATED: usize = 100;
/// آخر تشغيلات تبقى لكل روتين.
const RUNS_PER_ROUTINE: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    /// ملخص الرسائل القديمة الخارجة عن ميزانية السياق (يُحدَّث على دفعات).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<crate::compaction::Summary>,
    /// من أنشأها: فارغ = المستخدم، «task» أو «routine:<id>» = تشغيل تلقائي (يُحذف أقدمه عند بلوغ الحد).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// المهارة المفعّلة في هذه المحادثة وحدها: None = المهارة العامة، نص فارغ = أُلغيت هنا.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
}

pub struct ConversationStore {
    path: PathBuf,
    /// الأحدث أولاً.
    items: Vec<Conversation>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// عنوان تلقائي من أول رسالة للمستخدم.
fn auto_title(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .find(|m| m.role == "user")
        .map(|m| {
            let line = m.content.lines().next().unwrap_or("").trim();
            let short: String = line.chars().take(60).collect();
            if line.chars().count() > 60 { format!("{short}…") } else { short }
        })
        .filter(|t| !t.is_empty())
        .unwrap_or_default()
}

impl ConversationStore {
    pub fn open(path: &Path) -> Self {
        let mut items: Vec<Conversation> = crate::fsx::load_list(path);
        for item in &mut items {
            if item.title.is_empty() {
                item.title = auto_title(&item.messages);
            }
            // ملفات أقدم من حقل النوع: تُعرف المحادثات التلقائية من عنوانها
            if item.kind.is_empty() {
                item.kind = if item.title.starts_with("Routine · ") { "routine:" } else if item.title.starts_with("Task · ") { "task" } else { "" }.into();
            }
        }
        items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Self { path: path.to_path_buf(), items }
    }

    pub fn save(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        // ذري: انقطاع التشغيل أثناء الحفظ كان يتلف كل المحادثات
        match serde_json::to_vec(&self.items) {
            Ok(bytes) => {
                if let Err(err) = crate::fsx::write_atomic(&self.path, &bytes) {
                    eprintln!("conversations: save failed: {err}");
                }
            }
            Err(err) => eprintln!("conversations: serialize failed: {err}"),
        }
    }

    pub fn get(&self, id: &str) -> Option<&Conversation> {
        self.items.iter().find(|c| c.id == id)
    }

    /// ينشئ محادثة فارغة (تظهر في القائمة فوراً).
    pub fn create(&mut self, project_id: Option<String>, title: &str) -> Conversation {
        self.create_kind(project_id, title, "")
    }

    /// مثل `create` مع نوع المحادثة (`kind`).
    pub fn create_kind(&mut self, project_id: Option<String>, title: &str, kind: &str) -> Conversation {
        let stamp = now();
        let item = Conversation {
            id: format!("ses_{}", &uuid::Uuid::new_v4().to_string()[..8]),
            title: title.trim().to_string(),
            project_id: project_id.filter(|p| !p.is_empty()),
            created_at: stamp.clone(),
            updated_at: stamp,
            messages: Vec::new(),
            summary: None,
            kind: kind.to_string(),
            skill: None,
        };
        self.items.insert(0, item.clone());
        self.evict();
        item
    }

    /// يحذف أقدم التشغيلات التلقائية فوق الحد. كان الحد مشتركاً، فروتين «كل دقيقة» يمحو كل محادثات المستخدم في ساعات.
    fn evict(&mut self) {
        let mut automated = 0;
        let mut runs: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        self.items.retain(|c| {
            if c.kind.is_empty() {
                return true;
            }
            automated += 1;
            let same = runs.entry(c.kind.clone()).or_default();
            *same += 1;
            automated <= MAX_AUTOMATED && (!c.kind.starts_with("routine") || *same <= RUNS_PER_ROUTINE)
        });
    }

    /// يعيد كل المحادثات إلى المهارة العامة. true إن تغيّر شيء.
    pub fn clear_skills(&mut self) -> bool {
        let mut changed = false;
        for item in self.items.iter_mut().filter(|c| c.skill.is_some()) {
            item.skill = None;
            changed = true;
        }
        changed
    }

    pub fn set_skill(&mut self, id: &str, skill: Option<String>) {
        if let Some(item) = self.items.iter_mut().find(|c| c.id == id) {
            item.skill = skill;
        }
    }

    /// يحفظ ملخص السياق لمحادثة (لا يغيّر ترتيبها ولا وقت تحديثها).
    pub fn set_summary(&mut self, id: &str, summary: crate::compaction::Summary) {
        if let Some(item) = self.items.iter_mut().find(|c| c.id == id) {
            item.summary = Some(summary);
        }
    }

    /// يضيف رسائل إلى آخر المحادثة كما هي الآن وينقلها لأعلى القائمة (ما سُجّل أثناء دورة طويلة يبقى).
    /// محادثة حذفها المستخدم أثناء الدورة لا تعود: يعيد false.
    pub fn extend(&mut self, id: &str, new: Vec<ChatMessage>) -> bool {
        let Some(index) = self.items.iter().position(|c| c.id == id) else { return false };
        let mut item = self.items.remove(index);
        item.messages.extend(new);
        item.updated_at = now();
        if item.title.is_empty() {
            item.title = auto_title(&item.messages);
        }
        self.items.insert(0, item);
        true
    }

    pub fn rename(&mut self, id: &str, title: &str) -> bool {
        let title = title.trim();
        match self.items.iter_mut().find(|c| c.id == id) {
            Some(item) if !title.is_empty() => {
                item.title = title.chars().take(80).collect();
                true
            }
            _ => false,
        }
    }

    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|c| c.id != id);
        before != self.items.len()
    }

    /// عند حذف مشروع: تبقى محادثاته لكن بلا مشروع (لا نحذف سجل المستخدم ضمنياً).
    pub fn detach_project(&mut self, project_id: &str) -> usize {
        let mut count = 0;
        for item in self.items.iter_mut().filter(|c| c.project_id.as_deref() == Some(project_id)) {
            item.project_id = None;
            count += 1;
        }
        count
    }

    /// رؤوس القائمة الجانبية (بلا الرسائل لخفة الواجهة).
    pub fn heads(&self) -> Vec<Value> {
        self.items
            .iter()
            .map(|c| json!({
                "id": c.id,
                "title": if c.title.is_empty() { "New conversation" } else { c.title.as_str() },
                "projectId": c.project_id,
                "count": c.messages.iter().filter(|m| m.role == "user" || m.role == "assistant").count(),
                "updatedAt": c.updated_at,
            }))
            .collect()
    }

    /// يضيف سطراً منطوقاً (Gemini Live) لمحادثة: الجمل المتتالية من المتحدث نفسه تُدمج في رسالة واحدة
    /// حتى يبقى السجل «سؤال ← رد» لا عشرات الأسطر. محادثة حُذفت أثناء الجلسة لا يُعاد إنشاؤها.
    pub fn append(&mut self, id: &str, role: &str, text: &str) {
        let text = text.trim();
        let Some(index) = self.items.iter().position(|c| c.id == id).filter(|_| !text.is_empty()) else { return };
        let mut item = self.items.remove(index);
        match item.messages.last_mut() {
            Some(last) if last.role == role && last.tool_calls.is_empty() => {
                last.content.push(' ');
                last.content.push_str(text);
            }
            _ => item.messages.push(ChatMessage { images: Vec::new(), role: role.into(), content: text.into(), tool_calls: Vec::new(), tool_call_id: None }),
        }
        item.updated_at = now();
        if item.title.is_empty() {
            item.title = auto_title(&item.messages);
        }
        self.items.insert(0, item);
    }

    /// رسائل العرض فقط (المستخدم والمساعد).
    pub fn transcript(&self, id: &str) -> Vec<Value> {
        self.get(id)
            .map(|c| {
                c.messages
                    .iter()
                    .filter(|m| (m.role == "user" || m.role == "assistant") && !m.content.trim().is_empty())
                    .map(|m| json!({ "role": m.role, "content": m.content }))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// يقص السجل ليدخل ميزانية الأحرف: يحتفظ بالأحدث ويبدأ من رسالة مستخدم.
pub fn fit_history(history: &[ChatMessage], budget_chars: usize) -> Vec<ChatMessage> {
    let mut used = 0usize;
    let mut start = history.len();
    for (index, message) in history.iter().enumerate().rev() {
        let size = message.content.chars().count() + message.tool_calls.len() * 200;
        if used + size > budget_chars {
            break;
        }
        used += size;
        start = index;
    }
    // لا نبدأ بنتيجة أداة أو رد مساعد مقطوع عن سؤاله
    while start < history.len() && history[start].role != "user" {
        start += 1;
    }
    history[start..].to_vec()
}

/// مثل `fit_history` لكن بميزانية رموز مقدَّرة (تراعي كثافة العربية): أحدث الرسائل التي تتسع،
/// بدءاً من رسالة مستخدم دائماً.
pub fn fit_history_tokens(history: &[ChatMessage], budget_tokens: usize) -> Vec<ChatMessage> {
    let mut used = 0usize;
    let mut start = history.len();
    for (index, message) in history.iter().enumerate().rev() {
        let size = crate::compaction::message_tokens(message);
        if used + size > budget_tokens {
            break;
        }
        used += size;
        start = index;
    }
    while start < history.len() && history[start].role != "user" {
        start += 1;
    }
    history[start..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: &str, content: &str) -> ChatMessage {
        ChatMessage { images: Vec::new(), role: role.into(), content: content.into(), tool_calls: Vec::new(), tool_call_id: None }
    }

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("netron-conv-{}.json", uuid::Uuid::new_v4()))
    }

    /// مهمة طويلة تنتهي في محادثة سجّل فيها الصوت الحي كلاماً أثناء تنفيذها: لا يُمحى شيء.
    #[test]
    fn extend_keeps_lines_added_while_a_turn_was_running() {
        let mut store = ConversationStore::open(&temp());
        let id = store.create(None, "").id;
        store.append(&id, "user", "افتح المجلد");
        // أثناء المهمة: الصوت الحي يسجل حواراً جديداً
        store.append(&id, "assistant", "جارٍ التنفيذ");
        assert!(store.extend(&id, vec![msg("user", "task"), msg("assistant", "done")]));
        let contents: Vec<String> = store.get(&id).unwrap().messages.iter().map(|m| m.content.clone()).collect();
        assert_eq!(contents, ["افتح المجلد", "جارٍ التنفيذ", "task", "done"]);
    }

    #[test]
    fn create_record_rename_delete_and_reload() {
        let path = temp();
        let mut store = ConversationStore::open(&path);
        let a = store.create(Some("wsp_1".into()), "");
        store.extend(&a.id, vec![msg("user", "افحص المشروع"), msg("assistant", "تم")]);
        let head = &store.heads()[0];
        assert_eq!(head["title"], "افحص المشروع");
        assert_eq!(head["projectId"], "wsp_1", "project survives recording");
        assert_eq!(head["count"], 2);
        assert!(store.rename(&a.id, "Audit"));
        store.save();
        let again = ConversationStore::open(&path);
        assert_eq!(again.get(&a.id).unwrap().title, "Audit");
        let mut again = again;
        assert!(again.delete(&a.id));
        assert!(again.heads().is_empty());
        let _ = std::fs::remove_file(path);
    }

    /// حذف محادثة أثناء دورة جارية نهائي: نهاية الدورة لا تعيدها.
    #[test]
    fn a_deleted_conversation_is_not_recreated() {
        let mut store = ConversationStore::open(&temp());
        let id = store.create(None, "").id;
        store.delete(&id);
        assert!(!store.extend(&id, vec![msg("assistant", "late")]));
        store.append(&id, "assistant", "late");
        assert!(store.heads().is_empty());
    }

    /// التشغيلات التلقائية محدودة ولا تزيح محادثات المستخدم.
    #[test]
    fn automated_runs_never_push_out_user_conversations() {
        let mut store = ConversationStore::open(&temp());
        let mine: Vec<String> = (0..250).map(|i| store.create(None, &format!("chat {i}")).id).collect();
        for i in 0..300 {
            store.create_kind(None, "Routine · ping", "routine:r1");
            store.create_kind(None, &format!("Task · {i}"), "task");
        }
        assert!(mine.iter().all(|id| store.get(id).is_some()));
        assert_eq!(store.items.iter().filter(|c| c.kind == "routine:r1").count(), RUNS_PER_ROUTINE);
        assert!(store.items.iter().filter(|c| !c.kind.is_empty()).count() <= MAX_AUTOMATED);
    }

    #[test]
    fn reads_the_old_sessions_format() {
        let path = temp();
        std::fs::write(&path, r#"[{"id":"ses_old","messages":[{"role":"user","content":"hello there"}]}]"#).unwrap();
        let store = ConversationStore::open(&path);
        assert_eq!(store.heads()[0]["title"], "hello there");
        assert_eq!(store.heads()[0]["projectId"], Value::Null);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn deleting_a_project_keeps_its_conversations() {
        let mut store = ConversationStore::open(&temp());
        store.create(Some("p".into()), "x");
        assert_eq!(store.detach_project("p"), 1);
        assert_eq!(store.heads()[0]["projectId"], Value::Null);
    }

    #[test]
    fn history_is_trimmed_from_a_user_turn() {
        let history = vec![msg("user", "aaaa"), msg("assistant", "bbbb"), msg("tool", "cccc"), msg("user", "dd"), msg("assistant", "ee")];
        let fit = fit_history(&history, 10);
        assert_eq!(fit.first().unwrap().content, "dd");
        assert_eq!(fit.len(), 2);
        assert_eq!(fit_history(&history, 10_000).len(), 5);
    }

    #[test]
    fn live_lines_merge_by_speaker_into_question_and_answer() {
        let path = std::env::temp_dir().join(format!("netron-live-conv-{}.json", uuid::Uuid::new_v4()));
        let mut store = ConversationStore::open(&path);
        let id = store.create(None, "").id;
        store.append(&id, "user", "كم الساعة؟");
        store.append(&id, "assistant", "الساعة الثالثة.");
        store.append(&id, "assistant", "هل تريد شيئاً آخر؟");
        store.append(&id, "user", "  ");
        let c = store.get(&id).unwrap();
        assert_eq!(c.messages.len(), 2);
        assert_eq!(c.messages[1].content, "الساعة الثالثة. هل تريد شيئاً آخر؟");
        assert!(!c.title.is_empty());
    }

    #[test]
    fn token_fit_counts_arabic_as_denser_and_starts_at_a_user_turn() {
        // كل رسالة عربية من 200 حرف ≈ 104 رمز؛ ميزانية 220 تتسع لرسالتين
        let ar = "م".repeat(200);
        let history = vec![msg("user", &ar), msg("assistant", &ar), msg("user", &ar), msg("assistant", &ar)];
        let fit = fit_history_tokens(&history, 220);
        assert_eq!(fit.len(), 2);
        assert_eq!(fit[0].role, "user");
        // نفس الطول لاتينياً ≈ 54 رمز: الأربع تتسع
        let en = "a".repeat(200);
        let history: Vec<_> = ["user", "assistant", "user", "assistant"].iter().map(|r| msg(r, &en)).collect();
        assert_eq!(fit_history_tokens(&history, 220).len(), 4);
        assert!(fit_history_tokens(&history, 0).is_empty());
    }
}
