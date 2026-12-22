# Clicks at physical screen coordinates: powershell -File tools\click.ps1 x y
param([int]$x, [int]$y)
Add-Type -Namespace M -Name C -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(int f, int dx, int dy, int d, IntPtr e); [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[M.C]::SetProcessDPIAware() | Out-Null
[M.C]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 120
. "$PSScriptRoot\guard.ps1"; Assert-Monet $x $y
[M.C]::mouse_event(2,0,0,0,[IntPtr]::Zero); Start-Sleep -Milliseconds 60; [M.C]::mouse_event(4,0,0,0,[IntPtr]::Zero)
