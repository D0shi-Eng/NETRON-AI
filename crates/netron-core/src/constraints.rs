//! قيود المهمة التي يفرضها النظام لا النموذج: «ممنوع تعديل أي ملف» في الطلب نص قد يتجاهله النموذج،
//! وسياسة الأدوات قد تسمح بالكتابة دون سؤال. يُكتشف القيد من نص الطلب ويُفرض على كل أداة كتابة.

/// عبارات صريحة تمنع التعديل (بعد التطبيع: همزات وتاء مربوطة وياء).
const NO_CHANGE: &[&str] = &[
    "ممنوع تعديل", "ممنوع التعديل", "لا تعدل", "لا تعديل", "دون تعديل", "بدون تعديل", "من غير تعديل", "بلا تعديل",
    "لا تغير", "لا تكتب في", "للقراءه فقط", "قراءه فقط",
    "do not modify", "don't modify", "dont modify", "without modifying", "without changing", "do not change", "don't change",
    "do not edit", "don't edit", "read only", "read-only", "no changes",
];

/// ما يعني «كل شيء» بعد عبارة المنع؛ غيره (العنوان، اللون…) منع محدود.
const EVERYTHING: &[&str] = &[
    "any", "anything", "file", "files", "code", "project", "repo", "repository", "source", "it", "them", "this", "that", "nothing", "folder",
    "اي", "شي", "شيء", "شييا", "ملف", "ملفات", "الملف", "الملفات", "المشروع", "مشروع", "الكود", "كود", "المجلد", "عليه", "عليها", "فيه", "فيها",
];
/// أفعال تطلب تعديلاً صريحاً في جملة أخرى من الطلب نفسه.
const EDIT_VERBS: &[&str] = &["fix", "edit", "update", "change", "modify", "rewrite", "replace", "add", "rename", "correct", "refactor", "implement", "write", "create", "make", "build", "remove", "delete", "translate", "improve", "اصلح", "صلح", "عدل", "حدث", "غير", "اضف", "بدل", "صحح", "اكتب", "انشئ", "نفذ", "احذف", "ترجم", "حسن"];
/// متابعة لطلب سابق: قيوده تبقى سارية.
const CONTINUE: &[&str] = &["continue", "go on", "go ahead", "keep going", "resume", "proceed", "carry on", "كمل", "اكمل", "تابع", "استمر", "واصل", "يلا"];

/// هل يمنع الطلب تعديل الملفات صراحة؟
pub fn forbids_changes(request: &str) -> bool {
    let clauses: Vec<String> = split_clauses(request);
    clauses.iter().enumerate().any(|(i, clause)| {
        NO_CHANGE.iter().any(|p| {
            let phrase = crate::hearing::normalize(p);
            let Some(at) = clause.find(&phrase) else { return false };
            let object = clause[at + phrase.len()..].split_whitespace().find(|w| !matches!(*w, "the" | "my" | "our" | "في" | "على" | "of"));
            let narrow = object.is_some_and(|w| !EVERYTHING.contains(&w));
            // «لا تغيّر العنوان لكن أصلح الملف»: منع محدود مع طلب تعديل صريح ليس مهمة للقراءة فقط
            let edits_elsewhere = clauses.iter().enumerate().any(|(j, c)| j != i && c.split_whitespace().any(|w| EDIT_VERBS.contains(&w)));
            // «أضف اختبارات دون تغيير الكود الحالي»: التعديل مطلوب في الجملة نفسها قبل المنع المحدود
            let edits_before = clause[..at].split_whitespace().any(|w| EDIT_VERBS.contains(&w));
            !(narrow && (edits_elsewhere || edits_before))
        })
    })
}

/// جمل الطلب مطبّعة: تُفصل بعلامات الترقيم وأدوات الاستدراك.
fn split_clauses(request: &str) -> Vec<String> {
    request
        .to_lowercase()
        .replace('’', "'")
        .split(['.', ',', ';', '\n', '،', '؛', '!', '?', '؟'])
        .flat_map(|part| {
            let words = crate::hearing::normalize(part);
            let mut out = vec![String::new()];
            for word in words.split_whitespace() {
                if matches!(word, "but" | "just" | "لكن" | "ولكن" | "بل" | "فقط") && !out.last().is_some_and(|c| c.ends_with("للقراءه") || c.ends_with("قراءه")) {
                    out.push(String::new());
                } else if let Some(last) = out.last_mut() {
                    if !last.is_empty() {
                        last.push(' ');
                    }
                    last.push_str(word);
                }
            }
            out
        })
        .filter(|c| !c.is_empty())
        .collect()
}

/// مثل `forbids_changes`، ويرث القيد من الطلب السابق حين تكون الرسالة مجرد «تابع».
pub fn read_only_request(request: &str, earlier: &[&str]) -> bool {
    if forbids_changes(request) {
        return true;
    }
    let continues = |text: &str| {
        let norm = crate::hearing::normalize(text);
        norm.split_whitespace().count() <= 5 && CONTINUE.iter().any(|p| norm.starts_with(p))
    };
    if !continues(request) {
        return false;
    }
    earlier.iter().rev().find(|text| !continues(text)).is_some_and(|text| forbids_changes(text))
}

/// أدوات تغيّر ملفات أو حالة على القرص.
pub fn is_write_tool(tool: &str) -> bool {
    matches!(tool, "write_file" | "edit_file" | "create_document" | "undo" | "coding_agent")
}

/// نص الرفض الذي يراه الوكيل.
pub fn read_only_refusal(tool: &str) -> String {
    format!("Refused: this task is read-only — the user explicitly said not to modify files, so {tool} is blocked. Report the change you would make instead of making it.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_no_change_requests_are_detected() {
        for t in [
            "افحص المشروع وشغّل اختباراته. ممنوع تعديل أي ملف في المشروع",
            "راجع الكود دون تعديل المشروع",
            "Review the repo without modifying it",
            "audit it, read-only",
            "لا تعدّل شيئاً",
        ] {
            assert!(forbids_changes(t), "{t}");
        }
        for t in ["عدّل الملف وأصلح الخطأ", "fix the failing test", "اكتب تقريراً في ملف report.md"] {
            assert!(!forbids_changes(t), "{t}");
        }
    }

    #[test]
    fn a_narrow_exception_does_not_freeze_a_task_that_asks_for_edits() {
        assert!(!forbids_changes("Don't change the title, but fix the broken link in the file"));
        for t in ["Add tests without changing the existing code", "Refactor login, but don't change the API"] {
            assert!(!forbids_changes(t), "{t}");
        }
        assert!(forbids_changes("Write a summary without modifying the code"));
        assert!(!forbids_changes("لا تغير العنوان لكن أصلح الرابط"));
        assert!(forbids_changes("Don't change the title"), "nothing else asks for an edit");
        assert!(forbids_changes("Fix nothing, do not modify any file, explain the bug"));
        assert!(forbids_changes("Write a summary without modifying the code"));
    }

    #[test]
    fn a_plain_continue_keeps_the_earlier_restriction() {
        assert!(read_only_request("تابع", &["افحص المشروع بدون تعديل"]));
        assert!(read_only_request("continue please", &["review it, read-only", "go on"]));
        assert!(!read_only_request("continue", &["fix the failing test"]));
        assert!(!read_only_request("now fix the bug", &["review it, read-only"]));
    }

    #[test]
    fn write_tools_are_classified() {
        assert!(is_write_tool("edit_file") && is_write_tool("write_file"));
        assert!(!is_write_tool("read_file") && !is_write_tool("shell"));
    }
}
