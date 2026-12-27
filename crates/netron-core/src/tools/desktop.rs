/**
 * أدوات سطح المكتب: الصدفة، التحكم بالحاسوب (لوحة مفاتيح، فأرة، لقطة، فتح تطبيق)، الوسائط، الإشعارات وقراءات النظام.
 */
use super::{allow, ToolHost};
use crate::job::NoWindow;
use crate::permissions::Risk;
use serde_json::Value;
use tokio::process::Command;

/// النظر والقراءة (لقطة، قائمة عناصر، قراءة نص، انتظار نص) لا تغيّر شيئاً: متوسطة.
/// الكتابة والنقر والمفاتيح وفتح التطبيقات تتحكم بالحاسوب: خطيرة (تُسأل دائماً). كانت كلها «خطيرة» فتُرهق المستخدم بالموافقات.
pub(crate) fn computer_risk(action: &str) -> Risk {
    match action {
        "screenshot" | "list_elements" | "read_text" | "wait_for" => Risk::Moderate,
        _ => Risk::Dangerous,
    }
}

/// نص الموافقة: الإجراء وكل ما سيُستعمل فيه (التطبيق، الحقل، القيمة، الإحداثيات) كاملاً بلا قص.
fn computer_prompt(action: &str, args: &Value) -> String {
    let mut out = format!("computer {action}");
    for key in ["app", "text", "value", "key", "x", "y", "timeout"] {
        match &args[key] {
            Value::Null => {}
            Value::String(text) => out.push_str(&format!("\n{key}: {text}")),
            other => out.push_str(&format!("\n{key}: {other}")),
        }
    }
    out
}

