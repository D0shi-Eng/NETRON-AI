//! ميزانية خطوات الوكيل: تمدد عند التقدم وتتوقف عند التكرار.
//! السبب: حد ثابت صغير يقطع المهام الطويلة في منتصفها. التمديد مشروط بخطة مفتوحة وعدم تكرار نفس الإجراء، بسقف صارم.

use std::collections::VecDeque;

/// أقصى عدد تمديدات، وسقف مطلق للخطوات مهما كان الحد الأساسي.
pub const MAX_EXTENSIONS: u32 = 3;
pub const HARD_CAP: u32 = 96;
/// تكرار الإجراء نفسه بهذا العدد متتالياً = حلقة لا تقدّم.
pub const REPEAT_LIMIT: usize = 3;
/// نافذة كشف التناوب: زوج إجراءين يتكرر ثلاث مرات (A,B,A,B,A,B).
const WINDOW: usize = REPEAT_LIMIT * 2;
/// بادئة رسالة داخلية عند التكرار (لا تُحفظ في السجل).
pub const STUCK_PREFIX: &str = "[NETRON] You repeated the same action";

#[derive(Debug)]
pub struct Budget {
    base: u32,
    pub limit: u32,
    extensions: u32,
    recent: VecDeque<String>,
}

impl Budget {
    pub fn new(base: u32) -> Self {
        let base = base.max(1);
        Self { base, limit: base, extensions: 0, recent: VecDeque::new() }
    }

    /// يسجل استدعاء أداة فعلية. أدوات الملاحظة (لقطة، خطة) لا تُعد: نقرة مكررة بين لقطتين تبقى تكراراً.
    pub fn record_call(&mut self, name: &str, arguments: &serde_json::Value) {
        let observing = name == "see_screen" || name == "todo" || (name == "computer" && arguments["action"] == "screenshot");
        if !observing {
            self.record(format!("{name} {arguments}"));
        }
    }

    /// يسجل توقيع استدعاء أداة (الاسم + الوسائط).
    pub fn record(&mut self, signature: String) {
        self.recent.push_back(signature);
        while self.recent.len() > WINDOW {
            self.recent.pop_front();
        }
    }

    /// آخر REPEAT_LIMIT استدعاءات متطابقة، أو تناوب بين إجراءين REPEAT_LIMIT مرات.
    pub fn repeating(&self) -> bool {
        let n = self.recent.len();
        let same = n >= REPEAT_LIMIT && self.recent.iter().skip(n - REPEAT_LIMIT).all(|s| s == &self.recent[n - 1]);
        let alternating = n == WINDOW
            && self.recent[0] != self.recent[1]
            && (2..WINDOW).all(|i| self.recent[i] == self.recent[i - 2]);
        same || alternating
    }

    /// يمدد الحد إن كانت الخطة مفتوحة ولا تكرار؛ يعيد true إن مُدد.
    pub fn try_extend(&mut self, plan_open: bool) -> bool {
        if !plan_open || self.repeating() || self.extensions >= MAX_EXTENSIONS || self.limit >= HARD_CAP {
            return false;
        }
        self.extensions += 1;
        self.limit = (self.limit + self.base).min(HARD_CAP);
        true
    }

    pub fn stuck_note(&self) -> String {
        format!("{STUCK_PREFIX} {REPEAT_LIMIT} times in a row and it did not finish the task. Take a new screenshot, compare it with the goal, and try a different approach (another element, keyboard TAB/ENTER, or a different tool). Never report success that you have not seen.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// الحلقة المتناوبة (A,B,A,B,A,B) لم تكن تُكتشف لأن الكشف يطلب التطابق التام فقط.
    #[test]
    fn an_alternating_loop_is_detected() {
        let mut b = Budget::new(8);
        for _ in 0..3 {
            b.record("click 1".into());
            b.record("type x".into());
        }
        assert!(b.repeating());
        let mut progress = Budget::new(8);
        for sig in ["a", "b", "a", "c", "a", "b"] {
            progress.record(sig.into());
        }
        assert!(!progress.repeating());
    }

    #[test]
    fn extends_only_while_the_plan_is_open_and_progressing() {
        let mut b = Budget::new(8);
        assert!(!b.try_extend(false), "لا خطة مفتوحة = لا تمديد");
        assert!(b.try_extend(true));
        assert_eq!(b.limit, 16);
        assert!(b.try_extend(true) && b.try_extend(true));
        assert_eq!(b.limit, 32);
        assert!(!b.try_extend(true), "سقف التمديدات");
    }

    #[test]
    fn repeating_the_same_call_blocks_extension() {
        let mut b = Budget::new(8);
        for _ in 0..3 { b.record("computer {\"action\":\"click\",\"x\":489,\"y\":375}".into()); }
        assert!(b.repeating());
        assert!(!b.try_extend(true));
        b.record_call("see_screen", &serde_json::json!({}));
        assert!(b.repeating(), "اللقطة بين النقرات لا تكسر التكرار");
        b.record_call("computer", &serde_json::json!({"action":"key","key":"TAB"}));
        assert!(!b.repeating());
        assert!(b.try_extend(true));
    }

    #[test]
    fn hard_cap_holds_for_large_bases() {
        let mut b = Budget::new(60);
        assert!(b.try_extend(true));
        assert_eq!(b.limit, HARD_CAP);
        assert!(!b.try_extend(true));
    }
}
