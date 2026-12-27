//! التراجع عن تعديلات الملفات. قبل كل كتابة تُؤخذ نسخة من المحتوى السابق، فيستطيع المستخدم استعادته بكلمة.
//! لكل محادثة سجلها المستقل، ولا يُستعاد ملف تغيّر بعد كتابة NETRON له: تعديل المستخدم لا يُمحى.
//! السجل في الذاكرة فقط وينتهي بإغلاق التطبيق.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// أفعال كل صاحب، ومجموع النسخ المحفوظة لكل الأصحاب (الأقدم يُسقط).
const MAX_PER_OWNER: usize = 30;
const MAX_TOTAL_BYTES: usize = 60_000_000;
/// لا نحفظ نسخة ملف أكبر من هذا في الذاكرة.
const MAX_SNAPSHOT_BYTES: usize = 2_000_000;

tokio::task_local! {
    /// المحادثة التي تجري الدورة لها (تُضبط حول كل دورة وعامل).
    static SESSION: String;
}

/// ينفذ العمل بحيث تُنسب تعديلاته لهذه المحادثة.
pub async fn in_session<F: std::future::Future>(session: String, work: F) -> F::Output {
    SESSION.scope(session, work).await
}

/// المالك الكامل: المحادثة ثم صاحب الفعل داخلها.
fn scoped(owner: &str) -> String {
    SESSION.try_with(|s| format!("{s}/{owner}")).unwrap_or_else(|_| owner.to_string())
}

#[derive(Debug, Clone)]
pub enum Reverse {
    /// يعيد الملف لمحتواه السابق، أو يحذفه إن لم يكن موجوداً قبل الفعل.
    RestoreFile { path: PathBuf, before: Option<Vec<u8>> },
}

#[derive(Debug, Clone)]
pub struct Entry {
    /// «محادثة/وكيل»: الجذر أو معرّف العامل في السرب. لا يعكس وكيل ما كتبه غيره.
    pub owner: String,
    pub label: String,
    pub at: String,
    pub reverse: Reverse,
    /// بصمة الملف كما تركه NETRON.
    after: Option<[u8; 32]>,
}

impl Entry {
    fn bytes(&self) -> usize {
        let Reverse::RestoreFile { before, .. } = &self.reverse;
        before.as_ref().map_or(0, Vec::len)
    }
}

static STACK: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn stack() -> std::sync::MutexGuard<'static, Vec<Entry>> {
    STACK.lock().unwrap_or_else(|p| p.into_inner())
}

fn fingerprint(path: &Path) -> Option<[u8; 32]> {
    std::fs::read(path).ok().map(|bytes| Sha256::digest(bytes).into())
}

/// يلتقط حالة الملف قبل تغييره: Some(None) = غير موجود، None = أكبر من أن يُحفظ أو تعذّرت قراءته.
pub fn snapshot(path: &Path) -> Option<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() <= MAX_SNAPSHOT_BYTES => Some(Some(bytes)),
        Ok(_) => None,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Some(None),
        // ملف موجود لا يُقرأ: لا ندّعي أنه جديد فيحذفه التراجع
        Err(_) => None,
    }
}

/// يسجل طريقة عكس كتابة تمت للتو.
pub fn push(owner: &str, label: impl Into<String>, reverse: Reverse) {
    let Reverse::RestoreFile { path, .. } = &reverse;
    let after = fingerprint(path);
    let owner = scoped(owner);
    let mut stack = stack();
    stack.push(Entry { owner: owner.clone(), label: label.into(), at: chrono::Local::now().format("%H:%M:%S").to_string(), reverse, after });
    if stack.iter().filter(|e| e.owner == owner).count() > MAX_PER_OWNER {
        if let Some(oldest) = stack.iter().position(|e| e.owner == owner) {
            stack.remove(oldest);
        }
    }
    let mut total: usize = stack.iter().map(Entry::bytes).sum();
    while total > MAX_TOTAL_BYTES && stack.len() > 1 {
        total -= stack.remove(0).bytes();
    }
}

