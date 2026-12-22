# Drags with the left button from (x1,y1) to (x2,y2) in physical pixels.
# -Shot grabs the screen region "x y w h path" before releasing.
param([int]$x1,[int]$y1,[int]$x2,[int]$y2,[int]$ms=400,[string]$Shot="")
Add-Type -Namespace M -Name D -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern void mouse_event(int f, int x, int y, int d, System.IntPtr e);'
[M.D]::SetProcessDPIAware() | Out-Null
[M.D]::SetCursorPos($x1,$y1) | Out-Null; Start-Sleep -Milliseconds 120
. "$PSScriptRoot\guard.ps1"; Assert-Monet $x1 $y1
[M.D]::mouse_event(2,0,0,0,[IntPtr]::Zero)
$n = 20
for ($i = 1; $i -le $n; $i++) {
  [M.D]::SetCursorPos([int]($x1 + ($x2-$x1)*$i/$n), [int]($y1 + ($y2-$y1)*$i/$n)) | Out-Null
  Start-Sleep -Milliseconds ([int]($ms/$n))
}
if ($Shot) { $a = $Shot -split ' '; Start-Sleep -Milliseconds 150; & powershell -File "$PSScriptRoot\grab.ps1" $a[0] $a[1] $a[2] $a[3] $a[4] }
[M.D]::mouse_event(4,0,0,0,[IntPtr]::Zero)