pub(super) async fn computer(host: &ToolHost, args: &Value) -> Result<String, String> {
    let action = args["action"].as_str().unwrap_or("");
    allow(host, "computer", computer_risk(action), &computer_prompt(action, args)).await?;
    let done = match action {
        "open_app" => open_app(args["app"].as_str().unwrap_or("")).await,
        "type" => type_text(args["text"].as_str().unwrap_or("")).await,
        "key" => press_key(args["key"].as_str().unwrap_or("")).await,
        "screenshot" => return look(host).await,
        "move" | "click" => pointer(action, args["x"].as_f64(), args["y"].as_f64()).await,
        "click_element" => ui_element(args["text"].as_str().unwrap_or(""), args["app"].as_str().unwrap_or(""), true).await,
        "list_elements" => return ui_element("", args["app"].as_str().unwrap_or(""), false).await,
        "read_text" => return ui_read(args["app"].as_str().unwrap_or("")).await,
        "wait_for" => return wait_for(args["text"].as_str().unwrap_or(""), args["app"].as_str().unwrap_or(""), args["timeout"].as_u64().unwrap_or(300)).await,
        "fill" => ui_fill(args["text"].as_str().unwrap_or(""), args["app"].as_str().unwrap_or(""), args["value"].as_str().unwrap_or("")).await,
        _ => return Err(format!("Unknown computer action: {action}")),
    }?;
    // كل إجراء يغيّر الشاشة يُتبع بلقطة جديدة: كان النموذج يتوقف «لا أستطيع التحقق» أو يكرر نقرة عمياء
    match settle_delay(action) {
        Some(wait) if cfg!(windows) => {
            tokio::time::sleep(wait).await;
            let seen = look(host).await.unwrap_or_else(|err| format!("(no screenshot: {err})"));
            Ok(format!("{done}
After the action: {seen}"))
        }
        _ => Ok(done),
    }
}

/// مهلة استقرار الواجهة قبل اللقطة التالية (التطبيق يحتاج وقتاً ليظهر).
fn settle_delay(action: &str) -> Option<std::time::Duration> {
    match action {
        "open_app" => Some(std::time::Duration::from_millis(2500)),
        "click" | "click_element" | "fill" | "type" | "key" => Some(std::time::Duration::from_millis(800)),
        _ => None,
    }
}

async fn open_app(app: &str) -> Result<String, String> {
    if app.trim().is_empty() { return Err("app is required.".into()); }
    // الاسم يمر عبر cmd: نرفض محارف التسلسل والتحويل
    if app.chars().any(|c| "&|<>^%\"

".contains(c)) { return Err("App name contains unsafe characters.".into()); }
    if cfg!(windows) { return open_app_windows(app.trim()).await; }
    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg("-a").arg(app).spawn()
    } else {
        Command::new(app).spawn()
    };
    result.map(|_| format!("Launched {app}")).map_err(|err| err.to_string())
}

/// يحلّ اسم التطبيق إلى هدف حقيقي: اختصارات سطح المكتب وقائمة ابدأ، ثم تطبيقات المتجر
/// (Get-StartApps)، ثم PATH و App Paths. كان `cmd start` يُرجع نجاحاً حتى حين يفشل الفتح.
/// الاسم يمر عبر متغير بيئة لا عبر نص السكربت (منع الحقن).
/// دالة PowerShell مشتركة: عمليات التطبيق المسمى ذات النوافذ.
/// اسم العملية لا يكفي: Outlook الجديد عمليته olk.exe، فكان فحص «يعمل مسبقاً» يفشل دائماً
/// ويُفتح Outlook جديد في كل محاولة. تطبيقات المتجر تُطابق بمجلد حزمتها.
macro_rules! app_procs_ps { () => { r#"
function Get-AppProcs([string]$name) {
  $bare = $name -replace '\s',''
  $all = @(Get-Process -ErrorAction SilentlyContinue)
  $hit = @($all | Where-Object { $_.ProcessName -eq $name -or $_.ProcessName -eq $bare -or $_.ProcessName -like "$bare*" -or ($_.MainWindowTitle -and $_.MainWindowTitle -eq $name) })
  $start = @(Get-StartApps -ErrorAction SilentlyContinue | Where-Object { $_.Name -eq $name })
  if (-not $start) { $start = @(Get-StartApps -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "*$([WildcardPattern]::Escape($name))*" } | Select-Object -First 1) }
  foreach ($s in $start) {
    if ($s.AppID -notmatch '!') { continue }
    $family = $s.AppID.Split('!')[0]
    $pkg = Get-AppxPackage -ErrorAction SilentlyContinue | Where-Object { $_.PackageFamilyName -eq $family } | Select-Object -First 1
    if ($pkg -and $pkg.InstallLocation) {
      $loc = $pkg.InstallLocation.TrimEnd([char]92) + [char]92
      $hit += @($all | Where-Object { try { $_.Path -and $_.Path.StartsWith($loc, [StringComparison]::OrdinalIgnoreCase) } catch { $false } })
    }
  }
  @($hit | Sort-Object Id -Unique)
}
"# } }

const OPEN_APP_PS: &str = concat!(app_procs_ps!(), r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'
$n = $env:NETRON_APP_NAME
$p = '*' + [WildcardPattern]::Escape($n) + '*'
function Pick($items, $key) { $items | Sort-Object @{ e = { if ($_.$key -eq $n) { 0 } else { 1 } } }, @{ e = { $_.$key.Length } } | Select-Object -First 1 }
try {
  # تطبيق يعمل بنافذة ظاهرة: يُبرز بدل تشغيل نسخة جديدة (كانت كل محاولة تفتح نافذة إضافية)
  $running = Get-AppProcs $n | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
  if ($running) {
    Add-Type -Namespace NW -Name W -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h); [DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c);'
    [NW.W]::ShowWindow($running.MainWindowHandle, 9) | Out-Null
    [NW.W]::SetForegroundWindow($running.MainWindowHandle) | Out-Null
    "OK already running: focused the existing window (pid $($running.Id)) PROC=$($running.ProcessName)"; exit 0
  }
  $dirs = @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('CommonDesktopDirectory'),
    "$env:APPDATA\Microsoft\Windows\Start Menu\Programs", "$env:ProgramData\Microsoft\Windows\Start Menu\Programs")
  $links = @(Get-ChildItem -Path $dirs -Recurse -Include *.lnk,*.url,*.appref-ms -ErrorAction SilentlyContinue)
  $apps = @(Get-StartApps)
  # المطابقة التامة أولاً في كل المصادر، ثم الجزئية (كان notepad يلتقط تطبيقاً آخر يحوي الاسم)
  $lnk = $links | Where-Object { $_.BaseName -eq $n } | Select-Object -First 1
  if ($lnk) { Start-Process -FilePath $lnk.FullName; "OK shortcut: $($lnk.BaseName)"; exit 0 }
  $app = $apps | Where-Object { $_.Name -eq $n } | Select-Object -First 1
  if ($app) { Start-Process -FilePath ('shell:AppsFolder\' + $app.AppID); "OK app: $($app.Name)"; exit 0 }
  $cmd = Get-Command -Name ([WildcardPattern]::Escape($n)) -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($cmd) { Start-Process -FilePath $cmd.Source; "OK exe: $($cmd.Source)"; exit 0 }
  foreach ($root in 'HKCU:', 'HKLM:') {
    $reg = Get-ItemProperty -LiteralPath "$root\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\$n.exe" -ErrorAction SilentlyContinue
    if ($reg -and $reg.'(default)') { Start-Process -FilePath $reg.'(default)'; "OK exe: $($reg.'(default)')"; exit 0 }
  }
  $lnk = Pick ($links | Where-Object { $_.BaseName -like $p }) 'BaseName'
  if ($lnk) { Start-Process -FilePath $lnk.FullName; "OK shortcut: $($lnk.BaseName)"; exit 0 }
  $app = Pick ($apps | Where-Object { $_.Name -like $p }) 'Name'
  if ($app) { Start-Process -FilePath ('shell:AppsFolder\' + $app.AppID); "OK app: $($app.Name)"; exit 0 }
  # ويندوز بلغة أخرى يعرض الاسم مترجماً («الحاسبة»)؛ معرّف الحزمة يبقى بالإنجليزية (Microsoft.WindowsCalculator)
  $bare = [WildcardPattern]::Escape(($n -replace '\s',''))
  $app = Pick ($apps | Where-Object { $_.AppID -like "*$bare*" }) 'AppID'
  if ($app) { Start-Process -FilePath ('shell:AppsFolder\' + $app.AppID); "OK app: $($app.Name) ($($app.AppID))"; exit 0 }
  "NOT FOUND"; exit 3
} catch { "FAILED: $($_.Exception.Message)"; exit 4 }
"#);

async fn open_app_windows(app: &str) -> Result<String, String> {
    let mut child = Command::new("powershell.exe");
    child.args(["-NoProfile", "-NonInteractive", "-Command", OPEN_APP_PS]).env("NETRON_APP_NAME", app)
        .stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    child.creation_flags(0x0800_0000);
    let output = tokio::time::timeout(std::time::Duration::from_secs(30), child.output()).await
        .map_err(|_| format!("Opening {app} timed out; it was NOT confirmed open."))?
        .map_err(|err| err.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() && text.starts_with("OK") {
        Ok(format!("Launched {app} ({}). For click_element/read_text/wait_for use app=\"{app}\".", text.trim_start_matches("OK ")))
    } else if output.status.code() == Some(3) {
        Err(format!("No installed app, shortcut or program named \"{app}\" was found. It was NOT opened; tell the user honestly."))
    } else {
        Err(format!("Failed to open {app}; it was NOT opened. {text}"))
    }
}

async fn type_text(text: &str) -> Result<String, String> {
    if text.is_empty() { return Err("text is required.".into()); }
    if cfg!(target_os = "linux") {
        let mut cmd = Command::new("xdotool");
        cmd.args(["type", "--delay", "12", "--", text]);
        send_input(cmd, text.chars().count()).await?;
        Ok("Typed the text.".into())
    } else if cfg!(windows) {
        send_input(sendkeys_command(&escape_sendkeys(text)), text.chars().count()).await?;
        Ok("Typed the text.".into())
    } else {
        Err("Typing is wired for Linux (xdotool) and Windows (SendKeys).".into())
    }
}

async fn press_key(key: &str) -> Result<String, String> {
    if key.trim().is_empty() { return Err("key is required.".into()); }
    if cfg!(target_os = "linux") {
        let mut cmd = Command::new("xdotool");
        cmd.args(["key", "--", key]);
        send_input(cmd, 1).await?;
    } else if cfg!(windows) {
        // صيغة SendKeys: ENTER و TAB و ^c و %{F4} ...
        send_input(sendkeys_command(&sendkeys(key)), 1).await?;
    } else {
        return Err("Key press is wired for Windows and Linux.".into());
    }
    Ok(format!("Pressed {key}"))
}

pub(crate) const SENDKEYS_ENV: &str = "NETRON_SENDKEYS";

/// يبني أمر SendKeys بسكربت ثابت يقرأ النص من متغير بيئة، فلا يُضمَّن النص في شيفرة PowerShell أبداً
/// (التهريب بـ '' وحده لا يكفي: PowerShell يعامل ‘ ’ ‚ ‛ كعلامة اقتباس مفردة).
pub(crate) fn sendkeys_command(keys: &str) -> Command {
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait($env:NETRON_SENDKEYS)";
    let mut cmd = Command::new("powershell.exe");
    // بلا نافذة طرفية: كانت الجديدة قد تأخذ التركيز فتُكتب المفاتيح فيها لا في التطبيق المقصود
    cmd.no_window().args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT]).env(SENDKEYS_ENV, keys);
    cmd
}

/// يشغّل أمر إدخال بمهلة ويتحقق من رمز خروجه: الفشل يُبلَّغ بدل ادعاء أن النص كُتب.
/// المهلة 20 ثانية، وتزيد للنص الطويل حتى لا يُقطع في منتصفه.
async fn send_input(mut cmd: Command, chars: usize) -> Result<(), String> {
    cmd.stdin(std::process::Stdio::null()).kill_on_drop(true);
    let limit = std::time::Duration::from_secs(20 + chars as u64 / 40);
    let output = tokio::time::timeout(limit, cmd.output()).await
        .map_err(|_| format!("Keyboard input timed out after {} s; it may be incomplete. Check the screen before continuing.", limit.as_secs()))?
        .map_err(|err| format!("Keyboard input could not start, nothing was typed: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!("Keyboard input FAILED; do not assume anything was typed. {}", String::from_utf8_lossy(&output.stderr).trim().chars().take(300).collect::<String>()))
}

/// يهرّب محارف SendKeys الخاصة حتى تُكتب حرفياً.
pub(crate) fn escape_sendkeys(text: &str) -> String {
    text.chars().map(|c| if "+^%~(){}[]".contains(c) { format!("{{{c}}}") } else { c.to_string() }).collect()
}

/// يحوّل أسماء المفاتيح الشائعة إلى صيغة SendKeys.
pub(crate) fn sendkeys(key: &str) -> String {
    let upper = key.trim().to_uppercase();
    match upper.as_str() {
        "ENTER" | "RETURN" => "{ENTER}".into(),
        "TAB" => "{TAB}".into(),
        "ESC" | "ESCAPE" => "{ESC}".into(),
        "BACKSPACE" => "{BACKSPACE}".into(),
        "DELETE" | "DEL" => "{DELETE}".into(),
        "UP" | "DOWN" | "LEFT" | "RIGHT" | "HOME" | "END" | "PGUP" | "PGDN" => format!("{{{upper}}}"),
        "CTRL+C" => "^c".into(),
        "CTRL+V" => "^v".into(),
        "CTRL+A" => "^a".into(),
        "CTRL+S" => "^s".into(),
        "CTRL+L" => "^l".into(),
        "CTRL+T" => "^t".into(),
        "ALT+TAB" => "%{TAB}".into(),
        "ALT+F4" => "%{F4}".into(),
        _ if upper.starts_with('F') && upper[1..].parse::<u8>().is_ok() => format!("{{{upper}}}"),
        _ => key.to_string(),
    }
}

async fn pointer(action: &str, x: Option<f64>, y: Option<f64>) -> Result<String, String> {
    let (Some(x), Some(y)) = (x, y) else { return Err("x and y are required.".into()) };
    if cfg!(target_os = "linux") {
        let mut cmd = Command::new("xdotool");
        cmd.args(["mousemove", &format!("{:.0}", x), &format!("{:.0}", y)]);
        if action == "click" { cmd.args(["click", "1"]); }
        send_input(cmd, 1).await?;
    } else if cfg!(windows) {
        // الإحداثيات بوحدات آخر لقطة؛ تُحوَّل إلى الشاشة الفعلية ويُنقر أصلياً
        let (sx, sy) = crate::screen::pointer(x, y, action == "click").await?;
        return Ok(format!("{action} at screenshot ({x:.0},{y:.0}) = screen ({sx},{sy}). This only proves the input was sent: take a new screenshot and check the result before saying it worked."));
    } else {
        return Err("Mouse control is wired for Windows and Linux.".into());
    }
    Ok(format!("{action} at {x:.0},{y:.0}"))
}

/// أتمتة واجهة ويندوز (UI Automation): نقر عنصر باسمه الظاهر بدل تقدير البكسلات من صورة.
/// النماذج المحلية تخطئ في تقدير موضع الزر؛ الاسم («اختيار مجلد»، «Select Folder») لا يخطئ.
/// النص يمر عبر متغير بيئة لا عبر شيفرة السكربت (منع الحقن).
const UIA_PS: &str = concat!(app_procs_ps!(), r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace NU -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h); [DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c);'
$A = [System.Windows.Automation.AutomationElement]
$want = $env:NETRON_UI_TEXT; $app = $env:NETRON_UI_APP; $doClick = $env:NETRON_UI_CLICK -eq '1'
# النوافذ المستهدفة: كل نوافذ التطبيق المسمى (ومنها حوار اختيار المجلد) أو النافذة الأمامية
if ($app) {
  # الاسم يطابق العملية تماماً أو بادئةً (Calculator → CalculatorApp) أو عنوان النافذة
  $bare = $app -replace '\s',''
  $procs = @(Get-AppProcs $app)
  $ids = @($procs | ForEach-Object { $_.Id })
  $tops = @($A::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition))
  # تطبيقات المتجر (UWP): النافذة ملك ApplicationFrameHost، والتطبيق نافذة فرعية بعملية التطبيق نفسه
  $wins = @($tops | Where-Object {
    $w = $_
    ($ids -contains $w.Current.ProcessId) -or ($w.Current.Name -eq $app) -or
    ($w.Current.ClassName -eq 'ApplicationFrameWindow' -and $ids.Count -gt 0 -and @($w.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition) | Where-Object { $ids -contains $_.Current.ProcessId }).Count -gt 0)
  })
  if (-not $procs -and -not $wins) { "NO APP '$app' is running"; exit 5 }
  # الحوار (#32770) أولاً: إن كان مفتوحاً فهو ما ينتظر المستخدم
  $wins = @($wins | Sort-Object { if ($_.Current.ClassName -eq '#32770') { 0 } else { 1 } })
  if (-not $wins) { "NO WINDOW for '$app'"; exit 5 }
} else {
  $wins = @($A::FromHandle([NU.U]::GetForegroundWindow()))
}
function Collect($w) { @($w.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -and -not $_.Current.IsOffscreen -and $_.Current.IsEnabled }) }
$items = @(); foreach ($w in $wins) { $items += Collect $w }
# واجهات الويب (WebView2/Electron) تبني شجرة الوصول عند أول استعلام فقط
if ($items.Count -lt 15) { Start-Sleep -Milliseconds 700; $items = @(); foreach ($w in $wins) { $items += Collect $w } }
$top = $wins[0]
if ($env:NETRON_UI_READ -eq '1') {
  # كل النصوص الظاهرة بالترتيب (لقراءة الحالة والتقدم والتقارير)
  $seen = @{}
  foreach ($e in $items) { $n = $e.Current.Name.Trim(); if ($n -and -not $seen.ContainsKey($n)) { $seen[$n] = 1; $n } }
  exit 0
}
if (-not $doClick) {
  # الأزرار أولاً (الأهم للنقر)، ثم بقية العناصر التفاعلية؛ تكرار الأسماء يُحذف
  $order = 'Button','Pane','ListItem','TreeItem','TabItem','Hyperlink','MenuItem','CheckBox','RadioButton','ComboBox','Edit','DataItem'
  $items | Where-Object { $_.Current.ControlType.ProgrammaticName -match ($order -join '|') } |
    Sort-Object { $t = $_.Current.ControlType.ProgrammaticName -replace 'ControlType.',''; [array]::IndexOf($order, $t) } |
    Sort-Object { $_.Current.ControlType.ProgrammaticName + '|' + $_.Current.Name } -Unique |
    Sort-Object { $t = $_.Current.ControlType.ProgrammaticName -replace 'ControlType.',''; [array]::IndexOf($order, $t) } |
    Select-Object -First 150 | ForEach-Object { "[$($_.Current.ControlType.ProgrammaticName -replace 'ControlType.','')] $($_.Current.Name)" }
  "windows: " + (($wins | ForEach-Object { $_.Current.Name }) -join ' | '); exit 0
}
# الاسم قد يتكرر (نافذة الحوار «Select Folder» وزرها): الأزرار والعناصر القابلة للتفعيل أولاً، النوافذ آخراً
function Rank($e) {
  $ct = $e.Current.ControlType.ProgrammaticName; $cls = $e.Current.ClassName
  if ($ct -eq 'ControlType.Button' -or $cls -eq 'Button') { 0 }
  elseif ($ct -match 'Hyperlink|MenuItem|ListItem|TreeItem|TabItem|CheckBox|RadioButton') { 1 }
  elseif ($ct -match 'Window|Document|Pane' -and $cls -notmatch '^(Edit|Static)$') { 3 }
  else { 2 }
}
$hit = $items | Where-Object { $_.Current.Name -eq $want } | Sort-Object { Rank $_ } | Select-Object -First 1
if (-not $hit) { $hit = $items | Where-Object { $_.Current.Name -like ('*' + [WildcardPattern]::Escape($want) + '*') } | Sort-Object { Rank $_ }, { $_.Current.Name.Length } | Select-Object -First 1 }
if (-not $hit) { "NOT FOUND in: " + (($wins | ForEach-Object { $_.Current.Name }) -join ' | '); exit 3 }
# تسمية (Static/Text) تسبق حقلها: الهدف الحقيقي هو أول حقل إدخال بعدها
function IsField($el) { $el.Current.ControlType.ProgrammaticName -match 'Edit|ComboBox' -or $el.Current.ClassName -match '^(Edit|ComboBox|ComboBoxEx32)$' }
function FieldOf($el) {
  if (IsField $el) { return $el }
  # الشجرة الخام: حقول Win32 تظهر Pane بصنف Edit ولا تظهر في عرض التحكم
  $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
  $n = $el
  for ($i = 0; $i -lt 4; $i++) {
    $n = $walker.GetNextSibling($n); if (-not $n) { break }
    if (IsField $n) { return $n }
  }
  return $null
}
$hitName = $hit.Current.Name; $winName = $top.Current.Name
$value = $env:NETRON_UI_VALUE
if ($env:NETRON_UI_FILL -eq '1') {
  $field = FieldOf $hit
  if (-not $field) { "NO FIELD next to '$($hit.Current.Name)'"; exit 4 }
  $edit = $field
  if ($field.Current.ControlType.ProgrammaticName -match 'ComboBox') {
    $inner = $field.FindFirst([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::Edit)))
    if ($inner) { $edit = $inner }
  }
  $vp = $null
  if ($edit.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$vp)) {
    $vp.SetValue($value); $now = $vp.Current.Value
  } else {
    $eh = [System.IntPtr]$edit.Current.NativeWindowHandle
    if ($eh -eq [System.IntPtr]::Zero) { "NO WRITABLE FIELD next to '$($hit.Current.Name)'"; exit 4 }
    Add-Type -Namespace NT -Name T -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern System.IntPtr SendMessage(System.IntPtr h, int m, System.IntPtr w, string l); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern System.IntPtr SendMessage(System.IntPtr h, int m, System.IntPtr w, System.Text.StringBuilder l);'
    [NT.T]::SendMessage($eh, 0x000C, [System.IntPtr]::Zero, $value) | Out-Null
    $sb = New-Object System.Text.StringBuilder 1024
    [NT.T]::SendMessage($eh, 0x000D, [System.IntPtr]1024, $sb) | Out-Null
    $now = $sb.ToString()
  }
  # تحقق: القيمة تُقرأ من الحقل نفسه
  if ($now -ne $value) { "VALUE MISMATCH: field shows '$now'"; exit 4 }
  "OK Filled '$($hit.Current.Name)' = '$now'"; exit 0
}
$h = [System.IntPtr]$top.Current.NativeWindowHandle
if ($h -ne [System.IntPtr]::Zero) { [NU.U]::ShowWindow($h, 9) | Out-Null; [NU.U]::SetForegroundWindow($h) | Out-Null }
$p = $null
foreach ($pat in [System.Windows.Automation.InvokePattern]::Pattern, [System.Windows.Automation.SelectionItemPattern]::Pattern, [System.Windows.Automation.ExpandCollapsePattern]::Pattern) {
  if ($hit.TryGetCurrentPattern($pat, [ref]$p)) {
    if ($p -is [System.Windows.Automation.InvokePattern]) { $p.Invoke() } elseif ($p -is [System.Windows.Automation.SelectionItemPattern]) { $p.Select() } else { $p.Expand() }
    "OK $($pat.ProgrammaticName -replace 'PatternIdentifiers.Pattern','') '$hitName' in '$winName'"; exit 0
  }
}
# زر Win32 (class Button) في حوار نظام: BM_CLICK إلى مقبضه، لا يعتمد على موضع الفأرة أو التركيز
$bh = [System.IntPtr]$hit.Current.NativeWindowHandle
if ($hit.Current.ClassName -eq 'Button' -and $bh -ne [System.IntPtr]::Zero) {
  Add-Type -Namespace NB -Name B -MemberDefinition '[DllImport("user32.dll")] public static extern System.IntPtr SendMessage(System.IntPtr h, int m, System.IntPtr w, System.IntPtr l);'
  [NB.B]::SendMessage($bh, 0x00F5, [System.IntPtr]::Zero, [System.IntPtr]::Zero) | Out-Null
  "OK Press '$hitName' in '$winName'"; exit 0
}
# بلا نمط تفعيل (أزرار حوار ويندوز 11 تظهر Pane): نقرة حقيقية في منتصف العنصر من نفس العملية
# (إحداثيات UIA وSetCursorPos في سياق DPI واحد فلا انحراف)
$r = $hit.Current.BoundingRectangle
if ($r.Width -gt 0 -and $r.Height -gt 0) {
  Add-Type -Namespace NM -Name M -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); [DllImport("user32.dll")] public static extern void mouse_event(int f,int dx,int dy,int d,int e);'
  [NM.M]::SetCursorPos([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2)) | Out-Null
  Start-Sleep -Milliseconds 60
  [NM.M]::mouse_event(2,0,0,0,0); [NM.M]::mouse_event(4,0,0,0,0)
  "OK Click '$hitName' in '$winName'"; exit 0
}
$hit.SetFocus(); "OK Focus '$($hit.Current.Name)' in '$($top.Current.Name)' (type next)"; exit 0
"#);

async fn ui_element(text: &str, app: &str, click: bool) -> Result<String, String> {
    let done = ui_run(text, app, click, None).await?;
    if !click { return Ok(done); }
    // حالة النافذة بعد النقر نصاً (مثل «العرض هو 15»): النماذج المحلية كانت تخمّن النتيجة من الصورة خطأً
    match ui_read(app).await {
        Ok(state) if !state.trim().is_empty() => Ok(format!("{done}
Window text now: {}", window_digest(&state))),
        _ => Ok(done),
    }
}

/// أول نصوص النافذة في سطر واحد محدود الطول.
fn window_digest(state: &str) -> String {
    let joined = state.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | ");
    let mut out: String = joined.chars().take(400).collect();
    if joined.chars().count() > 400 { out.push('…'); }
    out
}

/// يكتب قيمة في الحقل المسمى (أو الحقل الذي يلي تسميته) ويتحقق منها بقراءتها.
async fn ui_fill(label: &str, app: &str, value: &str) -> Result<String, String> {
    if label.trim().is_empty() { return Err("text (the field's name or its label) is required.".into()); }
    ui_run(label, app, true, Some(value)).await
}

/// نصوص نافذة التطبيق الظاهرة (حالة، تقدم، تقرير) دون صورة.
async fn ui_read(app: &str) -> Result<String, String> {
    ui_exec("", app, false, None, true).await
}

/// ينتظر ظهور نص في نافذة التطبيق (مهام طويلة: فحص، تثبيت، رفع) دون استهلاك خطوات النموذج.
/// يعيد النصوص عند الظهور، أو خطأً صريحاً عند انتهاء المهلة (لا يُفترض الاكتمال أبداً).
async fn wait_for(text: &str, app: &str, timeout_secs: u64) -> Result<String, String> {
    if text.trim().is_empty() { return Err("text (what must appear when it is finished) is required.".into()); }
    let limit = std::time::Duration::from_secs(timeout_secs.clamp(5, 900));
    let started = std::time::Instant::now();
    let initial = ui_read(app).await.unwrap_or_default().to_lowercase();
    let plan = WaitPlan::parse(text, &initial);
    if plan.is_empty() {
        return Err(format!("Every text in \"{text}\" was already on screen before waiting, so it cannot prove the job finished. Pick words that appear only at the end, or wait for a progress text to disappear with !text (e.g. !جارٍ). Nothing was waited for."));
    }
    loop {
        let seen = ui_read(app).await.unwrap_or_default();
        if let Some(hit) = plan.met(&seen.to_lowercase()) {
            return Ok(format!("{hit} after {:.0} s. Window text now:
{}", started.elapsed().as_secs_f64(), seen.chars().take(3000).collect::<String>()));
        }
        if started.elapsed() >= limit {
            return Err(format!("\"{text}\" was NOT met within {} s; the job is NOT confirmed finished. Window text now:
{}", limit.as_secs(), seen.chars().take(2000).collect::<String>()));
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

/// شروط الانتظار: «نص» يجب أن يظهر جديداً (ما كان ظاهراً قبل الانتظار لا يُثبت الاكتمال —
/// زر ظاهر دائماً كان يحقق الانتظار فوراً)، و«!نص» يجب أن يختفي.
#[derive(Debug, PartialEq)]
pub(crate) struct WaitPlan { appear: Vec<String>, vanish: Vec<String> }

impl WaitPlan {
    pub(crate) fn parse(text: &str, initial_lower: &str) -> Self {
        let mut plan = WaitPlan { appear: Vec::new(), vanish: Vec::new() };
        for part in text.split('|').map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()) {
            if let Some(gone) = part.strip_prefix('!') {
                if !gone.trim().is_empty() { plan.vanish.push(gone.trim().to_string()); }
            } else if !initial_lower.contains(&part) {
                plan.appear.push(part);
            }
        }
        plan
    }
    fn is_empty(&self) -> bool { self.appear.is_empty() && self.vanish.is_empty() }
    pub(crate) fn met(&self, now_lower: &str) -> Option<String> {
        if let Some(a) = self.appear.iter().find(|a| now_lower.contains(a.as_str())) { return Some(format!("\"{a}\" appeared")); }
        self.vanish.iter().find(|v| !now_lower.contains(v.as_str())).map(|v| format!("\"{v}\" disappeared"))
    }
}

async fn ui_run(text: &str, app: &str, click: bool, fill: Option<&str>) -> Result<String, String> {
    ui_exec(text, app, click, fill, false).await
}

/// ينظف اسم التطبيق الذي يمرره النموذج: النماذج المحلية تنسخ نص المخرجات كما هو
/// («الحاسبة (Microsoft.WindowsCalculator_…!App)»، «windows: الحاسبة»، «notepad.exe»)
/// فلا تُطابق أي نافذة، فيلجأ النموذج للنقر بالبكسل.
fn app_hint(app: &str) -> String {
    let mut name = app.trim();
    for prefix in ["windows:", "app:", "exe:", "shortcut:"] {
        // get() لا يقطع حرفاً عربياً متعدد البايتات (كان القطع المباشر ينهار)
        if name.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix)) {
            name = name[prefix.len()..].trim();
        }
    }
    if let Some(i) = name.find(" (") {
        name = name[..i].trim();
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".exe") {
        name = &name[..name.len() - 4];
    }
    name.trim_matches(['"', '\'']).to_string()
}

async fn ui_exec(text: &str, app: &str, click: bool, fill: Option<&str>, read: bool) -> Result<String, String> {
    if click && text.trim().is_empty() { return Err("text (the element's visible name) is required.".into()); }
    if !cfg!(windows) { return Err("UI Automation is wired for Windows.".into()); }
    let mut child = Command::new("powershell.exe");
    child.args(["-NoProfile", "-NonInteractive", "-Command", UIA_PS]).env("NETRON_UI_TEXT", text.trim()).env("NETRON_UI_APP", app_hint(app)).env("NETRON_UI_FILL", if fill.is_some() { "1" } else { "0" }).env("NETRON_UI_VALUE", fill.unwrap_or("")).env("NETRON_UI_READ", if read { "1" } else { "0" }).env("NETRON_UI_CLICK", if click { "1" } else { "0" })
        .stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    child.creation_flags(0x0800_0000);
    let output = tokio::time::timeout(std::time::Duration::from_secs(20), child.output()).await
        .map_err(|_| "UI Automation timed out; nothing was clicked.".to_string())?
        .map_err(|err| err.to_string())?;
    let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
    match output.status.code() {
        Some(0) if read => Ok(if out.is_empty() { "No visible text in that window.".into() } else { out }),
        Some(0) if click => Ok(format!("Activated element: {}", out.trim_start_matches("OK "))),
        Some(0) => Ok(if out.is_empty() { "No named elements in the foreground window.".into() } else { out }),
        Some(5) => Err(format!("{out}. Open it first with open_app. Nothing was clicked.")),
        Some(3) => Err(format!("No element named \"{text}\" in the foreground window ({out}). Use list_elements to see the real names, or fall back to see_screen + click x,y. Nothing was clicked.")),
        Some(4) => Err(format!("The element was found but cannot be activated by UI Automation ({out}). Use see_screen + click x,y. Nothing was clicked.")),
        _ => Err(format!("UI Automation failed: {out} {}", String::from_utf8_lossy(&output.stderr).chars().take(300).collect::<String>())),
    }
}

/// أداة see_screen: قراءة الشاشة إرسالٌ لمحتواها إلى مزوّد النموذج، فتمر على بوابة الموافقة
/// (متوسطة: يمكن للمستخدم جعلها «اسمح دائماً» من سياسة الأدوات).
pub(super) async fn see_screen(host: &ToolHost, args: &Value) -> Result<String, String> {
    let reason = args["reason"].as_str().unwrap_or("").chars().take(160).collect::<String>();
    allow(host, "see_screen", Risk::Moderate, &format!("look at the screen {reason}")).await?;
    look(host).await
}

/// يلتقط الشاشة ويضعها في صندوق صور الدورة؛ حلقة الوكيل ترفقها بالطلب التالي.
async fn look(host: &ToolHost) -> Result<String, String> {
    // منع رؤية الشاشة يشمل كل لقطة: ‎computer screenshot‎ واللقطة التلقائية بعد كل إجراء
    if host.settings.agents.tool_policy.get("see_screen").is_some_and(|v| v == "deny") {
        return Err("Policy denied see_screen.".into());
    }
    if !cfg!(windows) { return screenshot().await; }
    let frame = crate::screen::capture(crate::screen::DEFAULT_MAX_WIDTH).await?;
    let (width, height) = (frame.width, frame.height);
    host.images.lock().await.push(frame.image);
    Ok(format!("Captured the screen ({width}x{height}, all monitors). The image is attached in the next message; describe or act on what you actually see."))
}

async fn screenshot() -> Result<String, String> {
    let file = std::env::temp_dir().join(format!("netron-shot-{}.png", chrono::Utc::now().timestamp()));
    let file_s = file.display().to_string();
    if cfg!(target_os = "macos") {
        Command::new("screencapture").args(["-x", &file_s]).status().await.map_err(|err| err.to_string())?;
    } else if cfg!(windows) {
        let script = format!("Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp=New-Object System.Drawing.Bitmap $b.Width,$b.Height; $g=[System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); $bmp.Save('{file_s}')");
        Command::new("powershell.exe").no_window().args(["-NoProfile", "-Command", &script]).status().await.map_err(|err| err.to_string())?;
    } else if which("gnome-screenshot") {
        Command::new("gnome-screenshot").args(["-f", &file_s]).status().await.map_err(|err| err.to_string())?;
    } else if which("scrot") {
        Command::new("scrot").arg(&file_s).status().await.map_err(|err| err.to_string())?;
    } else {
        return Err("No screenshot tool found.".into());
    }
    Ok(format!("Saved screenshot to {file_s}"))
}

fn which(name: &str) -> bool {
    std::env::var_os("PATH").map(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file())).unwrap_or(false)
}

pub(super) async fn notify(host: &ToolHost, args: &Value) -> Result<String, String> {
    let title = args["title"].as_str().unwrap_or("NETRON").to_string();
    let body = args["body"].as_str().unwrap_or("").to_string();
    host.notices.lock().await.insert(0, (title, body));
    Ok("Notification posted.".into())
}

pub(super) async fn system_tool(args: &Value) -> Result<String, String> {
    let topic = args["topic"].as_str().unwrap_or("stats");
    if topic == "weather" {
        let report = crate::system::fetch_weather("").await;
        return Ok(crate::system::format_weather(report.as_ref()));
    }
    // قراءتان للمعالج بينهما فاصل، والانتظار لا يحجز خيط async (كان std::thread::sleep وقراءة واحدة = 0%)
    let mut sys = sysinfo::System::new();
    sys.refresh_cpu_usage();
    tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(std::time::Duration::from_millis(200))).await;
    let sample = crate::system::sample_system(&mut sys);
    Ok(crate::system::format_sample(&sample))
}

pub(super) async fn media(host: &ToolHost, args: &Value) -> Result<String, String> {
    let action = args["action"].as_str().unwrap_or("");
    if action == "youtube" {
        let url = args["url"].as_str().unwrap_or("").to_string();
        allow(host, "media", Risk::Moderate, &url).await?;
        *host.youtube.lock().await = Some(url.clone());
        return Ok(format!("Queued on the HUD: {url}"));
    }
    if action == "spotify" {
        let command = args["command"].as_str().unwrap_or("play-pause");
        allow(host, "media", Risk::Moderate, command).await?;
        if cfg!(target_os = "linux") {
            Command::new("playerctl").args(["-p", "spotify", command]).status().await.map_err(|err| format!("playerctl: {err}"))?;
            return Ok(format!("Spotify: {command}"));
        }
        if cfg!(windows) {
            // مفاتيح الوسائط العامة: تعمل مع Spotify وأي مشغّل نشط
            let vk = match command { "next" => "0xB0", "previous" | "prev" => "0xB1", "stop" => "0xB2", _ => "0xB3" };
            let script = format!("Add-Type -Namespace N -Name K -MemberDefinition '[DllImport(\"user32.dll\")] public static extern void keybd_event(byte k,byte s,int f,int e);'; [N.K]::keybd_event({vk},0,0,0); [N.K]::keybd_event({vk},0,2,0)");
            let mut cmd = Command::new("powershell.exe");
            cmd.no_window().args(["-NoProfile", "-NonInteractive", "-Command", &script]);
            send_input(cmd, 1).await?;
            return Ok(format!("Media key: {command}"));
        }
        return Err("Media control is wired for Windows and Linux.".into());
    }
    Ok("Nothing is playing through a detectable desktop player.".into())
}

#[cfg(test)]
mod risk_tests {
    use super::computer_risk;
    use crate::permissions::Risk;

    /// القراءة كانت «خطيرة» مثل النقر والكتابة.
    #[test]
    fn looking_is_moderate_and_acting_is_dangerous() {
        for action in ["screenshot", "list_elements", "read_text", "wait_for"] {
            assert_eq!(computer_risk(action), Risk::Moderate, "{action}");
        }
        for action in ["click", "type", "key", "open_app", "fill", "click_element", "move", "anything"] {
            assert_eq!(computer_risk(action), Risk::Dangerous, "{action}");
        }
    }
}

#[cfg(test)]
mod app_hint_tests {
    use super::app_hint;

    #[test]
    fn copied_output_text_becomes_a_plain_app_name() {
        assert_eq!(app_hint("الحاسبة (Microsoft.WindowsCalculator_8wekyb3d8bbwe!App)"), "الحاسبة");
        assert_eq!(app_hint("windows: الحاسبة"), "الحاسبة");
        assert_eq!(app_hint("Notepad.exe"), "Notepad");
        assert_eq!(app_hint("  Paint "), "Paint");
        assert_eq!(app_hint(""), "");
    }
}

#[cfg(test)]
mod tests {
    /// كان `cmd start` يعيد «Launched» لأي اسم حتى لو لم يُفتح شيء.
    #[cfg(windows)]
    #[tokio::test]
    async fn missing_app_is_reported_as_not_opened() {
        let err = super::open_app("NetronNoSuchApp9f3c").await.unwrap_err();
        assert!(err.contains("NOT opened"), "{err}");
    }

    /// قراءة فقط: أسماء عناصر النافذة الأمامية عبر UI Automation (لا نقر).
    #[cfg(windows)]
    #[tokio::test]
    #[ignore]
    async fn lists_foreground_elements() {
        let out = super::ui_element("", "", false).await.unwrap();
        println!("{out}");
        assert!(out.contains("windows:"));
        let miss = super::ui_element("NetronNoSuchButton9f3c", "", true).await.unwrap_err();
        assert!(miss.contains("Nothing was clicked"), "{miss}");
    }

    /// التطبيق الذي تُجرَّب عليه الاختبارات اليدوية: NETRON_TEST_APP، وزر فتح حوار المجلد: NETRON_TEST_BUTTON.
    #[cfg(windows)]
    fn manual_target() -> (String, String) {
        let var = |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.into());
        (var("NETRON_TEST_APP", "SampleApp"), var("NETRON_TEST_BUTTON", "Select folder"))
    }

    /// يدوي: يفتح حوار اختيار مجلد بالاسم، يقرأ عناصره، ثم يلغيه (لا يغير شيئاً).
    #[cfg(windows)]
    #[tokio::test]
    #[ignore]
    async fn folder_dialog_opens_and_closes_by_name() {
        let (app, button) = manual_target();
        println!("{}", super::ui_element(&button, &app, true).await.unwrap());
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        let dialog = super::ui_element("", &app, false).await.unwrap();
        println!("{dialog}");
        let cancel = if dialog.contains("Cancel") { "Cancel" } else { "إلغاء" };
        println!("{:?}", super::ui_element(cancel, &app, true).await);
        assert!(dialog.contains("Select Folder") || dialog.contains("تحديد مجلد"), "{dialog}");
    }

    /// يدوي: المسار الكامل لاختيار مجلد بالأسماء فقط (لا يعدل ملفات).
    #[cfg(windows)]
    #[tokio::test]
    #[ignore]
    async fn a_folder_is_selected_by_name() {
        let (app, button) = manual_target();
        let app = app.as_str();
        let step = |t: String| async move { let r = super::ui_element(&t, app, true).await; println!("{t}: {r:?}"); tokio::time::sleep(std::time::Duration::from_millis(1200)).await; r };
        // حوارات متروكة من تجارب سابقة تُغلق أولاً
        for _ in 0..3 {
            if !super::ui_element("", app, false).await.unwrap_or_default().contains("Cancel") { break; }
            let _ = step("Cancel".into()).await;
        }
        step(button).await.unwrap();
        println!("fill: {:?}", super::ui_fill("Folder:", app, r"C:\Projects\sample").await.unwrap());
        step("Select Folder".into()).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        println!("{}", super::ui_element("", app, false).await.unwrap());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn failed_keyboard_input_is_reported() {
        let mut failing = super::Command::new("sh");
        failing.args(["-c", "echo no display >&2; exit 1"]);
        let err = super::send_input(failing, 1).await.unwrap_err();
        assert!(err.contains("FAILED") && err.contains("no display"), "{err}");
        assert!(super::send_input(super::Command::new("true"), 1).await.is_ok());
    }

    #[test]
    fn waiting_ignores_text_that_was_already_on_screen() {
        let before = "البداية التقرير 0 نتيجة حتى الآن";
        let plan = super::WaitPlan::parse("التقرير|اكتمل الفحص|!نتيجة حتى الآن", before);
        assert_eq!(plan.met(before), None, "لا شيء تحقق في البداية");
        assert!(plan.met("البداية التقرير اكتمل الفحص").unwrap().contains("appeared"));
        assert!(plan.met("البداية التقرير 656 نتيجة").unwrap().contains("disappeared"));
        assert!(super::WaitPlan::parse("التقرير", before).appear.is_empty());
    }

    #[test]
    fn screen_changing_actions_are_followed_by_a_screenshot() {
        for action in ["open_app", "click", "click_element", "type", "key"] { assert!(super::settle_delay(action).is_some(), "{action}"); }
        assert!(super::settle_delay("move").is_none() && super::settle_delay("screenshot").is_none());
    }

    #[test]
    fn named_keys_map_to_sendkeys() {
        assert_eq!(super::sendkeys("enter"), "{ENTER}");
        assert_eq!(super::sendkeys("Ctrl+L"), "^l");
        assert_eq!(super::sendkeys("F5"), "{F5}");
        assert_eq!(super::sendkeys("^c"), "^c");
        assert_eq!(super::escape_sendkeys("a+b (c)"), "a{+}b {(}c{)}");
    }

    #[test]
    fn sendkeys_command_never_embeds_the_payload() {
        // علامات الاقتباس الذكية كانت تكسر سلسلة PowerShell وتنفذ ما بعدها
        let payload = "x\u{2019}); Start-Process calc; (\u{2018}";
        let cmd = super::sendkeys_command(payload);
        let args: Vec<String> = cmd.as_std().get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args.iter().all(|a| !a.contains("calc")), "{args:?}");
        let env = cmd.as_std().get_envs().find(|(k, _)| *k == super::SENDKEYS_ENV).and_then(|(_, v)| v).unwrap();
        assert_eq!(env.to_string_lossy(), payload);
    }
}