pub fn list(owner: &str) -> Vec<(String, String)> {
    let owner = scoped(owner);
    stack().iter().rev().filter(|e| e.owner == owner).map(|e| (e.at.clone(), e.label.clone())).collect()
}

/// يعكس آخر `count` أفعال لهذا المالك (الأحدث أولاً) ويعيد وصف ما حدث لكل منها.
pub fn undo(owner: &str, count: usize) -> Vec<String> {
    let owner = scoped(owner);
    let mut done = Vec::new();
    for _ in 0..count.max(1) {
        let entry = {
            let mut stack = stack();
            let Some(index) = stack.iter().rposition(|e| e.owner == owner) else { break };
            stack.remove(index)
        };
        done.push(match apply(&entry) {
            Ok(()) => format!("undone: {}", entry.label),
            Err(err) => format!("could not undo {}: {err}", entry.label),
        });
    }
    done
}

fn apply(entry: &Entry) -> Result<(), String> {
    let Reverse::RestoreFile { path, before } = &entry.reverse;
    if fingerprint(path) != entry.after {
        return Err("the file was changed again after NETRON wrote it, so it was left as it is".into());
    }
    match before {
        Some(bytes) => crate::fsx::write_atomic(path, bytes).map_err(|e| e.to_string()),
        None => match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_overwritten_file_and_removes_created_one() {
        let dir = std::env::temp_dir().join(format!("netron-undo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("old.txt");
        let new = dir.join("new.txt");
        std::fs::write(&old, "original").unwrap();

        let before = snapshot(&old).unwrap();
        std::fs::write(&old, "overwritten").unwrap();
        push("t1", "write old.txt", Reverse::RestoreFile { path: old.clone(), before });
        let before = snapshot(&new).unwrap();
        assert!(before.is_none());
        std::fs::write(&new, "fresh").unwrap();
        push("t1", "write new.txt", Reverse::RestoreFile { path: new.clone(), before });

        let report = undo("t1", 2);
        assert_eq!(report.len(), 2, "{report:?}");
        assert!(report.iter().all(|r| r.starts_with("undone")), "{report:?}");
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "original");
        assert!(!new.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// «تراجع» عامل في السرب لا يعكس كتابة الجذر أو عامل آخر.
    #[test]
    fn undo_only_reverts_the_callers_own_actions() {
        let dir = std::env::temp_dir().join(format!("netron-undo-own-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mine = dir.join("mine.txt");
        let theirs = dir.join("theirs.txt");
        std::fs::write(&theirs, "root work").unwrap();
        push("root-x", "write theirs", Reverse::RestoreFile { path: theirs.clone(), before: None });
        std::fs::write(&mine, "worker work").unwrap();
        push("worker-x", "write mine", Reverse::RestoreFile { path: mine.clone(), before: None });
        let report = undo("root-x", 5);
        assert_eq!(report.len(), 1, "{report:?}");
        assert!(!theirs.exists());
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), "worker work");
        assert_eq!(list("worker-x").len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// «تراجع» في محادثة لا يمس ملفات كتبتها محادثة أخرى.
    #[tokio::test]
    async fn conversations_do_not_share_an_undo_history() {
        let file = std::env::temp_dir().join(format!("netron-undo-s-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&file, "by A").unwrap();
        in_session("ses_a".into(), async { push("root", "write", Reverse::RestoreFile { path: file.clone(), before: None }) }).await;
        assert!(in_session("ses_b".into(), async { undo("root", 1) }).await.is_empty());
        assert!(file.exists());
        assert!(in_session("ses_a".into(), async { undo("root", 1) }).await[0].starts_with("undone"));
        assert!(!file.exists());
    }

    /// تعديل المستخدم بعد كتابة NETRON لا يمحوه «تراجع».
    #[test]
    fn a_file_edited_since_is_left_alone() {
        let file = std::env::temp_dir().join(format!("netron-undo-e-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&file, "netron").unwrap();
        push("edit-x", "write", Reverse::RestoreFile { path: file.clone(), before: Some(b"old".to_vec()) });
        std::fs::write(&file, "the user's version").unwrap();
        assert!(undo("edit-x", 1)[0].contains("changed again"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "the user's version");
        let _ = std::fs::remove_file(file);
    }
}
