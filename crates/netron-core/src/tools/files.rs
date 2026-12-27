/**
 * أدوات الملفات والمشاريع: قراءة بنطاق أسطر، كتابة، تعديل نصي دقيق، بحث، ونظرة عامة على مشروع.
 * التعديل بالاستبدال الدقيق والبحث المتجاهل للمجلدات الثقيلة مستوحيان من jcode (design inspired by jcode, MIT).
 */
use super::{allow, file_risk, resolve_existing, resolve_path, ToolHost};
use crate::pdfdoc::{build_docx, build_pdf};
use crate::permissions::Risk;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// مجلدات لا تُفحص أبداً (ثقيلة أو مولَّدة).
const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", "target-new", "dist", "build", ".next", ".venv", "venv", "__pycache__", ".idea", ".vs", "graphify-out"];
const MAX_SCAN_FILES: usize = 6_000;
const MAX_HITS: usize = 120;

pub(super) async fn read_file(host: &ToolHost, args: &Value) -> Result<String, String> {
    let path = resolve_existing(host, args["path"].as_str().unwrap_or(""))?;
    allow(host, "read_file", file_risk(host, &path, Risk::Safe), &path.display().to_string()).await?;
    // الحجم يُفحص قبل القراءة: ملف ضخم لا يُحمَّل في الذاكرة ثم يُرفض
    if tokio::fs::metadata(&path).await.is_ok_and(|meta| meta.len() > 4_000_000) { return Err("File is larger than 4 MB.".into()); }
    let bytes = tokio::fs::read(&path).await.map_err(|err| format!("{}: {err}", path.display()))?;
    if bytes.contains(&0) { return Err("File looks binary.".into()); }
    let text = String::from_utf8_lossy(&bytes);
    let offset = args["offset"].as_u64().unwrap_or(1).max(1) as usize;
    let limit = args["limit"].as_u64().unwrap_or(400).clamp(1, 2_000) as usize;
    let header = if downloaded(&path) { super::UNTRUSTED } else { "" };
    Ok(format!("{header}{}", numbered(&text, offset, limit)))
}

/// ملف منزَّل من الإنترنت: ويندوز يعلّمه بتيار Zone.Identifier (المنطقة 3 فأعلى)، فمحتواه بيانات غير موثوقة.
fn downloaded(path: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let mut mark = path.as_os_str().to_os_string();
    mark.push(":Zone.Identifier");
    std::fs::read(mark).is_ok_and(|bytes| from_internet_zone(&String::from_utf8_lossy(&bytes)))
}

fn from_internet_zone(mark: &str) -> bool {
    mark.lines().any(|line| line.trim().strip_prefix("ZoneId=").and_then(|zone| zone.trim().parse::<u8>().ok()).is_some_and(|zone| zone >= 3))
}

/// أقصى ما يُعرض من محتوى ملف في بطاقة الموافقة.
const SHOWN_CONTENT: usize = 20_000;

/// يرقّم الأسطر مثل `cat -n` ويذكر إن بقي المزيد.
pub(crate) fn numbered(text: &str, offset: usize, limit: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = offset.saturating_sub(1).min(lines.len());
    let end = (start + limit).min(lines.len());
    let mut out: Vec<String> = lines[start..end].iter().enumerate().map(|(i, line)| format!("{:>5}\t{line}", start + i + 1)).collect();
    if end < lines.len() {
        out.push(format!("… {} more lines (use offset={})", lines.len() - end, end + 1));
    }
    if out.is_empty() { "(empty file)".into() } else { out.join("\n") }
}

