/**
 * سرب الوكلاء (Swarm): الوكيل الجذر يوزّع العمل على عمّال يعملون بالتوازي.
 * - تفريع بمستوى واحد: الجذر وحده يُنشئ، والعامل لا يُنشئ جيلاً آخر.
 * - حد للعمّال الأحياء (إعداد، افتراضياً 32) وسقف مطلق 1000 للسرب الواحد.
 * - لكل عامل مسار مهام (todo) مُعبّأ مسبقاً، وصندوق رسائل يُسلَّم عند نقاط آمنة.
 * - تقرير العامل يصل للجذر تلقائياً عند انتهائه (محدود الطول)؛ الجذر ينتظرهم قبل أن يرد.
 * - العمّال يرثون مجلد المشروع والذاكرة والمهارات والأدوات والبوابة والنموذج من الجذر.
 */
pub mod board;
pub mod report;

pub use board::{Board, Limits, MemberView, Note, Status, ROOT};

use std::sync::Arc;

/// بداية رسالة داخلية تحمل إشعارات السرب (لا تُحفظ في سجل المحادثة).
pub const NOTE_PREFIX: &str = "[swarm notifications]";
/// تذكير الجذر بانتظار عمّاله قبل الرد النهائي (داخلي).
pub const AWAIT_PREFIX: &str = "[swarm reminder]";
/// مرات تذكير الجذر في الدورة الواحدة.
pub const MAX_AWAIT_REMINDERS: u32 = 2;

/// مقعد في السرب: اللوحة المشتركة وهوية صاحب المقعد (`root` أو `wN`).
#[derive(Clone)]
pub struct Seat {
    pub board: Arc<Board>,
    pub me: String,
}

impl Seat {
    pub fn root(board: Arc<Board>) -> Self {
        Self { board, me: ROOT.into() }
    }

    pub fn is_root(&self) -> bool {
        self.me == ROOT
    }
}

/// يوقف كل العمّال حين تنتهي دورة الجذر أو تُلغى: إلغاء المستقبل وحده كان يتركهم يعملون.
pub struct StopOnDrop(pub Arc<Board>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.stop_all();
    }
}

/// أمر تشغيل عامل جديد (يبنيه أداة swarm وينفذه منفّذ الوقت التشغيلي).
pub struct SpawnOrder {
    pub id: String,
    pub label: String,
    pub task: String,
    pub lane: Vec<String>,
    pub board: Arc<Board>,
}

pub struct SpawnOutcome {
    pub report: String,
    pub failed: bool,
}

/// رسالة الإشعارات كما تُحقن في حلقة المستلم.
pub fn notes_message(notes: &[Note]) -> String {
    let body = notes.iter().map(|n| format!("- from {}: {}", n.from, n.text)).collect::<Vec<_>>().join("\n");
    format!("{NOTE_PREFIX}\n{body}\n(Use these if relevant; reply to a sender with swarm action \"message\".)")
}

/// تذكير الجذر: عمّال ما زالوا يعملون.
pub fn await_reminder(pending: &[String]) -> String {
    format!(
        "{AWAIT_PREFIX} Workers {} are still running. Call swarm with action \"await_members\" to collect their reports (or \"stop\" the ones you no longer need) before giving your final answer.",
        pending.join(", ")
    )
}

/// تعليمات العامل: من هو، مساره، وكيف يبلّغ.
pub fn worker_brief(id: &str, label: &str, lane: &[String], rules: &str) -> String {
    let lane = if lane.is_empty() {
        String::new()
    } else {
        format!("\nYour todo lane is already loaded in your plan: {}. Keep it updated with the todo tool.", lane.join(" | "))
    };
    format!(
        "You are worker {id} (\"{label}\") in a NETRON swarm. The root agent spawned you for one focused part of a larger job; other workers run in parallel.{lane}\n\
         Rules:\n\
         - Do your assigned scope only, with the tools. Never invent results.\n\
         - You cannot spawn agents. When you finish, your final reply is forwarded to the root automatically, so end with a short factual report (what you found or changed, file paths, open problems).\n\
         - If you are blocked or need a decision, use swarm action \"message\" (to \"root\" or a peer id). Put findings other workers need in swarm action \"share\".\n\
         - If another worker touches the same file, message it instead of overwriting its work.\n{rules}"
    )
}

/// لقطات العمّال كنص للنموذج.
pub fn format_views(views: &[MemberView]) -> String {
    if views.is_empty() {
        return "No workers in this swarm yet.".into();
    }
    views
        .iter()
        .map(|v| {
            let mut line = format!("{} ({}) — {}", v.id, v.label, board::status_word(v.status));
            if v.stalled {
                line.push_str(&format!(" ⚠ stalled, no activity for {}s", v.idle_seconds));
            }
            line.push_str(&format!(", {}s", v.seconds));
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// تقارير العمّال بعد الانتظار.
pub fn format_reports(views: &[MemberView]) -> String {
    if views.is_empty() {
        return "No workers to await.".into();
    }
    views
        .iter()
        .map(|v| match (&v.report, v.status.live()) {
            (Some(report), false) => format!("## {} ({}) — {}\n{}", v.id, v.label, board::status_word(v.status), report),
            _ => format!("## {} ({}) — still {}{} after the wait; await again or stop it.", v.id, v.label, board::status_word(v.status), if v.stalled { " (stalled)" } else { "" }),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_brief_states_the_one_level_rule_and_lane() {
        let brief = worker_brief("w2", "tests", &["write test".into()], "RULES");
        assert!(brief.contains("worker w2"));
        assert!(brief.contains("cannot spawn"));
        assert!(brief.contains("write test"));
        assert!(brief.ends_with("RULES"));
    }

    #[test]
    fn reports_show_finished_and_pending_workers() {
        let b = Board::new(Limits { max_concurrent: 4, stall_secs: 600 }, None);
        let a = b.admit("a", "t", vec![]).unwrap();
        b.admit("b", "t", vec![]).unwrap();
        b.finish(&a, "all good", false);
        let text = format_reports(&b.views());
        assert!(text.contains("## w1 (a) — completed\nall good"));
        assert!(text.contains("w2 (b) — still spawned"));
        assert!(notes_message(&b.drain(ROOT)).starts_with(NOTE_PREFIX));
    }
}
