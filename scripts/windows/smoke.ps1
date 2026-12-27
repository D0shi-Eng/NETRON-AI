<#
  Installs the built packages on a clean Windows machine, upgrades from an older version,
  runs the program and removes it. Used by .github/workflows/release.yml.
#>
param(
    [Parameter(Mandatory)][string]$Installers,
    [Parameter(Mandatory)][string]$OldInstallers,
    [Parameter(Mandatory)][string]$Evidence
)
. "$PSScriptRoot/common.ps1"
New-Item -ItemType Directory -Force $Evidence | Out-Null
$Evidence = (Resolve-Path $Evidence).Path
$version = Get-Version
$env:NETRON_HOME = Join-Path $env:RUNNER_TEMP "netron-smoke-home"

function Test-Program($dir) {
    $exe = Join-Path $dir "netron.exe"
    Assert (Test-Path $exe) "installed at $exe"
    foreach ($name in "LICENSE*", "NOTICE*", "THIRD_PARTY_NOTICES.txt") { Assert (Test-Path (Join-Path $dir $name)) "$name is included" }
    $shown = (& $exe --version | Out-String).Trim()
    Assert ($shown -eq "netron $version") "--version prints '$shown'"
    & $exe doctor | Out-File (Join-Path $Evidence "doctor.txt")
    Assert ($LASTEXITCODE -eq 0) "doctor exits 0"
}

function Test-Window($exe, $name) {
    $app = Start-Process $exe -PassThru
    Wait-For "the main window opens" 60 { $app.Refresh(); if ($app.HasExited) { throw "FAILED: the app exited" }; $app.MainWindowTitle -eq "NETRON" }
    # A cold start on a shared machine without a GPU is slow; after it the window must stay responsive.
    Wait-For "the window responds" 60 { $app.Refresh(); $app.Responding }
    $bad = 0
    1..20 | ForEach-Object { Start-Sleep 1; $app.Refresh(); if ($app.HasExited) { throw "FAILED: the app exited" }; if (-not $app.Responding) { $bad++ } }
    Assert ($bad -le 1) "it stays responsive for 20 s ($bad missed)"
    Wait-For "the interface is drawn" 60 { (Save-Screen (Join-Path $Evidence "$name.png")) -gt 50 }
    $children = (Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id)").Name
    Assert ($children -contains "msedgewebview2.exe") "WebView2 is running"
    Assert ($children -notcontains "conhost.exe") "no console window is attached"
    $cpu = $app.TotalProcessorTime.TotalSeconds; Start-Sleep 10; $app.Refresh()
    Write-Host ("info idle CPU {0:n1}% of one core, {1:n0} MB private memory" -f (($app.TotalProcessorTime.TotalSeconds - $cpu) * 10), ($app.PrivateMemorySize64 / 1MB))
    $second = Start-Process $exe -PassThru
    Assert ($second.WaitForExit(30000)) "a second copy exits (single instance)"
    Stop-Process -Id $app.Id -Force
    $app.WaitForExit()
    Start-Sleep 3
}

function Get-Installed { Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*", "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" -ErrorAction SilentlyContinue | Where-Object DisplayName -eq "NETRON" }

$setup = (Get-ChildItem $Installers -Filter *.exe).FullName
$msi = (Get-ChildItem $Installers -Filter *.msi).FullName
$zip = (Get-ChildItem $Installers -Filter *portable.zip).FullName
$oldSetup = (Get-ChildItem $OldInstallers -Filter *.exe).FullName
$oldMsi = (Get-ChildItem $OldInstallers -Filter *.msi).FullName
$marker = Join-Path $env:NETRON_HOME "keep-me.txt"
New-Item -ItemType Directory -Force $env:NETRON_HOME | Out-Null
"user data" | Set-Content $marker

# MSI first: NSIS leaves its folder in the registry for the next install, and the MSI would reuse it.
Write-Host "== MSI (all users)"
Run "msiexec.exe" "/i `"$oldMsi`" /qn /norestart"
Assert ((Get-Installed).DisplayVersion -eq "1.0.0") "the older version is installed"
Run "msiexec.exe" "/i `"$msi`" /qn /norestart"
Assert (@(Get-Installed).Count -eq 1 -and (Get-Installed).DisplayVersion -eq $version) "upgraded in place to $version"
$dir = Join-Path $env:ProgramFiles "NETRON"
Test-Program $dir
Run "msiexec.exe" "/x `"$msi`" /qn /norestart"
Assert (-not (Test-Path (Join-Path $dir "netron.exe"))) "uninstall removes the program"

Write-Host "== NSIS (current user)"
Run $oldSetup "/S"
Assert ((Get-Installed).DisplayVersion -eq "1.0.0") "the older version is installed"
Run $setup "/S"
Assert (@(Get-Installed).Count -eq 1 -and (Get-Installed).DisplayVersion -eq $version) "upgraded in place to $version"
$dir = Join-Path $env:LOCALAPPDATA "NETRON"
Test-Program $dir
$shortcut = Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter "NETRON.lnk"
Assert ($shortcut) "there is a Start menu shortcut"
Test-Window (Join-Path $dir "netron.exe") "installed"
Run (Join-Path $dir "uninstall.exe") "/S"
Wait-For "uninstall removes the program" 30 { -not (Test-Path (Join-Path $dir "netron.exe")) }
Assert (-not (Get-Installed)) "nothing is left in Installed apps"
Assert (Test-Path $marker) "user data survives the upgrade and the uninstall"

Write-Host "== Portable"
Expand-Archive $zip (Join-Path $env:RUNNER_TEMP "portable")
$dir = (Get-ChildItem (Join-Path $env:RUNNER_TEMP "portable") -Directory).FullName
Test-Program $dir
Test-Window (Join-Path $dir "netron.exe") "portable"