pub(super) async fn write_file(host: &ToolHost, args: &Value) -> Result<String, String> {
    let path = resolve_path(host, args["path"].as_str().unwrap_or(""))?;
    let content = args["content"].as_str().unwrap_or("");
    allow(host, "write_file", file_risk(host, &path, Risk::Moderate), &format!("{}\n---\n{}", path.display(), super::shown(content, SHOWN_CONTENT))).await?;
    if let Some(parent) = path.parent() { tokio::fs::create_dir_all(parent).await.map_err(|err| err.to_string())?; }
    let before = crate::undo::snapshot(&path);
    tokio::fs::write(&path, content).await.map_err(|err| err.to_string())?;
    let undoable = remember(host, &path, before, "write");
    Ok(format!("Wrote {} characters to {}{undoable}", content.chars().count(), path.display()))
}

pub(super) async fn edit_file(host: &ToolHost, args: &Value) -> Result<String, String> {
    let path = resolve_path(host, args["path"].as_str().unwrap_or(""))?;
    let old = args["old_text"].as_str().unwrap_or("");
    let new = args["new_text"].as_str().unwrap_or("");
    let all = args["replace_all"].as_bool().unwrap_or(false);
    // الموافقة قبل القراءة: كان الخطأ يكشف وجود الملف ومحتواه الجزئي (هل النص موجود) دون سؤال
    allow(host, "edit_file", file_risk(host, &path, Risk::Moderate), &format!("{} (edit{})\n--- replace\n{}\n--- with\n{}", path.display(), if all { ", every occurrence" } else { "" }, super::shown(old, SHOWN_CONTENT), super::shown(new, SHOWN_CONTENT))).await?;
    let text = tokio::fs::read_to_string(&path).await.map_err(|err| format!("{}: {err}", path.display()))?;
    let (next, count) = replace_exact(&text, old, new, all)?;
    let before = crate::undo::snapshot(&path);
    tokio::fs::write(&path, next).await.map_err(|err| err.to_string())?;
    let undoable = remember(host, &path, before, "edit");
    Ok(format!("Edited {}: {count} replacement(s).{undoable}", path.display()))
}

/// يسجّل طريقة عكس الكتابة في مكدس التراجع، ويقول للنموذج إن كان التراجع ممكناً.
fn remember(host: &ToolHost, path: &Path, before: Option<Option<Vec<u8>>>, verb: &str) -> &'static str {
    match before {
        Some(before) => {
            crate::undo::push(&super::undo_owner(host), format!("{verb} {}", path.display()), crate::undo::Reverse::RestoreFile { path: path.to_path_buf(), before });
            " (undo is available)"
        }
        None => " (file too large to keep an undo copy)",
    }
}

/// استبدال نصي دقيق: يرفض الغموض بدل التخمين.
pub(crate) fn replace_exact(text: &str, old: &str, new: &str, all: bool) -> Result<(String, usize), String> {
    if old.is_empty() { return Err("old_text is empty.".into()); }
    if old == new { return Err("old_text and new_text are identical.".into()); }
    let count = text.matches(old).count();
    match (count, all) {
        (0, _) => Err("old_text was not found. Read the file again and copy the exact text.".into()),
        (1, _) | (_, true) => Ok((text.replace(old, new), count)),
        (n, false) => Err(format!("old_text appears {n} times. Add surrounding lines to make it unique, or set replace_all.")),
    }
}

pub(super) async fn list_dir(host: &ToolHost, args: &Value) -> Result<String, String> {
    let path = resolve_existing(host, args["path"].as_str().unwrap_or("."))?;
    allow(host, "list_dir", file_risk(host, &path, Risk::Safe), &path.display().to_string()).await?;
    let mut entries = tokio::fs::read_dir(&path).await.map_err(|err| format!("{}: {err}", path.display()))?;
    let mut lines = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let kind = if entry.path().is_dir() { "dir " } else { "file" };
        lines.push(format!("{kind} {}", entry.file_name().to_string_lossy()));
        if lines.len() > 400 { break; }
    }
    lines.sort();
    Ok(if lines.is_empty() { "(empty)".into() } else { lines.join("\n") })
}

