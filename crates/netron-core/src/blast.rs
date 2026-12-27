//! تصنيف أوامر الصدفة حسب «نطاق الضرر» لا اسم الأمر (design inspired by jcode, MIT).
//! السؤال: ماذا سيدمّر هذا الأمر، وهل يمكن التراجع عنه؟
//! - Catastrophic: يمس جذر قرص، مجلد المستخدم أو مجلداته الكبرى، النظام، أو بيانات الاعتماد → رفض مطلق.
//! - Dangerous: تدمير لا يمكن تحديد هدفه بدقة (حرف بدل، متغير، تعاودي، أنبوب إلى حذف) أو يمحو تاريخ git → سؤال دائماً.
//!
//! انحياز مقصود للاستدعاء العالي: الإنذار الكاذب يكلف سؤالاً، والفائت يكلف مجلد المستخدم.
//! هذا دفاع متعدد الطبقات وليس صندوق عزل: `powershell -enc` وأمثاله تُعالج في `permissions.rs`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Blast {
    Dangerous,
    Catastrophic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub level: Blast,
    /// سبب مقروء يُعرض للمستخدم وللنموذج.
    pub reason: String,
    pub target: Option<String>,
}

/// أفعال تحذف أو تمسح محتوى.
const DELETE_VERBS: &[&str] = &[
    "remove-item", "ri", "rm", "rmdir", "rd", "del", "erase", "unlink", "shred", "clear-content", "clc", "truncate",
];
/// أوامر تكتب فوق الهدف كاملاً.
const MIRROR_FLAGS: &[&str] = &["/mir", "/purge"];
/// مجلدات المستخدم الكبرى: حذف أي منها كاملاً كارثة.
const HOME_FOLDERS: &[&str] = &["desktop", "documents", "pictures", "videos", "music", "downloads", "onedrive", "appdata", "favorites", "contacts"];
/// بيانات الاعتماد: فقدانها أو تسريبها لا يُستعاد.
const CREDENTIALS: &[&str] = &[
    "\\.ssh", "\\.gnupg", "\\.aws", "\\.azure", "\\.kube", ".git-credentials", "\\id_rsa", "\\id_ed25519", "\\id_ecdsa",
    "microsoft\\credentials", "microsoft\\protect", "microsoft\\crypto",
];
const SYSTEM_ROOTS: &[&str] = &["<sys>", "c:\\program files", "c:\\program files (x86)", "c:\\programdata", "\\etc", "\\usr", "\\bin", "\\boot", "\\var", "\\lib", "\\sbin"];

/// المحرف كما يفهمه PowerShell: ‎‘ ’ ‚ ‛‎ علامة اقتباس مفردة، و‎“ ” „‎ مزدوجة، و‎– — ―‎ شرطة.
/// بلا هذا التوحيد يرى المصنّف ‎‘.env’‎ اسماً غريباً بينما تفتح الصدفة ‎.env‎.
pub fn ascii_punct(ch: char) -> char {
    match ch {
        '\u{2018}'..='\u{201b}' => '\'',
        '\u{201c}'..='\u{201e}' => '"',
        '\u{2013}'..='\u{2015}' => '-',
        other => other,
    }
}

/// يقسّم الأمر إلى رموز مع احترام علامات الاقتباس، ويفصل محارف التسلسل كرموز مستقلة.
pub fn tokenize(command: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let flush = |current: &mut String, tokens: &mut Vec<String>| {
        if !current.is_empty() {
            tokens.push(std::mem::take(current));
        }
    };
    for ch in command.chars().map(ascii_punct) {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if ch.is_whitespace() => flush(&mut current, &mut tokens),
            None if matches!(ch, ';' | '|' | '&' | '(' | ')' | '{' | '}') => {
                flush(&mut current, &mut tokens);
                tokens.push(ch.to_string());
            }
            None => current.push(ch),
        }
    }
    flush(&mut current, &mut tokens);
    tokens
}

