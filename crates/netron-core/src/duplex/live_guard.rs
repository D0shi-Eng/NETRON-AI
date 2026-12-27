//! حواجز صدق الصوت الحي: ما يحق لـ Gemini قوله عن المهام يأتي من NETRON لا من خياله.
//! - كلام المستخدم الحرفي يرافق الهدف المفوَّض (كان Gemini يحوّل «أرسل» إلى «جهّز مسودة واطلب موافقتي»).
//! - كشف «ملاحظات نظام» يختلقها Gemini بصوته (مثل «[System] Task #4 resulted in success» لمهمة لم تُشغَّل).
//! - تحديثات تقدّم دورية للمهام الطويلة بدل الصمت حتى النهاية.

use std::time::Duration;

use serde_json::Value;

use super::live_tasks::Update;

/// حالة الجلسة التي تبقى عبر إعادة الاتصال.
#[derive(Default)]
pub struct LiveState {
    pub tasks: super::live_tasks::LiveTasks,
    pub words: UserWords,
    pub spoken: SpokenTurn,
    /// ادعاء تنفيذ بلا مهمة ينتظر مهلة قصيرة: Gemini قد ينهي الدور الصوتي ثم يستدعي الأداة بعده مباشرة
    /// (الحكم الفوري إنذار خاطئ).
    pub unstarted_since: Option<std::time::Instant>,
    /// أُلغيت المهام بأمر إيقاف في هذا الدور (لا يُكرر الإلغاء لكل جزء من التفريغ).
    pub stopped_this_turn: bool,
}

/// مهلة انتظار استدعاء الأداة بعد ادعاء التنفيذ.
pub const UNSTARTED_GRACE: Duration = Duration::from_millis(3_000);

impl LiveState {
    /// هل حان التصحيح؟ (مضت المهلة ولا تفويض ولا مهمة تجري)
    pub fn unstarted_due(&mut self) -> bool {
        match self.unstarted_since {
            Some(t) if t.elapsed() >= UNSTARTED_GRACE => {
                self.unstarted_since = None;
                !self.tasks.has_running()
            }
            _ => false,
        }
    }
}

/// بادئة خطوة «تنتظر موافقة المستخدم» (تُعلن فوراً لا دورياً).
pub const APPROVAL_WAIT: &str = "WAITING FOR THE USER'S APPROVAL on the screen card — ";

/// ملاحظة فورية لـ Gemini: المهمة معلقة على بطاقة الموافقة.
pub fn approval_note(id: u64, step: &str) -> String {
    let what = step.strip_prefix(APPROVAL_WAIT).unwrap_or(step);
    format!("[NETRON] Task #{id} is paused, waiting for the user to approve on the screen card: {what}. Tell the user now, in one short sentence in their language, to press Allow (سماح) on the card if they want it. Do not say it is working or pressing keys.")
}

/// كل كم يُبلَّغ المستخدم بتقدّم مهمة جارية.
pub const UPDATE_EVERY: Duration = Duration::from_secs(25);

/// أقصى طول لكلام المستخدم المرفق بالهدف.
const MAX_WORDS_CHARS: usize = 600;

/// مفتاح مقارنة الأهداف: تطبيع عربي (همزات، تاء مربوطة، ياء) بلا ترقيم أو مسافات زائدة.
pub fn goal_key(goal: &str) -> String {
    crate::hearing::normalize(goal)
}

/// كم دوراً سابقاً يرافق الهدف: الطلب قد يمتد على دورين («اصبر…» ثم «أرسل له…»)،
/// وأكثر من ذلك يخلط مهاماً منفصلة (طلب فيديو قديم مع مهمة بريد).
const CARRIED_TURNS: usize = 1;

/// كلام المستخدم الأخير فقط، مقسوماً بالأدوار: يُرفق بالهدف كما قيل ثم يُفرَّغ.
#[derive(Default)]
pub struct UserWords {
    /// الأدوار المكتملة الأحدث (بحد `CARRIED_TURNS`).
    previous: std::collections::VecDeque<String>,
    /// الدور الجاري.
    current: String,
}

