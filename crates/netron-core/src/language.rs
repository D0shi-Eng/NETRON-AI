//! لغات الرد المسموحة: يختارها المستخدم، وتُفرض في تعليمات النموذج وفي التعرف على الكلام
//! وفي فحص الرد بعد توليده (رد بلغة غير مسموحة يُعاد كتابته مرة واحدة).

/// اللغات التي يمكن للمستخدم السماح بها (رمز قصير، اسم للنموذج).
pub const LANGUAGES: &[(&str, &str)] = &[
    ("ar", "Arabic"),
    ("en", "English"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("de", "German"),
    ("it", "Italian"),
    ("nl", "Dutch"),
    ("pt", "Portuguese"),
    ("tr", "Turkish"),
    ("ur", "Urdu"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
];

/// رمز قصير من رمز كامل («ar-SA» ← «ar»).
pub fn short(code: &str) -> String {
    code.split(['-', '_']).next().unwrap_or("").trim().to_lowercase()
}

pub fn name(code: &str) -> &'static str {
    let code = short(code);
    LANGUAGES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n).unwrap_or("English")
}

/// القائمة الفعلية: رموز معروفة بلا تكرار؛ قائمة فارغة = لغة الصوت + الإنجليزية.
pub fn effective(configured: &[String], voice_language: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for code in configured.iter().map(|c| short(c)) {
        if LANGUAGES.iter().any(|(c, _)| *c == code) && !out.contains(&code) {
            out.push(code);
        }
    }
    if out.is_empty() {
        let primary = short(voice_language);
        if LANGUAGES.iter().any(|(c, _)| *c == primary) {
            out.push(primary);
        }
        if !out.iter().any(|c| c == "en") {
            out.push("en".into());
        }
    }
    out
}

/// قاعدة صارمة للنموذج. الأولى في القائمة هي اللغة الافتراضية.
pub fn rule(allowed: &[String]) -> String {
    let names: Vec<&str> = allowed.iter().map(|c| name(c)).collect();
    let primary = names.first().copied().unwrap_or("English");
    format!(
        "LANGUAGE RULE (strict, set by the user): you may reply ONLY in {}. Each reply is in exactly ONE language: the language of the user's latest message (English question = English reply, Arabic question = Arabic reply). \
The app's interface language and voice setting do not decide it, and you never translate or repeat the answer in a second language. \
If it is in any other language, or the speech transcript looks like another language, reply in {primary}. Never reply in any other language, not even one sentence. \
Decide the language from the user's LATEST message only: an earlier switch never carries over, so if they speak Arabic again, reply in Arabic again. \
A single word or a short fragment in another language (often a speech-to-text error such as \"with\" or \"inglés\") is not a request to switch; switch only when the user clearly asks for it in a full sentence.",
        names.join(" or ")
    )
}

/// أقل عدد أحرف وأدنى نسبة للكتابة الغالبة كي تُعد لغة النص «واضحة».
const CLEAR_MIN_LETTERS: usize = 10;
const CLEAR_SHARE_PERCENT: usize = 80;

/// لغة النص إن كانت واضحة: نص كافٍ وكتابة واحدة تغلب عليه (≥80%). الخليط والكلمات القصيرة = None.
pub fn clear_language(text: &str) -> Option<&'static str> {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() < CLEAR_MIN_LETTERS {
        return None;
    }
    let arabic = letters.iter().filter(|c| matches!(**c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)).count();
    let latin = letters.iter().filter(|c| c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(*c)).count();
    let dominant = arabic.max(latin).max(letters.len() - arabic - latin);
    if dominant * 100 < letters.len() * CLEAR_SHARE_PERCENT {
        return None;
    }
    // كلمة عربية وسط مصطلحات إنجليزية («اشرح the API») = عربي بمصطلحات، لا طلب إنجليزي
    if latin == dominant && arabic >= 3 {
        return None;
    }
    guess(text)
}

/// تخمين لغة نص (يكفي لكشف رد بلغة خاطئة؛ ليس كاشفاً عاماً).
pub fn guess(text: &str) -> Option<&'static str> {
    let mut arabic = 0usize;
    let mut latin = 0usize;
    let mut cjk = 0usize;
    let mut kana = 0usize;
    let mut hangul = 0usize;
    // أبجديات أخرى (ديفاناغاري، سيريلية، يونانية، عبرية، تايلندية...): كانت لا تُحسب فلا يُكشف تفريغ بلغة غريبة
    let mut other = 0usize;
    for ch in text.chars() {
        match ch as u32 {
            0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => arabic += 1,
            0x3040..=0x30FF => kana += 1,
            0xAC00..=0xD7AF => hangul += 1,
            0x4E00..=0x9FFF => cjk += 1,
            _ if ch.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&ch) => latin += 1,
            _ if ch.is_alphabetic() => other += 1,
            _ => {}
        }
    }
    let total = arabic + latin + cjk + kana + hangul + other;
    if total < 3 {
        return None;
    }
    if other * 2 >= total {
        return Some("other");
    }
    if arabic * 2 >= total {
        return Some(if text.chars().any(|c| matches!(c, 'ٹ' | 'ڈ' | 'ڑ' | 'ں' | 'ے')) { "ur" } else { "ar" });
    }
    if hangul * 2 >= total {
        return Some("ko");
    }
    if kana > 0 && (kana + cjk) * 2 >= total {
        return Some("ja");
    }
    if cjk * 2 >= total {
        return Some("zh");
    }
    if latin * 2 < total {
        return None;
    }
    latin_language(text)
}

