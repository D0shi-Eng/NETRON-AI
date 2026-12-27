//! كتابة ملفات البيانات بشكل ذري: ملف مؤقت بجانب الهدف ثم إعادة تسمية.
//! كانت الذاكرة والمحادثات والمهام والأسرار تُكتب فوق الملف مباشرة، فانقطاع التشغيل أثناء الكتابة يتلفه.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// ملفات موجودة تعذّرت قراءتها وحفظ نسخة منها: الكتابة فوقها ممنوعة حتى لا تضيع بياناتها.
static UNREADABLE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn unreadable() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    UNREADABLE.lock().unwrap_or_else(|p| p.into_inner())
}

/// يقرأ مخزن JSON. الملف الغائب وحده يعني «فارغاً»؛ أي ملف لا يُحلَّل يُنقل إلى
/// ‎<الاسم>.corrupt-<الوقت>‎ قبل البدء من الصفر، فلا يكتب الحفظ التالي فوق بيانات المستخدم.
pub fn load_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    let Some(bytes) = read_or_protect(path) else { return T::default() };
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).unwrap_or_else(|err| {
        set_aside(path, &err.to_string(), true);
        T::default()
    })
}

/// قائمة سجلات من ملف JSON: السجل المعطوب وحده يسقط (بعد نسخ الملف)، والبقية تُحمَّل.
pub fn load_list<T: serde::de::DeserializeOwned>(path: &Path) -> Vec<T> {
    match load_json::<serde_json::Value>(path) {
        serde_json::Value::Null => Vec::new(),
        serde_json::Value::Array(items) => salvage(path, items),
        _ => {
            set_aside(path, "not a list", true);
            Vec::new()
        }
    }
}

pub(crate) fn salvage<T: serde::de::DeserializeOwned>(path: &Path, items: Vec<serde_json::Value>) -> Vec<T> {
    let total = items.len();
    let kept: Vec<T> = items.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
    if kept.len() < total {
        set_aside(path, &format!("{} of {total} records are damaged", total - kept.len()), false);
    }
    kept
}

/// بايتات الملف، أو None إن لم يوجد. ملف مقفل مؤقتاً (مضاد فيروسات، مزامنة سحابية) يُعاد المحاولة عليه.
fn read_or_protect(path: &Path) -> Option<Vec<u8>> {
    for attempt in 0..5 {
        match std::fs::read(path) {
            Ok(bytes) => return Some(bytes),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
            Err(err) if attempt == 4 => {
                eprintln!("{}: cannot read ({err}); it will not be overwritten in this run", path.display());
                unreadable().push(path.to_path_buf());
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
    None
}

/// يحفظ ملفاً معطوباً جانباً: `whole` = لا شيء منه صالح فيُنقل، وإلا يُنسخ ويبقى الأصل حتى الحفظ التالي.
/// إن تعذّر حفظه مُنعت الكتابة فوقه.
pub(crate) fn set_aside(path: &Path, why: &str, whole: bool) {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("data");
    let aside = path.with_file_name(format!("{name}.corrupt-{}-{}", chrono::Utc::now().format("%Y%m%dT%H%M%S"), &uuid::Uuid::new_v4().simple().to_string()[..6]));
    let kept = if whole { std::fs::rename(path, &aside).or_else(|_| std::fs::copy(path, &aside).map(|_| ())) } else { std::fs::copy(path, &aside).map(|_| ()) };
    match kept {
        Ok(()) => eprintln!("{}: {why}; the original was kept as {}", path.display(), aside.display()),
        Err(err) => {
            eprintln!("{}: {why}; it could not be kept aside ({err}), so it will not be overwritten in this run", path.display());
            unreadable().push(path.to_path_buf());
        }
    }
}

/// يكتب `bytes` إلى `path` ذرياً: لا يرى القارئ أبداً ملفاً نصف مكتوب.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if unreadable().iter().any(|p| p == path) {
        return Err(std::io::Error::other("the existing file could not be read, so it was not overwritten"));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("data");
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corrupt_store_is_set_aside_and_a_missing_one_is_empty() {
        let dir = std::env::temp_dir().join(format!("netron-fsx-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data.json");
        assert!(load_json::<Vec<u32>>(&path).is_empty());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "a missing file leaves nothing behind");
        std::fs::write(&path, "[1,2").unwrap();
        assert!(load_json::<Vec<u32>>(&path).is_empty());
        let kept: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].file_name().unwrap().to_string_lossy().starts_with("data.json.corrupt-"), "{kept:?}");
        assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), "[1,2");
        std::fs::write(&path, "\u{feff}[3]").unwrap();
        assert_eq!(load_json::<Vec<u32>>(&path), vec![3]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn replaces_the_file_and_leaves_no_temporaries() {
        let dir = std::env::temp_dir().join(format!("netron-fsx-{}", uuid::Uuid::new_v4()));
        let path = dir.join("data.json");
        write_atomic(&path, b"[1]").unwrap();
        write_atomic(&path, b"[1,2]").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[1,2]");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "temporary files were left behind");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_file_is_kept_aside_and_good_records_survive() {
        let dir = std::env::temp_dir().join(format!("netron-fsx-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("list.json");
        assert!(load_list::<u32>(&path).is_empty());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "a missing file is not an error");
        std::fs::write(&path, r#"[1, "broken", 3]"#).unwrap();
        assert_eq!(load_list::<u32>(&path), vec![1, 3]);
        std::fs::write(&path, "[1, 2").unwrap();
        assert!(load_list::<u32>(&path).is_empty());
        let copies: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".corrupt-")).map(|e| std::fs::read_to_string(e.path()).unwrap()).collect();
        assert_eq!(copies.len(), 2);
        assert!(copies.contains(&"[1, 2".to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
