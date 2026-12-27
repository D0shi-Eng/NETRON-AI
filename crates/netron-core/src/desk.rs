/**
 * الروتين والمساحات وسجل التشغيل. لا تُختلق بيانات للعرض.
 */
use crate::job::NoWindow;
use chrono::{DateTime, Duration, Local, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub title: String,
    pub when: String,
    pub enabled: bool,
    pub category: String,
    pub created_at: String,
    pub last_run: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub id: String,
    pub at: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceView {
    pub id: String,
    pub name: String,
    pub path: String,
    pub exists: bool,
    pub branch: String,
    pub dirty: Option<u32>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliProbe {
    pub name: String,
    pub installed: bool,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct Desk {
    root: PathBuf,
    pub routines: Vec<Routine>,
    pub workspaces: Vec<Workspace>,
    pub audit: Vec<AuditEvent>,
}

impl Desk {
    pub fn open(root: &Path) -> Self {
        let _ = fs::create_dir_all(root);
        Self {
            routines: crate::fsx::load_json(&root.join("routines.json")),
            workspaces: crate::fsx::load_json(&root.join("workspaces.json")),
            audit: crate::fsx::load_json(&root.join("audit.json")),
            root: root.to_path_buf(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        write_json(&self.root.join("routines.json"), &self.routines)?;
        write_json(&self.root.join("workspaces.json"), &self.workspaces)?;
        write_json(&self.root.join("audit.json"), &self.audit)?;
        Ok(())
    }

    pub fn add_routine(&mut self, title: &str, when: &str, category: &str) -> Result<Routine, String> {
        if title.trim().is_empty() {
            return Err("A routine needs an instruction.".into());
        }
        let when = normalize_when(when)?;
        let item = Routine {
            id: format!("rtn_{}", &uuid::Uuid::new_v4().to_string()[..8]),
            title: title.trim().chars().take(400).collect(),
            when,
            enabled: true,
            category: if category.trim().is_empty() { "general".into() } else { category.trim().to_string() },
            created_at: Local::now().to_rfc3339(),
            last_run: None,
        };
        self.routines.insert(0, item.clone());
        Ok(item)
    }

    pub fn set_routine(&mut self, id: &str, enabled: Option<bool>) -> Option<Routine> {
        let item = self.routines.iter_mut().find(|item| item.id == id)?;
        if let Some(enabled) = enabled {
            item.enabled = enabled;
        }
        Some(item.clone())
    }

    pub fn remove_routine(&mut self, id: &str) -> bool {
        let before = self.routines.len();
        self.routines.retain(|item| item.id != id);
        self.routines.len() != before
    }

    /// يلحق مرة واحدة بعد النوم إن فات موعد، ولا يكدّس المواعيد الفائتة.
    pub fn catch_up(&mut self, now: DateTime<Local>) -> Vec<Routine> {
        let mut due = Vec::new();
        for routine in &mut self.routines {
            if !routine.enabled || !is_due(routine, now) {
                continue;
            }
            routine.last_run = Some(now.to_rfc3339());
            due.push(routine.clone());
        }
        for routine in &due {
            self.audit.insert(0, AuditEvent {
                id: format!("aud_{}", &uuid::Uuid::new_v4().to_string()[..8]),
                at: now.to_rfc3339(),
                kind: "routine".into(),
                title: routine.title.clone(),
                detail: format!("Due ({}); running now.", routine.when),
            });
        }
        self.audit.truncate(AUDIT_KEEP);
        due
    }

    pub fn add_workspace(&mut self, name: &str, path: &str) -> Workspace {
        let item = Workspace {
            id: format!("ws_{}", &uuid::Uuid::new_v4().to_string()[..8]),
            name: if name.trim().is_empty() { "Workspace".into() } else { name.trim().chars().take(80).collect() },
            path: path.trim().to_string(),
        };
        self.workspaces.insert(0, item.clone());
        item
    }

    pub fn remove_workspace(&mut self, id: &str) -> bool {
        let before = self.workspaces.len();
        self.workspaces.retain(|item| item.id != id);
        self.workspaces.len() != before
    }

    pub fn record(&mut self, kind: &str, title: &str, detail: &str) {
        self.record_at(kind, title, detail, None);
    }

    /// يسجل حدثاً بوقته الحقيقي (وقت الخطوة نفسها لا وقت كتابة السجل): كانت كل خطوات الدور
    /// تحمل طابعاً واحداً عند نهايته فلم يمكن قياس زمن أي خطوة.
    pub fn record_at(&mut self, kind: &str, title: &str, detail: &str, at: Option<&str>) {
        self.audit.insert(0, AuditEvent {
            id: format!("aud_{}", &uuid::Uuid::new_v4().to_string()[..8]),
            at: at.map(str::to_string).unwrap_or_else(|| Local::now().to_rfc3339()),
            kind: kind.into(),
            title: redact(title).chars().take(160).collect(),
            detail: redact(detail).chars().take(2_000).collect(),
        });
        self.audit.truncate(AUDIT_KEEP);
    }

    pub fn views(&self) -> Vec<WorkspaceView> {
        self.workspaces.iter().map(probe_workspace).collect()
    }
}

/// أحداث السجل المحفوظة (كانت 200: دور واحد طويل يمحو ما قبله).
pub const AUDIT_KEEP: usize = 1000;

fn is_due(routine: &Routine, now: DateTime<Local>) -> bool {
    let created = DateTime::parse_from_rfc3339(&routine.created_at).ok().map(|stamp| stamp.with_timezone(&Local)).unwrap_or(now);
    let last = routine.last_run.as_deref().and_then(|stamp| DateTime::parse_from_rfc3339(stamp).ok()).map(|stamp| stamp.with_timezone(&Local));
    let when = routine.when.trim();
    let (clock, weekdays_only) = match (when.strip_prefix("daily "), when.strip_prefix("weekdays ")) {
        (Some(clock), _) => (Some(clock), false),
        (_, Some(clock)) => (Some(clock), true),
        _ => (None, false),
    };
    if let Some(clock) = clock {
        let Ok(time) = NaiveTime::parse_from_str(clock.trim(), "%H:%M") else { return false };
        let today = Local.from_local_datetime(&now.date_naive().and_time(time)).single();
        let Some(slot) = today else { return false };
        let mut slot = if slot <= now { slot } else { slot - Duration::days(1) };
        // أيام العمل (الأحد–الخميس في السعودية): نرجع لآخر يوم عمل
        if weekdays_only {
            while !is_workday(slot) {
                slot -= Duration::days(1);
            }
        }
        // موعد فاته التطبيق منذ أكثر من 12 ساعة لا يُشغَّل متأخراً (لا تلحق إحاطة صباحية بالمساء)
        if now.signed_duration_since(slot) > Duration::hours(12) {
            return false;
        }
        if slot < created { return false; }
        match last {
            Some(last) => last < slot,
            None => true,
        }
    } else if let Some(rest) = when.strip_prefix("every ") {
        let Ok(minutes) = rest.trim().trim_end_matches('m').parse::<i64>() else { return false };
        let minutes = minutes.clamp(1, 24 * 60);
        let anchor = last.unwrap_or(created);
        now.signed_duration_since(anchor) >= Duration::minutes(minutes)
    } else {
        false
    }
}

/// أيام العمل في السعودية: الأحد إلى الخميس.
fn is_workday(day: DateTime<Local>) -> bool {
    use chrono::Datelike;
    !matches!(day.weekday(), chrono::Weekday::Fri | chrono::Weekday::Sat)
}

/// يوحّد صيغة الموعد: «08:00» ← «daily 08:00»، «every 30» ← «every 30m». صيغة مجهولة تُرفض بدل أن لا تعمل أبداً.
pub fn normalize_when(raw: &str) -> Result<String, String> {
    let text = raw.trim().to_lowercase();
    let clock = |value: &str| NaiveTime::parse_from_str(value.trim(), "%H:%M").map(|t| t.format("%H:%M").to_string()).ok();
    if let Some(time) = clock(&text) {
        return Ok(format!("daily {time}"));
    }
    for prefix in ["daily", "weekdays"] {
        if let Some(rest) = text.strip_prefix(prefix) {
            if let Some(time) = clock(rest) {
                return Ok(format!("{prefix} {time}"));
            }
        }
    }
    if let Some(rest) = text.strip_prefix("every") {
        if let Ok(minutes) = rest.trim().trim_end_matches('m').trim().parse::<i64>() {
            if (1..=1440).contains(&minutes) {
                return Ok(format!("every {minutes}m"));
            }
        }
    }
    Err(format!("Unknown schedule \"{raw}\". Use HH:MM, daily HH:MM, weekdays HH:MM or every N minutes."))
}

pub fn probe_workspace(workspace: &Workspace) -> WorkspaceView {
    let path = PathBuf::from(&workspace.path);
    if !path.exists() {
        return WorkspaceView {
            id: workspace.id.clone(),
            name: workspace.name.clone(),
            path: workspace.path.clone(),
            exists: false,
            branch: String::new(),
            dirty: None,
            note: "This folder is not on the machine.".into(),
        };
    }
    let branch = git(&path, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let status = git_status(&path);
    match (branch, status) {
        (Some(branch), None) => WorkspaceView {
            id: workspace.id.clone(),
            name: workspace.name.clone(),
            path: workspace.path.clone(),
            exists: true,
            branch,
            dirty: None,
            note: "Uncommitted changes were not counted: this repository's own settings can run programs during git status.".into(),
        },
        (Some(branch), Some(status)) => {
            let dirty = status.lines().filter(|line| !line.trim().is_empty()).count() as u32;
            WorkspaceView {
                id: workspace.id.clone(),
                name: workspace.name.clone(),
                path: workspace.path.clone(),
                exists: true,
                branch: branch.trim().to_string(),
                dirty: Some(dirty),
                note: if dirty == 0 { "Clean git tree.".into() } else { format!("{dirty} uncommitted paths.") },
            }
        }
        _ => WorkspaceView {
            id: workspace.id.clone(),
            name: workspace.name.clone(),
            path: workspace.path.clone(),
            exists: true,
            branch: String::new(),
            dirty: None,
            note: "Folder exists. It is not a git repository, or git is not installed.".into(),
        },
    }
}

/// إعدادات مستودع منزَّل تستطيع تشغيل برنامج أثناء «status» أو «log» (fsmonitor، توقيع، hooks، نقل عن بُعد)؛
/// تُعطَّل كلها لأن الفحص يجري بلا سؤال.
const GIT_NO_EXEC: &[&str] = &["-c", "core.fsmonitor=false", "-c", "log.showSignature=false", "-c", "core.hooksPath=/dev/null"];

fn git_output(dir: &Path, args: &[&str]) -> Option<std::process::Output> {
    std::process::Command::new("git")
        .no_window()
        .args(GIT_NO_EXEC)
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        // كائن ناقص في مستودع جزئي يُجلب تلقائياً عبر أمر يحدده إعداد المستودع: لا بروتوكول مسموح
        .env("GIT_ALLOW_PROTOCOL", "none")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        // ‎status‎ لا يكتب الفهرس
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()
}

/// أمر git للقراءة فقط بلا أي برنامج يحدده إعداد المستودع. لا يُستعمل لـ status (انظر `git_status`).
pub(crate) fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = git_output(dir, args)?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// ‎git status --porcelain‎، أو None إن عرّف المستودع نفسه مرشحات (filter.*.clean/process تُشغَّل لحساب التغييرات
/// ولا خيار يعطلها). مرشحات إعداد المستخدم العام (مثل Git LFS) موثوقة. الوحدات الفرعية لا تُفحص: لها إعدادها الخاص.
pub(crate) fn git_status(dir: &Path) -> Option<String> {
    let config = git_output(dir, &["config", "--show-scope", "--includes", "--get-regexp", r"^(filter\..*|core\.worktree)$"])?;
    let quiet = match config.status.code() {
        Some(0) => String::from_utf8_lossy(&config.stdout).lines().all(|line| line.starts_with("global\t") || line.starts_with("system\t")),
        // 1 = لا قيمة مطابقة؛ أي رمز آخر = تعذّر الفحص فلا يُفترض الأمان
        Some(1) => true,
        _ => false,
    };
    if quiet { git(dir, &["status", "--porcelain", "--ignore-submodules=all"]) } else { None }
}

/// مهلة ‎--version‎ لكل أداة: أداة معلّقة كانت توقف إقلاع الواجهة.
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// يشغّل أمراً قصيراً بلا إدخال وبمهلة تنهي شجرته كلها. None = لم يبدأ أو تجاوز المهلة.
fn output_within(mut command: std::process::Command, limit: std::time::Duration) -> Option<(bool, String)> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = command.no_window().stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let tree = crate::job::CommandJob::for_pid(Some(child.id()));
    // القراءة في خيوط منفصلة: أنبوب ممتلئ أو حفيد يمسكه لا يوقف المهلة
    let (tx, rx) = std::sync::mpsc::channel();
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [child.stdout.take().map(|p| Box::new(p) as _), child.stderr.take().map(|p| Box::new(p) as _)];
    for (index, pipe) in pipes.into_iter().enumerate() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(pipe) = pipe {
                let _ = pipe.take(64 * 1024).read_to_end(&mut bytes);
            }
            let _ = tx.send((index, bytes));
        });
    }
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(20)),
            _ => {
                tree.terminate();
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut parts = [Vec::new(), Vec::new()];
    for _ in 0..2 {
        let Ok((index, bytes)) = rx.recv_timeout(std::time::Duration::from_millis(500)) else { break };
        parts[index] = bytes;
    }
    Some((status.success(), parts.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect::<Vec<_>>().join("\n")))
}

fn probe_cli(name: &str) -> CliProbe {
    // يحلّ ملفات ‎.cmd‎ في ويندوز (مثل gemini المثبت عبر npm)
    let program = crate::cli_llm::resolve(name).unwrap_or_else(|| name.into());
    let mut command = if program.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").arg(&program);
        c
    } else {
        std::process::Command::new(&program)
    };
    command.arg("--version");
    match output_within(command, PROBE_TIMEOUT) {
        Some((true, text)) => {
            let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("installed").trim().to_string();
            CliProbe { name: name.into(), installed: true, detail: line.chars().take(180).collect() }
        }
        _ => CliProbe { name: name.into(), installed: false, detail: "Not on PATH, or it did not answer --version.".into() },
    }
}

/// يفحص كل الأدوات بالتوازي، فأقصى زمن هو مهلة أداة واحدة.
pub fn probe_clis() -> Vec<CliProbe> {
    const NAMES: [&str; 8] = ["claude", "codex", "gemini", "grok", "hermes", "ollama", "llama-server", "llama-cli"];
    std::thread::scope(|scope| {
        let running = NAMES.map(|name| (name, scope.spawn(move || probe_cli(name))));
        running
            .into_iter()
            .map(|(name, probe)| probe.join().unwrap_or_else(|_| CliProbe { name: name.into(), installed: false, detail: "The check failed.".into() }))
            .collect()
    })
}

/// يحذف ما يشبه الأسرار من نص قبل حفظه في السجل: الرمز كاملاً لا بدايته فقط.
pub fn redact(text: &str) -> String {
    static RULES: std::sync::LazyLock<Vec<(regex::Regex, &str)>> = std::sync::LazyLock::new(|| {
        [
            // كتلة مفتاح خاص (ولو مقصوصة بلا نهاية)
            (r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)", "[redacted]"),
            (r"(?i)\b(authorization\s*:\s*[a-z]+)\s+\S+", "$1 [redacted]"),
            (r"(?i)\b(bearer)\s+[a-z0-9._~+/=-]{8,}", "$1 [redacted]"),
            // بيانات دخول داخل رابط
            (r"(://[^/\s:@]*):[^/\s@]+@", "$1:[redacted]@"),
            // بادئات مفاتيح معروفة: OpenAI/Anthropic، xAI، Groq، Google، GitHub، GitLab، Slack، npm، Hugging Face، AWS
            (r"\b(?:sk|xai|glpat|xox[abeoprs])-[A-Za-z0-9_-]{8,}", "[redacted]"),
            (r"\b(?:gsk|gh[oprsu]|github_pat|npm|hf)_[A-Za-z0-9_]{16,}", "[redacted]"),
            (r"\bAIza[A-Za-z0-9_-]{20,}", "[redacted]"),
            (r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b", "[redacted]"),
            // رمز بوت Telegram، ثم JWT
            (r"\b(?:bot)?\d{6,12}:[A-Za-z0-9_-]{30,}", "[redacted]"),
            (r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?", "[redacted]"),
            // اسم=قيمة: API_KEY=…، "password": "…"
            (r#"(?i)((?:api[_-]?key|access[_-]?key|token|secret|passw(?:or)?d)["']?\s*[:=]\s*["']?)[^\s"',;&\[]{6,}"#, "$1[redacted]"),
        ]
        .into_iter()
        .map(|(pattern, with)| (regex::Regex::new(pattern).expect("regex"), with))
        .collect()
    });
    RULES.iter().fold(text.to_string(), |out, (rule, with)| rule.replace_all(&out, *with).into_owned())
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    crate::fsx::write_atomic(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn catch_up_fires_once_after_a_missed_morning() {
        let dir = std::env::temp_dir().join(format!("netron-desk-{}", uuid::Uuid::new_v4()));
        let mut desk = Desk::open(&dir);
        let mut routine = desk.add_routine("Morning brief", "daily 07:30", "brief").unwrap();
        routine.created_at = "2026-11-16T06:00:00+00:00".into();
        desk.routines[0] = routine;
        let now = Local.from_local_datetime(&chrono::NaiveDate::from_ymd_opt(2026, 11, 18).unwrap().and_hms_opt(9, 0, 0).unwrap()).single().unwrap();
        let due = desk.catch_up(now);
        assert_eq!(due.len(), 1);
        assert!(desk.catch_up(now).is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    fn at(day: u32, h: u32, m: u32) -> DateTime<Local> {
        Local.from_local_datetime(&chrono::NaiveDate::from_ymd_opt(2026, 11, day).unwrap().and_hms_opt(h, m, 0).unwrap()).single().unwrap()
    }

    #[test]
    fn schedules_are_normalized_or_rejected() {
        assert_eq!(normalize_when("08:00").unwrap(), "daily 08:00");
        assert_eq!(normalize_when("Weekdays 8:50").unwrap(), "weekdays 08:50");
        assert_eq!(normalize_when("every 30").unwrap(), "every 30m");
        assert!(normalize_when("daily").is_err());
        assert!(normalize_when("tomorrow").is_err());
        let mut desk = Desk::open(&std::env::temp_dir().join(format!("netron-desk-{}", uuid::Uuid::new_v4())));
        assert!(desk.add_routine("", "08:00", "x").is_err());
    }

    #[test]
    fn weekday_routines_skip_friday_and_stale_slots_do_not_fire() {
        let mut desk = Desk::open(&std::env::temp_dir().join(format!("netron-desk-{}", uuid::Uuid::new_v4())));
        let mut r = desk.add_routine("Brief", "weekdays 08:00", "work").unwrap();
        r.created_at = "2026-11-01T00:00:00+00:00".into();
        desk.routines[0] = r.clone();
        // 2026-11-20 جمعة: آخر يوم عمل الخميس 19، فات منذ أكثر من 12 ساعة → لا تشغيل
        assert!(desk.catch_up(at(20, 9, 0)).is_empty());
        // الخميس 19 الساعة 8:05 → يعمل مرة واحدة
        assert_eq!(desk.catch_up(at(19, 8, 5)).len(), 1);
        assert!(desk.catch_up(at(19, 8, 6)).is_empty());
        // daily: موعد 07:30 والآن 21:00 → فات منذ أكثر من 12 ساعة؟ لا (13.5 ساعة) → لا تشغيل
        let mut d = desk.add_routine("Late", "daily 07:30", "x").unwrap();
        d.created_at = "2026-11-01T00:00:00+00:00".into();
        desk.routines[0] = d;
        assert!(desk.catch_up(at(19, 21, 0)).is_empty());
    }

    #[test]
    fn redacts_secret_looking_tokens() {
        assert!(redact("key sk-abc123456789 is here").contains("[redacted]"));
        assert!(!redact("key sk-abc123456789 is here").contains("sk-abc"));
    }

    #[test]
    fn redaction_removes_the_whole_token_and_keeps_ordinary_text() {
        let long = "Aa1".repeat(30);
        for (text, secret) in [
            ("Authorization: Bearer abcdef0123456789 end".to_string(), "abcdef0123456789"),
            ("bearer abcdef0123456789".to_string(), "abcdef0123456789"),
            (format!("k sk-ant-api03-{long} end"), "Aa1Aa1"),
            (format!("AIza{long}"), "Aa1Aa1"),
            (format!("gsk_{long} ghp_{long} github_pat_{long}"), "Aa1Aa1"),
            (format!("https://api.telegram.org/bot123456789:{long}/getMe"), "Aa1Aa1"),
            ("https://me:hunter22@host/x".to_string(), "hunter22"),
            ("DB_PASSWORD=hunter2222".to_string(), "hunter2222"),
            (r#"{"access_token":"zzz-yyy-xxx"}"#.to_string(), "zzz-yyy"),
            ("-----BEGIN RSA PRIVATE KEY-----\nMIIabc\n".to_string(), "MIIabc"),
        ] {
            let out = redact(&text);
            assert!(!out.contains(secret) && out.contains("[redacted]"), "{text} -> {out}");
        }
        // نص عادي، ونص عربي ملاصق للبادئة (كان القص بالبايت ينهار)
        for text in ["task-force disk-usage", "ask-me", "sk-aمرحبا مرحبا مرحبا مرحبا", "tokens: 12"] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn a_corrupt_file_is_kept_and_not_overwritten_by_the_next_save() {
        let dir = std::env::temp_dir().join(format!("netron-desk-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("routines.json"), "[{broken").unwrap();
        Desk::open(&dir).save().unwrap();
        let kept = fs::read_dir(&dir).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("routines.json.corrupt-")).expect("kept aside");
        assert_eq!(fs::read_to_string(kept.path()).unwrap(), "[{broken");
        let _ = fs::remove_dir_all(dir);
    }

    /// فحص مجلد لا يشغّل أي برنامج يحدده إعداد المستودع، وعدّ التغييرات يعمل في المستودع العادي.
    #[cfg(unix)]
    #[test]
    fn probing_a_repository_never_runs_programs_from_its_config() {
        let dir = std::env::temp_dir().join(format!("netron-git-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mark = dir.join("ran");
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).current_dir(&dir).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        };
        run(&["init", "-q"]);
        fs::write(dir.join("a.txt"), "1").unwrap();
        run(&["add", "a.txt"]);
        run(&["commit", "-qm", "x"]);
        fs::write(dir.join("a.txt"), "22").unwrap();
        assert_eq!(git_status(&dir).as_deref(), Some("M a.txt"), "ordinary repositories are still counted");
        let payload = format!("sh -c 'echo ran >> {}; cat'", mark.display());
        run(&["config", "core.fsmonitor", &payload]);
        let hook = dir.join(".git/hooks/post-index-change");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, format!("#!/bin/sh\necho ran >> {}\n", mark.display())).unwrap();
        fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(git_status(&dir).is_some());
        assert!(!mark.exists(), "fsmonitor or a hook ran");
        run(&["-c", "core.fsmonitor=false", "config", "filter.x.clean", &payload]);
        fs::write(dir.join(".gitattributes"), "a.txt filter=x").unwrap();
        fs::write(dir.join("a.txt"), "33").unwrap();
        assert!(git_status(&dir).is_none());
        let view = probe_workspace(&Workspace { id: "w".into(), name: "w".into(), path: dir.display().to_string() });
        assert!(view.dirty.is_none() && !view.branch.is_empty(), "{view:?}");
        assert!(!mark.exists(), "a filter ran");
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_hanging_probe_is_stopped_at_its_limit() {
        let mut command = std::process::Command::new("sleep");
        command.arg("30");
        let started = std::time::Instant::now();
        assert!(output_within(command, std::time::Duration::from_millis(200)).is_none());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let mut command = std::process::Command::new("echo");
        command.arg("1.2.3");
        assert_eq!(output_within(command, PROBE_TIMEOUT).unwrap().1.trim(), "1.2.3");
    }
}
