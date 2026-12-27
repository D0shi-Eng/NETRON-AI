//! أداة shell: تصنيف الخطورة (الأمر + مجلد التشغيل + مساس الأسرار)، والتشغيل بمهلة تقتل شجرة العمليات كلها.
use super::{allow, ToolHost};
use crate::permissions::{classify_command, Risk};
use serde_json::Value;
use tokio::process::Command;

pub(super) async fn shell(host: &ToolHost, args: &Value) -> Result<String, String> {
    let command = args["command"].as_str().unwrap_or("").trim();
    if command.is_empty() { return Err("command is required.".into()); }
    if let Some(found) = crate::blast::assess(command).filter(|f| f.level == crate::blast::Blast::Catastrophic) {
        let target = found.target.map(|t| format!(" (target: {t})")).unwrap_or_default();
        return Err(format!("Refused: {}{target}. NETRON never runs this, whatever the settings. If the user truly wants it, they must run it themselves.", found.reason));
    }
    // مجلد التشغيل: المشروع افتراضياً أو مجلد آخر يُحل بقواعد المسارات نفسها (Desktop الحقيقي، حد المساحة)
    let cwd = match args["cwd"].as_str().filter(|c| !c.trim().is_empty()) {
        Some(c) => super::resolve_path(host, c)?,
        None => host.cwd.clone(),
    };
    // مجلد التشغيل جزء من الخطورة: «cat config» داخل ~/.ssh يقرأ مفتاحاً (كان يُصنف آمناً)
    let cwd_risk = super::file_risk(host, &cwd, Risk::Safe);
    let class = classify_command(command);
    // «cat D:\\x» يقرأ خارج مجلد العمل: يُسأل عنه كما يُسأل read_file عن المسار نفسه
    let class = if class == Risk::Safe { read_scope_risk(host, &cwd, command) } else { class };
    let risk = [class, cwd_risk].into_iter().max_by_key(|r| *r as u8).unwrap_or(Risk::Moderate);
    // المساس بالأسرار يُسأل دائماً: اسم أداة مستقل لا تشمله سياسة «allow» للصدفة ولا «السماح بالخطِر»
    let secret = crate::permissions::touches_secrets(command) || cwd_risk == Risk::Dangerous;
    let gate_name = if secret { "shell-secrets" } else { "shell" };
    allow(host, gate_name, risk, &if args["cwd"].is_string() { format!("{command}\n(in {})", cwd.display()) } else { command.to_string() }).await?;
    let shell = if cfg!(windows) { "powershell.exe" } else { "bash" };
    let shell_args: Vec<&str> = if cfg!(windows) { vec!["-NoProfile", "-Command", command] } else { vec!["-lc", command] };
    // اختبارات مشروع كبير تستغرق دقائق، فالمهلة يحددها الطلب ضمن حد
    let limit = args["timeout_seconds"].as_u64().unwrap_or(120).clamp(5, 900);
    let mut child = Command::new(shell);
    // انتهاء المهلة يقتل العملية (كانت تبقى تعمل في الخلفية)، وبلا نافذة طرفية منبثقة
    child
        .args(&shell_args)
        .current_dir(&cwd)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    child.creation_flags(0x0800_0000);
    let mut spawned = child.spawn().map_err(|err| err.to_string())?;
    let pid = spawned.id();
    // الأمر وأبناؤه يموتون مع NETRON (Job Object)
    crate::job::adopt(pid);
    // إيقاف الدورة يُسقط هذا المستقبل: الحارس ينهي الأمر وكل أحفاده
    let tree = crate::job::TreeGuard::new(pid);
    // القراءة في مهام منفصلة حتى يبقى مقبض العملية معنا: عند المهلة تُقتل الشجرة والأب ما زال حياً
    let stdout_task = tokio::spawn(read_all(spawned.stdout.take()));
    let stderr_task = tokio::spawn(read_all(spawned.stderr.take()));
    let status = match tokio::time::timeout(std::time::Duration::from_secs(limit), spawned.wait()).await {
        Ok(Ok(status)) => status,
        Ok(Err(err)) => return Err(err.to_string()),
        Err(_) => {
            // كان يُقتل powershell وحده ويبقى أبناؤه يعملون؛ Job الأمر ينهي الشجرة كلها ذرياً
            drop(tree);
            if let Some(pid) = pid {
                kill_tree(pid).await;
            }
            let _ = spawned.kill().await;
            stdout_task.abort();
            stderr_task.abort();
            return Ok(format!("Timed out after {limit} s; the command and its child processes were stopped. Retry with a larger timeout_seconds (max 900) if it needs longer."));
        }
    };
    // انتهى الأمر لكن حفيداً في الخلفية قد يمسك الأنبوب: لا ننتظر مخرجاته إلى ما لا نهاية
    let grace = std::time::Duration::from_secs(3);
    let (stdout, stderr) = match tokio::time::timeout(grace, async { (stdout_task.await, stderr_task.await) }).await {
        Ok((out, err)) => (out.unwrap_or_default(), err.unwrap_or_default()),
        Err(_) => {
            if let Some(pid) = pid {
                kill_tree(pid).await;
            }
            (b"(output truncated: a background process kept the output open and was stopped)
".to_vec(), Vec::new())
        }
    };
    tree.disarm();
    let output = std::process::Output { status, stdout, stderr };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Ok(format!("exit {}\n{stdout}{stderr}", output.status.code().unwrap_or(1)))
}

/// خطورة مسارات أمر قراءة «آمن»: كل وسيط يُحكم عليه بقواعد أدوات الملفات نفسها.
fn read_scope_risk(host: &ToolHost, cwd: &std::path::Path, command: &str) -> Risk {
    let home = super::default_cwd();
    crate::blast::tokenize(command)
        .iter()
        .skip(1)
        .map(|t| if t.starts_with('-') { t.split_once([':', '=']).map(|(_, v)| v).unwrap_or("") } else { t.as_str() })
        .flat_map(|t| t.split(','))
        .filter(|t| !t.is_empty())
        .map(|t| {
            let path = match t.strip_prefix('~') {
                Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
                None => cwd.join(t),
            };
            super::file_risk(host, &super::canonical_lenient(&path), Risk::Safe)
        })
        .max_by_key(|r| *r as u8)
        .unwrap_or(Risk::Safe)
}

/// أقصى ما يُحفظ من كل مخرج؛ الباقي يُقرأ ويُهمل فلا يتوقف الأمر على أنبوب ممتلئ ولا تنفد الذاكرة.
const MAX_OUTPUT: usize = 512 * 1024;

async fn read_all<R: tokio::io::AsyncRead + Unpin>(pipe: Option<R>) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
    let mut buf = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = (&mut pipe).take(MAX_OUTPUT as u64).read_to_end(&mut buf).await;
        if buf.len() == MAX_OUTPUT && tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await.is_ok_and(|rest| rest > 0) {
            buf.extend_from_slice(format!("\n[output cut after {} KB]\n", MAX_OUTPUT / 1024).as_bytes());
        }
    }
    buf
}

