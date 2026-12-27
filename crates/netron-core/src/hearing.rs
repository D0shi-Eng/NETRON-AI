//! الاستماع الدائم الموثوق: قبل إرسال المقطع للهمس نتحقق بنموذج Silero أن فيه كلاماً فعلاً،
//! وبعد النسخ نُسقط «هلوسات الصمت» المعروفة، ونطابق كلمة التنبيه مطابقة تقريبية
//! (الهمس يكتب «نيترم» و«نعطون» بدل «نيترون»).
//!
//! مرجع الحل (مشاريع مفتوحة المصدر): faster-whisper ‏vad_filter + قوائم حظر العبارات المهلوسة
//! (whisper-webui، whisper-timestamped)، والمطابقة التقريبية بدل نموذج تنبيه مدرَّب.

use crate::duplex::vad::{SileroVad, CHUNK};

/// نسبة نوافذ الكلام (احتمال Silero ≥ 0.5) وعددها في مقطع 16 كيلوهرتز.
pub fn speech_frames(samples: &[f32]) -> Result<usize, String> {
    let mut vad = SileroVad::new()?;
    let mut voiced = 0;
    for chunk in samples.as_chunks::<CHUNK>().0 {
        if vad.probability(chunk)? >= 0.5 {
            voiced += 1;
        }
    }
    Ok(voiced)
}

/// أقل كلام يُرسل للنسخ: 6 نوافذ ≈ 190 مللي ثانية («نيترون» وحدها ≈ 400 مللي ثانية).
pub const MIN_SPEECH_FRAMES: usize = 6;

/// عبارات يكتبها الهمس على الصمت أو الضجيج (معروفة من تقارير المجتمع ومن التجربة).
const HALLUCINATIONS: &[&str] = &[
    "وقالت بخير", "تقفل", "اشتركوا في القناة", "شكرا للمشاهدة", "شكرا على المشاهدة", "ترجمة نانسي قنقر", "نانسي قنقر",
    "موسيقى", "الهو", "تشعر", "لا تنسى الاشتراك", "شكراً لكم", "شكرا لكم", "السلام عليكم ورحمة الله وبركاته",
    "thank you", "thanks for watching", "thank you for watching", "please subscribe", "subtitles by", "you",
    "bye", "music", "applause", "silence",
];

