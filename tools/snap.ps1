# Saves a PNG of every visible Monet window (PrintWindow works where screen capture misses them).
# Usage: powershell -File tools\snap.ps1 [outdir]
param([string]$Out = "$PSScriptRoot\..\snaps")
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public class Snap {
 delegate bool EP(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
 [StructLayout(LayoutKind.Sequential)] public struct R { public int l,t,r,b; }
 public static List<object[]> Windows(uint[] ids) { var o = new List<object[]>();
  EnumWindows((h,l)=>{ uint p; GetWindowThreadProcessId(h,out p); R r; if (Array.IndexOf(ids,p)>=0 && IsWindowVisible(h) && GetWindowRect(h,out r) && r.r-r.l>20) o.Add(new object[]{h, r.r-r.l, r.b-r.t, r.l, r.t}); return true;}, IntPtr.Zero); return o; } }
"@
[Snap]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $Out | Out-Null
$ids = [uint32[]](Get-Process monet -ErrorAction Stop).Id
$i = 0
foreach ($w in [Snap]::Windows($ids)) {
  $bmp = New-Object System.Drawing.Bitmap $w[1], $w[2]
  $g = [System.Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
  [Snap]::PrintWindow($w[0], $dc, 2) | Out-Null
  $g.ReleaseHdc($dc); $g.Dispose()
  $f = Join-Path $Out ("win{0}_{1}x{2}_at{3}-{4}.png" -f $i, $w[1], $w[2], $w[3], $w[4]); $bmp.Save($f); $f; $i++
}
