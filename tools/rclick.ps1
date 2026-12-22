param([int]$x,[int]$y)
Add-Type -Namespace M -Name R -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(int f, int dx, int dy, int d, IntPtr e); [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[M.R]::SetProcessDPIAware() | Out-Null
[M.R]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 300
. "$PSScriptRoot\guard.ps1"; Assert-Monet $x $y
[M.R]::mouse_event(8,0,0,0,[IntPtr]::Zero); Start-Sleep -Milliseconds 60; [M.R]::mouse_event(16,0,0,0,[IntPtr]::Zero)
