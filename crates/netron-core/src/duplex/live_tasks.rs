//! سجل المهام المفوَّضة في جلسة Gemini Live: الجارية والمنتهية بنتائجها الحقيقية.
//! يعيش طوال الجلسة (لا يضيع بإعادة الاتصال) ويخدم `task_status` و`cancel_task` وتحديثات التقدّم.
//! هو المصدر الوحيد لحالة المهام: كان Gemini يختلق «نجحت المهمة #4» ولا سجل يكذّبه.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::bus::TaskId;

/// كم مهمة منتهية تبقى في السجل.
const HISTORY: usize = 12;
/// أقصى طول لنص النتيجة/الخطأ المحفوظ.
const MAX_TEXT: usize = 1_200;

struct Entry {
    goal: String,
    brain: String,
    since: Instant,
    step: Option<String>,
    steps: u32,
    /// آخر مرة أُبلغ فيها المستخدم بالتقدّم
    told: Instant,
    /// عدد الخطوات عند آخر إبلاغ: لا يُعاد الإبلاغ نفسه كل 25 ث.
    told_steps: u32,
}

struct Done {
    id: TaskId,
    goal: String,
    brain: String,
    outcome: &'static str,
    text: String,
    seconds: u64,
    steps: u32,
}

#[derive(Default)]
pub struct LiveTasks {
    running: BTreeMap<TaskId, Entry>,
    done: VecDeque<Done>,
}

/// تحديث دوري لمهمة جارية.
#[derive(Debug, PartialEq)]
pub struct Update {
    pub id: TaskId,
    pub seconds: u64,
    pub steps: u32,
    pub step: Option<String>,
}

impl LiveTasks {
    pub fn started(&mut self, id: TaskId, goal: &str, brain: &str) {
        let now = Instant::now();
        self.running.insert(id, Entry { goal: goal.to_string(), brain: brain.to_string(), since: now, step: None, steps: 0, told: now, told_steps: 0 });
    }

    pub fn progress(&mut self, id: TaskId, note: &str) {
        if let Some(entry) = self.running.get_mut(&id) {
            entry.step = Some(note.to_string());
            entry.steps += 1;
        }
    }

    /// يزيل المهمة من الجاري ويحفظ نتيجتها الحقيقية؛ يعيد مدتها المقاسة.
    pub fn finish(&mut self, id: TaskId, outcome: &'static str, text: &str) -> Option<Duration> {
        let entry = self.running.remove(&id)?;
        let took = entry.since.elapsed();
        self.done.push_back(Done { id, goal: entry.goal, brain: entry.brain, outcome, text: clip(text), seconds: took.as_secs(), steps: entry.steps });
        while self.done.len() > HISTORY {
            self.done.pop_front();
        }
        Some(took)
    }

    pub fn has_running(&self) -> bool {
        !self.running.is_empty()
    }

    /// العقل الذي نُفذت/تُنفذ به المهمة.
    pub fn brain_of(&self, id: TaskId) -> Option<String> {
        self.running.get(&id).map(|e| e.brain.clone()).or_else(|| self.done.iter().find(|d| d.id == id).map(|d| d.brain.clone()))
    }

    /// المهام المستهدفة بالإيقاف: المحددة إن كانت جارية، وإلا كل الجاري.
    pub fn targets(&self, id: Option<TaskId>) -> Vec<TaskId> {
        match id {
            Some(id) => self.running.contains_key(&id).then_some(id).into_iter().collect(),
            None => self.running.keys().copied().collect(),
        }
    }

    /// مهمة جارية بالهدف نفسه (بعد التطبيع): تكرار الطلب لا يكدّس مهام متطابقة.
    pub fn running_same(&self, goal: &str) -> Option<TaskId> {
        let key = super::live_guard::goal_key(goal);
        self.running.iter().find(|(_, e)| super::live_guard::goal_key(&e.goal) == key).map(|(id, _)| *id)
    }

    /// المهام الجارية التي مضى على آخر إبلاغ عنها `every` أو أكثر؛ تُعلَّم كمُبلَّغ عنها.
    pub fn due_updates(&mut self, every: Duration) -> Vec<Update> {
        let mut out = Vec::new();
        for (id, e) in self.running.iter_mut() {
            // خطوة جديدة منذ آخر إبلاغ، أو صمت طويل (3 أضعاف) يستحق «ما زالت تعمل»
            let moved = e.steps != e.told_steps;
            if (moved && e.told.elapsed() >= every) || e.told.elapsed() >= every * 3 {
                e.told = Instant::now();
                e.told_steps = e.steps;
                out.push(Update { id: *id, seconds: e.since.elapsed().as_secs(), steps: e.steps, step: e.step.clone() });
            }
        }
        out
    }

