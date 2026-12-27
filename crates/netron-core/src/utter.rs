//! تجهيز النص للنطق: اكتشاف لغة الرد، إزالة رموز ماركداون والروابط،
//! وتقسيم الردود الطويلة إلى مقاطع بحدود الجمل.
//! سبب وجودها: صوت إنجليزي كان يُطلب لقراءة رد عربي فيفشل ويسقط إلى صوت ويندوز الآلي.


/// حد طول المقطع الواحد المرسل لمحرك النطق.
pub const CHUNK_CHARS: usize = 700;

fn in_range(c: char, a: u32, b: u32) -> bool {
    (a..=b).contains(&(c as u32))
}

/// يحدد لغة النطق من نص الرد نفسه؛ وإلا يعيد اللغة المختارة في الإعدادات.
pub fn detect_language(text: &str, fallback: &str) -> String {
    let (mut arabic, mut latin, mut han, mut kana, mut hangul) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for c in text.chars() {
        if in_range(c, 0x0600, 0x06FF) || in_range(c, 0x0750, 0x077F) || in_range(c, 0xFB50, 0xFDFF) || in_range(c, 0xFE70, 0xFEFF) {
            arabic += 1;
        } else if c.is_ascii_alphabetic() || in_range(c, 0x00C0, 0x024F) {
            latin += 1;
        } else if in_range(c, 0x3040, 0x30FF) {
            kana += 1;
        } else if in_range(c, 0x4E00, 0x9FFF) {
            han += 1;
        } else if in_range(c, 0xAC00, 0xD7AF) {
            hangul += 1;
        }
    }
    let total = arabic + latin + han + kana + hangul;
    if total == 0 {
        return fallback.into();
    }
    if arabic * 2 >= total {
        return "ar-SA".into();
    }
    if kana > 0 {
        return "ja-JP".into();
    }
    if hangul * 2 >= total {
        return "ko-KR".into();
    }
    if han * 2 >= total {
        return "zh-CN".into();
    }
    // نص لاتيني: نحترم لغة الإعدادات إن كانت لاتينية، وإلا الإنجليزية البريطانية
    if fallback.starts_with("ar") || fallback.starts_with("zh") || fallback.starts_with("ja") || fallback.starts_with("ko") {
        "en-GB".into()
    } else {
        fallback.into()
    }
}

/// يحذف ما لا يُنطق: كتل الشيفرة، رموز ماركداون، الروابط، والرموز التعبيرية الزخرفية.
pub fn speakable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_code = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let line = trimmed.trim_start_matches(['#', '>', '-', '*', '•', ' ']);
        out.push_str(&strip_inline(line));
        out.push(' ');
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// يحوّل [نص](رابط) إلى «نص»، ويحذف الروابط العارية والرموز `*_~`.
fn strip_inline(line: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '[' {
            if let Some(close) = chars[i..].iter().position(|ch| *ch == ']') {
                let label: String = chars[i + 1..i + close].iter().collect();
                let after = i + close + 1;
                if chars.get(after) == Some(&'(') {
                    if let Some(end) = chars[after..].iter().position(|ch| *ch == ')') {
                        result.push_str(&label);
                        i = after + end + 1;
                        continue;
                    }
                }
            }
        }
        if matches!(c, '*' | '_' | '`' | '~' | '|') {
            i += 1;
            continue;
        }
        result.push(c);
        i += 1;
    }
    result
        .split_whitespace()
        .filter(|word| !word.starts_with("http://") && !word.starts_with("https://"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// يقسم النص إلى مقاطع لا تتجاوز الحد، ويفضّل القطع عند نهاية جملة.
pub fn chunks(text: &str, limit: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    for sentence in sentences(text) {
        if current.chars().count() + sentence.chars().count() > limit && !current.is_empty() {
            parts.push(current.trim().to_string());
            current.clear();
        }
        if sentence.chars().count() > limit {
            // جملة أطول من الحد: تُقطع عند المسافات
            for word in sentence.split_whitespace() {
                if current.chars().count() + word.chars().count() + 1 > limit && !current.is_empty() {
                    parts.push(current.trim().to_string());
                    current.clear();
                }
                current.push_str(word);
                current.push(' ');
            }
        } else {
            current.push_str(&sentence);
            current.push(' ');
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    parts
}

fn sentences(text: &str) -> Vec<String> {
    let mut list = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        current.push(c);
        if matches!(c, '.' | '!' | '?' | '؟' | '。' | '！' | '？' | '\n') {
            list.push(current.trim().to_string());
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        list.push(current.trim().to_string());
    }
    list.into_iter().filter(|s| !s.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_reply_uses_arabic_voice_even_with_english_setting() {
        assert_eq!(detect_language("مرحباً، كيف أساعدك اليوم؟", "en-GB"), "ar-SA");
        assert_eq!(detect_language("All systems online.", "en-GB"), "en-GB");
        assert_eq!(detect_language("All systems online.", "ar-SA"), "en-GB");
        assert_eq!(detect_language("こんにちは", "en-US"), "ja-JP");
        assert_eq!(detect_language("12345", "de-DE"), "de-DE");
    }

    #[test]
    fn markdown_and_links_are_not_read_aloud() {
        let text = "## Status\n**CPU** is `9%`. See [the docs](https://x.y) or https://a.b\n```rust\nfn main(){}\n```\n- done";
        assert_eq!(speakable(text), "Status CPU is 9%. See the docs or done");
    }

    #[test]
    fn long_text_splits_at_sentences_within_limit() {
        let text = "جملة أولى قصيرة. ".repeat(60);
        let parts = chunks(&text, 120);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| p.chars().count() <= 120));
        assert!(parts[0].ends_with('.'));
    }
}
