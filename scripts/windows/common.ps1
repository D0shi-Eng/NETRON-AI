# Shared by smoke.ps1 and e2e.ps1. These scripts install, stop and remove NETRON: run them on a throwaway machine.
$ErrorActionPreference = "Stop"

function Assert($ok, $message) {
    if (-not $ok) { throw "FAILED: $message" }
    Write-Host "ok  $message"
}

function Run($file, $arguments) {
    $p = Start-Process $file -ArgumentList $arguments -Wait -PassThru
    Assert ($p.ExitCode -eq 0) "$(Split-Path $file -Leaf) $arguments -> exit $($p.ExitCode)"
}

function Get-Version { (Get-Content -Raw apps/desktop/src-tauri/tauri.conf.json | ConvertFrom-Json).version }

# Waits until the condition holds and returns the seconds it took; fails after the limit.
function Wait-For($message, $seconds, [scriptblock]$condition) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $condition)) {
        if ($clock.Elapsed.TotalSeconds -gt $seconds) { throw "FAILED: $message (waited $seconds s)" }
        Start-Sleep -Milliseconds 500
    }
    Write-Host ("ok  {0} ({1:n1} s)" -f $message, $clock.Elapsed.TotalSeconds)
}

function Save-Screen($path) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $bmp.Save($path)
    $colors = @{}
    for ($x = 0; $x -lt $b.Width; $x += 16) { for ($y = 0; $y -lt $b.Height; $y += 16) { $colors[$bmp.GetPixel($x, $y).ToArgb()] = 1 } }
    $colors.Count
}
