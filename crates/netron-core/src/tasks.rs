/**
 * لوحة المهام: كل مهمة يمكن أن ينفذها وكيل نترون فعلاً (todo → doing → done/blocked)،
 * مع النتيجة الحقيقية والمحادثة التي جرى فيها التنفيذ، ومشروع اختياري تعمل داخله.
 */
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskItem {
    pub id: String,
    pub title: String,
    pub done: bool,
    #[serde(default = "todo_column")]
    pub status: String,
    #[serde(default)]
    pub priority: String,
    pub created_at: String,
    /// مشروع التنفيذ (مجلد العمل).
    #[serde(default)]
    pub project_id: Option<String>,
    /// تقرير الوكيل الحقيقي بعد التنفيذ، أو سبب الفشل.
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub finished_at: Option<String>,
    /// عدد مرات انقطاع التنفيذ (إغلاق التطبيق أثناءه). بعد MAX_ATTEMPTS تُحجب بدل الاستئناف للأبد.
    #[serde(default)]
    pub attempts: u32,
    /// انقطعت أثناء التنفيذ وستُستأنف من محادثتها نفسها عند الإقلاع.
    #[serde(default)]
    pub resume: bool,
}

/// عدد مرات الإغلاق أثناء التنفيذ الذي تُحجب بعده المهمة: ما يوقف التطبيق ثلاث مرات قد يوقفه دائماً.
pub const MAX_ATTEMPTS: u32 = 3;

fn todo_column() -> String {
    "todo".into()
}

/// الأعمدة المعروفة؛ أي قيمة أخرى تعود إلى todo.
const COLUMNS: [&str; 4] = ["todo", "doing", "blocked", "done"];

/// المكان الوحيد الذي يكتب الحالة: `done` مشتق دائماً من `status` (يبقى محفوظاً للتوافق مع الواجهة والملفات القديمة).
fn set_status(item: &mut TaskItem, status: &str) {
    item.status = if COLUMNS.contains(&status) { status } else { "todo" }.into();
    item.done = item.status == "done";
}

#[derive(Debug, Clone)]
pub struct TaskStore {
    path: std::path::PathBuf,
    items: Vec<TaskItem>,
}

impl TaskStore {
    pub fn open(path: &Path) -> Self {
        let mut items: Vec<TaskItem> = crate::fsx::load_list(path);
        for item in &mut items {
            // done=true في ملف قديم يغلب (السلوك السابق)، وإلا تُوحَّد الحالة ويُشتق done
            let status = if item.done { "done".to_string() } else { item.status.clone() };
            set_status(item, &status);
            // تنفيذ انقطع بإغلاق التطبيق: لا ندّعي أنه ما زال يعمل
            if item.status == "doing" && item.started_at.is_some() && item.finished_at.is_none() {
                item.attempts += 1;
                if item.attempts >= MAX_ATTEMPTS {
                    set_status(item, "blocked");
                    item.resume = false;
                    item.result = format!("Interrupted {} times while running; stopped retrying. Run it again by hand.", item.attempts);
                    item.finished_at = Some(chrono::Utc::now().to_rfc3339());
                } else {
                    // يُستأنف من محادثته: كل خطوة مكتملة محفوظة فيها
                    set_status(item, "todo");
                    item.resume = true;
                    item.result = "Interrupted: NETRON was closed while this task was running. It resumes where it stopped.".into();
                }
            }
        }
        Self { path: path.to_path_buf(), items }
    }

    pub fn list(&self) -> Vec<TaskItem> {
        self.items.clone()
    }

    pub fn add(&mut self, title: &str) -> TaskItem {
        let item = TaskItem {
            id: format!("task_{}", &uuid::Uuid::new_v4().to_string()[..8]),
            title: title.trim().chars().take(240).collect(),
            done: false,
            status: "todo".into(),
            priority: "normal".into(),
            created_at: chrono::Utc::now().to_rfc3339(),
            project_id: None,
            result: String::new(),
            conversation_id: None,
            started_at: None,
            finished_at: None,
            attempts: 0,
            resume: false,
        };
        self.items.insert(0, item.clone());
        item
    }

