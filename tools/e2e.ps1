# End-to-end check of a running Monet: taskbar, Win key, shortcuts, dock auto-hide,
# heads-up notifications. Prints PASS/FAIL lines and leaves snapshots in snaps\.
# Usage: powershell -File tools\e2e.ps1   (Monet must be running)
Set-Location "$PSScriptRoot\.."
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public class E {
 delegate bool EP(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll")] public static extern void keybd_event(byte v, byte s, int f, IntPtr e);
 [StructLayout(LayoutKind.Sequential)] public struct R { public int l,t,r,b; }
 public static string Text(IntPtr h) { var s = new StringBuilder(256); GetWindowText(h, s, 256); return s.ToString(); }
 public static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
 public static int[] Rect(IntPtr h) { R r; GetWindowRect(h, out r); return new int[]{r.l, r.t, r.r, r.b}; }
 public static List<IntPtr> Titled(string t) { var o = new List<IntPtr>();
  EnumWindows((h,l)=>{ if (IsWindowVisible(h) && Text(h) == t) o.Add(h); return true; }, IntPtr.Zero); return o; }
 // Keys carrying Monet's test marker, which its hook treats as physical.
 public static void Key(byte vk, bool up) { keybd_event(vk, 0, up ? 2 : 0, (IntPtr)0x4D4F4E54); }
}
"@
[E]::SetProcessDPIAware() | Out-Null
$fails = 0
function Check($name, $ok, $detail) {
  if ($ok) { "PASS  $name  $detail" } else { "FAIL  $name  $detail"; $script:fails++ }
}
function Tap([byte[]]$keys) {
  foreach ($k in $keys) { [E]::Key($k, $false); Start-Sleep -Milliseconds 40 }
  [array]::Reverse($keys)
  foreach ($k in $keys) { [E]::Key($k, $true); Start-Sleep -Milliseconds 40 }
}
function Shown($title) { ([E]::Titled($title)).Count -gt 0 }
function Esc() { [E]::keybd_event(0x1B,0,0,[IntPtr]::Zero); [E]::keybd_event(0x1B,0,2,[IntPtr]::Zero) }
$screenH = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Height
$screenW = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width
Remove-Item snaps\* -ErrorAction SilentlyContinue
[E]::SetCursorPos([int]($screenW/2), [int]($screenH/2)) | Out-Null
Start-Sleep 1

# 1. Taskbar hidden.
$tray = [E]::FindWindow("Shell_TrayWnd", $null)
Check "taskbar hidden" (-not [E]::IsWindowVisible($tray)) ""

# 2. Win tap opens the launcher, not Start.
Tap @(0x5B); Start-Sleep 2
$fg = [E]::GetForegroundWindow()
Check "Win tap -> launcher" (Shown "Monet launcher") ("foreground: " + [E]::Text($fg) + " / " + [E]::Class($fg))
Check "Win tap -> no Start menu" ([E]::Class($fg) -ne "Windows.UI.Core.CoreWindow") ""
powershell -File tools\snap.ps1 | Out-Null
Get-ChildItem snaps\win*.png | ForEach-Object { Move-Item -Force $_.FullName "snaps\launcher_$($_.Name)" }
Esc; Start-Sleep 1
Check "Esc closes launcher" (-not (Shown "Monet launcher")) ""

# 3. Win+N opens the shade; Esc closes it.
Tap @(0x5B, 0x4E); Start-Sleep 2
Check "Win+N -> shade" (Shown "Monet notifications") ""
powershell -File tools\snap.ps1 | Out-Null
Get-ChildItem snaps\win*.png | ForEach-Object { Move-Item -Force $_.FullName "snaps\shade_$($_.Name)" }
Esc; Start-Sleep 1
Check "Esc closes shade" (-not (Shown "Monet notifications")) ""
Check "Win+N -> no launcher" (-not (Shown "Monet launcher")) ""

# 4. Other Win shortcuts still reach Windows: Win+R opens Run.
Tap @(0x5B, 0x52); Start-Sleep 2
$run = [E]::Titled("Run") | Where-Object { [E]::Class($_) -eq "#32770" }
Check "Win+R passes through" ($run.Count -gt 0) ""
foreach ($h in $run) { [E]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
Check "Win+R -> no launcher" (-not (Shown "Monet launcher")) ""

# 5. Dock auto-hide: hidden exactly when the foreground window covers the dock;
#    the bottom edge reveals it.
$dock = ([E]::Titled("Monet"))[0]
# The dock window never moves; the bar slides inside it. So compare the strip
# where the bar sits with what the shell itself reports.
$bar = [E]::Rect($dock)
$scale = [Math]::Max(1, [E]::GetDpiForWindow($dock) / 96.0)
$barBottom = $screenH - 10 * $scale; $barTop = $barBottom - 68 * $scale
function Covered() {
  $f = [E]::GetForegroundWindow(); $r = [E]::Rect($f)
  if ([E]::Class($f) -in "Progman","WorkerW") { return $false }
  return ($r[0] -lt $bar[2]) -and ($r[2] -gt $bar[0]) -and ($r[1] -lt $barBottom) -and ($r[3] -gt $barTop)
}
function DockShown() { (Get-Content "$env:TEMP\monet-dock.log" -Tail 1) -match "shown=1\.00" }
# Another window may move at any moment: agree within 3 s, on an unchanged front window.
function Agrees() {
  for ($i = 0; $i -lt 12; $i++) { $c = Covered; $s = DockShown; if ($c -ne $s -and $c -eq (Covered)) { return $true }; Start-Sleep -Milliseconds 250 }
  $false
}
if (Test-Path "$env:TEMP\monet-dock.log") {
  Start-Sleep 1
  Check "dock hidden iff covered" (Agrees) "covered=$(Covered) shown=$(DockShown)"
  [E]::SetCursorPos([int]($screenW/2), $screenH - 1) | Out-Null; Start-Sleep 1
  Check "bottom edge reveals dock" (DockShown) ""
  [E]::SetCursorPos([int]($screenW/2), [int]($screenH/2)) | Out-Null; Start-Sleep 2
  Check "dock returns to covered state" (Agrees) "covered=$(Covered) shown=$(DockShown)"
} else { "SKIP  dock checks need Monet started with MONET_DEBUG=1" }

# 6. A new notification pops up in the island (the window is fixed; the
# pill appears inside it, so compare what is on screen there).
Add-Type -AssemblyName System.Drawing
function Snap() { $b = New-Object System.Drawing.Bitmap 400, 80; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(760, 0, 0, 0, $b.Size); $g.Dispose(); $b }
function Dark($b) { $n = 0; for ($x = 0; $x -lt 400; $x += 4) { for ($y = 0; $y -lt 80; $y += 4) { $c = $b.GetPixel($x, $y); if ($c.R + $c.G + $c.B -lt 15) { $n++ } } }; $n }
$before = Dark (Snap)
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
$xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$t = $xml.GetElementsByTagName("text"); $t.Item(0).AppendChild($xml.CreateTextNode("Monet test")) | Out-Null; $t.Item(1).AppendChild($xml.CreateTextNode("Heads-up notification check")) | Out-Null
$app = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show([Windows.UI.Notifications.ToastNotification]::new($xml))
Start-Sleep 2
$after = Dark (Snap)
Check "heads-up shows the island" ($after -gt $before + 300) ("black pixels at the top: $before -> $after")
powershell -File tools\snap.ps1 | Out-Null
Get-ChildItem snaps\win*.png | ForEach-Object { Move-Item -Force $_.FullName "snaps\headsup_$($_.Name)" }
[Windows.UI.Notifications.ToastNotificationManager]::History.Clear($app)

"--- $fails failure(s)"