/// تطبيع للمطابقة: حروف صغيرة، بلا تشكيل، توحيد الألف والياء والتاء المربوطة، بلا ترقيم.
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.to_lowercase().chars() {
        let mapped = match ch {
            '\u{064B}'..='\u{065F}' | '\u{0670}' | 'ـ' => continue,
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            'ؤ' => 'و',
            'ئ' => 'ي',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        out.push(mapped);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// هل النص هلوسة صمت؟ (عبارة معروفة، أو تكرار الكلمة نفسها، أو حرفان فقط).
pub fn is_hallucination(text: &str) -> bool {
    let norm = normalize(text);
    if norm.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
        return true;
    }
    if HALLUCINATIONS.iter().any(|h| normalize(h) == norm) {
        return true;
    }
    let words: Vec<&str> = norm.split(' ').collect();
    if words.len() >= 3 && words.iter().all(|w| *w == words[0]) {
        return true;
    }
    // «ووووووو»: حرف واحد مكرر
    let letters: Vec<char> = norm.chars().filter(|c| !c.is_whitespace()).collect();
    letters.len() >= 4 && letters.iter().all(|c| *c == letters[0])
}

fn edit_distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(row[j + 1] + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// أين تقع كلمة التنبيه في النص (فهرس الكلمة الأولى وعدد كلماتها)، بمطابقة تقريبية.
/// المسافة المسموحة: 1 للكلمات القصيرة (≤5 أحرف) و2 للأطول، ويجب أن يتطابق الحرف الأول أو الأخير.
pub fn find_wake(transcript: &str, phrases: &[String]) -> Option<(usize, usize)> {
    let norm = normalize(transcript);
    let words: Vec<&str> = norm.split(' ').filter(|w| !w.is_empty()).collect();
    for phrase in phrases {
        let target = normalize(phrase);
        if target.is_empty() {
            continue;
        }
        let parts = target.split(' ').count();
        let goal: Vec<char> = target.chars().collect();
        for start in 0..words.len() {
            for span in [parts, parts + 1].into_iter().filter(|s| *s >= 1 && start + s <= words.len()) {
                let candidate: Vec<char> = words[start..start + span].join(" ").chars().collect();
                // نسمح بلاصقة «يا» أو «ال» قبل الاسم («يانيترون»)
                let trimmed: Vec<char> = strip_prefix(&candidate);
                for option in [&candidate, &trimmed] {
                    let allowed = if goal.len() <= 5 { 1 } else { 2 };
                    let anchored = option.first() == goal.first() || option.last() == goal.last();
                    if anchored && option.len() + 2 >= goal.len() && edit_distance(option, &goal) <= allowed {
                        return Some((start, span));
                    }
                }
            }
        }
    }
    None
}

fn strip_prefix(word: &[char]) -> Vec<char> {
    for prefix in [&['ي', 'ا'][..], &['ا', 'ل'][..], &['ب'][..], &['و'][..]] {
        if word.len() > prefix.len() + 3 && word.starts_with(prefix) {
            return word[prefix.len()..].to_vec();
        }
    }
    word.to_vec()
}

/// الأمر بعد كلمة التنبيه («يا نيترون افتح البريد» ← «افتح البريد»).
pub fn command_after_wake(transcript: &str, phrases: &[String]) -> Option<String> {
    let (start, span) = find_wake(transcript, phrases)?;
    // الأمر يُعاد بكلمات المستخدم الأصلية (همزات وترقيم)، لا بالنص المطبّع.
    // كل كلمة أصلية قد تنتج أكثر من كلمة مطبّعة («what's» ← «what s»)، فنربط الفهارس.
    let mut owner: Vec<usize> = Vec::new();
    let originals: Vec<&str> = transcript.split_whitespace().collect();
    for (i, word) in originals.iter().enumerate() {
        for _ in normalize(word).split(' ').filter(|w| !w.is_empty()) {
            owner.push(i);
        }
    }
    let first = owner.get(start).copied().unwrap_or(0);
    let last = owner.get(start + span - 1).copied().unwrap_or(first);
    let fillers = ["يا", "هاي", "hey", "ok", "okay", "hi", "اوكي"];
    let keep = |w: &&&str| !fillers.contains(&normalize(w).as_str()) && !normalize(w).is_empty();
    let clean = |list: Vec<&str>| list.join(" ").trim_matches(|c: char| c == ',' || c == '،' || c == '.' || c.is_whitespace()).to_string();
    let rest = clean(originals.iter().skip(last + 1).filter(keep).copied().collect());
    let before = clean(originals.iter().take(first).filter(keep).copied().collect());
    // الأمر قبل الاسم أيضاً ممكن («افتح البريد يا نيترون»)
    Some(if rest.is_empty() { before } else { rest })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrases() -> Vec<String> {
        crate::voice::wake_phrases("NETRON", &[])
    }

    #[test]
    fn silence_hallucinations_are_dropped() {
        for text in ["وقالت بخير", "تقفل", "ووووووووو", "أكثر أكثر أكثر أكثر أكثر أكثر", "Thank you.", "الهو", "?"] {
            assert!(is_hallucination(text), "{text}");
        }
        for text in ["افتح البريد", "كم الساعة", "صباح الخير نيترون"] {
            assert!(!is_hallucination(text), "{text}");
        }
    }

    #[test]
    fn wake_word_is_found_in_misheard_spellings() {
        // تهجئات يكتبها الهمس عند سماع «نيترون»
        for text in ["هلا نيترم", "على نيتر", "صباح الخير نيترون استمع", "يا نترون", "Hey Netron, open mail", "يانيترون"] {
            assert!(find_wake(text, &phrases()).is_some(), "{text}");
        }
    }

    #[test]
    fn ordinary_speech_does_not_wake() {
        for text in ["وقالت بخير", "مرحبا كيف حالك", "نترك الموضوع", "هل أفضلت بأفضل", "the router is fine", "نتيجة الاختبار"] {
            assert!(find_wake(text, &phrases()).is_none(), "{text}");
        }
    }

    #[test]
    fn command_is_taken_after_or_before_the_name() {
        assert_eq!(command_after_wake("يا نيترون افتح البريد", &phrases()).unwrap(), "افتح البريد");
        assert_eq!(command_after_wake("افتح البريد يا نيترون", &phrases()).unwrap(), "افتح البريد");
        assert_eq!(command_after_wake("نيترون", &phrases()).unwrap(), "");
        // كلمات المستخدم الأصلية تبقى كما هي (لا «رسايل» ولا «الان»)
        assert_eq!(command_after_wake("يانيترون افتح البريد ولخص لي آخر رسائل", &phrases()).unwrap(), "افتح البريد ولخص لي آخر رسائل");
        assert_eq!(command_after_wake("Hey Netron, what's the weather today?", &phrases()).unwrap(), "what's the weather today?");
    }

    /// حالات اختبارات voice::hears_wake/strip_wake المحذوفة (بدّلها find_wake/command_after_wake).
    #[test]
    fn cases_from_the_removed_wake_helpers_still_hold() {
        assert!(find_wake("hey netron, status", &phrases()).is_some());
        assert!(find_wake("يا نيترون", &phrases()).is_some());
        assert!(find_wake("just the weather", &phrases()).is_none());
        assert!(find_wake("Hey Neutron what time is it", &phrases()).is_some());
        assert_eq!(command_after_wake("يا نترون، كم الساعة؟", &phrases()).unwrap(), "كم الساعة؟");
        assert_eq!(command_after_wake("Hey Neutron, open my calendar", &phrases()).unwrap(), "open my calendar");
    }

    #[test]
    fn silence_has_no_speech_frames() {
        let silence = vec![0.0f32; 16_000];
        assert_eq!(speech_frames(&silence).unwrap(), 0);
    }
}
