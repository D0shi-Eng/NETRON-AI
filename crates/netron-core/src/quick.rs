//! أوامر فتح فورية بلا نموذج: «افتح يوتيوب»، «افتح التلقرام من سطح المكتب»، «open gmail».
//! سبب وجودها: كل أمر بسيط كان يمر بعدة دورات كاملة لنموذج المهام (عملية CLI جديدة لكل خطوة،
//! ومهلة 300 ث لكل خطوة عند التعليق) فيستغرق من ثوانٍ إلى دقائق، بينما الأداة نفسها تنفذ في أقل من ثانية.
//! المحلّل محافظ: أي كلمة غير معروفة (بحث، رسالة، سؤال) = لا مسار سريع، ويذهب الطلب للوكيل كما كان.

/// إجراء فوري ينفَّذ عبر الأدوات العادية (بوابة الأذونات نفسها).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickAction {
    /// فتح رابط؛ `chrome` = طلب المستخدم متصفح Google Chrome صراحة.
    Site { label: &'static str, url: &'static str, chrome: bool },
    /// فتح تطبيق سطح المكتب بالاسم.
    App { label: &'static str, app: &'static str },
}

struct Target {
    label: &'static str,
    aliases: &'static [&'static str],
    /// رابط الويب (None = تطبيق فقط).
    web: Option<&'static str>,
    /// اسم تطبيق سطح المكتب (None = موقع فقط).
    app: Option<&'static str>,
    /// المكان الافتراضي حين لا يحدد المستخدم: true = التطبيق.
    prefer_app: bool,
}

const TARGETS: &[Target] = &[
    Target { label: "YouTube", aliases: &["youtube", "يوتيوب", "اليوتيوب", "يوتوب", "اليوتوب"], web: Some("https://www.youtube.com/"), app: None, prefer_app: false },
    Target { label: "Gmail", aliases: &["gmail", "جيميل", "الجيميل", "جي ميل", "الجي ميل", "جيمل", "الجيمل"], web: Some("https://mail.google.com/mail/"), app: None, prefer_app: false },
    Target { label: "Google", aliases: &["google", "قوقل", "جوجل", "غوغل"], web: Some("https://www.google.com/"), app: None, prefer_app: false },
    Target { label: "Outlook", aliases: &["outlook", "اوتلوك", "الاوتلوك", "اوت لوك", "الاوت لوك", "هوتميل", "الهوتميل", "hotmail"], web: Some("https://outlook.live.com/mail/"), app: Some("Outlook"), prefer_app: true },
    Target { label: "TikTok", aliases: &["tiktok", "tik tok", "تيك توك", "التيك توك", "تيكتوك", "التيكتوك"], web: Some("https://www.tiktok.com/"), app: Some("TikTok"), prefer_app: true },
    Target { label: "Telegram", aliases: &["telegram", "تلقرام", "التلقرام", "تليقرام", "التليقرام", "تلجرام", "التلجرام", "تليجرام", "التليجرام", "تيليجرام", "التيليجرام", "تلغرام", "التلغرام"], web: Some("https://web.telegram.org/"), app: Some("Telegram"), prefer_app: true },
    Target { label: "WhatsApp", aliases: &["whatsapp", "واتساب", "الواتساب", "واتس اب", "الواتس اب", "الواتس"], web: Some("https://web.whatsapp.com/"), app: Some("WhatsApp"), prefer_app: true },
];

/// أفعال الفتح (لا بد من واحد منها).
const VERBS: &[&str] = &["افتح", "افتحلي", "افتحي", "فتح", "شغل", "شغللي", "ادخل", "ادخلني", "open", "launch", "start"];
/// كلمات مجاملة وحشو لا تغير المعنى.
const FILLER: &[&str] = &[
    "لو", "سمحت", "سمحتي", "من فضلك", "فضلك", "لي", "ممكن", "رجاء", "الرجاء", "بليز", "اذا", "تكرمت", "يا", "نترون", "netron",
    "الان", "الحين", "هلا", "طيب", "please", "can", "could", "would", "you", "the", "my", "me", "for", "up", "now", "pls", "hey",
    "على", "في", "عن", "طريق", "عبر", "من", "ب", "in", "on", "via", "with", "using", "from", "through", "a", "an",
];
/// تفضيل المتصفح.
const BROWSER: &[&str] = &["المتصفح", "متصفح", "بالمتصفح", "browser", "web", "الويب", "موقع", "الموقع", "site", "website"];
/// تفضيل Google Chrome تحديداً.
const CHROME: &[&str] = &["كروم", "الكروم", "بكروم", "chrome", "قوقل كروم", "جوجل كروم", "google chrome"];
/// تفضيل تطبيق سطح المكتب.
const DESKTOP: &[&str] = &["سطح المكتب", "سطح", "المكتب", "desktop", "app", "application", "تطبيق", "التطبيق", "برنامج", "البرنامج"];

#[derive(Clone, Copy, PartialEq)]
enum Token {
    Verb,
    Filler,
    Browser,
    Chrome,
    Desktop,
    Target(usize),
}

/// يوحّد النص: حروف صغيرة، بلا تشكيل أو تطويل، همزات موحّدة، بلا ترقيم.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            '\u{064B}'..='\u{065F}' | '\u{0670}' | 'ـ' => {}
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ى' => out.push('ي'),
            'ة' => out.push('ه'),
            c if c.is_alphanumeric() => out.push(c),
            _ => out.push(' '),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// يحلل أمراً قصيراً كاملاً إلى إجراء فوري، أو None إن كان فيه أي شيء آخر.