impl UserWords {
    pub fn heard(&mut self, t: &str) {
        self.current.push_str(t);
        let count = self.current.chars().count();
        if count > MAX_WORDS_CHARS {
            self.current = self.current.chars().skip(count - MAX_WORDS_CHARS).collect();
        }
    }

    /// انتهى دور: الكلام يبقى مرشحاً لدور واحد تالٍ فقط ثم يسقط.
    pub fn turn_ended(&mut self) {
        let done = std::mem::take(&mut self.current);
        if done.trim().is_empty() {
            return;
        }
        self.previous.push_back(done);
        while self.previous.len() > CARRIED_TURNS {
            self.previous.pop_front();
        }
    }

    /// إلغاء مهمة أو بدء موضوع جديد: لا يُحمل شيء لما بعده.
    pub fn clear(&mut self) {
        self.previous.clear();
        self.current.clear();
    }

    /// كلام الدور الجاري (لكشف أمر الإيقاف).
    pub fn current(&self) -> &str {
        &self.current
    }

    /// الهدف كما صاغه Gemini + كلام المستخدم الأخير الحرفي، ثم يُفرَّغ.
    pub fn attach(&mut self, goal: &str) -> String {
        let mut parts: Vec<String> = self.previous.drain(..).collect();
        parts.push(std::mem::take(&mut self.current));
        let words = parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
        if words.is_empty() || goal_key(goal).contains(&goal_key(&words)) {
            return goal.to_string();
        }
        format!(
            "{goal}

The user's latest words for THIS request (speech-to-text, may contain misheard fragments in other languages; ignore those): «{words}»
These words are the user's current request. Earlier requests are separate tasks: do not continue or mix them in. If the goal above contradicts or weakens these words (for example the user said send and the goal says draft or ask approval, or the goal names a different task), follow these words."
        )
    }
}

/// كلمات الإيقاف (بعد التطبيع). «هوقف» تفريغ شائع لـ«وقف» باللهجة.
const STOP_WORDS: &[&str] = &["وقف", "اوقف", "وقفها", "اوقفها", "هوقف", "قف", "الغ", "الغي", "الغيها", "كنسل", "stop", "cancel", "abort"];
/// أمر الإيقاف جملة قصيرة؛ الطويلة كلام عادي فيه الكلمة عرضاً.
const STOP_MAX_WORDS: usize = 7;

/// هل هذا الكلام أمر إيقاف صريح للمهمة الجارية؟ حتمي بلا نموذج: كان الإلغاء يعتمد على Gemini
/// فقد يرد «ما فهمتك» وتستمر المهمة.
pub fn is_stop_command(text: &str) -> bool {
    let norm = crate::hearing::normalize(text);
    let words: Vec<&str> = norm.split_whitespace().collect();
    if words.is_empty() || words.len() > STOP_MAX_WORDS {
        return false;
    }
    // إملاء أو اقتباس («اكتب stop في الملف») ليس أمراً
    if words.iter().any(|w| DICTATION.contains(w)) {
        return false;
    }
    let negated = |i: usize| i > 0 && matches!(words[i - 1], "لا" | "ما" | "don't" | "dont" | "not" | "never");
    // الأمر يأتي في أول الكلام (بعد حشو مثل «خلاص/بس») لا في وسطه
    words.iter().enumerate().take(STOP_LEAD).any(|(i, w)| {
        let w = w.strip_prefix('و').filter(|r| STOP_WORDS.contains(r)).unwrap_or(w);
        STOP_WORDS.contains(&w) && !negated(i)
    })
}

/// أقصى موضع لكلمة الإيقاف من بداية الكلام.
const STOP_LEAD: usize = 3;
/// أفعال إملاء/بحث تجعل كلمة الإيقاف مادةً لا أمراً.
const DICTATION: &[&str] = &["اكتب", "قل", "ابحث", "write", "type", "say", "search", "named", "word"];

