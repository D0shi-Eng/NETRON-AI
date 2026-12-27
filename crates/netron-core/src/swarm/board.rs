/**
 * لوحة السرب: سجل العمّال لدورة واحدة من الوكيل الجذر.
 * القواعد: الجذر وحده يُنشئ العمّال (تفريع بمستوى واحد)، عدد العمّال الأحياء محدود،
 * كل عامل له صندوق رسائل يُسلَّم عند نقاط آمنة في حلقته، وتقريره يُحوَّل تلقائياً للجذر.
 * القفل std (لا await داخله أبداً)، والانتظار عبر Notify.
 */
use super::report::{bounded_report, clip, headline};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio::task::AbortHandle;

/// السقف المطلق لعدد العمّال في سرب واحد (حتى لو عُطّل حد التزامن).
pub const HARD_CAP: usize = 1_000;
/// عدد سطور سجل النشاط المحفوظة لكل عامل (للملخص).
const ACTIVITY_LINES: usize = 16;
/// المعرّف المحجوز للوكيل الجذر في الرسائل.
pub const ROOT: &str = "root";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Spawned,
    Running,
    Completed,
    Failed,
    Stopped,
}

impl Status {
    pub fn live(self) -> bool {
        matches!(self, Status::Spawned | Status::Running)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// أقصى عدد عمّال أحياء في الوقت نفسه؛ 0 = السقف المطلق فقط.
    pub max_concurrent: usize,
    /// عامل يعمل بلا أي نشاط لهذه المدة يُعلَّم «متعطلاً»؛ 0 = معطّل.
    pub stall_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub from: String,
    pub text: String,
    /// إشعار إكمال تلقائي (يُحذف إذا استُلم التقرير عبر await_members).
    #[serde(skip)]
    pub completion: bool,
}

struct Member {
    id: String,
    label: String,
    task: String,
    lane: Vec<String>,
    status: Status,
    report: Option<String>,
    started: Instant,
    finished: Option<Instant>,
    last_activity: Instant,
    activity: VecDeque<String>,
    inbox: Vec<Note>,
    /// استلم الجذر تقريره عبر await_members (فلا يُذكَّر به).
    collected: bool,
    abort: Option<AbortHandle>,
}

/// لقطة عامل للحالة والقائمة (بلا قفل خارج اللوحة).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub id: String,
    pub label: String,
    pub status: Status,
    /// يعمل لكن بلا نشاط منذ مدة التعطل.
    pub stalled: bool,
    pub seconds: u64,
    pub idle_seconds: u64,
    pub lane: Vec<String>,
    pub report: Option<String>,
}

#[derive(Default)]
struct State {
    members: Vec<Member>,
    next: usize,
    shared: BTreeMap<String, String>,
    root_inbox: Vec<Note>,
}

pub type Notifier = Arc<dyn Fn(Value) + Send + Sync>;

pub struct Board {
    state: Mutex<State>,
    changed: Notify,
    limits: Limits,
    notify: Option<Notifier>,
}

