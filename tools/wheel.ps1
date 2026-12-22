# Scrolls the wheel at physical x y: powershell -File tools\wheel.ps1 x y notches (negative = down)
param([int]$x,[int]$y,[int]$n=-3)
Add-Type -Namespace M -Name W -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(int f, int dx, int dy, int d, IntPtr e); [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[M.W]::SetProcessDPIAware() | Out-Null
[M.W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 150
. "$PSScriptRoot\guard.ps1"; Assert-Monet $x $y
for ($i = 0; $i -lt [Math]::Abs($n); $i++) { [M.W]::mouse_event(0x0800, 0, 0, [Math]::Sign($n) * 120, [IntPtr]::Zero); Start-Sleep -Milliseconds 60 }
