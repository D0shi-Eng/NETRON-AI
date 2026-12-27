/**
 * تنفيذ المهام والروتينات فعلياً عبر وكيل نترون.
 * المهمة: todo → doing → done (نجاح) أو blocked (فشل) مع تقرير الوكيل الحقيقي ومحادثة التنفيذ.
 * الروتين: عند حلول موعده يُنفَّذ أمره في محادثة خاصة ويُنشر الناتج إشعاراً. لا نتيجة مختلقة.
 */
use super::Runtime;
use crate::desk::Routine;
use crate::tasks::TaskItem;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// المهام والروتينات قيد التنفيذ (لا تُشغَّل واحدة مرتين).
#[derive(Default)]
pub(super) struct RunningSet(Mutex<HashSet<String>>);

impl RunningSet {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn contains(&self, key: &str) -> bool {
        self.lock().contains(key)
    }

    /// يحجز المفتاح حتى يُسقط الحارس، فلا تبقى مهمة «قيد التنفيذ» بعد إيقاف أو انهيار.
    fn claim(&self, key: &str) -> Option<Claim<'_>> {
        self.lock().insert(key.to_string()).then(|| Claim { set: self, key: key.to_string() })
    }
}

struct Claim<'a> {
    set: &'a RunningSet,
    key: String,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.set.lock().remove(&self.key);
    }
}

/// نتيجة ما أوقفه المستخدم.
const STOPPED_BY_USER: &str = "Stopped by the user.";

/// نتيجة دورة وكيل واحدة: النص النهائي وهل نجحت فعلاً.
struct Outcome {
    text: String,
    ok: bool,
}

/// ما رصدته الدورة من أحداث الوكيل (كان علمين منفصلين يضيعان رسالة الخطأ).
#[derive(Debug, Default, Clone)]
struct Signals {
    /// الرد جاء من «ردود دون نموذج»: لا مزوّد متصل.
    offline: bool,
    /// أول خطأ أبلغ عنه المزوّد أو الحلقة.
    error: Option<String>,
    /// عدد الأدوات «الفعلية» التي نجحت (لا todo/notify/skill): دليل أن شيئاً أُنجز حقاً.
    work: u32,
    /// أوقفها المستخدم.
    stopped: bool,
    /// نفدت خطواتها أو قُطع ردها قبل أن تنتهي.
    ran_out: bool,
}

/// القرار الوحيد لنتيجة الدورة: غير متصل ← خطأ بلا نص ← بلا تقرير ← محجوبة/منجزة حسب سطر STATUS.
fn judge(signals: &Signals, raw: &str) -> Outcome {
    if signals.offline {
        return Outcome { text: "No AI model is connected, so the task was not executed. Connect a provider in Models.".into(), ok: false };
    }
    if signals.stopped {
        return Outcome { text: STOPPED_BY_USER.into(), ok: false };
    }
    // «…» هو بديل الرد الفارغ في حلقة الوكيل، ليس تقريراً
    let raw = if raw.trim() == "…" { "" } else { raw };
    let (text, status) = read_status(raw);
    if text.trim().is_empty() {
        let text = match &signals.error {
            Some(error) => format!("The model failed before reporting, so this task was not completed: {}", error.chars().take(400).collect::<String>()),
            None => "NETRON stopped without a report, so this task was not completed. Open the conversation to see the steps it took.".into(),
        };
        return Outcome { text, ok: false };
    }
    // لا «منجزة» بلا دليل: المهمة تتطلب فعلاً (نماذج تعلن الإنجاز بلا أي أداة)
    if signals.work == 0 && status != Some(false) {
        return Outcome {
            text: format!("{text}\n\n[NETRON] Not marked done: no tool actually ran for this task, so nothing proves it was completed."),
            ok: false,
        };
    }
    // بلوغ الحد ليس إكمالاً مهما قال التقرير
    if signals.ran_out {
        return Outcome { text: format!("{text}\n\n[NETRON] Not marked done: the work stopped at its limit before it was finished. Run the task again to continue."), ok: false };
    }
    Outcome { ok: signals.error.is_none() && status != Some(false), text }
}