/// ملاحظة لـ Gemini بعد إيقاف حتمي.
pub fn stopped_note(ids: &[u64]) -> String {
    let list = ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(", ");
    format!("[NETRON] The user said stop, so NETRON already stopped task {list}. Confirm in one short sentence in the user's language that it stopped. Do not call cancel_task again and do not start anything.")
}

/// نص الدور الذي نطقه Gemini: يُجمع حتى نهاية الدور لكشف الاختلاق.
#[derive(Default)]
pub struct SpokenTurn {
    text: String,
    /// ما قاله المستخدم في هذا الدور (تفريغ الإدخال): أساس حكم لغة الرد.
    heard: String,
    /// استدعى أداة مهام في هذا الدور (تفويض/حالة/إلغاء)
    acted: bool,
}

/// حكم نهاية الدور.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Fine,
    /// نطق «ملاحظة نظام» بنفسه
    Fabricated,
    /// قال «أعمل عليه/فتحت/أرسلت» ولا مهمة بدأت ولا مهمة تجري
    ClaimedWithoutTask,
    /// ردّ على تفريغ بلغة غير مسموحة (سمع خطأ) بدل أن يطلب التوضيح
    Misheard,
    /// تكلم المستخدم بلغة مسموحة فردّ بلغة أخرى
    WrongLanguage(&'static str),
}

/// جملة طلب التوضيح.
pub const MISHEARD_AR: &str = "ترا ما فهمتك، ممكن توضح لي وش تقصد؟";
const MISHEARD_EN: &str = "Sorry, I didn't catch that. Could you say it again?";
/// علامات أن الرد طلبُ توضيح لا جوابٌ على كلام مسموع خطأً.
const CLARIFY_MARKERS: &[&str] = &["ما فهمت", "لم أفهم", "لم افهم", "ممكن توضح", "وضح لي", "أعد ما قلت", "اعد ما قلت", "didn't catch", "did not catch", "say it again", "could you repeat", "please repeat that", "didn't understand"];

/// تصحيح بعد الرد على كلام مسموع خطأً: قل جملة التوضيح بلغة المستخدم الأولى، ولا تنفذ شيئاً.
pub fn misheard_correction(allowed: &[String]) -> String {
    let phrase = if allowed.first().map(String::as_str) == Some("en") { MISHEARD_EN } else { MISHEARD_AR };
    format!("[NETRON] The user's last words were not understood: speech-to-text heard another language. Do not act on them. Say only: {phrase}")
}

/// تصحيح بعد الرد بلغة غير لغة المستخدم.
pub fn wrong_language_correction(lang: &str) -> String {
    let name = crate::language::name(lang);
    format!("[NETRON] The user spoke {name}, but you answered in another language. Repeat your last answer now, in {name} only, without mentioning this note.")
}

impl SpokenTurn {
    pub fn said(&mut self, t: &str) {
        self.text.push_str(t);
    }

    pub fn heard(&mut self, t: &str) {
        self.heard.push_str(t);
    }

    pub fn acted(&mut self) {
        self.acted = true;
    }

    /// يُستدعى عند نهاية الدور. `running` = توجد مهمة جارية الآن.
    pub fn end(&mut self, running: bool, allowed: &[String]) -> Verdict {
        // يُحكم فقط على كلام واضح اللغة: خليط عربي بمصطلحات إنجليزية أو كلمة قصيرة ليسا تبديلاً للغة
        let user = crate::language::clear_language(&self.heard);
        let reply = crate::language::clear_language(&self.text);
        let foreign = user.is_some_and(|l| !allowed.iter().any(|a| a == l));
        let clarifies = CLARIFY_MARKERS.iter().any(|m| self.text.to_lowercase().contains(m));
        let wrong_language = match (user, reply) {
            (Some(u), Some(r)) if !foreign && u != r => Some(u),
            _ => None,
        };
        let verdict = if is_fabricated(&self.text) {
            Verdict::Fabricated
        } else if foreign && !self.text.trim().is_empty() && !clarifies {
            Verdict::Misheard
        } else if let Some(lang) = wrong_language {
            Verdict::WrongLanguage(lang)
        } else if !self.acted && !running && claims_action(&self.text) {
            Verdict::ClaimedWithoutTask
        } else {
            Verdict::Fine
        };
        self.text.clear();
        self.heard.clear();
        self.acted = false;
        verdict
    }
}

