param([int]$x,[int]$y)
Add-Type -Namespace M -Name P -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[M.P]::SetProcessDPIAware() | Out-Null; [M.P]::SetCursorPos($x,$y) | Out-Null