/// تعليمات تنفيذ مهمة: إنجاز كامل ثم تقرير صادق.
/// تعليمات الاستئناف: أكمل من حيث توقفت ولا تكرر ما نُفّذ (أي تكرار لفعل = فعل مرتين).
pub fn task_resume_goal(title: &str) -> String {
    format!(
        "[RESUME] NETRON was closed while you were working on this task: {title}\n\
Read what you already did above in this conversation. Do NOT repeat actions that already succeeded (running them again would do them twice). \
The action in progress when NETRON closed may have taken effect without a recorded result: check its real state first, and if it cannot be checked (a sent message, a payment), do not redo it; report that instead. Continue from the first unfinished step, verify the result, and finish with the same report format and a STATUS line."
    )
}

/// المهام المنقطعة التي تُستأنف عند الإقلاع.
impl crate::runtime::Runtime {
    pub async fn resumable_tasks(&self) -> Vec<String> {
        self.tasks.lock().await.resumable().into_iter().map(|t| t.id).collect()
    }
}

pub fn task_goal(title: &str) -> String {
    format!(
        "Carry out this task completely now, using your tools as needed. When finished, report the real outcome in a few sentences \
(what you did, what you found, files or links produced). Before reporting, verify your work: read back every file you created or changed and check it against the facts you gathered. If you cannot finish it, say exactly what blocked you. Do not ask for confirmation unless the task is irreversible. \
Write the whole report in the language the Task line is written in (Arabic task = Arabic report), not in the language of these instructions.\n\
End your report with one final line: `STATUS: DONE` if the task is really complete, or `STATUS: BLOCKED` if it is not.\nTask: {title}"
    )
}

/// التعليمات المغلِّفة إنجليزية: بلا هذه القاعدة تعود مهمة عربية بتقرير إنجليزي.
#[cfg(test)]
#[test]
fn task_goal_pins_the_report_language_to_the_task() {
    assert!(task_goal("احذف المجلد").contains("language the Task line is written in"));
}

/// يقرأ سطر الحالة الذي يختم به الوكيل تقريره ويحذفه من النص.
/// Some(true) = منجزة، Some(false) = محجوبة، None = لم يذكر حالة.
/// كانت المهمة تُعلَّم «منجزة» لمجرد غياب خطأ تقني، حتى لو قال الوكيل «لم أستطع».
pub fn read_status(text: &str) -> (String, Option<bool>) {
    // العلامة قد تأتي في أي موضع (أول الرد أو آخره أو ملحقة بجملة) وبزخرفة ` أو **.
    // «BLOCKED» تغلب دائماً: لا تُعلَّم مهمة منجزة إن قال الوكيل في أي مكان إنها محجوبة.
    let pattern = regex::Regex::new(r"(?i)[`*]*\bSTATUS:\s*[`*]*\s*(DONE|BLOCKED)\b[`*]*\s*[-—:.]?").expect("regex");
    let mut status = None;
    for found in pattern.captures_iter(text) {
        let done = found[1].eq_ignore_ascii_case("DONE");
        status = Some(status.unwrap_or(true) && done);
    }
    let clean = pattern.replace_all(text, "");
    (clean.trim().to_string(), status)
}