pub(super) async fn search_files(host: &ToolHost, args: &Value) -> Result<String, String> {
    let root = resolve_path(host, args["path"].as_str().unwrap_or(""))?;
    let pattern = args["pattern"].as_str().unwrap_or("");
    let regex = regex::RegexBuilder::new(pattern).case_insensitive(true).build().map_err(|err| format!("Bad pattern: {err}"))?;
    let glob = args["glob"].as_str().unwrap_or("").trim().to_string();
    allow(host, "search_files", file_risk(host, &root, Risk::Safe), &format!("{pattern} in {}", root.display())).await?;
    let hits = tokio::task::spawn_blocking(move || grep(&root, &regex, &glob)).await.map_err(|err| err.to_string())?;
    Ok(if hits.is_empty() { "No matches.".into() } else { hits.join("\n") })
}

/// بحث متزامن في الشجرة (يُشغَّل في خيط منفصل).
pub(crate) fn grep(root: &Path, regex: &regex::Regex, glob: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for file in walk(root, MAX_SCAN_FILES) {
        if !glob.is_empty() && !glob_match(glob, &file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()) {
            continue;
        }
        if std::fs::metadata(&file).map_or(true, |meta| meta.len() > 2_000_000) { continue; }
        let Ok(bytes) = std::fs::read(&file) else { continue };
        if bytes.contains(&0) { continue; }
        let text = String::from_utf8_lossy(&bytes);
        let rel = file.strip_prefix(root).unwrap_or(&file).display().to_string();
        for (n, line) in text.lines().enumerate() {
            if regex.is_match(line) {
                hits.push(format!("{rel}:{}: {}", n + 1, line.trim().chars().take(200).collect::<String>()));
                if hits.len() >= MAX_HITS {
                    hits.push(format!("… stopped at {MAX_HITS} matches; narrow the pattern or path."));
                    return hits;
                }
            }
        }
    }
    hits
}

/// مطابقة أسماء بسيطة: `*.rs`، `*test*`، أو اسم كامل.
pub(crate) fn glob_match(glob: &str, name: &str) -> bool {
    let pattern = format!("^{}$", regex::escape(glob).replace(r"\*", ".*").replace(r"\?", "."));
    regex::RegexBuilder::new(&pattern).case_insensitive(true).build().map(|r| r.is_match(name)).unwrap_or(false)
}

/// يمشي الشجرة متجاهلاً المجلدات الثقيلة والمخفية، بحد أقصى للملفات.
pub(crate) fn walk(root: &Path, max: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            // الروابط والوصلات (junction) قد تشير خارج المجلد الذي وافق عليه المستخدم أو إلى ملف سري باسم عادي.
            // is_symlink يشمل الوصلات ولا يشمل ملفات OneDrive السحابية (نقاط إعادة تحليل ليست روابط)
            if entry.file_type().map_or(true, |kind| kind.is_symlink()) {
                continue;
            }
            if path.is_dir() {
                // AppData: رموز جلسات التطبيقات ومخازنها، لا تُمسح ضمن بحث عام
                if !SKIP_DIRS.contains(&name.as_str()) && !name.starts_with('.') && !name.eq_ignore_ascii_case("appdata") {
                    stack.push(path);
                }
            } else if !super::is_sensitive(&path) {
                // ملفات الأسرار (.env، .npmrc، *.pem…) لا تدخل البحث أو النظرة العامة: محتواها لا يُعاد بلا سؤال
                out.push(path);
                if out.len() >= max { return out; }
            }
        }
    }
    out
}

pub(super) async fn project_overview(host: &ToolHost, args: &Value) -> Result<String, String> {
    let root = resolve_path(host, args["path"].as_str().unwrap_or(""))?;
    allow(host, "project_overview", file_risk(host, &root, Risk::Safe), &root.display().to_string()).await?;
    if !root.is_dir() { return Err(format!("{} is not a folder.", root.display())); }
    tokio::task::spawn_blocking(move || overview(&root)).await.map_err(|err| err.to_string())
}

