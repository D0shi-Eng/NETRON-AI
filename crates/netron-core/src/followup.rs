//! سياسة إكمال المهام (تصميم مستوحى من jcode، رخصة MIT).
//! وكيل كتب خطة ثم ردّ بلا أدوات وبنودها مفتوحة: يُذكَّر بإكمالها بدل التوقف المبكر.
//! - ميزانية 3 تذكيرات لقائمة مفتوحة لم تتغير؛ أي تقدم (تغيّر البنود المفتوحة) يعيدها.
//! - لا تذكير حين ينتظر قرار المستخدم (سؤال، تسجيل دخول) أو حين البنود المفتوحة كلها «waiting».

use crate::tools::PlanItem;

pub const MAX_POKES: u32 = 3;
/// بادئة رسالة التذكير الداخلية (لا تُحفظ في سجل المحادثة).
pub const POKE_PREFIX: &str = "[NETRON] Your plan still has open items";

#[derive(Debug, Default)]
pub struct FollowUp {
    used: u32,
    last_open: Vec<usize>,
}

/// بند مفتوح يُنتظر فيه المستخدم لا الوكيل.
fn is_open(item: &PlanItem) -> bool {
    item.status != "done" && item.status != "waiting"
}

/// الرد يطلب من المستخدم شيئاً (قرار، دخول، تأكيد): التوقف هنا صحيح.
pub fn waits_on_user(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    if t.ends_with('?') || t.ends_with('؟') {
        return true;
    }
    // عبارات طلب كاملة لا كلمات مفردة: «confirmed the login works» تقرير لا سؤال
    const ASKS: &[&str] = &[
        "please sign in", "please log in", "please login", "please confirm", "please approve", "you to log in", "you to sign in", "your approval", "need you to", "needs your", "need your",
        "waiting for you", "waiting for your", "confirm whether", "confirm that you", "confirm if", "can you confirm", "which one", "do you want",
        "سجّل الدخول", "سجل الدخول", "موافقتك", "أحتاج منك", "بانتظارك", "هل تريد", "أكّد لي", "أكد لي", "يرجى التأكيد", "يرجى تأكيد",
    ];
    ASKS.iter().any(|p| t.contains(p))
}

impl FollowUp {
    /// يعيد رسالة التذكير إن وجب الاستمرار، أو None للتوقف.
    pub fn next(&mut self, plan: &[PlanItem], reply: &str) -> Option<String> {
        let open: Vec<&PlanItem> = plan.iter().filter(|i| is_open(i)).collect();
        if open.is_empty() || waits_on_user(reply) {
            return None;
        }
        let ids: Vec<usize> = open.iter().map(|i| i.id).collect();
        if ids != self.last_open {
            // تقدّم أو خطة جديدة: ميزانية جديدة
            self.last_open = ids;
            self.used = 0;
        }
        if self.used >= MAX_POKES {
            return None;
        }
        self.used += 1;
        let list = open.iter().map(|i| format!("#{} {} ({})", i.id, i.title, i.status)).collect::<Vec<_>>().join("; ");
        Some(format!(
            "{POKE_PREFIX}: {list}. Continue now with the next one using tools. Mark each item done with todo(update) when it is really finished. \
If an item needs the user (login, a decision), mark it status \"waiting\" and say exactly what you need. If the plan is wrong, replace it with todo(set)."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(statuses: &[&str]) -> Vec<PlanItem> {
        statuses.iter().enumerate().map(|(i, s)| PlanItem { id: i + 1, title: format!("step {}", i + 1), status: (*s).into() }).collect()
    }

    #[test]
    fn pokes_open_plans_at_most_three_times_without_progress() {
        let mut f = FollowUp::default();
        let p = plan(&["done", "active", "pending"]);
        for _ in 0..MAX_POKES {
            let msg = f.next(&p, "Done with step 1.").expect("poke");
            assert!(msg.starts_with(POKE_PREFIX) && msg.contains("#2 step 2") && !msg.contains("#1 "));
        }
        assert_eq!(f.next(&p, "Done."), None, "budget exhausted");
        // تقدّم: البند 2 أُنجز → ميزانية جديدة
        assert!(f.next(&plan(&["done", "done", "active"]), "ok").is_some());
    }

    #[test]
    fn stops_when_finished_waiting_or_asking() {
        let mut f = FollowUp::default();
        assert_eq!(f.next(&plan(&["done", "done"]), "All done."), None);
        assert_eq!(f.next(&[], "hi"), None, "no plan, no poke");
        assert_eq!(f.next(&plan(&["done", "waiting"]), "Need your login."), None);
        assert_eq!(f.next(&plan(&["active"]), "Which folder should I use?"), None);
        assert_eq!(f.next(&plan(&["active"]), "أحتاج منك تسجيل الدخول إلى Gmail"), None);
        assert_eq!(f.next(&plan(&["active"]), "هل تريد المتابعة؟"), None);
        assert_eq!(f.next(&plan(&["active"]), "Please confirm the address first."), None);
        assert!(f.next(&plan(&["active"]), "I confirmed that the login page works.").is_some(), "a report is not a question");
    }
}