impl Board {
    pub fn new(limits: Limits, notify: Option<Notifier>) -> Self {
        Self { state: Mutex::new(State::default()), changed: Notify::new(), limits, notify }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// إشعار الواجهة بتغير عامل (حدث `swarm`).
    fn announce(&self, view: &MemberView) {
        if let Some(notify) = &self.notify {
            notify(json!({ "type": "swarm", "id": view.id, "label": view.label, "status": view.status }));
        }
    }

    /// يحجز مكاناً لعامل جديد أو يرفض بسبب واضح.
    pub fn admit(&self, label: &str, task: &str, lane: Vec<String>) -> Result<String, String> {
        let view = {
            let mut state = self.lock();
            if state.members.len() >= HARD_CAP {
                return Err(format!("This swarm already has {HARD_CAP} workers (hard cap)."));
            }
            let live = state.members.iter().filter(|m| m.status.live()).count();
            if self.limits.max_concurrent > 0 && live >= self.limits.max_concurrent {
                return Err(format!(
                    "{live} workers are already running (limit {}). Await or stop some before spawning more.",
                    self.limits.max_concurrent
                ));
            }
            state.next += 1;
            let id = format!("w{}", state.next);
            let now = Instant::now();
            state.members.push(Member {
                id: id.clone(),
                label: label.to_string(),
                task: task.to_string(),
                lane,
                status: Status::Spawned,
                report: None,
                started: now,
                finished: None,
                last_activity: now,
                activity: VecDeque::new(),
                inbox: Vec::new(),
                collected: false,
                abort: None,
            });
            view_of(state.members.last().expect("just pushed"), &self.limits)
        };
        self.announce(&view);
        Ok(view.id)
    }

    /// يربط مهمة tokio بالعامل حتى يمكن إيقافه.
    pub fn attach(&self, id: &str, abort: AbortHandle) {
        let mut state = self.lock();
        if let Some(member) = state.members.iter_mut().find(|m| m.id == id) {
            if member.status.live() {
                member.abort = Some(abort);
            } else {
                abort.abort();
            }
        }
    }

    /// العامل بدأ العمل فعلاً.
    pub fn running(&self, id: &str) {
        let view = {
            let mut state = self.lock();
            let Some(member) = state.members.iter_mut().find(|m| m.id == id) else { return };
            if member.status != Status::Spawned {
                return;
            }
            member.status = Status::Running;
            member.last_activity = Instant::now();
            view_of(member, &self.limits)
        };
        self.announce(&view);
    }

    /// سطر نشاط (أداة بدأت/انتهت، نص): يحدّث نبض العامل ويغذي الملخص.
    pub fn activity(&self, id: &str, line: &str) {
        let mut state = self.lock();
        if let Some(member) = state.members.iter_mut().find(|m| m.id == id) {
            member.last_activity = Instant::now();
            if member.activity.len() >= ACTIVITY_LINES {
                member.activity.pop_front();
            }
            member.activity.push_back(clip(line, 160));
        }
    }

    /// انتهى العامل: يُحفظ تقريره المحدود ويُحوَّل إشعار الإكمال للجذر.
    pub fn finish(&self, id: &str, report: &str, failed: bool) {
        let view = {
            let mut state = self.lock();
            let Some(index) = state.members.iter().position(|m| m.id == id) else { return };
            if !state.members[index].status.live() {
                return;
            }
            let report = bounded_report(report);
            let member = &mut state.members[index];
            member.status = if failed { Status::Failed } else { Status::Completed };
            member.finished = Some(Instant::now());
            member.abort = None;
            member.report = Some(report.clone());
            let text = format!("{} ({}) {}: {}", member.id, member.label, if failed { "failed" } else { "completed" }, headline(&report));
            let view = view_of(member, &self.limits);
            state.root_inbox.push(Note { from: id.to_string(), text, completion: true });
            view
        };
        self.announce(&view);
        self.changed.notify_waiters();
    }

    /// يوقف عاملاً حياً. خطأ إن لم يوجد أو انتهى.
    pub fn stop(&self, id: &str) -> Result<String, String> {
        let view = {
            let mut state = self.lock();
            let member = state.members.iter_mut().find(|m| m.id == id).ok_or_else(|| format!("No worker named {id}."))?;
            if !member.status.live() {
                return Err(format!("{id} is already {}.", status_word(member.status)));
            }
            if let Some(abort) = member.abort.take() {
                abort.abort();
            }
            member.status = Status::Stopped;
            member.finished = Some(Instant::now());
            member.report.get_or_insert_with(|| "Stopped before finishing.".into());
            view_of(member, &self.limits)
        };
        self.announce(&view);
        self.changed.notify_waiters();
        Ok(format!("Stopped {id} ({}).", view.label))
    }

    /// يوقف كل العمّال الأحياء (نهاية دورة الجذر: لا عمّال يتامى).
    pub fn stop_all(&self) -> usize {
        let ids: Vec<String> = self.lock().members.iter().filter(|m| m.status.live()).map(|m| m.id.clone()).collect();
        ids.iter().filter(|id| self.stop(id).is_ok()).count()
    }

    pub fn exists(&self, id: &str) -> bool {
        id == ROOT || self.lock().members.iter().any(|m| m.id == id)
    }

    /// يضع رسالة في صندوق مستلم واحد (الجذر أو عامل حي).
    pub fn send(&self, from: &str, to: &str, text: &str) -> Result<(), String> {
        let mut state = self.lock();
        let note = Note { from: from.to_string(), text: text.to_string(), completion: false };
        if to == ROOT {
            state.root_inbox.push(note);
            return Ok(());
        }
        let member = state.members.iter_mut().find(|m| m.id == to).ok_or_else(|| format!("No worker named {to}."))?;
        if !member.status.live() {
            return Err(format!("{to} is {} and will not read messages; spawn a new worker instead.", status_word(member.status)));
        }
        member.inbox.push(note);
        Ok(())
    }

    /// رسالة لكل العمّال الأحياء (للجذر فقط). يعيد عدد المستلمين.
    pub fn broadcast(&self, from: &str, text: &str) -> usize {
        let mut state = self.lock();
        let mut count = 0;
        for member in state.members.iter_mut().filter(|m| m.status.live() && m.id != from) {
            member.inbox.push(Note { from: from.to_string(), text: text.to_string(), completion: false });
            count += 1;
        }
        count
    }

    /// يسحب الرسائل المنتظرة لمستلم (تُحقن في حلقته عند نقطة آمنة).
    pub fn drain(&self, who: &str) -> Vec<Note> {
        let mut state = self.lock();
        if who == ROOT {
            return std::mem::take(&mut state.root_inbox);
        }
        state.members.iter_mut().find(|m| m.id == who).map(|m| std::mem::take(&mut m.inbox)).unwrap_or_default()
    }

    /// سياق مشترك بمفاتيح: كتابة أو إلحاق.
    pub fn share(&self, key: &str, value: &str, append: bool) {
        let mut state = self.lock();
        let entry = state.shared.entry(key.to_string()).or_default();
        if append && !entry.is_empty() {
            entry.push('\n');
        } else if !append {
            entry.clear();
        }
        entry.push_str(value);
    }

    pub fn read_shared(&self, key: Option<&str>) -> String {
        let state = self.lock();
        match key {
            Some(key) => state.shared.get(key).cloned().unwrap_or_else(|| format!("(nothing shared under \"{key}\")")),
            None if state.shared.is_empty() => "(nothing shared yet)".into(),
            None => state.shared.iter().map(|(k, v)| format!("## {k}\n{v}")).collect::<Vec<_>>().join("\n\n"),
        }
    }

    pub fn views(&self) -> Vec<MemberView> {
        self.lock().members.iter().map(|m| view_of(m, &self.limits)).collect()
    }

    /// ملخص نشاط عامل: المهمة والمسار وآخر السطور.
    pub fn summary(&self, id: &str) -> Result<String, String> {
        let state = self.lock();
        let member = state.members.iter().find(|m| m.id == id).ok_or_else(|| format!("No worker named {id}."))?;
        let view = view_of(member, &self.limits);
        let mut out = format!("{} ({}) — {}{}\nTask: {}\n", member.id, member.label, status_word(member.status), if view.stalled { " (stalled)" } else { "" }, clip(&member.task, 400));
        if !member.lane.is_empty() {
            out.push_str(&format!("Lane: {}\n", member.lane.join(" | ")));
        }
        if member.activity.is_empty() {
            out.push_str("No activity yet.");
        } else {
            out.push_str("Recent activity:\n");
            out.push_str(&member.activity.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"));
        }
        Ok(out)
    }

    /// عمّال أحياء لم يُنتظروا بعد (تذكير الجذر قبل أن ينهي رده).
    pub fn pending(&self) -> Vec<String> {
        self.lock().members.iter().filter(|m| m.status.live()).map(|m| m.id.clone()).collect()
    }

    /// ينتظر انتهاء العمّال المحددين (أو كل غير المستلَمين) حتى المهلة، ثم يعيد لقطاتهم.
    pub async fn await_members(&self, ids: &[String], timeout: Duration) -> Result<Vec<MemberView>, String> {
        let targets: Vec<String> = if ids.is_empty() {
            self.lock().members.iter().filter(|m| !m.collected).map(|m| m.id.clone()).collect()
        } else {
            for id in ids {
                if !self.exists(id) || id == ROOT {
                    return Err(format!("No worker named {id}."));
                }
            }
            ids.to_vec()
        };
        let deadline = Instant::now() + timeout;
        loop {
            // التسجيل قبل الفحص: لا يضيع إشعار إكمال يصل بينهما
            let wake = self.changed.notified();
            tokio::pin!(wake);
            wake.as_mut().enable();
            let done = {
                let state = self.lock();
                targets.iter().all(|id| state.members.iter().find(|m| &m.id == id).map(|m| !m.status.live()).unwrap_or(true))
            };
            let now = Instant::now();
            if done || now >= deadline {
                break;
            }
            let _ = tokio::time::timeout(deadline - now, wake).await;
        }
        let mut state = self.lock();
        let mut out = Vec::new();
        for member in state.members.iter_mut().filter(|m| targets.contains(&m.id)) {
            if !member.status.live() {
                member.collected = true;
            }
            out.push(view_of(member, &self.limits));
        }
        // إشعارات الإكمال لمن استُلم تقريره الآن لا داعي لتكرارها في الصندوق
        let collected: Vec<String> = out.iter().filter(|v| !v.status.live()).map(|v| v.id.clone()).collect();
        state.root_inbox.retain(|note| !(note.completion && collected.contains(&note.from)));
        Ok(out)
    }
}

pub fn status_word(status: Status) -> &'static str {
    match status {
        Status::Spawned => "spawned",
        Status::Running => "running",
        Status::Completed => "completed",
        Status::Failed => "failed",
        Status::Stopped => "stopped",
    }
}

fn view_of(member: &Member, limits: &Limits) -> MemberView {
    let now = Instant::now();
    let end = member.finished.unwrap_or(now);
    let idle = now.duration_since(member.last_activity).as_secs();
    MemberView {
        id: member.id.clone(),
        label: member.label.clone(),
        status: member.status,
        stalled: member.status == Status::Running && limits.stall_secs > 0 && idle >= limits.stall_secs,
        seconds: end.duration_since(member.started).as_secs(),
        idle_seconds: idle,
        lane: member.lane.clone(),
        report: member.report.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(max: usize) -> Board {
        Board::new(Limits { max_concurrent: max, stall_secs: 600 }, None)
    }

    #[test]
    fn concurrency_limit_counts_only_live_workers() {
        let b = board(2);
        let a = b.admit("a", "t", vec![]).unwrap();
        b.admit("b", "t", vec![]).unwrap();
        assert!(b.admit("c", "t", vec![]).unwrap_err().contains("limit 2"));
        b.finish(&a, "done", false);
        assert_eq!(b.admit("c", "t", vec![]).unwrap(), "w3", "a finished worker frees its slot");
    }

    #[test]
    fn zero_limit_leaves_only_the_hard_cap() {
        let b = board(0);
        for _ in 0..50 {
            b.admit("x", "t", vec![]).unwrap();
        }
        assert_eq!(b.views().len(), 50);
    }

    #[test]
    fn completion_is_forwarded_to_the_root_once() {
        let b = board(4);
        let id = b.admit("scan", "t", vec![]).unwrap();
        b.running(&id);
        b.finish(&id, "Found 3 files\nmore", false);
        b.finish(&id, "again", true);
        let notes = b.drain(ROOT);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].text.contains("w1 (scan) completed: Found 3 files"));
        assert_eq!(b.views()[0].status, Status::Completed);
    }