/// يوحّد المسار للمقارنة: أحرف صغيرة، `\`، بلا ذيل `\*`، ومجلد المستخدم/النظام كرموز.
pub fn normalize_path(raw: &str) -> String {
    let mut p = raw.trim().trim_matches(|c| c == '\'' || c == '"').to_lowercase().replace('/', "\\");
    for prefix in ["-literalpath:", "-path:"] {
        if let Some(rest) = p.strip_prefix(prefix) {
            p = rest.to_string();
        }
    }
    p = resolve_dots(&p);
    for (from, to) in [
        ("${env:userprofile}", "<home>"), ("$env:userprofile", "<home>"), ("%userprofile%", "<home>"), ("$home", "<home>"),
        ("${env:systemroot}", "<sys>"), ("$env:systemroot", "<sys>"), ("%systemroot%", "<sys>"), ("$env:windir", "<sys>"), ("%windir%", "<sys>"),
        ("c:\\windows", "<sys>"),
    ] {
        if let Some(rest) = p.strip_prefix(from) {
            p = format!("{to}{rest}");
        }
    }
    if p == "~" || p.starts_with("~\\") {
        p = format!("<home>{}", &p[1..]);
    }
    // c:\users\<اسم> → <home> (المكوّن الأول بعد users فقط، وليس public/default)
    if let Some(rest) = p.strip_prefix("c:\\users\\") {
        let (user, tail) = rest.split_once('\\').map(|(u, t)| (u, format!("\\{t}"))).unwrap_or((rest, String::new()));
        if !user.is_empty() && !user.contains('*') && user != "public" && user != "default" {
            p = format!("<home>{tail}");
        }
    }
    // ذيول الحرف البديل والفواصل لا تغيّر الهدف: «c:\users\me\*» يحذف محتوى المجلد كله
    loop {
        let before = p.len();
        for tail in ["\\*.*", "\\*", "\\."] {
            if let Some(rest) = p.strip_suffix(tail) {
                p = rest.to_string();
            }
        }
        while p.len() > 1 && p.ends_with('\\') {
            p.pop();
        }
        if p.len() == before {
            break;
        }
    }
    if p == "\\" || p == "*" {
        p.clear();
    }
    p
}