    /// الحالة الحقيقية: العقل الحالي، الجاري بخطوته، وآخر المنتهي بنتيجته أو خطئه حرفياً.
    pub fn status(&self, brain: &Result<String, String>) -> Value {
        let running: Vec<Value> = self
            .running
            .iter()
            .map(|(id, e)| json!({ "taskId": id, "goal": e.goal, "brain": e.brain, "elapsedSeconds": e.since.elapsed().as_secs(), "toolSteps": e.steps, "currentStep": e.step }))
            .collect();
        let finished: Vec<Value> = self
            .done
            .iter()
            .rev()
            .map(|d| json!({ "taskId": d.id, "goal": d.goal, "brain": d.brain, "outcome": d.outcome, "detail": d.text, "seconds": d.seconds, "toolSteps": d.steps }))
            .collect();
        let brain = match brain {
            Ok(b) => json!({ "ready": true, "name": b }),
            Err(e) => json!({ "ready": false, "problem": e }),
        };
        json!({
            "status": "ok",
            "taskBrainNow": brain,
            "running": running,
            "finished": finished,
            "note": "This is the only source of truth about tasks and the task brain. A task not listed here was never run. Report outcome and detail exactly; never claim success for a task that is not listed as succeeded."
        })
    }
}

fn clip(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT {
        return text.to_string();
    }
    format!("{}…", text.chars().take(MAX_TEXT).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brain() -> Result<String, String> {
        Ok("cli-claude / haiku".into())
    }

    #[test]
    fn tracks_steps_and_keeps_real_outcomes() {
        let mut tasks = LiveTasks::default();
        tasks.started(1, "اكتب تقرير", "cli-claude / haiku");
        tasks.progress(1, "using write_file");
        let status = tasks.status(&brain());
        assert_eq!(status["running"][0]["toolSteps"], 1);
        assert_eq!(status["running"][0]["currentStep"], "using write_file");
        assert!(tasks.finish(1, "failed", "Provider HTTP 429 Too Many Requests").is_some());
        assert!(tasks.finish(1, "failed", "x").is_none());
        let status = tasks.status(&brain());
        assert_eq!(status["running"].as_array().unwrap().len(), 0);
        assert_eq!(status["finished"][0]["outcome"], "failed");
        assert_eq!(status["finished"][0]["detail"], "Provider HTTP 429 Too Many Requests");
        assert_eq!(status["finished"][0]["brain"], "cli-claude / haiku");
    }

    #[test]
    fn status_reports_the_brain_as_it_is_now() {
        let tasks = LiveTasks::default();
        assert_eq!(tasks.status(&brain())["taskBrainNow"]["name"], "cli-claude / haiku");
        let none = tasks.status(&Err("No task brain is configured.".into()));
        assert_eq!(none["taskBrainNow"]["ready"], false);
    }

    #[test]
    fn history_is_bounded() {
        let mut tasks = LiveTasks::default();
        for id in 0..30 {
            tasks.started(id, "g", "b");
            tasks.finish(id, "succeeded", "ok");
        }
        assert_eq!(tasks.status(&brain())["finished"].as_array().unwrap().len(), HISTORY);
    }

    #[test]
    fn same_goal_is_detected_despite_hamza_and_spacing() {
        let mut tasks = LiveTasks::default();
        tasks.started(4, "افتح ملف الإيميل على سطح المكتب", "b");
        assert_eq!(tasks.running_same("افتح  ملف الايميل على سطح المكتب."), Some(4));
        assert_eq!(tasks.running_same("افتح يوتيوب"), None);
    }

    #[test]
    fn updates_are_due_once_per_interval() {
        let mut tasks = LiveTasks::default();
        tasks.started(1, "g", "b");
        assert_eq!(tasks.due_updates(Duration::ZERO).len(), 1);
        assert!(tasks.due_updates(Duration::from_secs(60)).is_empty());
    }

    /// الخطوة نفسها لا تُعلن مراراً.
    #[test]
    fn an_unchanged_step_is_not_announced_again_until_a_long_silence() {
        let mut tasks = LiveTasks::default();
        tasks.started(1, "g", "b");
        tasks.progress(1, "using computer: key ENTER");
        let every = Duration::from_millis(40);
        std::thread::sleep(every);
        assert_eq!(tasks.due_updates(every).len(), 1, "خطوة جديدة تُعلن");
        std::thread::sleep(every);
        assert!(tasks.due_updates(every).is_empty(), "الخطوة نفسها لا تُعاد");
        tasks.progress(1, "using computer: screenshot");
        std::thread::sleep(every);
        assert_eq!(tasks.due_updates(every).len(), 1);
        std::thread::sleep(every * 3);
        assert_eq!(tasks.due_updates(every).len(), 1, "صمت طويل يستحق «ما زالت تعمل»");
    }

    #[test]
    fn cancel_targets_one_task_or_all_running() {
        let mut tasks = LiveTasks::default();
        tasks.started(1, "a", "b");
        tasks.started(2, "b", "b");
        assert_eq!(tasks.targets(Some(2)), vec![2]);
        assert_eq!(tasks.targets(Some(9)), Vec::<TaskId>::new());
        assert_eq!(tasks.targets(None), vec![1, 2]);
    }
}
