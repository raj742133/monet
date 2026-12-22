# Captures one window by title even when others cover it: printwin.ps1 "Monet widget music" name
param([string]$Title,[string]$Name)
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace P -Name W -MemberDefinition '[DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr d,int f);[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();public struct R{public int l,t,r,b;}'
[void][P.W]::SetProcessDPIAware()
$h=[P.W]::FindWindow([NullString]::Value,$Title); $r=New-Object P.W+R; [void][P.W]::GetWindowRect($h,[ref]$r)
$b=New-Object Drawing.Bitmap ($r.r-$r.l),($r.b-$r.t); $g=[Drawing.Graphics]::FromImage($b); $d=$g.GetHdc()
"$h $($r.l),$($r.t) $($b.Width)x$($b.Height) ok=$([P.W]::PrintWindow($h,$d,2))"
$g.ReleaseHdc($d); $b.Save((Join-Path $PSScriptRoot "..\snaps\$Name.png"))