/// تقرير مختصر عن مجلد: الحجم، اللغات، الشجرة العليا، README، وحالة git.
pub(crate) fn overview(root: &Path) -> String {
    let files = walk(root, MAX_SCAN_FILES);
    let mut langs: BTreeMap<String, usize> = BTreeMap::new();
    for file in &files {
        let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "(none)".into());
        *langs.entry(ext).or_default() += 1;
    }
    let mut langs: Vec<_> = langs.into_iter().collect();
    langs.sort_by_key(|item| std::cmp::Reverse(item.1));
    let top: Vec<String> = langs.iter().take(8).map(|(ext, n)| format!(".{ext} ×{n}")).collect();
    let mut tree: Vec<String> = std::fs::read_dir(root)
        .map(|it| it.flatten().map(|e| format!("{}{}", e.file_name().to_string_lossy(), if e.path().is_dir() { "/" } else { "" })).collect())
        .unwrap_or_default();
    tree.sort();
    let readme = ["README.md", "README.ar.md", "readme.md", "README.txt", "README"]
        .iter()
        .map(|name| root.join(name))
        .filter(|path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= 2_000_000))
        .find_map(|path| std::fs::read_to_string(path).ok())
        .map(|text| text.lines().take(25).collect::<Vec<_>>().join("\n"))
        .unwrap_or_else(|| "(no README)".into());
    let git = |args: &[&str]| crate::desk::git(root, args);
    let git_line = match git(&["rev-parse", "--abbrev-ref", "HEAD"]) {
        Some(branch) => format!(
            "git branch {branch}, {}\nRecent commits:\n{}",
            match crate::desk::git_status(root) {
                Some(status) => format!("{} uncommitted paths", status.lines().filter(|l| !l.trim().is_empty()).count()),
                None => "uncommitted paths not counted (the repository's own settings can run programs)".into(),
            },
            git(&["log", "-5", "--pretty=%h %ad %s", "--date=short"]).unwrap_or_default()
        ),
        _ => "Not a git repository.".into(),
    };
    format!(
        "Project: {}\nFiles scanned: {}{}\nTypes: {}\nTop level: {}\n{git_line}\nREADME:\n{readme}",
        root.display(),
        files.len(),
        if files.len() >= MAX_SCAN_FILES { "+ (capped)" } else { "" },
        top.join(", "),
        tree.join("  "),
    )
}

