# Dot-sourced by the click tools: stops when the point is over a program other
# than Monet, so a test never clicks into something the user has open.
# Set MONET_CLICK_ANY=1 to click anywhere.
function Assert-Monet([int]$x, [int]$y) {
  if ($env:MONET_CLICK_ANY -eq '1') { return }
  Add-Type -Namespace M -Name G -MemberDefinition '[StructLayout(LayoutKind.Sequential)] public struct P { public int X; public int Y; } [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(P p); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);'
  [M.G]::SetProcessDPIAware() | Out-Null
  $p = New-Object M.G+P; $p.X = $x; $p.Y = $y; [uint32]$id = 0
  [M.G]::GetWindowThreadProcessId([M.G]::WindowFromPoint($p), [ref]$id) | Out-Null
  $name = (Get-Process -Id $id -ErrorAction SilentlyContinue).ProcessName
  if ($name -ne 'monet') { Write-Output "REFUSED: ($x,$y) is over '$name', not Monet"; exit 3 }
}