/// يقتل عملية وكل أبنائها.
async fn kill_tree(pid: u32) {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &pid.to_string()]).creation_flags(0x0800_0000);
        c
    };
    // خارج ويندوز: مجموعة العملية كاملة (الأحفاد ضمنها)، لا الأبناء المباشرون فقط
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", &format!("kill -KILL -- -$(ps -o pgid= {pid} | tr -d ' ') 2>/dev/null || pkill -KILL -P {pid}")]);
        c
    };
    let _ = cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// «cat» لملف خارج مجلد العمل أو داخل مجلد بيانات نترون كان ينفّذ بلا سؤال بينما read_file يسأل.
    #[test]
    fn shell_reads_follow_the_file_tool_rules() {
        // ليس في المجلد المؤقت: هو داخل AppData على ويندوز، وقراءة AppData تُسأل دائماً
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target-new").join(format!("scope-{}", uuid::Uuid::new_v4()));
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(root.join("home")).unwrap();
        let mut host = crate::agent::tests::test_host(&root);
        host.home = root.join("home");
        host.cwd = work.clone();
        let outside = root.join("other.txt").display().to_string();
        for cmd in ["cat notes.txt", "ls -la src", "git log --oneline -5", "dir", "cat a.txt,b.txt"] {
            assert_eq!(read_scope_risk(&host, &work, cmd), Risk::Safe, "{cmd}");
        }
        for cmd in ["cat ../other.txt".to_string(), format!("cat '{outside}'"), format!("cat a.txt,'{outside}'"), format!("get-content '-Path:{outside}'")] {
            assert_eq!(read_scope_risk(&host, &work, &cmd), Risk::Moderate, "{cmd}");
        }
        assert_eq!(read_scope_risk(&host, &work, "cat ../home/settings.json"), Risk::Dangerous);
        let _ = std::fs::remove_dir_all(root);
    }

    /// «إيقاف» يُسقط الأمر أثناء عمله: أحفاده (node، python…) لا يبقون يكتبون في الخلفية.
    #[cfg(windows)]
    #[tokio::test]
    async fn stopping_a_command_stops_its_grandchildren() {
        let root = std::env::temp_dir().join(format!("netron-stop-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let host = crate::agent::tests::test_host(&root);
        let log = root.join("ticks.txt");
        let args = serde_json::json!({ "command": "cmd /c 'for /L %i in (1,1,60) do @(echo x>>ticks.txt & ping -n 2 127.0.0.1 >NUL)'" });
        let size = || std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
        tokio::select! {
            out = shell(&host, &args) => panic!("ended early: {out:?}"),
            _ = async { while size() < 6 { tokio::time::sleep(std::time::Duration::from_millis(200)).await; } } => {}
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let stopped_at = size();
        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        assert_eq!(size(), stopped_at, "a grandchild kept running after the stop");
        let _ = std::fs::remove_dir_all(root);
    }
}
