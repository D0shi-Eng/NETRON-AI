//! مجلدات المستخدم الحقيقية ومطابقة أسماء الملفات العربية.
//! سطح المكتب قد يكون `OneDrive\سطح المكتب` (إعادة توجيه OneDrive باسم عربي)،
//! بينما `C:\Users\<u>\Desktop` مجلد آخر شبه فارغ، فيبحث عقل المهام في المكان الخطأ.
//! والاسم يُكتب بهمزة وبدونها («الايميل»، «الإيميل») فلا يطابق الملف حرفياً.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// المجلدات المعروفة كما يراها ويندوز فعلاً (بعد إعادة توجيه OneDrive).
#[derive(Debug, Clone, Default)]
pub struct KnownFolders {
    pub desktop: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
}

static KNOWN: LazyLock<KnownFolders> = LazyLock::new(detect);

pub fn known() -> &'static KnownFolders {
    &KNOWN
}

#[cfg(windows)]
fn detect() -> KnownFolders {
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, SHGetKnownFolderPath};

    fn get(id: &GUID) -> Option<PathBuf> {
        let mut raw: windows_sys::core::PWSTR = std::ptr::null_mut();
        // SAFETY: المؤشر يُحرَّر بـ CoTaskMemFree كما تشترط الدالة، ولا يُقرأ بعد التحرير.
        unsafe {
            let hr = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw);
            if hr != 0 || raw.is_null() {
                if !raw.is_null() { CoTaskMemFree(raw as _); }
                return None;
            }
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
            CoTaskMemFree(raw as _);
            Some(PathBuf::from(path))
        }
    }
    KnownFolders { desktop: get(&FOLDERID_Desktop), documents: get(&FOLDERID_Documents), downloads: get(&FOLDERID_Downloads) }
}

#[cfg(not(windows))]
fn detect() -> KnownFolders {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let sub = |name: &str| home.as_ref().map(|h| h.join(name)).filter(|p| p.is_dir());
    KnownFolders { desktop: sub("Desktop"), documents: sub("Documents"), downloads: sub("Downloads") }
}

/// سطر للتعليمات: أين مجلدات المستخدم فعلاً.
pub fn prompt_line(k: &KnownFolders) -> String {
    let show = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "unknown".into());
    format!(
        "- User folders (real paths, use them exactly; Desktop / سطح المكتب means this Desktop path): Desktop = {}; Documents = {}; Downloads = {}. \
File names may be spelled with or without hamza (الايميل / الإيميل) and without extension: list the folder and pick the matching file instead of saying it is missing.",
        show(&k.desktop),
        show(&k.documents),
        show(&k.downloads)
    )
}

/// يحوّل اسماً شائعاً لمجلد معروف إلى مساره الحقيقي:
/// `Desktop\x`، `~/Desktop/x`، `سطح المكتب\x`، أو `C:\Users\<u>\Desktop\x` حين لا يكون هذا هو سطح المكتب الحقيقي.
pub fn alias(raw: &str, k: &KnownFolders, home: Option<&Path>) -> Option<PathBuf> {
    let norm = raw.trim().replace('\\', "/");
    let table: [(&[&str], &Option<PathBuf>); 3] = [
        (&["desktop", "سطح المكتب"], &k.desktop),
        (&["documents", "my documents", "المستندات"], &k.documents),
        (&["downloads", "التنزيلات", "التحميلات"], &k.downloads),
    ];
    let mut rest = norm.as_str();
    if let Some(r) = rest.strip_prefix("~/") {
        rest = r;
    } else if let Some(home) = home {
        let h = home.display().to_string().replace('\\', "/");
        // مقارنة آمنة للحروف متعددة البايتات (العربية): get بدل الفهرسة المباشرة
        if let Some(head) = rest.get(..h.len()).filter(|head| head.eq_ignore_ascii_case(&h)) {
            if let Some(r) = rest[head.len()..].strip_prefix('/') {
                rest = r;
            }
        }
    }
    let (first, tail) = match rest.split_once('/') {
        Some((a, b)) => (a, b),
        None => (rest, ""),
    };
    for (names, real) in table {
        if names.iter().any(|n| n.eq_ignore_ascii_case(first.trim())) {
            let real = real.as_ref()?;
            return Some(if tail.is_empty() { real.clone() } else { real.join(tail) });
        }
    }
    None
}

/// مفتاح مطابقة اسم ملف: تطبيع عربي بلا الامتداد.
fn name_key(name: &str) -> String {
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    crate::hearing::normalize(stem)
}

/// ملف غير موجود بهذا الاسم: يبحث في مجلده الأب عن ملف واحد يطابقه بعد التطبيع
/// (همزات، تاء مربوطة، ياء، امتداد غائب). أكثر من تطابق = لا تخمين.
pub fn similar(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return None;
    }
    let parent = path.parent()?;
    let wanted = name_key(path.file_name()?.to_str()?);
    if wanted.is_empty() {
        return None;
    }
    let matches: Vec<PathBuf> = std::fs::read_dir(parent)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| name_key(n) == wanted))
        .map(|e| e.path())
        .collect();
    (matches.len() == 1).then(|| matches.into_iter().next()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(root: &Path) -> KnownFolders {
        KnownFolders { desktop: Some(root.join("سطح المكتب")), documents: Some(root.join("المستندات")), downloads: Some(root.join("Downloads")) }
    }

    #[test]
    fn desktop_names_map_to_the_real_redirected_desktop() {
        let root = PathBuf::from(r"C:\Users\u\OneDrive");
        let folders = k(&root);
        let home = PathBuf::from(r"C:\Users\u");
        let want = root.join("سطح المكتب").join("الإيميل.txt");
        assert_eq!(alias(r"Desktop\الإيميل.txt", &folders, Some(&home)), Some(want.clone()));
        assert_eq!(alias("~/Desktop/الإيميل.txt", &folders, Some(&home)), Some(want.clone()));
        assert_eq!(alias("سطح المكتب/الإيميل.txt", &folders, Some(&home)), Some(want.clone()));
        assert_eq!(alias(r"C:\Users\u\Desktop\الإيميل.txt", &folders, Some(&home)), Some(want));
        assert_eq!(alias(r"C:\Users\u\Downloads", &folders, Some(&home)), Some(root.join("Downloads")));
        assert_eq!(alias(r"D:\work\Desktop\a.txt", &folders, Some(&home)), None, "other drives are untouched");
        assert_eq!(alias("notes.txt", &folders, Some(&home)), None);
    }

    #[test]
    fn hamza_and_missing_extension_still_find_the_one_file() {
        let dir = std::env::temp_dir().join(format!("netron-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("الإيميل.txt"), "a@b.com").unwrap();
        std::fs::write(dir.join("تقرير.md"), "x").unwrap();
        assert_eq!(similar(&dir.join("الايميل")), Some(dir.join("الإيميل.txt")));
        assert_eq!(similar(&dir.join("الايميل.txt")), Some(dir.join("الإيميل.txt")));
        assert_eq!(similar(&dir.join("الإيميل.txt")), None, "exists: nothing to fix");
        assert_eq!(similar(&dir.join("غير موجود.txt")), None);
        // تطابقان = لا تخمين
        std::fs::write(dir.join("الإيميل.md"), "y").unwrap();
        assert_eq!(similar(&dir.join("الايميل")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prompt_line_names_real_paths() {
        let line = prompt_line(&k(Path::new("/o")));
        assert!(line.contains("سطح المكتب") && line.contains("الايميل / الإيميل"));
    }
}