/// عبارات تدّعي تنفيذاً جارياً أو منجزاً (بعد التطبيع العربي: بلا همزات).
const ACTION_CLAIMS: &[&str] = &[
    "اعمل على", "اشتغل على", "بدات", "جاري", "سأقوم", "ساقوم", "اقوم الان", "اقوم ب", "بصدد", "انا الان", "على وشك", "سافتح", "سارسل", "سانشي",
    "تم فتح", "تم ارسال", "تم انشاء", "تم تجهيز", "فتحت", "ارسلت", "جهزت", "انشات", "قيد التنفيذ",
    // ادعاء فشل/خطأ بلا مهمة («حدث خطأ أثناء إنشاء البريد» ولا أداة استُدعيت)
    "حدث خطا", "مشكله تقنيه", "تعذر", "فشلت المهمه", "فشل الارسال", "there was an error", "an error occurred", "failed to",
    "working on", "i'm opening", "i am opening", "i'll open", "i will open", "i'll send", "i will send", "sending it", "i opened", "i sent", "has been sent", "is now open", "started the task",
];

/// نص ملاحظة من NETRON (لا يصلح هدفاً لمهمة).
pub fn is_note(goal: &str) -> bool {
    let t = goal.trim_start();
    t.starts_with("[NETRON]") || t.starts_with("[System]")
}

/// هل يدّعي الكلام تنفيذاً؟
pub fn claims_action(spoken: &str) -> bool {
    let norm = crate::hearing::normalize(spoken);
    ACTION_CLAIMS.iter().any(|c| norm.contains(&crate::hearing::normalize(c)))
}

/// سياق صامت لـ Gemini (لا يطلب رداً): العقل الحالي. يُرسل عند البدء وكلما تغيّر.
pub fn brain_context(brain: &Result<String, String>) -> Value {
    let text = match brain {
        Ok(b) => format!("[NETRON] Context (do not reply to this): the task brain right now is {b}. When asked which model/brain runs NETRON's tasks, answer with exactly this provider and model, immediately."),
        Err(e) => format!("[NETRON] Context (do not reply to this): no task brain is ready right now: {e}"),
    };
    serde_json::json!({ "clientContent": { "turns": [{ "role": "user", "parts": [{ "text": text }] }], "turnComplete": false } })
}

/// تصحيح بعد ادعاء تنفيذ بلا مهمة.
pub fn unstarted_correction() -> String {
    "[NETRON] Check: you just told the user you are doing or did something, but NO task was started and none is running. \
If the user asked for an action, call delegate_task NOW with their exact request and every detail they gave (do not ask again for details already given), then say only that you started it. \
If you have not started anything, tell the user plainly that nothing has been done yet."
        .to_string()
}

/// ملاحظات المهام تصل من NETRON نصاً ولا تُنطق كما هي؛ نطقها يعني أن Gemini اختلقها أو قرأها حرفياً.
pub fn is_fabricated(spoken: &str) -> bool {
    let lower = spoken.to_lowercase();
    lower.contains("[system]") || lower.contains("[netron]") || lower.contains("status: done") || lower.contains("status: blocked")
}

/// تصحيح يُرسل لـ Gemini بعد اختلاق: الحالة الحقيقية من السجل.
pub fn correction(status: &Value) -> String {
    format!(
        "[NETRON] Correction: you just spoke a task/system note yourself. Only NETRON reports task results, and you must never read notes aloud or invent them. \
The real state now (only source of truth): {status}. Tell the user in one or two short sentences, in their language, what is really true now, and apologise briefly for the wrong statement."
    )
}