    #[test]
    fn messages_reach_live_workers_only() {
        let b = board(4);
        let id = b.admit("a", "t", vec![]).unwrap();
        b.send(ROOT, &id, "focus on tests").unwrap();
        assert_eq!(b.broadcast(ROOT, "all"), 1);
        assert_eq!(b.drain(&id).len(), 2);
        b.finish(&id, "ok", false);
        assert!(b.send(ROOT, &id, "late").is_err());
        assert!(b.send(&id, "w9", "x").is_err());
        b.send(&id, ROOT, "question").unwrap();
    }

    #[test]
    fn shared_context_writes_and_appends() {
        let b = board(4);
        b.share("api", "v1", false);
        b.share("api", "v2", true);
        assert_eq!(b.read_shared(Some("api")), "v1\nv2");
        b.share("api", "v3", false);
        assert_eq!(b.read_shared(Some("api")), "v3");
        assert!(b.read_shared(Some("none")).contains("nothing shared"));
    }

    #[test]
    fn stop_marks_the_worker_and_rejects_repeats() {
        let b = board(4);
        let id = b.admit("a", "t", vec![]).unwrap();
        assert!(b.stop(&id).unwrap().contains("Stopped w1"));
        assert!(b.stop(&id).is_err());
        assert_eq!(b.stop_all(), 0);
        assert!(b.pending().is_empty());
    }

