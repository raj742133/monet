# Freezes the development build of Monet to check that its helper brings it back.
Add-Type -Namespace N -Name P -MemberDefinition '[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr h);'
$dev = Join-Path (Split-Path $PSScriptRoot) 'target\fast\monet.exe'
$p = Get-CimInstance Win32_Process -Filter "Name='monet.exe'" | Where-Object { $_.ExecutablePath -eq $dev -and $_.CommandLine -notmatch '--hook' } | Select-Object -First 1
"frozen $($p.ProcessId)"
[void][N.P]::NtSuspendProcess((Get-Process -Id $p.ProcessId).Handle)
$t = Get-Date
do {
  Start-Sleep -Milliseconds 500
  $n = Get-CimInstance Win32_Process -Filter "Name='monet.exe'" | Where-Object { $_.ExecutablePath -eq $dev -and $_.CommandLine -notmatch '--hook' -and $_.ProcessId -ne $p.ProcessId }
} until ($n -or ((Get-Date) - $t).TotalSeconds -gt 40)
"back as $($n.ProcessId) after $([int]((Get-Date) - $t).TotalSeconds) s"
