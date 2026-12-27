<#
  A new user's first session with the installed app and a real local model (llama.cpp, no key).
  The interface is driven through WebView2's debugging port by app.e2e.mjs.
#>
param(
    [Parameter(Mandatory)][string]$Installers,
    [Parameter(Mandatory)][string]$Evidence
)
. "$PSScriptRoot/common.ps1"
New-Item -ItemType Directory -Force $Evidence | Out-Null
$Evidence = (Resolve-Path $Evidence).Path
$work = Join-Path $env:RUNNER_TEMP "e2e"
New-Item -ItemType Directory -Force $work, "$work\home", "$work\project" | Out-Null

$release = "https://github.com/ggml-org/llama.cpp/releases/download/b13723/llama-b13723-bin-win-cpu-x64.zip"
$model = "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf"
curl.exe -fsSL --retry 5 -o "$work\llama.zip" $release
Assert ($LASTEXITCODE -eq 0) "llama.cpp downloaded"
curl.exe -fsSL --retry 5 -o "$work\model.gguf" $model
Assert ($LASTEXITCODE -eq 0) "model downloaded"
Expand-Archive "$work\llama.zip" "$work\llama"
$server = (Get-ChildItem "$work\llama" -Recurse -Filter "llama-server.exe").FullName
$llama = Start-Process $server -PassThru -WindowStyle Hidden -RedirectStandardError "$Evidence\llama.log" -ArgumentList "-m `"$work\model.gguf`" --host 127.0.0.1 --port 8080 -c 16384 -np 1 --jinja"
Wait-For "the model server is ready" 180 { try { (Invoke-RestMethod http://127.0.0.1:8080/health).status -eq "ok" } catch { $false } }

Run (Get-ChildItem $Installers -Filter *.exe).FullName "/S"
Push-Location $work
npm init -y | Out-Null
npm install --no-audit --no-fund playwright-core@1.66.1 | Out-Null
Pop-Location
Copy-Item "$PSScriptRoot\app.e2e.mjs" $work

$env:NETRON_HOME = "$work\home"
# WebView2 ignores the environment variable and HKCU in an elevated process, so the machine policy is set.
$policy = "HKLM:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"
New-Item -Force $policy | Out-Null
Set-ItemProperty $policy -Name "netron.exe" -Value "--remote-debugging-port=9333"
$env:E2E_EXE = Join-Path $env:LOCALAPPDATA "NETRON\netron.exe"
$env:E2E_PROJECT = "$work\project"
$env:E2E_EVIDENCE = $Evidence
node "$work\app.e2e.mjs"
$code = $LASTEXITCODE
Save-Screen "$Evidence\desktop.png" | Out-Null
if ($code -ne 0) {
    Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Select-Object -First 1 -ExpandProperty CommandLine | Write-Host
    Get-Content "$Evidence\llama.log" -Tail 15 | Write-Host
}
Stop-Process -Name netron -Force -ErrorAction SilentlyContinue
Stop-Process -Id $llama.Id -Force -ErrorAction SilentlyContinue
exit $code