/// ملاحظة نتيجة مهمة حقيقية لـ Gemini.
pub fn task_note(id: u64, ok: bool, text: &str, took: Option<Duration>, brain: Option<&str>) -> String {
    let took = took.map(|t| format!(" Measured duration: {:.1} s.", t.as_secs_f64())).unwrap_or_default();
    let by = brain.map(|b| format!(" Executed by task brain: {b}.")).unwrap_or_default();
    let head = if ok {
        format!("SUCCEEDED. Result reported by the task brain: {text}.")
    } else {
        format!("FAILED. Exact error: {text}. Tell the user this exact reason in plain words (for example a 429 means the provider's quota or rate limit is exhausted); do not replace it with another reason.")
    };
    format!(
        "[NETRON] Task #{id} {head}{by}{took} Say it to the user briefly and truthfully in the language the user is speaking (not the language of this note). \
Do not read this note aloud and do not add anything the result does not say: if the result says a draft was opened, say a draft was opened, not that it was sent."
    )
}

/// تحديث تقدّم دوري لـ Gemini لينقله للمستخدم بجملة قصيرة.
pub fn update_note(u: &Update) -> String {
    let step = u.step.as_deref().unwrap_or("thinking (no tool used yet)");
    format!(
        "[NETRON] Progress of task #{}: still running for {} s, {} tool steps so far, current step: {step}. \
Tell the user in one short sentence in their language that it is still working and what this exact step is (translate the tool and its detail plainly); do not add steps, guesses or stages that are not in this note, and do not claim it finished."
        , u.id, u.seconds, u.steps
    )
}

#[cfg(test)]
mod tests {

    fn allowed() -> Vec<String> {
        vec!["ar".into(), "en".into()]
    }

    /// سؤال بالعربية ورد بالإنجليزية.
    #[test]
    fn an_english_reply_to_arabic_speech_is_caught() {
        let mut turn = SpokenTurn::default();
        turn.heard("هل تقدر تشغل موسيقى يعني عندك في الخلفية؟");
        turn.said("NETRON can control Spotify or open YouTube links for music.");
        assert_eq!(turn.end(false, &allowed()), Verdict::WrongLanguage("ar"));
        let mut ok = SpokenTurn::default();
        ok.heard("هل تقدر تشغل موسيقى؟");
        ok.said("أكيد، أقدر أشغل لك موسيقى من سبوتيفاي.");
        assert_eq!(ok.end(false, &allowed()), Verdict::Fine);
    }

    /// تفريغ خاطئ بلغة أخرى لا يُرد عليه كأنه طلب؛ المطلوب «ترا ما فهمتك».
    #[test]
    fn a_reply_to_misheard_foreign_speech_is_caught() {
        let mut turn = SpokenTurn::default();
        turn.heard("नमस्ते, आज मौसम कैसा है");
        turn.said("مثل ما ذكرت سابقاً، عندي أربع مهارات محملة.");
        assert_eq!(turn.end(false, &allowed()), Verdict::Misheard);
        let mut asked = SpokenTurn::default();
        asked.heard("नमस्ते, आज मौसम कैसा है");
        asked.said("ترا ما فهمتك، ممكن توضح لي وش تقصد؟");
        assert_eq!(asked.end(false, &allowed()), Verdict::Fine);
    }

    /// كلام عربي فيه مصطلحات إنجليزية، أو كلمة إنجليزية قصيرة، لا يعني أن المستخدم تكلم بالإنجليزية.
    #[test]
    fn mixed_or_short_speech_does_not_trigger_a_language_correction() {
        let mut mixed = SpokenTurn::default();
        mixed.heard("اشرح the API for Windows");
        mixed.said("واجهة البرمجة في ويندوز تسمح للتطبيقات بالتواصل مع النظام.");
        assert_eq!(mixed.end(false, &allowed()), Verdict::Fine);
        let mut short = SpokenTurn::default();
        short.heard("with");
        short.said("ترا ما فهمتك، ممكن توضح لي وش تقصد؟");
        assert_eq!(short.end(false, &allowed()), Verdict::Fine);
    }