    #[tokio::test]
    async fn await_returns_when_workers_finish_and_marks_them_collected() {
        let b = Arc::new(board(4));
        let id = b.admit("a", "t", vec![]).unwrap();
        let other = b.clone();
        let id2 = id.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            other.finish(&id2, "report", false);
        });
        let views = b.await_members(&[], Duration::from_secs(5)).await.unwrap();
        assert_eq!(views[0].report.as_deref(), Some("report"));
        assert!(b.drain(ROOT).is_empty(), "collected reports are not repeated as notes");
        assert!(b.await_members(&[], Duration::from_millis(10)).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn await_times_out_with_live_status() {
        let b = board(4);
        b.admit("slow", "t", vec![]).unwrap();
        let started = Instant::now();
        let views = b.await_members(&[], Duration::from_millis(60)).await.unwrap();
        assert!(started.elapsed() >= Duration::from_millis(50));
        assert!(views[0].status.live());
        assert!(b.await_members(&["w7".into()], Duration::from_millis(1)).await.is_err());
    }

    #[tokio::test]
    async fn stopping_aborts_the_attached_task() {
        let b = board(4);
        let id = b.admit("a", "t", vec![]).unwrap();
        let task = tokio::spawn(async { tokio::time::sleep(Duration::from_secs(30)).await });
        b.attach(&id, task.abort_handle());
        b.stop(&id).unwrap();
        assert!(task.await.unwrap_err().is_cancelled());
    }

    #[test]
    fn stall_is_flagged_only_for_running_workers() {
        let b = Board::new(Limits { max_concurrent: 4, stall_secs: 0 }, None);
        let id = b.admit("a", "t", vec![]).unwrap();
        b.running(&id);
        assert!(!b.views()[0].stalled, "0 disables the watchdog");
        let mut state = b.lock();
        state.members[0].last_activity = Instant::now() - Duration::from_secs(700);
        drop(state);
        let b2 = Board { limits: Limits { max_concurrent: 4, stall_secs: 600 }, ..b };
        assert!(b2.views()[0].stalled);
        assert!(b2.summary(&id).unwrap().contains("(stalled)"));
    }
}
