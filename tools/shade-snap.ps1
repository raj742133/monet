# Opens the shade with Win+N (test-marked keys) and snapshots Monet's windows.
param([switch]$Power)
Set-Location "$PSScriptRoot\.."
Add-Type -Namespace M -Name K -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte v, byte s, int f, IntPtr e);'
$m = [IntPtr]0x4D4F4E54
[M.K]::keybd_event(0x5B,0,0,$m); [M.K]::keybd_event(0x4E,0,0,$m); [M.K]::keybd_event(0x4E,0,2,$m); [M.K]::keybd_event(0x5B,0,2,$m)
Start-Sleep -Milliseconds 1500
Remove-Item snaps\win* -ErrorAction SilentlyContinue
powershell -File tools\snap.ps1