    /// وجود كلمة «repeat» عرضاً في رد عادي كان يخفي الرد على كلام مسموع خطأً.
    #[test]
    fn an_incidental_word_is_not_a_clarification() {
        let mut turn = SpokenTurn::default();
        turn.heard("Привет, как дела у тебя сегодня?");
        turn.said("Please repeat the deployment tomorrow.");
        assert_eq!(turn.end(false, &allowed()), Verdict::Misheard);
    }

    #[test]
    fn corrections_name_the_exact_phrases() {
        assert!(misheard_correction(&allowed()).contains(MISHEARD_AR));
        assert!(wrong_language_correction("ar").contains("Arabic"));
    }

    use super::*;

    #[test]
    fn user_words_ride_with_the_goal_and_win_over_a_weaker_rewrite() {
        let mut w = UserWords::default();
        w.heard("افتح الملف وانسخ العنوان منه ");
        w.heard("وأرسل له السلام عليكم");
        let goal = w.attach("Compose a draft and ask me to approve sending it.");
        assert!(goal.contains("وأرسل له السلام عليكم"));
        assert!(goal.contains("follow these words"));
        // يُفرَّغ بعد الإرفاق: التفويض التالي لا يحمل كلاماً قديماً
        assert_eq!(w.attach("افتح يوتيوب"), "افتح يوتيوب");
    }

    /// مهمة جديدة لا تحمل طلب أغنية قديماً ولا أحاديث الأدوار السابقة.
    #[test]
    fn an_old_request_from_earlier_turns_never_rides_with_a_new_task() {
        let mut w = UserWords::default();
        for turn in ["Play some jazz.", "لحظة من فضلك.", "شاهد الفيديو الجديد", "هل وصل البريد؟"] {
            w.heard(turn);
            w.turn_ended();
        }
        w.heard("ادخل على الاوت لوك التطبيق وارسل له السلام عليكم");
        let goal = w.attach("Send the email via the Outlook app.");
        assert!(goal.contains("الاوت لوك"));
        assert!(!goal.contains("jazz") && !goal.contains("الفيديو") && !goal.contains("لحظة"), "{goal}");
    }

    /// الطلب الممتد على دورين يبقى كاملاً.
    #[test]
    fn the_previous_turn_still_rides_once() {
        let mut w = UserWords::default();
        w.heard("ادخل على الاوت لوك");
        w.turn_ended();
        w.heard("وأرسل له السلام عليكم");
        let goal = w.attach("Send email");
        assert!(goal.contains("ادخل على الاوت لوك") && goal.contains("وأرسل له السلام عليكم"));
    }

    /// أوامر إيقاف بصيغها الشائعة، وجمل عادية لا تُلغي شيئاً.
    #[test]
    fn stop_commands_are_recognised_without_the_model() {
        for t in ["خلاص وقف وقف المهمة", "هوقف المهمة", "وقف المهمة", "ألغِ المهمة", "اوقفها", "Stop", "cancel it", "بس وقف"] {
            assert!(is_stop_command(t), "{t}");
        }
        for t in ["لا توقف", "لا وقف خلها تكمل", "ما وقف", "write stop in the file", "do not stop", "اكتب وقف في الملف", "المفروض ما توقف ابدا", "افتح المتصفح ثم رتب المواعيد حسب التاريخ ثم وقف عند يوم الخميس", "موقف السيارات", "رتب الملفات"] {
            assert!(!is_stop_command(t), "{t}");
        }
    }

    #[test]
    fn cancel_clears_everything() {
        let mut w = UserWords::default();
        w.heard("شغل الأغنية");
        w.turn_ended();
        w.clear();
        assert_eq!(w.attach("Send email"), "Send email");
    }

    #[test]
    fn identical_words_are_not_duplicated() {
        let mut w = UserWords::default();
        w.heard("افتح يوتيوب");
        assert_eq!(w.attach("افتح يوتيوب."), "افتح يوتيوب.");
    }

