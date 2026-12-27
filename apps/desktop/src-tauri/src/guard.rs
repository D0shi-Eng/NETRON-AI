//! حراسة المسارات التي تصل من الواجهة: الواجهة قد تُحقن، فلا تقرأ النواة أي مسار تطلبه.
use std::path::{Path, PathBuf};

/// امتدادات الصور المقبولة عند إفلات صورة على النافذة.
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];
/// أقصى حجم لصورة مُفلتة.
pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// نص مسار موحّد للمقارنة: بلا بادئة \\?\ وبفاصل «/» وبأحرف صغيرة على ويندوز.
fn norm(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text).trim_end_matches('/').to_string();
    if cfg!(windows) { text.to_lowercase() } else { text }
}

/// هل المسار داخل الجذر (أو هو نفسه)؟ يُقارن بالجذر كما هو وبصيغته الحقيقية.
fn inside(path: &Path, root: &Path) -> bool {
    let p = norm(path);
    [root.to_path_buf(), root.canonicalize().unwrap_or_else(|_| root.to_path_buf())].iter().any(|r| {
        let r = norm(r);
        p == r || p.starts_with(&format!("{r}/"))
    })
}

/// صورة مُفلتة: ملف عادي موجود بامتداد صورة، حتى 20MB، ليس سراً وليس داخل مجلد بيانات نترون.
pub fn check_image_path(raw: &str, home: &Path) -> Result<PathBuf, String> {
    let path = Path::new(raw).canonicalize().map_err(|_| "Image file not found.".to_string())?;
    let meta = std::fs::metadata(&path).map_err(|err| err.to_string())?;
    if !meta.is_file() {
        return Err("Not a regular file.".into());
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !IMAGE_EXTS.contains(&ext.as_str()) {
        return Err("Not an image file.".into());
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err("Image is larger than 20 MB.".into());
    }
    if netron_core::tools::is_sensitive_path(&path) || inside(&path, home) {
        return Err("This path is protected.".into());
    }
    Ok(path)
}

/// مجلد عمل: يُرفض مسار سري أو مجلد بيانات نترون (الإعدادات والأسرار وhooks).
pub fn check_workspace_path(raw: &str, home: &Path) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty path.".into());
    }
    let given = PathBuf::from(trimmed);
    let path = given.canonicalize().unwrap_or(given);
    if netron_core::tools::is_sensitive_path(&path) || inside(&path, home) {
        return Err("This folder is protected and cannot be a workspace.".into());
    }
    Ok(())
}

/// سطر الأمر كما سيُشغَّل، لعرضه في نافذة التأكيد.
pub fn command_line(command: &str, args: &[String]) -> String {
    std::iter::once(command.to_string())
        .chain(args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }))
        .collect::<Vec<_>>()
        .join(" ")
}

/// إعدادات تشغّل برنامجاً أو تحدد أين تُرسل المحادثات والمفاتيح: تغييرها يحتاج موافقة في نافذة نظام.
const CONFIRMED_SETTINGS: &[(&str, &str)] = &[
    ("/hooks/turnStart", "Hook: turn start"),
    ("/hooks/turnEnd", "Hook: turn end"),
    ("/hooks/preTool", "Hook: before a tool"),
    ("/hooks/postTool", "Hook: after a tool"),
    ("/voice/piperCommand", "Piper program"),
    ("/voice/whisperCommand", "Whisper program"),
    ("/providers/ollamaUrl", "Ollama address"),
    ("/providers/lmStudioUrl", "LM Studio address"),
    ("/providers/llamaUrl", "llama.cpp address"),
    ("/providers/nousBaseUrl", "Nous address"),
    ("/providers/compatibleBaseUrl", "OpenAI-compatible address"),
];

/// التغييرات الحساسة بين الإعدادات الحالية والمطلوبة، سطر لكل تغيير. فارغ = لا حاجة للسؤال.
pub fn sensitive_changes(current: &serde_json::Value, next: &serde_json::Value) -> Vec<String> {
    CONFIRMED_SETTINGS
        .iter()
        .filter_map(|(pointer, label)| {
            let new = next.pointer(pointer)?.as_str()?;
            let old = current.pointer(pointer).and_then(|v| v.as_str()).unwrap_or("");
            let shown = if new.trim().is_empty() { "(empty)" } else { new };
            (new != old).then(|| format!("{label}: {shown}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("netron-guard-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn image_accepts_real_png_outside_home() {
        let dir = temp_dir("ok");
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let img = dir.join("a.png");
        std::fs::write(&img, b"x").unwrap();
        assert!(check_image_path(img.to_str().unwrap(), &home).is_ok());
    }

    #[test]
    fn image_refuses_missing_dir_wrong_ext_and_home() {
        let dir = temp_dir("bad");
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        assert!(check_image_path(dir.join("none.png").to_str().unwrap(), &home).is_err());
        let folder = dir.join("x.png");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(check_image_path(folder.to_str().unwrap(), &home).is_err());
        let text = dir.join("a.txt");
        std::fs::write(&text, b"x").unwrap();
        assert!(check_image_path(text.to_str().unwrap(), &home).is_err());
        let inner = home.join("b.png");
        std::fs::write(&inner, b"x").unwrap();
        assert!(check_image_path(inner.to_str().unwrap(), &home).is_err());
    }

    #[test]
    fn image_refuses_sensitive_and_oversize() {
        let dir = temp_dir("sens");
        let home = dir.join("home");
        let ssh = dir.join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        let key = ssh.join("k.png");
        std::fs::write(&key, b"x").unwrap();
        assert!(check_image_path(key.to_str().unwrap(), &home).is_err());
        let big = dir.join("big.png");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(MAX_IMAGE_BYTES + 1).unwrap();
        assert!(check_image_path(big.to_str().unwrap(), &home).is_err());
    }

    #[test]
    fn workspace_refuses_home_and_sensitive() {
        let dir = temp_dir("ws");
        let home = dir.join("home");
        std::fs::create_dir_all(home.join("sub")).unwrap();
        assert!(check_workspace_path(home.to_str().unwrap(), &home).is_err());
        assert!(check_workspace_path(home.join("sub").to_str().unwrap(), &home).is_err());
        assert!(check_workspace_path(dir.join(".aws").to_str().unwrap(), &home).is_err());
        assert!(check_workspace_path("  ", &home).is_err());
        assert!(check_workspace_path(dir.join("project").to_str().unwrap(), &home).is_ok());
    }

    #[test]
    fn command_line_quotes_spaced_args() {
        assert_eq!(command_line("npx", &["-y".into(), "a b".into()]), "npx -y \"a b\"");
    }

    #[test]
    fn only_changed_programs_and_addresses_need_confirmation() {
        let now = serde_json::json!({ "hooks": { "preTool": "" }, "voice": { "piperCommand": "piper", "rate": 1.0 }, "providers": { "ollamaUrl": "http://127.0.0.1:11434" } });
        assert!(sensitive_changes(&now, &now).is_empty());
        let mut next = now.clone();
        next["voice"]["rate"] = serde_json::json!(1.2);
        assert!(sensitive_changes(&now, &next).is_empty(), "an ordinary setting never asks");
        next["hooks"]["preTool"] = "calc.exe".into();
        next["providers"]["ollamaUrl"] = "http://example.test".into();
        assert_eq!(sensitive_changes(&now, &next), ["Hook: before a tool: calc.exe", "Ollama address: http://example.test"]);
        // حقل غائب لا يغيّر شيئاً
        assert!(sensitive_changes(&now, &serde_json::json!({})).is_empty());
    }
}