pub fn parse(input: &str) -> Option<QuickAction> {
    let text = normalize(input);
    if text.is_empty() || text.chars().count() > 120 {
        return None;
    }
    // قاموس العبارات: الأطول أولاً حتى تُلتقط «سطح المكتب» و«تيك توك» قبل كلماتها المفردة
    let mut phrases: Vec<(Vec<String>, Token)> = Vec::new();
    let mut add = |list: &[&str], token: Token| {
        for p in list {
            phrases.push((normalize(p).split(' ').map(String::from).collect(), token));
        }
    };
    add(VERBS, Token::Verb);
    add(FILLER, Token::Filler);
    add(BROWSER, Token::Browser);
    add(CHROME, Token::Chrome);
    add(DESKTOP, Token::Desktop);
    for (i, target) in TARGETS.iter().enumerate() {
        add(target.aliases, Token::Target(i));
    }
    phrases.sort_by_key(|p| std::cmp::Reverse(p.0.len()));

    let words: Vec<&str> = text.split(' ').collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    'scan: while i < words.len() {
        for (phrase, token) in &phrases {
            if words.len() - i >= phrase.len() && phrase.iter().zip(&words[i..]).all(|(a, b)| a == b) {
                tokens.push(*token);
                i += phrase.len();
                continue 'scan;
            }
        }
        // كلمة مجهولة: الطلب أكثر من أمر فتح بسيط
        return None;
    }
    if !tokens.contains(&Token::Verb) {
        return None;
    }
    let mut targets: Vec<usize> = tokens.iter().filter_map(|t| if let Token::Target(i) = t { Some(*i) } else { None }).collect();
    targets.dedup();
    let google = TARGETS.iter().position(|t| t.label == "Google").unwrap_or(usize::MAX);
    let mut chrome = tokens.contains(&Token::Chrome);
    // «افتح جوجل وادخل على اليوتيوب» / «يوتيوب عن طريق المتصفح قوقل»: قوقل هنا هو المتصفح
    if targets.len() == 2 && targets.contains(&google) {
        targets.retain(|t| *t != google);
        chrome = true;
    }
    let [index] = targets[..] else { return None };
    let target = &TARGETS[index];
    let wants_web = chrome || tokens.contains(&Token::Browser);
    let wants_app = tokens.contains(&Token::Desktop);
    if wants_web && wants_app {
        return None;
    }
    let use_app = match (target.app, target.web) {
        (Some(_), None) => true,
        (None, _) => false,
        (Some(_), Some(_)) => wants_app || (!wants_web && target.prefer_app),
    };
    if use_app {
        Some(QuickAction::App { label: target.label, app: target.app? })
    } else {
        Some(QuickAction::Site { label: target.label, url: target.web?, chrome })
    }
}

/// يستخرج المهمة من غلاف `task_goal` (مهام الصوت والمهام المجدولة) أو يعيد النص كما هو.
pub fn unwrap_goal(input: &str) -> (&str, bool) {
    if input.starts_with("Carry out this task completely now") {
        if let Some((_, task)) = input.rsplit_once("\nTask: ") {
            return (task, true);
        }
    }
    (input, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(label: &'static str, chrome: bool) -> Option<QuickAction> {
        let url = TARGETS.iter().find(|t| t.label == label).and_then(|t| t.web).unwrap();
        Some(QuickAction::Site { label, url, chrome })
    }
    fn app(label: &'static str) -> Option<QuickAction> {
        let app = TARGETS.iter().find(|t| t.label == label).and_then(|t| t.app).unwrap();
        Some(QuickAction::App { label, app })
    }

    #[test]
    fn plain_open_requests_map_to_instant_actions() {
        assert_eq!(parse("افتح لي اليوتيوب عن طريق المتصفح قوقل"), site("YouTube", true));
        assert_eq!(parse("افتح اليوتيوب"), site("YouTube", false));
        assert_eq!(parse("لو سمحت افتح جوجل.ادخل على اليوتيوب."), site("YouTube", true));
        assert_eq!(parse("افتح الجيميل"), site("Gmail", false));
        assert_eq!(parse("افتح لي الأوت لوك"), app("Outlook"));
        assert_eq!(parse("I need to open my Outlook, please."), None, "need/i are not known words → agent");
        assert_eq!(parse("open outlook in the browser"), site("Outlook", false));
        assert_eq!(parse("افتح تيك توك من سطح المكتب"), app("TikTok"));
        assert_eq!(parse("افتح التلقرام"), app("Telegram"));
        assert_eq!(parse("شغّل التليجرام لو سمحت"), app("Telegram"));
        assert_eq!(parse("Open YouTube in Chrome please"), site("YouTube", true));
        assert_eq!(parse("open gmail"), site("Gmail", false));
    }

    #[test]
    fn anything_more_than_a_plain_open_goes_to_the_agent() {
        assert_eq!(parse("افتح اليوتيوب وابحث عن أغاني فيروز"), None);
        assert_eq!(parse("ارسل ايميل لأحمد"), None);
        assert_eq!(parse("ما هو اليوتيوب"), None, "no verb");
        assert_eq!(parse("افتح اليوتيوب والتيك توك"), None);
        assert_eq!(parse("افتح التيك توك من سطح المكتب في المتصفح"), None, "contradiction");
        assert_eq!(parse("افتح ملف التقرير"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn task_wrapper_is_unwrapped() {
        let wrapped = crate::runtime::jobs::task_goal("افتح التلقرام");
        assert_eq!(unwrap_goal(&wrapped), ("افتح التلقرام", true));
        assert_eq!(unwrap_goal("افتح التلقرام"), ("افتح التلقرام", false));
    }
}
