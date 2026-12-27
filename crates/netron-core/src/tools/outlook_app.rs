//! محوّل تطبيق Outlook المحلي (الجديد olk.exe): إرسال حقيقي عبر واجهة التطبيق نفسه
//! حين لا يوجد حساب Graph مربوط. المسودة تُفتح بـ mailto (معالجها المسجل هو Outlook)،
//! ثم يُضغط زر «إرسال» بـ UI Automation، ولا يُعلن الإرسال إلا إذا أُغلقت نافذة المسودة بعده.
//! كل المدخلات تمر عبر متغيرات بيئة لا عبر نص السكربت (منع الحقن).

use tokio::process::Command;

/// نافذة المسودة تُعرف بعنوانها = الموضوع؛ ينتظر ظهورها ثم يضغط «إرسال» وينتظر إغلاقها.
const SEND_PS: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$subject = $env:NETRON_MAIL_SUBJECT
function Drafts {
  $ids = @(Get-Process olk, outlook -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
  @($A::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition) |
    Where-Object { ($ids -contains $_.Current.ProcessId) -and $_.Current.Name -eq $subject })
}
try {
  $before = @(Drafts).Count
  Start-Process -FilePath $env:NETRON_MAIL_URL
  $draft = $null
  for ($i = 0; $i -lt 60 -and -not $draft; $i++) {
    Start-Sleep -Milliseconds 500
    $now = @(Drafts)
    if ($now.Count -gt $before) { $draft = $now[-1] }
  }
  if (-not $draft) { "NO_DRAFT"; exit 3 }
  # هوية هذه النافذة بالذات (RuntimeId): إغلاق مسودة أخرى بالموضوع نفسه لا يُعدّ إرسالاً
  $rid = ($draft.GetRuntimeId() -join ',')
  $buttons = $draft.FindAll([System.Windows.Automation.TreeScope]::Descendants,
    (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)))
  $send = $null
  for ($i = 0; $i -lt 20 -and -not $send; $i++) {
    $send = @($buttons | Where-Object { $_.Current.IsEnabled -and ($_.Current.AutomationId -like '*primaryActionButton*' -or $_.Current.Name -eq 'Send' -or $_.Current.Name -eq 'إرسال') }) | Select-Object -First 1
    if (-not $send) { Start-Sleep -Milliseconds 500; $buttons = $draft.FindAll([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button))) }
  }
  if (-not $send) { "NO_SEND_BUTTON"; exit 4 }
  $send.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  for ($i = 0; $i -lt 40; $i++) {
    Start-Sleep -Milliseconds 500
    if (-not @(Drafts | Where-Object { ($_.GetRuntimeId() -join ',') -eq $rid })) { "SENT"; exit 0 }
  }
  "STILL_OPEN"; exit 5
} catch { "FAILED: $($_.Exception.Message)"; exit 6 }
"#;

/// نتيجة السكربت إلى نص صادق للوكيل.
pub(crate) fn verdict(code: Option<i32>, out: &str, to: &str, subject: &str) -> Result<String, String> {
    match (code, out.trim()) {
        (Some(0), "SENT") => Ok(format!(
            "SENT via the local Outlook app: the draft to {to} (subject: {subject}) was opened in Outlook, Send was pressed and that exact draft window closed, so Outlook accepted it for sending (it then appears in Sent Items)."
        )),
        (Some(3), _) => Err("NOT SENT: the Outlook app did not open a draft window within 30 s. Nothing was sent.".into()),
        (Some(4), _) => Err("NOT SENT: the draft opened in Outlook but its Send button was not found. The draft is still open for the user; nothing was sent.".into()),
        (Some(5), _) => Err("NOT SENT (unconfirmed): Send was pressed but the draft window did not close (Outlook may be showing an error). Check the open draft; do not claim it was sent.".into()),
        (_, other) => Err(format!("NOT SENT: the Outlook app send failed: {other}")),
    }
}

/// يرسل عبر تطبيق Outlook المحلي. يُستدعى بعد موافقة الإرسال فقط.
pub(crate) async fn send(to: &str, subject: &str, body: &str) -> Result<String, String> {
    let url = super::web::email_url("default", to, subject, body);
    let mut child = Command::new("powershell.exe");
    child
        .args(["-NoProfile", "-NonInteractive", "-Command", SEND_PS])
        .env("NETRON_MAIL_URL", &url)
        .env("NETRON_MAIL_SUBJECT", subject)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    child.creation_flags(0x0800_0000);
    let output = tokio::time::timeout(std::time::Duration::from_secs(90), child.output())
        .await
        .map_err(|_| "NOT SENT (unconfirmed): the Outlook app did not finish within 90 s. Check the open draft; do not claim it was sent.".to_string())?
        .map_err(|e| e.to_string())?;
    verdict(output.status.code(), &String::from_utf8_lossy(&output.stdout), to, subject)
}

/// موضوع غير فارغ: نافذة المسودة تُعرف به. بلا موضوع يُستعمل أول سطر من النص (حتى 60 حرفاً).
pub(crate) fn subject_or_body(subject: &str, body: &str) -> String {
    if !subject.trim().is_empty() {
        return subject.trim().to_string();
    }
    body.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("NETRON").chars().take(60).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_closed_draft_after_send_counts_as_sent() {
        assert!(verdict(Some(0), "SENT\r\n", "a@b.c", "s").unwrap().starts_with("SENT via the local Outlook app"));
        for code in [3, 4, 5, 6] {
            assert!(verdict(Some(code), "x", "a@b.c", "s").unwrap_err().starts_with("NOT SENT"), "{code}");
        }
        // نجاح العملية بنص غير SENT ليس إرسالاً
        assert!(verdict(Some(0), "", "a@b.c", "s").is_err());
    }

    #[test]
    fn subject_falls_back_to_the_first_body_line() {
        assert_eq!(subject_or_body("  ", "\nالسلام عليكم\nثانٍ"), "السلام عليكم");
        assert_eq!(subject_or_body("تحية", "x"), "تحية");
    }

    #[test]
    fn inputs_never_enter_the_script_text() {
        assert!(!SEND_PS.contains("{to}") && SEND_PS.contains("$env:NETRON_MAIL_URL"));
    }
}