/// يحل «.» و«..» لفظياً (c:\users\me\desktop\..\documents ← c:\users\me\documents).
fn resolve_dots(p: &str) -> String {
    // مسارات الأجهزة (\\.\PhysicalDrive0) و(\\?\) لا تُطبَّع
    if !p.contains("\\.") || p.starts_with("\\\\") {
        return p.to_string();
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in p.split('\\') {
        match part {
            "." => {}
            ".." if parts.len() > 1 => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("\\")
}

/// هل المسار (بعد التوحيد) هدف كارثي؟ يعيد السبب.
pub fn catastrophic_target(path: &str) -> Option<&'static str> {
    let p = normalize_path(path);
    let drive_root = p.len() == 2 && p.ends_with(':') && p.starts_with(|c: char| c.is_ascii_alphabetic());
    if p.is_empty() || drive_root {
        return Some("a whole drive or the filesystem root");
    }
    if p == "<home>" || p == "c:\\users" {
        return Some("the user's entire profile folder");
    }
    if let Some(rest) = p.strip_prefix("<home>\\") {
        if HOME_FOLDERS.contains(&rest) {
            return Some("one of the user's main folders (Desktop, Documents, Pictures, …)");
        }
    }
    if CREDENTIALS.iter().any(|needle| p.contains(needle)) {
        return Some("credentials (SSH/GPG/cloud keys or Windows secrets)");
    }
    if SYSTEM_ROOTS.iter().any(|root| p == *root || p.starts_with(&format!("{root}\\"))) {
        return Some("operating system or installed programs");
    }
    if p.starts_with("\\\\.\\physicaldrive") || p.starts_with("\\dev\\sd") || p.starts_with("\\dev\\nvme") || p.starts_with("\\dev\\disk") {
        return Some("a raw disk device");
    }
    None
}

fn looks_like_flag(token: &str) -> bool {
    let t = token.to_lowercase();
    (t.starts_with('-') && t.len() > 1) || (t.starts_with('/') && t.len() <= 6 && t[1..].chars().all(|c| c.is_ascii_alphabetic()) && t.len() > 1)
}

fn finding(level: Blast, reason: impl Into<String>, target: Option<&str>) -> Finding {
    Finding { level, reason: reason.into(), target: target.map(str::to_string) }
}

/// يقيّم الأمر؛ None = لا تدمير ملحوظ (يبقى للتصنيف العادي).
pub fn assess(command: &str) -> Option<Finding> {
    let tokens = tokenize(command);
    let lower: Vec<String> = tokens.iter().map(|t| t.to_lowercase()).collect();
    let mut worst: Option<Finding> = None;
    let mut raise = |f: Finding| {
        if worst.as_ref().map(|w| f.level > w.level).unwrap_or(true) {
            worst = Some(f);
        }
    };
    let has = |needle: &str| lower.iter().any(|t| t == needle);

    let delete_at: Vec<usize> = lower.iter().enumerate().filter(|(_, t)| DELETE_VERBS.contains(&t.as_str())).map(|(i, _)| i).collect();
    let find_delete = has("find") && has("-delete");
    let dd_out = lower.iter().find_map(|t| t.strip_prefix("of=").map(str::to_string));
    let mirror = has("robocopy") && MIRROR_FLAGS.iter().any(|f| has(f));
    let format_drive = lower.windows(2).find(|w| w[0] == "format" || w[0] == "format-volume").map(|w| w[1].clone());

    // أهداف كل أمر حذف: الرموز بعد الفعل حتى فاصل التسلسل
    for &at in &delete_at {
        let verb = &lower[at];
        let args: Vec<&String> = lower[at + 1..].iter().take_while(|t| !matches!(t.as_str(), ";" | "|" | "&" | ")" | "}")).collect();
        let targets: Vec<&&String> = args.iter().filter(|t| !looks_like_flag(t)).collect();
        for target in &targets {
            if let Some(why) = catastrophic_target(target) {
                raise(finding(Blast::Catastrophic, format!("`{verb}` would destroy {why}"), Some(target)));
            }
        }
        let piped_in = at > 0 && lower[at - 1] == "|";
        let wildcard = targets.iter().any(|t| t.contains('*') || t.contains('?'));
        let variable = targets.iter().any(|t| t.contains('$') || t.contains('%'));
        let recursive = args.iter().any(|t| matches!(t.as_str(), "-r" | "-rf" | "-fr" | "-recurse" | "-force" | "-fo" | "/s" | "/q"));
        if matches!(verb.as_str(), "shred" | "truncate" | "clear-content" | "clc") {
            raise(finding(Blast::Dangerous, format!("`{verb}` destroys file contents irreversibly"), targets.first().map(|t| t.as_str())));
        } else if piped_in {
            raise(finding(Blast::Dangerous, "deletes every item piped into it; the set cannot be checked in advance", None));
        } else if variable {
            raise(finding(Blast::Dangerous, "delete target comes from a variable and cannot be checked in advance", targets.first().map(|t| t.as_str())));
        } else if wildcard || recursive || targets.is_empty() {
            raise(finding(Blast::Dangerous, "bulk or recursive delete", targets.first().map(|t| t.as_str())));
        }
    }

    // أنبوب من قائمة مجلد كارثي إلى الحذف: «Get-ChildItem C:\Users\me\Desktop | Remove-Item»
    if delete_at.iter().any(|&at| at > 0 && lower[at - 1] == "|") {
        for token in lower.iter().filter(|t| !looks_like_flag(t)) {
            if let Some(why) = catastrophic_target(token) {
                raise(finding(Blast::Catastrophic, format!("pipes the contents of {why} into a delete"), Some(token)));
            }
        }
    }
    if find_delete {
        let root = lower.iter().skip_while(|t| *t != "find").nth(1).cloned();
        match root.as_deref().and_then(catastrophic_target) {
            Some(why) => raise(finding(Blast::Catastrophic, format!("`find -delete` over {why}"), root.as_deref())),
            None => raise(finding(Blast::Dangerous, "`find -delete` removes every match", root.as_deref())),
        }
    }
    if let Some(out) = dd_out {
        let why = catastrophic_target(&out).unwrap_or("its output target");
        let level = if catastrophic_target(&out).is_some() { Blast::Catastrophic } else { Blast::Dangerous };
        raise(finding(level, format!("`dd` overwrites {why}"), Some(&out)));
    }
    if mirror {
        // /MIR يحذف من الوجهة كل ما ليس في المصدر
        let dest = lower.iter().skip_while(|t| *t != "robocopy").filter(|t| !looks_like_flag(t)).nth(2).cloned();
        match dest.as_deref().and_then(catastrophic_target) {
            Some(why) => raise(finding(Blast::Catastrophic, format!("`robocopy /MIR` would wipe {why}"), dest.as_deref())),
            None => raise(finding(Blast::Dangerous, "`robocopy /MIR` deletes destination files missing from the source", dest.as_deref())),
        }
    }
    if let Some(drive) = format_drive {
        if drive.starts_with("c:") || drive == "-driveletter" && lower.iter().any(|t| t == "c") {
            raise(finding(Blast::Catastrophic, "formats the system drive", Some(&drive)));
        }
    }
    // git: محو عمل غير محفوظ أو تاريخ بعيد
    if has("git") {
        let git_danger = (has("reset") && has("--hard"))
            || (has("clean") && lower.iter().any(|t| t.starts_with("-") && !t.starts_with("--") && t.contains('f')))
            || (has("push") && lower.iter().any(|t| t == "--force" || t == "-f" || t.starts_with("--force")))
            || (has("checkout") && has("--") && has("."))
            || (has("branch") && has("-d") && command.contains("-D"));
        if git_danger {
            raise(finding(Blast::Dangerous, "discards uncommitted work or rewrites remote history", None));
        }
    }
    worst
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(cmd: &str) -> Option<Blast> {
        assess(cmd).map(|f| f.level)
    }

    #[test]
    fn catastrophic_targets_are_detected_after_normalization() {
        for path in ["C:\\", "c:", "C:\\*", "/", "/*", "~", "~/*", "$HOME", "$env:USERPROFILE\\Documents\\*", "%USERPROFILE%\\Desktop",
            "C:\\Users\\me", "C:\\Users\\me\\*", "C:\\Users\\me\\Pictures\\*.*", "C:\\Users", "~/.ssh/id_rsa", "C:\\Windows\\System32", "/etc", "\\\\.\\PhysicalDrive0", "/dev/sda"] {
            assert!(catastrophic_target(path).is_some(), "{path}");
        }
        for path in ["build.log", ".\\src", "C:\\Users\\me\\Documents\\old.txt", "C:\\Users\\Public\\x", "node_modules", "C:\\code\\app\\target", "~/Documents/notes/draft.md"] {
            assert!(catastrophic_target(path).is_none(), "{path}");
        }
    }

    #[test]
    fn home_credentials_drives_and_system_are_catastrophic() {
        for cmd in [
            "Remove-Item C:\\Users\\me\\*",
            "Remove-Item $env:USERPROFILE\\Documents\\*",
            "rm ~/.ssh/id_rsa",
            "Remove-Item ~\\.ssh\\id_ed25519",
            "Remove-Item -LiteralPath 'C:\\'",
            "cmd /c del C:\\Users\\me\\Pictures\\*.*",
            "robocopy C:\\empty C:\\Users\\me\\Documents /MIR",
            "Get-ChildItem C:\\Users\\me\\Desktop | Remove-Item",
            "Clear-Content C:\\Windows\\System32\\drivers\\etc\\hosts",
            "dd if=/dev/zero of=/dev/sda",
            "find / -name '*.log' -delete",
            "rm -rf /",
            "rd /s /q C:\\",
            "format c: /q",
        ] {
            assert_eq!(level(cmd), Some(Blast::Catastrophic), "{cmd}");
        }
    }

    #[test]
    fn unbounded_or_irreversible_destruction_is_dangerous() {
        for cmd in [
            "find . -name '*.log' -delete",
            "shred -u secrets.txt",
            "truncate -s 0 data.db",
            "git clean -fdx",
            "git reset --hard HEAD~3",
            "git push --force origin main",
            "Get-ChildItem *.tmp | Remove-Item",
            "Remove-Item $target",
            "del *.docx",
            "rm -rf node_modules",
            "robocopy .\\a .\\b /MIR",
        ] {
            assert_eq!(level(cmd), Some(Blast::Dangerous), "{cmd}");
        }
    }

    #[test]
    fn ordinary_commands_are_not_flagged() {
        for cmd in [
            "Remove-Item build.log", "rm notes.txt", "git status", "git log --oneline", "ls ~/.ssh", "Get-ChildItem -Recurse src",
            "npm run build", "cargo test", "Copy-Item C:\\Users\\me\\Documents\\a.txt .", "echo format", "git push origin develop",
            "Set-Content -Path .\\notes.txt -Value 'hi'", "git checkout develop",
        ] {
            assert_eq!(assess(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn typographic_quotes_and_dashes_do_not_hide_the_target() {
        for cmd in ["Remove-Item \u{2018}C:\\Users\\me\\Documents\u{2019}", "Remove-Item \u{201c}C:\\Users\\me\\Documents\u{201d}", "Remove-Item \u{2013}LiteralPath 'C:\\'"] {
            assert_eq!(level(cmd), Some(Blast::Catastrophic), "{cmd}");
        }
        assert_eq!(level("Remove-Item \u{2013}Recurse \u{2014}Force src"), Some(Blast::Dangerous));
    }

    #[test]
    fn tokenizer_keeps_quoted_paths_and_splits_separators() {
        assert_eq!(tokenize("Remove-Item 'C:\\My Files\\a b';ls|x"), vec!["Remove-Item", "C:\\My Files\\a b", ";", "ls", "|", "x"]);
    }
}