    #[test]
    fn fabricated_system_notes_are_caught() {
        let mut t = SpokenTurn::default();
        t.said("[System] Task #4 resulted in success. ");
        t.said("The draft was created.");
        assert_eq!(t.end(false, &[]), Verdict::Fabricated);
        t.said("الطقس اليوم جميل.");
        assert_eq!(t.end(false, &[]), Verdict::Fine, "a normal sentence after the reset is not flagged");
        assert!(is_fabricated("Outlook is open. STATUS: DONE"));
    }

    /// «أنا أعمل على ذلك الآن» بلا delegate_task.
    #[test]
    fn claiming_work_without_a_task_is_caught_but_real_work_is_not() {
        let mut t = SpokenTurn::default();
        t.said("أنا أعمل على ذلك الآن.");
        assert_eq!(t.end(false, &[]), Verdict::ClaimedWithoutTask);
        t.said("أنا أقوم بفتح مسودة البريد الإلكتروني لتتمكن من إرساله.");
        assert_eq!(t.end(false, &[]), Verdict::ClaimedWithoutTask);
        // فوّض في الدور نفسه: صادق
        t.acted();
        t.said("بدأت العمل على طلبك.");
        assert_eq!(t.end(false, &[]), Verdict::Fine);
        // مهمة تجري فعلاً: «لا يزال قيد التنفيذ» صادق
        t.said("طلبك قيد التنفيذ.");
        assert_eq!(t.end(true, &[]), Verdict::Fine);
        // حديث عادي لا يُعدّ ادعاء تنفيذ
        t.said("عقل المهام الحالي هو cli-claude والنموذج haiku.");
        assert_eq!(t.end(false, &[]), Verdict::Fine);
        assert!(claims_action("Sure, I'm opening Outlook now."));
        assert!(claims_action("I apologize, but there was an error when trying to create that email."));
        assert!(claims_action("حدثت مشكلة تقنية عند محاولة إرسال البريد."));
        let ctx = brain_context(&Ok("provider cli-codex, model gpt-6-sol".into()));
        assert_eq!(ctx["clientContent"]["turnComplete"], false, "context must not trigger a reply");
        assert!(ctx["clientContent"]["turns"][0]["parts"][0]["text"].as_str().unwrap().contains("gpt-6-sol"));
        // مهلة الادعاء: تُلغى بالتفويض، وتُطلق بعد انقضائها فقط
        let mut s = LiveState { unstarted_since: Some(std::time::Instant::now()), ..Default::default() };
        assert!(!s.unstarted_due(), "still within the grace period");
        s.unstarted_since = Some(std::time::Instant::now() - UNSTARTED_GRACE);
        assert!(s.unstarted_due());
        assert!(!s.unstarted_due(), "fires once");
        // إعلان نتيجة حقيقية وصلت من NETRON في هذا الدور: صادق
        t.acted();
        t.said("تم العثور على العنوان وفتحت المسودة.");
        assert_eq!(t.end(false, &[]), Verdict::Fine);
        assert!(is_note("[NETRON] Check: you just told") && !is_note("أرسل بريداً"));
    }

    #[test]
    fn failure_note_carries_the_exact_error_and_brain() {
        let n = task_note(2, false, "Provider HTTP 429 Too Many Requests", Some(Duration::from_millis(1500)), Some("gemini-api / gemini-4-argon"));
        assert!(n.starts_with("[NETRON] Task #2 FAILED. Exact error: Provider HTTP 429"));
        assert!(n.contains("Executed by task brain: gemini-api / gemini-4-argon.") && n.contains("1.5 s"));
        let ok = task_note(3, true, "opened a draft", None, None);
        assert!(ok.contains("SUCCEEDED") && ok.contains("not that it was sent"));
    }

    #[test]
    fn progress_update_names_the_step() {
        let n = update_note(&Update { id: 5, seconds: 30, steps: 2, step: Some("using read_file".into()) });
        assert!(n.contains("task #5") && n.contains("30 s") && n.contains("using read_file"));
    }
}
