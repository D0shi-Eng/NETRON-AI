use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;

pub type TaskId = u64;

/// نموذج المهام الذي يختاره المستخدم (أي مزوّد). النموذج الصوتي لا ينفذ المهام بنفسه.
#[async_trait]
pub trait TaskWorker: Send + Sync {
    /// ينفذ الهدف ويرسل تقدّماً اختيارياً عبر `progress`.
    async fn run(&self, goal: String, progress: mpsc::UnboundedSender<String>) -> Result<String, String>;

    /// اسم العقل الذي سينفذ المهمة الآن (مزوّد / نموذج)، أو سبب عدم جاهزيته.
    /// يُقرأ لحظة السؤال لا عند بدء الجلسة: كان الصوت يذكر عقلاً قديماً بعد أن غيّره المستخدم.
    async fn brain(&self) -> Result<String, String> {
        Ok("task worker".into())
    }
}

/// أحداث ترجع للنموذج الصوتي ليعلنها للمستخدم.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskEvent {
    Started { id: TaskId, goal: String },
    Progress { id: TaskId, note: String },
    Finished { id: TaskId, result: String },
    Failed { id: TaskId, error: String },
    Cancelled { id: TaskId },
}

/// ناقل مهام غير متزامن: يفوّض، يلغي، ويبث الأحداث.
pub struct TaskBus {
    worker: Arc<dyn TaskWorker>,
    events: mpsc::UnboundedSender<TaskEvent>,
    running: Arc<Mutex<HashMap<TaskId, JoinHandle<()>>>>,
    next: Mutex<TaskId>,
}

impl TaskBus {
    pub fn new(worker: Arc<dyn TaskWorker>) -> (Self, mpsc::UnboundedReceiver<TaskEvent>) {
        let (events, rx) = mpsc::unbounded_channel();
        let bus = Self { worker, events, running: Arc::new(Mutex::new(HashMap::new())), next: Mutex::new(0) };
        (bus, rx)
    }

    /// يفوّض هدفاً ويعيد رقمه فوراً دون انتظار التنفيذ.
    pub async fn delegate(&self, goal: &str) -> TaskId {
        let id = {
            let mut next = self.next.lock().await;
            *next += 1;
            *next
        };
        let goal = goal.to_string();
        let _ = self.events.send(TaskEvent::Started { id, goal: goal.clone() });
        // نمسك القفل أثناء الإنشاء حتى لا تنتهي المهمة قبل تسجيلها.
        let mut running = self.running.lock().await;
        let handle = tokio::spawn(run_task(id, goal, self.worker.clone(), self.events.clone(), self.running.clone()));
        running.insert(id, handle);
        id
    }

    /// يلغي مهمة جارية. يعيد `false` إن لم تكن موجودة.
    pub async fn cancel(&self, id: TaskId) -> bool {
        let Some(handle) = self.running.lock().await.remove(&id) else {
            return false;
        };
        handle.abort();
        let _ = self.events.send(TaskEvent::Cancelled { id });
        true
    }

    /// يلغي كل المهام الجارية (نهاية الجلسة الحية) ويعيد عددها.
    pub async fn cancel_all(&self) -> usize {
        let handles: Vec<(TaskId, JoinHandle<()>)> = self.running.lock().await.drain().collect();
        for (id, handle) in &handles {
            handle.abort();
            let _ = self.events.send(TaskEvent::Cancelled { id: *id });
        }
        handles.len()
    }

    /// العقل الحالي كما يراه المنفذ نفسه.
    pub async fn brain(&self) -> Result<String, String> {
        self.worker.brain().await
    }

    pub async fn running(&self) -> Vec<TaskId> {
        let mut ids: Vec<TaskId> = self.running.lock().await.keys().copied().collect();
        ids.sort_unstable();
        ids
    }
}