/// كلمات وظيفية شائعة لكل لغة لاتينية.
const STOPWORDS: &[(&str, &[&str])] = &[
    ("en", &["the", "and", "is", "are", "you", "to", "of", "it", "that", "this", "with", "for", "i", "what", "have", "can", "your", "will", "be"]),
    ("es", &["el", "la", "los", "las", "que", "es", "y", "de", "en", "un", "una", "por", "para", "con", "no", "lo", "está", "qué", "puedo", "usted", "tu", "hola", "como", "cómo", "pero", "más", "muy", "aquí"]),
    ("fr", &["le", "la", "les", "est", "et", "de", "un", "une", "je", "vous", "que", "pour", "pas", "avec", "dans", "ce", "qui", "sur", "bonjour", "c'est"]),
    ("de", &["der", "die", "das", "und", "ist", "ich", "sie", "nicht", "mit", "ein", "eine", "zu", "auf", "für", "wie", "was", "bitte"]),
    ("it", &["il", "la", "che", "è", "e", "di", "un", "una", "per", "non", "con", "sono", "ciao", "come", "questo", "anche"]),
    ("pt", &["o", "a", "os", "as", "que", "é", "e", "de", "um", "uma", "não", "com", "para", "você", "olá", "como", "está"]),
    ("nl", &["de", "het", "een", "en", "is", "ik", "je", "niet", "van", "dat", "met", "voor", "wat", "hoe"]),
    ("tr", &["ve", "bir", "bu", "için", "ne", "nasıl", "ben", "sen", "değil", "var", "merhaba", "evet"]),
];

fn latin_language(text: &str) -> Option<&'static str> {
    let words: Vec<String> = text
        .split(|c: char| !(c.is_alphabetic() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    if words.is_empty() {
        return None;
    }
    let mut best: Option<(&'static str, usize)> = None;
    for (code, list) in STOPWORDS {
        let hits = words.iter().filter(|w| list.contains(&w.as_str())).count();
        if hits > best.map(|(_, h)| h).unwrap_or(0) {
            best = Some((code, hits));
        }
    }
    // نص لاتيني بلا كلمات وظيفية معروفة (أسماء، أوامر، شيفرة) لا يُحكم عليه
    best.filter(|(_, hits)| *hits >= 2 || words.len() <= 3 && *hits >= 1).map(|(c, _)| c)
}

/// هل الرد مكتوب بلغة غير مسموحة؟ (غير المؤكد لا يُعد مخالفة).
pub fn violates(text: &str, allowed: &[String]) -> Option<&'static str> {
    // الشيفرة والمسارات لا تُحسب: نفحص النص خارج كتل ```
    let prose: String = text.split("```").step_by(2).collect::<Vec<_>>().join(" ");
    let found = guess(&prose)?;
    (!allowed.iter().any(|c| c == found)).then_some(found)
}

#[cfg(test)]
mod tests {

    /// الرد بلغة واحدة فقط هي لغة سؤال المستخدم، مهما كانت لغة الواجهة أو الصوت.
    #[test]
    fn the_rule_demands_one_language_mirrored_from_the_question() {
        let r = super::rule(&["ar".to_string(), "en".to_string()]);
        assert!(r.contains("exactly ONE language"), "{r}");
        assert!(r.contains("never translate"), "{r}");
        let p = crate::agent::system_prompt("N", "", "", "Arabic", "neutral", "", &[], &crate::agent::Situation { time: String::new(), weather: String::new(), system: String::new(), now_playing: String::new() });
        assert!(!p.contains("Default reply language"), "{p}");
    }

    /// تفريغ بأبجدية أخرى يُكشف فلا يُرد عليه كأنه كلام حقيقي.
    #[test]
    fn other_scripts_are_detected_as_foreign() {
        assert_eq!(guess("नमस्ते, आज मौसम कैसा है"), Some("other"));
        assert_eq!(guess("Привет, как дела?"), Some("other"));
        assert_eq!(guess("السلام عليكم"), Some("ar"));
    }

    use super::*;

    fn codes(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_setting_means_voice_language_and_english() {
        assert_eq!(effective(&[], "ar-SA"), codes(&["ar", "en"]));
        assert_eq!(effective(&codes(&["ar-SA", "ar", "xx"]), "en-US"), codes(&["ar"]));
    }

    #[test]
    fn rule_names_only_the_allowed_languages() {
        let r = rule(&codes(&["ar", "en"]));
        assert!(r.contains("ONLY in Arabic or English") && r.contains("reply in Arabic"));
        assert!(!r.contains("Spanish"));
    }

    /// نسخ خاطئ لكلمة («with»، «inglés») لا يقلب لغة الرد. القاعدة: لغة آخر رسالة فقط، وكلمة مفردة لا تغيّر اللغة.
    #[test]
    fn rule_follows_the_latest_message_and_ignores_single_odd_words() {
        let r = rule(&codes(&["ar", "en"]));
        assert!(r.contains("LATEST message"), "{r}");
        assert!(r.contains("single word"), "{r}");
    }

    #[test]
    fn detects_spanish_reply_when_only_arabic_and_english_are_allowed() {
        let allowed = codes(&["ar", "en"]);
        assert_eq!(violates("¡Hola! ¿Cómo estás? Estoy aquí para ayudarte con lo que necesites.", &allowed), Some("es"));
        assert_eq!(violates("صباح النور، كيف أقدر أساعدك؟", &allowed), None);
        assert_eq!(violates("Good morning, what can I do for you today?", &allowed), None);
        // شيفرة داخل الرد لا تُحسب لغة
        assert_eq!(violates("تم.\n```\nel la que es de\n```", &allowed), None);
        assert_eq!(violates("Bonjour, je suis là pour vous aider.", &codes(&["ar"])), Some("fr"));
    }

    #[test]
    fn short_or_ambiguous_text_is_not_judged() {
        assert_eq!(guess("OK"), None);
        assert_eq!(guess("NETRON v1.2"), None);
    }
}