impl Runtime {
    /// يشغّل دورة وكيل في محادثة ويحدد النجاح: لا خطأ من المزوّد، ونموذج حقيقي لا «ردود دون نموذج».
    async fn run_turn<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, goal: &str, conversation: &str, emit: Arc<E>) -> Outcome {
        let signals = Arc::new(Mutex::new(Signals::default()));
        let (signals_in, forward) = (signals.clone(), emit.clone());
        let text = self
            .chat_steps(goal, Some(conversation.to_string()), Some(super::conversation_api::JOB_MIN_STEPS), move |event| {
                if let Ok(mut s) = signals_in.lock() {
                    if event["type"] == "error" && s.error.is_none() {
                        s.error = Some(event["message"].as_str().unwrap_or("unknown error").to_string());
                    }
                    if event["type"] == "route" && event["providerId"] == "reflex" {
                        s.offline = true;
                    }
                    if event["type"] == "tool-end" && event["ok"] == true && !crate::agent::is_bookkeeping(event["name"].as_str().unwrap_or("")) {
                        s.work += 1;
                    }
                    if event["type"] == "cancelled" {
                        s.stopped = true;
                    }
                    if event["type"] == "turn-stop" && event["reason"] == "limit" {
                        s.ran_out = true;
                    }
                }
                forward(event);
            })
            .await;
        let signals = signals.lock().map(|s| s.clone()).unwrap_or_default();
        judge(&signals, &text)
    }

    pub async fn set_task_project(&self, id: &str, project_id: Option<String>) -> Option<TaskItem> {
        let mut tasks = self.tasks.lock().await;
        let item = tasks.set_project(id, project_id);
        let result = tasks.save();
        drop(tasks);
        self.saved("Tasks", result).await;
        item
    }

    pub async fn remove_task(&self, id: &str) -> bool {
        if self.running.contains(id) {
            return false;
        }
        let mut tasks = self.tasks.lock().await;
        let removed = tasks.remove(id);
        let result = tasks.save();
        drop(tasks);
        self.saved("Tasks", result).await;
        removed
    }

    /// ينفّذ مهمة باللوحة. `emit` يستقبل أحداث المحادثة (موافقات، أدوات) و`{"type":"task"}` عند تغيّر الحالة.
    pub async fn run_task<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, id: &str, emit: E) -> Result<TaskItem, String> {
        let _claim = self.running.claim(id).ok_or("This task is already running.")?;
        let emit = Arc::new(emit);
        // انهيار غير متوقع يُسجَّل فشلاً: كانت المهمة تبقى «قيد التنفيذ» وتُعاد عند الإقلاع
        use futures_util::FutureExt;
        let work = std::panic::AssertUnwindSafe(self.run_task_inner(id, emit.clone())).catch_unwind();
        let result = match self.turns.track(super::turns::Kind::Task, id, work).await {
            Some(Ok(result)) => result,
            Some(Err(_)) => self.finish_task(id, Outcome { text: "NETRON hit an internal error while running this task.".into(), ok: false }).await,
            None => self.finish_task(id, Outcome { text: STOPPED_BY_USER.into(), ok: false }).await,
        };
        if let Ok(item) = &result {
            emit(json!({ "type": "task", "task": item }));
        }
        result
    }

    async fn finish_task(&self, id: &str, outcome: Outcome) -> Result<TaskItem, String> {
        let finished = {
            let mut tasks = self.tasks.lock().await;
            let item = tasks.finish_run(id, outcome.ok, &outcome.text);
            let result = tasks.save();
            drop(tasks);
            self.saved("Tasks", result).await;
            item.ok_or("Task was removed while running.")?
        };
        let mut desk = self.desk.lock().await;
        desk.record("task", &finished.title, &outcome.text);
        let _ = desk.save();
        Ok(finished)
    }

    async fn run_task_inner<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, id: &str, emit: Arc<E>) -> Result<TaskItem, String> {
        let task = self.tasks.lock().await.get(id).ok_or("Task not found.")?;
        // استئناف بعد انقطاع: المحادثة نفسها، وفيها كل خطوة اكتملت
        let resumed = task.resume.then(|| task.conversation_id.clone()).flatten().filter(|c| !c.is_empty());
        if let Some(conversation) = &resumed {
            let recorded = self.conversations.lock().await.get(conversation).is_some_and(|c| !c.messages.is_empty());
            // بلا سجل لا يُعرف ما نُفّذ: الإعادة من الصفر قد ترسل البريد أو تحذف الملف مرتين
            if !recorded {
                return self.finish_task(id, Outcome { text: "NETRON was closed while this task was running and there is no record of what it had already done (transcripts are off or the conversation was deleted), so it was not restarted automatically. Check the result, then run it again if needed.".into(), ok: false }).await;
            }
        }
        let conversation_id = match &resumed {
            Some(existing) => existing.clone(),
            None => self.conversation_for(task.project_id.clone(), &format!("Task · {}", task.title.chars().take(50).collect::<String>()), "task").await,
        };
        let started = {
            let mut tasks = self.tasks.lock().await;
            let before = tasks.clone();
            let item = tasks.start_run(id, &conversation_id);
            // بلا تسجيل البدء على القرص لا يُعرف بعد انقطاع أن المهمة كانت تعمل
            if let Err(err) = tasks.save() {
                *tasks = before;
                return Err(format!("The task was not started because its state could not be saved: {err}"));
            }
            item.ok_or("Task not found.")?
        };
        emit(json!({ "type": "task", "task": started }));
        let goal = if resumed.is_some() { task_resume_goal(&task.title) } else { task_goal(&task.title) };
        let outcome = self.run_turn(&goal, &conversation_id, emit).await;
        self.finish_task(id, outcome).await
    }

    /* ------------------------------------------------ الروتينات */

    /// الروتينات التي حان موعدها الآن (تُعلَّم مرة واحدة حتى لا تتكرر).
    pub async fn due_routines(&self) -> Vec<Routine> {
        let mut desk = self.desk.lock().await;
        let due = desk.catch_up(chrono::Local::now());
        if !due.is_empty() {
            let _ = desk.save();
        }
        due
    }

    /// هل يعمل هذا الروتين الآن؟ (الجدولة تتخطاه بدل تشغيل نسخة ثانية فوقه)
    pub async fn routine_busy(&self, id: &str) -> bool {
        self.running.contains(&format!("routine:{id}"))
    }

    /// ينفّذ أمر الروتين في محادثة خاصة وينشر الناتج إشعاراً. يعيد (نجح؟، النص).
    /// تشغيلان متزامنان لنفس الروتين ممنوعان: روتين «كل دقيقة» يستغرق خمس دقائق كان يتراكم.
    pub async fn run_routine<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, routine: &Routine, emit: E) -> (bool, String) {
        let key = format!("routine:{}", routine.id);
        let Some(_claim) = self.running.claim(&key) else {
            return (false, "This routine is still running from its previous start.".into());
        };
        self.turns.track(super::turns::Kind::Routine, &routine.id, self.run_routine_inner(routine, emit)).await.unwrap_or_else(|| (false, STOPPED_BY_USER.into()))
    }

    async fn run_routine_inner<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, routine: &Routine, emit: E) -> (bool, String) {
        let conversation_id = self.conversation_for(None, &format!("Routine · {}", routine.title.chars().take(50).collect::<String>()), &format!("routine:{}", routine.id)).await;
        let outcome = self.run_turn(&task_goal(&routine.title), &conversation_id, Arc::new(emit)).await;
        self.post_notice(format!("Routine · {}", routine.title), outcome.text.chars().take(600).collect()).await;
        let mut desk = self.desk.lock().await;
        if let Some(item) = desk.routines.iter_mut().find(|r| r.id == routine.id) {
            item.last_run = Some(chrono::Local::now().to_rfc3339());
        }
        desk.record("routine", &routine.title, &outcome.text);
        let _ = desk.save();
        (outcome.ok, outcome.text)
    }

    /// تشغيل روتين يدوياً («شغّل الآن»).
    pub async fn run_routine_now<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, id: &str, emit: E) -> Result<(bool, String), String> {
        let routine = self.desk.lock().await.routines.iter().find(|r| r.id == id).cloned().ok_or("Routine not found.")?;
        Ok(self.run_routine(&routine, emit).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(offline: bool, error: Option<&str>) -> Signals {
        Signals { offline, error: error.map(String::from), work: 1, ..Default::default() }
    }

    /// كل نتيجة نهائية لدورة الوكيل: غير متصل، خطأ مزوّد، بلا تقرير، محجوبة، منجزة.
    #[test]
    fn judge_covers_every_terminal_outcome() {
        let o = judge(&sig(true, None), "anything");
        assert!(!o.ok && o.text.contains("No AI model"));
        let o = judge(&sig(false, None), "Wrote the file.
STATUS: DONE");
        assert!(o.ok && o.text == "Wrote the file.");
        let o = judge(&sig(false, None), "Could not.
STATUS: BLOCKED");
        assert!(!o.ok && o.text == "Could not.");
        let o = judge(&sig(false, None), "…");
        assert!(!o.ok && o.text.contains("without a report"));
        // خطأ مع نص جزئي: يبقى النص ويُحجب
        let o = judge(&sig(false, Some("rate limited")), "Half done");
        assert!(!o.ok && o.text == "Half done");
    }

    /// «STATUS: DONE» بلا أي أداة فعلية ناجحة كان يُعلَّم منجزاً.
    #[test]
    fn done_without_any_real_tool_is_not_done() {
        let idle = Signals::default();
        let o = judge(&idle, "No function call needed. STATUS: DONE");
        assert!(!o.ok, "{}", o.text);
        assert!(o.text.contains("no tool actually ran"));
        let o = judge(&idle, "Cannot do it. STATUS: BLOCKED");
        assert!(!o.ok && !o.text.contains("no tool actually ran"));
        let worked = Signals { work: 2, ..Default::default() };
        assert!(judge(&worked, "Wrote it. STATUS: DONE").ok);
    }

    /// خطأ مزوّد بلا نص: يُعرض سبب الخطأ الحقيقي لا «توقف دون تقرير».
    #[test]
    fn provider_error_without_text_shows_the_real_error() {
        let o = judge(&sig(false, Some("401 invalid api key")), "");
        assert!(!o.ok);
        assert!(o.text.contains("401 invalid api key"), "{}", o.text);
    }

    #[test]
    fn task_goal_demands_a_real_report_and_names_the_task() {
        let goal = task_goal("Summarize C:/Docs/plan.md");
        assert!(goal.contains("Task: Summarize C:/Docs/plan.md"));
        assert!(goal.contains("real outcome") && goal.contains("what blocked you") && goal.contains("read back every file"));
    }

    #[test]
    fn the_status_line_decides_done_or_blocked_and_is_removed() {
        assert_eq!(read_status("Edited the file.\nSTATUS: DONE"), ("Edited the file.".to_string(), Some(true)));
        assert_eq!(read_status("I could not read it.\n**STATUS: BLOCKED**"), ("I could not read it.".to_string(), Some(false)));
        assert_eq!(read_status("No status here."), ("No status here.".to_string(), None));
        // ملحق بآخر الجملة
        assert_eq!(read_status("I could not add the board task. STATUS: BLOCKED").1, Some(false));
        assert_eq!(read_status("Done. `STATUS: DONE`").0, "Done.");
        // في أول الرد، وتغلب BLOCKED حتى لو ذُكرت DONE
        let (rest, status) = read_status("STATUS: BLOCKED — I have no results to read the files.");
        assert_eq!(status, Some(false));
        assert_eq!(rest, "I have no results to read the files.");
        assert_eq!(read_status("STATUS: DONE then later STATUS: BLOCKED").1, Some(false));
        assert!(task_goal("x").contains("STATUS: BLOCKED"));
    }

    #[tokio::test]
    async fn a_routine_already_running_is_not_started_twice() {
        let home = std::env::temp_dir().join(format!("netron-jobs-{}", uuid::Uuid::new_v4()));
        let runtime = Runtime::open(home.clone());
        let routine = runtime.desk.lock().await.add_routine("Say hi", "every 5", "test").unwrap();
        let _claim = runtime.running.claim(&format!("routine:{}", routine.id)).unwrap();
        assert!(runtime.routine_busy(&routine.id).await);
        let (ok, text) = runtime.run_routine(&routine, |_| {}).await;
        assert!(!ok && text.contains("still running"));
        assert!(runtime.ambient.notices.lock().await.is_empty(), "a skipped run must not post a notice");
        let _ = std::fs::remove_dir_all(home);
    }

    #[tokio::test]
    async fn a_task_without_a_model_is_blocked_not_faked() {
        // مزوّد غير موجود ونموذج غير محلي → يسقط إلى reflex → المهمة محجوبة بصدق
        let home = std::env::temp_dir().join(format!("netron-jobs-{}", uuid::Uuid::new_v4()));
        let runtime = Runtime::open(home.clone());
        let mut settings = runtime.settings().await;
        settings.providers.active.provider_id = "reflex".into();
        // عناوين محلية مغلقة حتى لا يلتقط الاختبار نموذجاً يعمل على الجهاز
        for url in [&mut settings.providers.ollama_url, &mut settings.providers.lm_studio_url, &mut settings.providers.llama_url] {
            *url = "http://127.0.0.1:9".into();
        }
        runtime.save_settings(serde_json::to_value(&settings).unwrap()).await.unwrap();
        let task = runtime.add_task("Write a haiku").await;
        let done = runtime.run_task(&task.id, |_| {}).await.unwrap();
        assert_eq!(done.status, "blocked", "{}", done.result);
        assert!(done.result.contains("No AI model"));
        assert!(done.conversation_id.is_some());
        let _ = std::fs::remove_dir_all(home);
    }
}