/// ينفذ المهمة ويمرر التقدّم بالترتيب، ثم يعلن النتيجة ما لم تُلغَ.
async fn run_task(
    id: TaskId,
    goal: String,
    worker: Arc<dyn TaskWorker>,
    events: mpsc::UnboundedSender<TaskEvent>,
    running: Arc<Mutex<HashMap<TaskId, JoinHandle<()>>>>,
) {
    let (ptx, mut prx) = mpsc::unbounded_channel();
    let work = worker.run(goal, ptx);
    tokio::pin!(work);
    let result = loop {
        tokio::select! {
            biased;
            Some(note) = prx.recv() => { let _ = events.send(TaskEvent::Progress { id, note }); }
            result = &mut work => break result,
        }
    };
    while let Ok(note) = prx.try_recv() {
        let _ = events.send(TaskEvent::Progress { id, note });
    }
    // الإزالة من الجدول هي الحَكَم: إن لم نجدها فقد أُلغيت ولا نعلن شيئاً.
    if running.lock().await.remove(&id).is_none() {
        return;
    }
    let _ = events.send(match result {
        Ok(result) => TaskEvent::Finished { id, result },
        Err(error) => TaskEvent::Failed { id, error },
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Forever;
    #[async_trait]
    impl TaskWorker for Forever {
        async fn run(&self, _goal: String, _p: mpsc::UnboundedSender<String>) -> Result<String, String> {
            std::future::pending().await
        }
    }

    /// نهاية الجلسة الحية تلغي كل مهامها: لا تبقى تعمل بلا من يعلن نتيجتها.
    #[tokio::test]
    async fn cancel_all_stops_every_running_task() {
        let (bus, mut rx) = TaskBus::new(Arc::new(Forever));
        let a = bus.delegate("a").await;
        let b = bus.delegate("b").await;
        assert_eq!(bus.cancel_all().await, 2);
        assert!(bus.running().await.is_empty());
        let mut cancelled = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let TaskEvent::Cancelled { id } = e { cancelled.push(id); }
        }
        cancelled.sort_unstable();
        assert_eq!(cancelled, vec![a, b]);
    }

    struct Echo;
    #[async_trait]
    impl TaskWorker for Echo {
        async fn run(&self, goal: String, progress: mpsc::UnboundedSender<String>) -> Result<String, String> {
            let _ = progress.send("half".into());
            Ok(format!("done: {goal}"))
        }
    }

    struct Slow;
    #[async_trait]
    impl TaskWorker for Slow {
        async fn run(&self, _goal: String, _p: mpsc::UnboundedSender<String>) -> Result<String, String> {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok("never".into())
        }
    }

    struct Broken;
    #[async_trait]
    impl TaskWorker for Broken {
        async fn run(&self, _goal: String, _p: mpsc::UnboundedSender<String>) -> Result<String, String> {
            Err("boom".into())
        }
    }

    async fn next(rx: &mut mpsc::UnboundedReceiver<TaskEvent>) -> TaskEvent {
        tokio::time::timeout(Duration::from_secs(2), rx.recv()).await.expect("timeout").expect("closed")
    }

    #[tokio::test]
    async fn delegate_streams_started_progress_finished() {
        let (bus, mut rx) = TaskBus::new(Arc::new(Echo));
        let id = bus.delegate("report").await;
        assert_eq!(next(&mut rx).await, TaskEvent::Started { id, goal: "report".into() });
        assert_eq!(next(&mut rx).await, TaskEvent::Progress { id, note: "half".into() });
        assert_eq!(next(&mut rx).await, TaskEvent::Finished { id, result: "done: report".into() });
    }

    #[tokio::test]
    async fn ids_are_unique() {
        let (bus, _rx) = TaskBus::new(Arc::new(Echo));
        assert_ne!(bus.delegate("a").await, bus.delegate("b").await);
    }

    #[tokio::test]
    async fn failure_is_reported() {
        let (bus, mut rx) = TaskBus::new(Arc::new(Broken));
        let id = bus.delegate("x").await;
        next(&mut rx).await;
        assert_eq!(next(&mut rx).await, TaskEvent::Failed { id, error: "boom".into() });
    }

    #[tokio::test]
    async fn cancel_stops_running_task() {
        let (bus, mut rx) = TaskBus::new(Arc::new(Slow));
        let id = bus.delegate("long").await;
        next(&mut rx).await;
        assert_eq!(bus.running().await, vec![id]);
        assert!(bus.cancel(id).await);
        assert_eq!(next(&mut rx).await, TaskEvent::Cancelled { id });
        assert!(bus.running().await.is_empty());
        assert!(!bus.cancel(id).await);
    }

    #[tokio::test]
    async fn finished_task_leaves_running_set() {
        let (bus, mut rx) = TaskBus::new(Arc::new(Echo));
        bus.delegate("a").await;
        for _ in 0..3 {
            next(&mut rx).await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(bus.running().await.is_empty());
    }
}
