# Rebuilds (debug), launches Monet with the panel and island open, taps the Win key, snapshots every window.
param([switch]$Release, [switch]$NoWin)
Set-Location "$PSScriptRoot\.."
Get-Process monet -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
$mode = if ($Release) { "--release" } else { "" }
cargo build $mode 2>&1 | Select-String -Pattern '^error' -Context 0,9
$exe = if ($Release) { "target\release\monet.exe" } else { "target\debug\monet.exe" }
$env:MONET_PANEL = "1"; $env:MONET_ISLAND = "1"
Start-Process $exe
Start-Sleep 7
if ($env:MONET_AUTOPLAY) { Start-Sleep 12 }
if (-not $NoWin) { powershell -File tools\winkey.ps1 }
Start-Sleep 2
Remove-Item snaps\* -ErrorAction SilentlyContinue
powershell -File tools\snap.ps1