pub(super) async fn document(host: &ToolHost, args: &Value) -> Result<String, String> {
    let format = args["format"].as_str().unwrap_or("");
    let path = resolve_path(host, args["path"].as_str().unwrap_or("netron-note.pdf"))?;
    let title = args["title"].as_str().unwrap_or("NETRON");
    let body = args["body"].as_str().unwrap_or("");
    allow(host, "create_document", file_risk(host, &path, Risk::Moderate), &format!("{}\n---\n{title}\n\n{}", path.display(), super::shown(body, SHOWN_CONTENT))).await?;
    if let Some(parent) = path.parent() { tokio::fs::create_dir_all(parent).await.map_err(|err| err.to_string())?; }
    match format {
        "md" => tokio::fs::write(&path, format!("# {title}\n\n{body}\n")).await.map_err(|err| err.to_string())?,
        "docx" => tokio::fs::write(&path, build_docx(title, body)?).await.map_err(|err| err.to_string())?,
        "pdf" => tokio::fs::write(&path, build_pdf(title, body)?).await.map_err(|err| err.to_string())?,
        _ => return Err("format must be pdf, docx, or md.".into()),
    }
    Ok(format!("Created {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("netron-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {\n    println!(\"hello\");\n}\n").unwrap();
        std::fs::write(dir.join("node_modules/x/a.js"), "hello").unwrap();
        std::fs::write(dir.join("README.md"), "# Demo\nA demo project.").unwrap();
        dir
    }

    #[test]
    fn exact_replace_refuses_missing_and_ambiguous_text() {
        assert!(replace_exact("a b", "c", "d", false).unwrap_err().contains("not found"));
        assert!(replace_exact("x x", "x", "y", false).unwrap_err().contains("2 times"));
        assert_eq!(replace_exact("x x", "x", "y", true).unwrap(), ("y y".into(), 2));
        assert_eq!(replace_exact("one two", "two", "2", false).unwrap(), ("one 2".into(), 1));
    }

    #[test]
    fn numbered_reads_a_window_and_says_what_is_left() {
        let text = "a\nb\nc\nd";
        let out = numbered(text, 2, 2);
        assert!(out.contains("    2\tb") && out.contains("    3\tc"));
        assert!(out.contains("1 more lines (use offset=4)"));
    }

    #[test]
    fn grep_skips_heavy_folders_and_filters_by_glob() {
        let dir = temp();
        let re = regex::Regex::new("hello").unwrap();
        let hits = grep(&dir, &re, "");
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(hits[0].starts_with(&format!("src{}main.rs:2:", std::path::MAIN_SEPARATOR)));
        assert!(grep(&dir, &re, "*.md").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// البحث من مجلد المستخدم كان ينزل إلى AppData (رموز جلسات التطبيقات).
    #[test]
    fn search_does_not_descend_into_app_data() {
        let dir = temp();
        std::fs::create_dir_all(dir.join("AppData/Roaming/App")).unwrap();
        std::fs::write(dir.join("AppData/Roaming/App/storage.json"), "hello token").unwrap();
        let hits = grep(&dir, &regex::Regex::new("hello").unwrap(), "");
        assert!(hits.iter().all(|h| !h.to_lowercase().contains("appdata")), "{hits:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// البحث كان يعيد محتوى .env و.npmrc بلا سؤال.
    #[test]
    fn grep_never_returns_secret_file_contents() {
        let dir = temp();
        std::fs::write(dir.join(".env"), "API_KEY=hello-secret").unwrap();
        std::fs::write(dir.join(".npmrc"), "//registry/:_authToken=hello").unwrap();
        std::fs::write(dir.join("src/site.pem"), "hello").unwrap();
        let hits = grep(&dir, &regex::Regex::new("hello").unwrap(), "");
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(!walk(&dir, 100).iter().any(|p| crate::tools::is_sensitive(p)));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// رابط داخل المجلد إلى ملف سري أو مجلد خارجي كان يُقرأ بلا سؤال.
    #[cfg(unix)]
    #[test]
    fn search_and_overview_do_not_follow_links_out_of_the_folder() {
        let (dir, outside) = (temp(), temp());
        std::fs::write(outside.join("secret.txt"), "hello outside").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), dir.join("notes.txt")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("linked")).unwrap();
        std::fs::remove_file(dir.join("README.md")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), dir.join("README.md")).unwrap();
        let hits = grep(&dir, &regex::Regex::new("hello").unwrap(), "");
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(!overview(&dir).contains("hello outside"));
        for dir in [dir, outside] { let _ = std::fs::remove_dir_all(dir); }
    }

    /// ملف منزَّل من الإنترنت يُعلَّم محتواه بأنه غير موثوق.
    #[test]
    fn the_internet_zone_mark_is_recognised() {
        assert!(from_internet_zone("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://x.example/"));
        assert!(!from_internet_zone("[ZoneTransfer]\r\nZoneId=0\r\n") && !from_internet_zone(""));
    }

    #[test]
    fn glob_matches_extensions_case_insensitively() {
        assert!(glob_match("*.rs", "Main.RS"));
        assert!(!glob_match("*.rs", "main.ts"));
    }

    #[test]
    fn overview_reports_types_readme_and_git_state() {
        let dir = temp();
        let report = overview(&dir);
        assert!(report.contains(".rs ×1") && report.contains("# Demo") && report.contains("src/"));
        assert!(report.contains("Not a git repository."));
        let _ = std::fs::remove_dir_all(dir);
    }
}
