# Clicks a point and reports whether Do not disturb flipped, and how fast.
param([int]$x,[int]$y)
$k='HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings'
function Get-Dnd { (Get-ItemProperty $k -ErrorAction SilentlyContinue).NOC_GLOBAL_SETTING_TOASTS_ENABLED }
$before = Get-Dnd
& powershell -File "$PSScriptRoot\click.ps1" $x $y
$sw=[Diagnostics.Stopwatch]::StartNew()
while ($sw.ElapsedMilliseconds -lt 5000) { if ((Get-Dnd) -ne $before) { break }; Start-Sleep -Milliseconds 50 }
"before=$before after=$(Get-Dnd) latency=$($sw.ElapsedMilliseconds)ms"
