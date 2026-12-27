//! نصوص السرب: تقارير العمّال المحدودة، الملخص القصير (tldr)، واسم المهمة.
//! دوال نقية بلا حالة حتى تُختبر وحدها.

/// أقصى طول لتقرير عامل يصل للوكيل الجذر (الباقي يُقص من البداية ويبقى الذيل).
pub const MAX_REPORT_CHARS: usize = 4_000;
/// رسالة أطول من هذا تحتاج ملخصاً قصيراً حتى لا تُغرق سياق المستلم.
pub const TLDR_REQUIRED_OVER: usize = 240;
pub const MAX_TLDR_CHARS: usize = 200;
pub const MAX_LABEL_CHARS: usize = 48;

/// يقص النص إلى حد معيّن بعلامة «…» في آخره.
pub fn clip(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    let max = max.max(1);
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// تقرير العامل كما يصل للجذر: الذيل هو الأهم (الخلاصة تأتي في الآخر عادة).
pub fn bounded_report(report: &str) -> String {
    let trimmed = report.trim();
    let count = trimmed.chars().count();
    if count <= MAX_REPORT_CHARS {
        return trimmed.to_string();
    }
    let prefix = "…(earlier part trimmed)\n";
    let keep = MAX_REPORT_CHARS.saturating_sub(prefix.chars().count());
    let tail: String = trimmed.chars().skip(count - keep).collect();
    format!("{prefix}{tail}")
}

/// اسم قصير للعامل من نص مهمته إن لم يُعطَ اسم.
pub fn derive_label(task: &str) -> String {
    let collapsed = task.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return "worker".into();
    }
    clip(&collapsed, MAX_LABEL_CHARS)
}

/// يتحقق من ملخص الرسالة: الرسائل الطويلة تحتاجه، وطوله محدود.
pub fn check_tldr(body: &str, tldr: Option<&str>) -> Result<Option<String>, String> {
    let tldr = tldr.map(str::trim).filter(|t| !t.is_empty());
    match tldr {
        Some(t) if t.chars().count() > MAX_TLDR_CHARS => Err(format!("tldr must be at most {MAX_TLDR_CHARS} characters.")),
        Some(t) => Ok(Some(t.to_string())),
        None if body.trim().chars().count() > TLDR_REQUIRED_OVER => Err(format!(
            "Messages longer than {TLDR_REQUIRED_OVER} characters need a tldr (≤ {MAX_TLDR_CHARS} chars), e.g. \"{}\".",
            clip(body, 60)
        )),
        None => Ok(None),
    }
}

/// ملخص سطر واحد لتقرير طويل (لإشعار الإكمال).
pub fn headline(report: &str) -> String {
    let first = report.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    clip(first, MAX_TLDR_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_reports_keep_their_tail_within_the_cap() {
        let report = format!("{}END", "x".repeat(MAX_REPORT_CHARS + 500));
        let out = bounded_report(&report);
        assert_eq!(out.chars().count(), MAX_REPORT_CHARS);
        assert!(out.ends_with("END"));
        assert!(out.starts_with("…(earlier"));
        assert_eq!(bounded_report("  short  "), "short");
    }

    #[test]
    fn labels_are_short_and_never_empty() {
        assert_eq!(derive_label("   "), "worker");
        assert_eq!(derive_label("fix\n the   parser"), "fix the parser");
        let long = derive_label(&"كلمة ".repeat(40));
        assert!(long.chars().count() <= MAX_LABEL_CHARS);
    }

    #[test]
    fn long_messages_require_a_bounded_tldr() {
        let long = "a".repeat(TLDR_REQUIRED_OVER + 1);
        assert!(check_tldr(&long, None).is_err());
        assert!(check_tldr(&long, Some(&"b".repeat(MAX_TLDR_CHARS + 1))).is_err());
        assert_eq!(check_tldr(&long, Some(" ok ")).unwrap().as_deref(), Some("ok"));
        assert_eq!(check_tldr("short", None).unwrap(), None);
    }

    #[test]
    fn headline_is_the_first_non_empty_line() {
        assert_eq!(headline("\n\n Done: 3 files \nmore"), "Done: 3 files");
    }
}