    pub fn update(&mut self, id: &str, done: Option<bool>, title: Option<&str>) -> Option<TaskItem> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        if let Some(done) = done {
            let status = if done { "done".to_string() } else if item.status == "done" { "todo".to_string() } else { item.status.clone() };
            set_status(item, &status);
        }
        if let Some(title) = title {
            if !title.trim().is_empty() { item.title = title.trim().to_string(); }
        }
        Some(item.clone())
    }

    pub fn move_to(&mut self, id: &str, status: &str) -> Option<TaskItem> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        set_status(item, status);
        Some(item.clone())
    }

    pub fn get(&self, id: &str) -> Option<TaskItem> {
        self.items.iter().find(|item| item.id == id).cloned()
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        before != self.items.len()
    }

    pub fn set_project(&mut self, id: &str, project_id: Option<String>) -> Option<TaskItem> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        item.project_id = project_id.filter(|p| !p.is_empty());
        Some(item.clone())
    }

    /// المهام المنقطعة التي تُستأنف الآن.
    pub fn resumable(&self) -> Vec<TaskItem> {
        self.items.iter().filter(|item| item.resume && item.status == "todo").cloned().collect()
    }

    /// بداية التنفيذ: «قيد التنفيذ» وتُمسح نتيجة سابقة.
    pub fn start_run(&mut self, id: &str, conversation_id: &str) -> Option<TaskItem> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        set_status(item, "doing");
        item.result.clear();
        item.conversation_id = Some(conversation_id.into());
        item.started_at = Some(chrono::Utc::now().to_rfc3339());
        item.finished_at = None;
        item.resume = false;
        Some(item.clone())
    }

    /// نهاية التنفيذ: «منجزة» عند النجاح، «محجوبة» عند الفشل، والنتيجة كما أعادها الوكيل.
    pub fn finish_run(&mut self, id: &str, ok: bool, result: &str) -> Option<TaskItem> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        set_status(item, if ok { "done" } else { "blocked" });
        item.result = result.chars().take(4_000).collect();
        item.attempts = 0;
        item.finished_at = Some(chrono::Utc::now().to_rfc3339());
        Some(item.clone())
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(&self.items).map_err(std::io::Error::other)?;
        crate::fsx::write_atomic(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ملف قديم أو معطوب: done و status متعارضان أو status غير معروف — الحالة تُوحَّد عند الفتح.
    #[test]
    fn open_reconciles_done_with_status_from_disk() {
        let path = std::env::temp_dir().join(format!("netron-tasks-{}.json", uuid::Uuid::new_v4()));
        let raw = r#"[
          {"id":"a","title":"a","done":false,"status":"done","createdAt":"x"},
          {"id":"b","title":"b","done":false,"status":"weird","createdAt":"x"},
          {"id":"c","title":"c","done":true,"status":"blocked","createdAt":"x"},
          {"id":"d","title":"d","done":false,"createdAt":"x"}
        ]"#;
        fs::write(&path, raw).unwrap();
        let store = TaskStore::open(&path);
        let get = |id: &str| store.get(id).unwrap();
        assert_eq!((get("a").status.as_str(), get("a").done), ("done", true));
        assert_eq!((get("b").status.as_str(), get("b").done), ("todo", false));
        assert_eq!((get("c").status.as_str(), get("c").done), ("done", true));
        assert_eq!((get("d").status.as_str(), get("d").done), ("todo", false));
        let _ = fs::remove_file(&path);
    }

    /// كل انتقال يُبقي done == (status == "done").
    #[test]
    fn every_transition_keeps_done_equal_to_status_done() {
        let path = std::env::temp_dir().join(format!("netron-tasks-{}.json", uuid::Uuid::new_v4()));
        let mut store = TaskStore::open(&path);
        let id = store.add("x").id;
        let ok = |t: TaskItem| assert_eq!(t.done, t.status == "done", "{} {}", t.status, t.done);
        ok(store.move_to(&id, "done").unwrap());
        ok(store.update(&id, Some(false), None).unwrap());
        ok(store.move_to(&id, "nonsense").unwrap());
        ok(store.start_run(&id, "s").unwrap());
        ok(store.finish_run(&id, false, "e").unwrap());
        ok(store.update(&id, Some(true), None).unwrap());
    }

    #[test]
    fn a_run_moves_through_doing_to_done_or_blocked_and_keeps_the_result() {
        let path = std::env::temp_dir().join(format!("netron-tasks-{}.json", uuid::Uuid::new_v4()));
        let mut store = TaskStore::open(&path);
        let task = store.add("Summarize the README");
        assert_eq!(store.start_run(&task.id, "ses_1").unwrap().status, "doing");
        let done = store.finish_run(&task.id, true, "It is a Rust desktop app.").unwrap();
        assert!(done.done && done.status == "done" && done.result.contains("Rust"));
        assert_eq!(store.finish_run(&task.id, false, "model offline").unwrap().status, "blocked");
        store.save().unwrap();
        let mut again = TaskStore::open(&path);
        assert_eq!(again.get(&task.id).unwrap().conversation_id.as_deref(), Some("ses_1"));
        assert!(again.remove(&task.id));
        // تشغيل انقطع (doing بلا نهاية) يُستأنف عند الفتح التالي (يُحجب بعد MAX_ATTEMPTS)
        let half = again.add("Long job");
        again.start_run(&half.id, "ses_2");
        again.save().unwrap();
        let reopened = TaskStore::open(&path);
        let item = reopened.get(&half.id).unwrap();
        assert_eq!((item.status.as_str(), item.resume), ("todo", true));
        assert!(item.result.starts_with("Interrupted"));
        let mut again = reopened;
        again.remove(&half.id);
        assert!(again.list().is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn interrupted_task_resumes_then_blocks_after_max_attempts() {
        let dir = std::env::temp_dir().join(format!("netron-resume-{}", std::process::id()));
        let path = dir.join("tasks.json");
        let mut store = TaskStore::open(&path);
        let task = store.add("write the report");
        store.start_run(&task.id, "ses_9");
        store.save().unwrap();
        for attempt in 1..MAX_ATTEMPTS {
            let mut reopened = TaskStore::open(&path);
            let item = reopened.get(&task.id).unwrap();
            assert_eq!((item.status.as_str(), item.resume, item.attempts), ("todo", true, attempt));
            assert_eq!(reopened.resumable().len(), 1);
            assert_eq!(item.conversation_id.as_deref(), Some("ses_9"));
            reopened.start_run(&task.id, "ses_9");
            reopened.save().unwrap();
        }
        let last = TaskStore::open(&path);
        let item = last.get(&task.id).unwrap();
        assert_eq!(item.status, "blocked");
        assert!(last.resumable().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
